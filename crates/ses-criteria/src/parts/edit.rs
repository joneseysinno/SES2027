//! Editing a [`Structure`] the way the parts editor does: add a part, add
//! four walls in one go, connect and disconnect, remove, and the ranks the
//! editor lays the parts out by.

use std::collections::HashMap;

use super::{Link, Part, PartKind, Structure};
use crate::geometry::{Axis, Side};

/// A relationship as the editor lists it on a part.
#[derive(Debug, Clone, PartialEq)]
pub struct Connection {
    /// "sits on", "carries", "attached to", "carries attached", "held by",
    /// "holds", "beside", "has beside".
    pub label: &'static str,
    pub other: String,
    /// Index of the link in `Structure::links`.
    pub link: usize,
}

/// What the editor can make of "connect A to B".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    SitsOn,
    AttachedTo,
    HeldBy,
    /// The reverse of `HeldBy`, so a beam or post line can be connected
    /// from its own panel.
    Holds,
    Beside,
}

impl Relation {
    pub const ALL: [Relation; 5] = [Self::SitsOn, Self::AttachedTo, Self::HeldBy, Self::Holds, Self::Beside];

    pub fn id(self) -> &'static str {
        match self {
            Self::SitsOn => "on",
            Self::AttachedTo => "attached",
            Self::HeldBy => "held",
            Self::Holds => "holds",
            Self::Beside => "beside",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.id() == s)
    }

    /// The core meaning, and whether this word points backward along it.
    /// `held by` names the thing that is supported, so the other thing
    /// supports it.
    pub fn core(self) -> (ses_system::Meaning, bool) {
        match self {
            Self::SitsOn => (ses_system::Meaning::BearsOn, false),
            Self::AttachedTo => (ses_system::Meaning::Attached, false),
            Self::HeldBy => (ses_system::Meaning::Supports, true),
            Self::Holds => (ses_system::Meaning::Supports, false),
            Self::Beside => (ses_system::Meaning::Abuts, false),
        }
    }

    /// Key in [`ses_system::LEGACY`].
    pub fn legacy_source(self) -> &'static str {
        match self {
            Self::SitsOn => "criteria.on",
            Self::AttachedTo => "criteria.attached",
            Self::HeldBy => "criteria.held",
            Self::Holds => "criteria.holds",
            Self::Beside => "criteria.beside",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SitsOn => "sits on",
            Self::AttachedTo => "is attached to",
            Self::HeldBy => "is held by",
            Self::Holds => "holds up",
            Self::Beside => "is beside",
        }
    }
}

impl Structure {
    /// A fresh id: `{prefix}{n}`.
    pub fn next_id(&self, prefix: &str) -> String {
        (1..).map(|n| format!("{prefix}{n}")).find(|id| self.part(id).is_none()).unwrap_or_default()
    }

    /// Add a part; returns its id.
    pub fn add(&mut self, name: &str, kind: PartKind) -> String {
        let prefix = match &kind {
            PartKind::Foundation { .. } => "fdn",
            PartKind::Footing { .. } => "ftg",
            PartKind::Floor { .. } => "floor",
            PartKind::Wall { .. } => "wall",
            PartKind::Roof { .. } => "roof",
            PartKind::Beam { .. } => "beam",
            PartKind::Posts { .. } => "posts",
        };
        let id = self.next_id(prefix);
        self.parts.push(Part { id: id.clone(), name: name.to_string(), kind });
        id
    }

    /// Four walls (south, east, north, west) sitting on `on`, each its own
    /// part; returns their ids.
    pub fn add_walls(&mut self, on: &str, height_ft: f64, label: &str) -> Vec<String> {
        let mut ids = Vec::new();
        for side in [Side::South, Side::East, Side::North, Side::West] {
            let name = format!("{label} {}", side.label());
            let id = self.add(name.trim(), PartKind::Wall { side, height_ft, parapet_ft: 0.0 });
            self.sit_on(&id, on);
            ids.push(id);
        }
        ids
    }

    /// `upper` sits on `lower` too (one `on` hyperedge per upper part).
    pub fn sit_on(&mut self, upper: &str, lower: &str) {
        if upper == lower {
            return;
        }
        for l in &mut self.links {
            if let Link::On { upper: u, lower: ls } = l {
                if u == upper {
                    if !ls.iter().any(|x| x == lower) {
                        ls.push(lower.to_string());
                    }
                    return;
                }
            }
        }
        self.links.push(Link::On { upper: upper.into(), lower: vec![lower.into()] });
    }

    /// Connect `a` to `b`. `sits on` adds to `a`'s supports; the others
    /// replace whatever placed `a` before. Returns a reason when the pair
    /// cannot take that relationship.
    pub fn connect(&mut self, a: &str, rel: Relation, b: &str) -> Result<(), String> {
        let (Some(pa), Some(pb)) = (self.part(a), self.part(b)) else {
            return Err("Pick two parts.".into());
        };
        if a == b {
            return Err("A part cannot connect to itself.".into());
        }
        let (ka, kb) = (&pa.kind, &pb.kind);
        let holder = |k: &PartKind| matches!(k, PartKind::Beam { .. } | PartKind::Posts { .. });
        let held = |k: &PartKind| matches!(k, PartKind::Roof { .. } | PartKind::Beam { .. });
        // Say it either way round: "the beam sits on the posts", "the posts
        // hold the beam", "the beam is held by the posts" are one thing.
        let rel = match rel {
            Relation::SitsOn if held(ka) && holder(kb) => Relation::HeldBy,
            Relation::HeldBy if holder(ka) && held(kb) && !holder(kb) => Relation::Holds,
            Relation::HeldBy if holder(ka) && holder(kb) && matches!(ka, PartKind::Posts { .. }) => Relation::Holds,
            r => r,
        };
        if rel == Relation::Holds {
            if !holder(ka) {
                return Err("Only a beam or posts hold something up.".into());
            }
            if !held(kb) {
                return Err("Posts and beams hold a porch roof or a beam.".into());
            }
            let (a, b) = (b.to_string(), a.to_string());
            return self.connect(&a, Relation::HeldBy, &b);
        }
        let link = match rel {
            Relation::SitsOn => {
                if matches!(ka, PartKind::Footing { .. }) {
                    return Err("A footing is the bottom; things sit on it.".into());
                }
                if matches!(ka, PartKind::Posts { .. }) && !matches!(kb, PartKind::Footing { .. } | PartKind::Floor { .. } | PartKind::Foundation { .. }) {
                    return Err("Posts stand on a footing, a floor or deck, or a foundation.".into());
                }
                // Posts are placed by what they hold; standing them on a
                // footing or deck must not drop that.
                if !matches!(ka, PartKind::Posts { .. }) {
                    self.unplace(a, true);
                }
                self.sit_on(a, b);
                return Ok(());
            }
            Relation::AttachedTo => {
                if !matches!(ka, PartKind::Roof { .. }) || !matches!(kb, PartKind::Wall { .. }) {
                    return Err("Only a roof is attached, and only to a wall.".into());
                }
                Link::Attached { part: a.into(), host: b.into(), below_eave_ft: 0.0, depth_ft: 8.0, from_ft: 0.0, width_ft: 0.0 }
            }
            Relation::HeldBy => {
                if !holder(kb) {
                    return Err("Only a beam or posts hold something up.".into());
                }
                if !held(ka) {
                    return Err("Posts and beams hold a porch roof or a beam.".into());
                }
                // The held part keeps its own placement; the holder is placed by it.
                self.unplace(b, false);
                self.links.push(Link::Held { part: a.into(), support: b.into() });
                return Ok(());
            }
            Relation::Holds => unreachable!(),
            Relation::Beside => {
                if !matches!(ka, PartKind::Foundation { .. }) || !matches!(kb, PartKind::Foundation { .. }) {
                    return Err("Only a foundation is placed beside another foundation.".into());
                }
                if let Some(PartKind::Foundation { at, .. }) = self.parts.iter_mut().find(|p| p.id == a).map(|p| &mut p.kind) {
                    *at = None;
                }
                Link::Beside { part: a.into(), host: b.into(), side: Side::East, offset_ft: 0.0 }
            }
        };
        self.unplace(a, false);
        self.links.push(link);
        Ok(())
    }

    /// Drop the relationships that place `id` (keeping its `on` supports
    /// when `keep_on`).
    fn unplace(&mut self, id: &str, keep_on: bool) {
        self.links.retain(|l| match l {
            Link::On { upper, .. } => keep_on || upper != id,
            other => other.placed() != id,
        });
    }

    /// Remove every relationship between `a` and `b`.
    pub fn disconnect(&mut self, a: &str, b: &str) {
        let pair = |x: &str, y: &str| (x == a && y == b) || (x == b && y == a);
        for l in &mut self.links {
            if let Link::On { upper, lower } = l {
                if upper == a {
                    lower.retain(|x| x != b);
                } else if upper == b {
                    lower.retain(|x| x != a);
                }
            }
        }
        self.links.retain(|l| match l {
            Link::On { lower, .. } => !lower.is_empty(),
            Link::Attached { part, host, .. } | Link::Beside { part, host, .. } => !pair(part, host),
            Link::Held { part, support } => !pair(part, support),
        });
    }

    /// Remove a part and every relationship that names it.
    pub fn remove(&mut self, id: &str) {
        self.parts.retain(|p| p.id != id);
        self.systems.retain(|s| s.part != id);
        for l in &mut self.links {
            if let Link::On { lower, .. } = l {
                lower.retain(|x| x != id);
            }
        }
        self.links.retain(|l| match l {
            Link::On { upper, lower } => upper != id && !lower.is_empty(),
            Link::Attached { part, host, .. } | Link::Beside { part, host, .. } => part != id && host != id,
            Link::Held { part, support } => part != id && support != id,
        });
    }

    /// Every relationship of `id`, seen from `id`.
    pub fn connections(&self, id: &str) -> Vec<Connection> {
        let mut out = Vec::new();
        let mut push = |label, other: &String, link| out.push(Connection { label, other: other.clone(), link });
        for (i, l) in self.links.iter().enumerate() {
            match l {
                Link::On { upper, lower } => {
                    if upper == id {
                        lower.iter().for_each(|x| push("sits on", x, i));
                    } else if lower.iter().any(|x| x == id) {
                        push("carries", upper, i);
                    }
                }
                Link::Attached { part, host, .. } => {
                    if part == id {
                        push("attached to", host, i);
                    } else if host == id {
                        push("carries attached", part, i);
                    }
                }
                Link::Held { part, support } => {
                    if part == id {
                        push("held by", support, i);
                    } else if support == id {
                        push("holds", part, i);
                    }
                }
                Link::Beside { part, host, .. } => {
                    if part == id {
                        push("beside", host, i);
                    } else if host == id {
                        push("has beside", part, i);
                    }
                }
            }
        }
        out
    }

    /// How far up the load path each part is: 0 for what rests on nothing
    /// (footings, posts), one more than the highest thing it rests on
    /// otherwise. The editor draws rank 0 at the bottom. Parts in a loop
    /// get the rank of what was reached first.
    pub fn ranks(&self) -> HashMap<String, usize> {
        // What each part rests on: its `on` supports, its host wall, and
        // whatever holds it.
        let mut rests: HashMap<&str, Vec<&str>> = HashMap::new();
        for l in &self.links {
            match l {
                Link::On { upper, lower } => rests.entry(upper).or_default().extend(lower.iter().map(String::as_str)),
                Link::Attached { part, host, .. } => rests.entry(part).or_default().push(host),
                Link::Held { part, support } => rests.entry(part).or_default().push(support),
                Link::Beside { .. } => {}
            }
        }
        let mut rank: HashMap<String, usize> = HashMap::new();
        fn walk<'a>(id: &'a str, rests: &HashMap<&'a str, Vec<&'a str>>, rank: &mut HashMap<String, usize>, path: &mut Vec<&'a str>) -> usize {
            if let Some(r) = rank.get(id) {
                return *r;
            }
            if path.contains(&id) {
                return 0;
            }
            path.push(id);
            let r = rests.get(id).map_or(0, |ls| ls.iter().map(|l| walk(l, rests, rank, path) + 1).max().unwrap_or(0));
            path.pop();
            rank.insert(id.to_string(), r);
            r
        }
        for p in &self.parts {
            walk(&p.id, &rests, &mut rank, &mut Vec::new());
        }
        rank
    }

    /// A whole porch in one go: a roof attached to `wall` at the eave (its
    /// top at the roof surface over the wall), projecting `p.depth_ft` to a
    /// beam line, the roof running `p.past_beam_ft` past the beam, the beam
    /// held by a post line, and the posts on a footing when `p.footing`.
    /// Returns (roof, beam, posts).
    pub fn add_porch(&mut self, wall: &str, p: &Porch) -> Result<(String, String, String), String> {
        let Some(PartKind::Wall { side, .. }) = self.part(wall).map(|x| x.kind.clone()) else {
            return Err("Select the wall the porch roof hangs from.".into());
        };
        let name = if p.name.is_empty() {
            let l = side.label();
            format!("{}{} porch", l[..1].to_uppercase(), &l[1..])
        } else {
            p.name.clone()
        };
        let ridge = side.axis().other();
        let roof = self.add(
            &format!("{name} roof"),
            PartKind::Roof { form: crate::geometry::RoofForm::Mono, pitch: p.pitch, ridge, reversed: false, heel_ft: p.heel_ft, overhang: Default::default(), surface: Some("roof".into()), open: false },
        );
        self.links.push(Link::Attached { part: roof.clone(), host: wall.into(), below_eave_ft: 0.0, depth_ft: p.depth_ft, from_ft: 0.0, width_ft: 0.0 });
        self.set_past_beam(&roof, p.past_beam_ft);
        self.set_porch_ends(&roof, p.ends_ft);
        let beam = self.add(&format!("{name} beam"), PartKind::Beam { depth_ft: p.beam_depth_ft });
        self.links.push(Link::Held { part: roof.clone(), support: beam.clone() });
        let posts = self.add(&format!("{name} posts"), PartKind::Posts { count: p.posts, bays_ft: Vec::new(), base_ft: p.base_ft });
        self.links.push(Link::Held { part: beam.clone(), support: posts.clone() });
        if p.footing {
            let ftg = self.add(&format!("{name} post footings"), PartKind::Footing { width_ft: 1.5, thickness_ft: 0.67, bottom_ft: 2.5 });
            self.sit_on(&posts, &ftg);
        }
        Ok((roof, beam, posts))
    }

    /// The side of an attached roof that faces away from its wall: where
    /// its beam is and where it overhangs past the beam.
    pub fn free_side(&self, roof: &str) -> Option<Side> {
        self.attached_side(roof)
    }

    /// How far an attached roof runs past its beam line, ft.
    pub fn past_beam(&self, roof: &str) -> f64 {
        match (self.free_side(roof), self.part(roof).map(|p| &p.kind)) {
            (Some(side), Some(PartKind::Roof { overhang, .. })) => overhang.get(side),
            _ => 0.0,
        }
    }

    /// Set how far an attached roof runs past its beam line.
    pub fn set_past_beam(&mut self, roof: &str, v: f64) {
        let Some(side) = self.free_side(roof) else { return };
        if let Some(PartKind::Roof { overhang, .. }) = self.parts.iter_mut().find(|p| p.id == roof).map(|p| &mut p.kind) {
            overhang.set(side, v.max(0.0));
        }
    }

    /// Set an attached roof's overhang at its two ends (along its wall).
    pub fn set_porch_ends(&mut self, roof: &str, v: f64) {
        let Some(side) = self.free_side(roof) else { return };
        if let Some(PartKind::Roof { overhang, .. }) = self.parts.iter_mut().find(|p| p.id == roof).map(|p| &mut p.kind) {
            for s in [Side::North, Side::South, Side::East, Side::West] {
                if s.axis() != side.axis() {
                    overhang.set(s, v.max(0.0));
                }
            }
        }
    }

    /// Set a roof's overhang on its gable ends (or, for a hip or flat
    /// roof, the sides along the ridge) to `v`.
    pub fn set_rake(&mut self, roof: &str, v: f64) {
        self.set_roof_sides(roof, v, true);
    }

    /// Set a roof's overhang on its eave sides to `v`.
    pub fn set_eaves(&mut self, roof: &str, v: f64) {
        self.set_roof_sides(roof, v, false);
    }

    fn set_roof_sides(&mut self, roof: &str, v: f64, ends: bool) {
        if let Some(PartKind::Roof { ridge, overhang, .. }) = self.parts.iter_mut().find(|p| p.id == roof).map(|p| &mut p.kind) {
            for side in [Side::North, Side::South, Side::East, Side::West] {
                // A side faces along the ridge at a gable end.
                let is_end = side.axis() == *ridge;
                if is_end == ends {
                    overhang.set(side, v);
                }
            }
        }
    }
}

/// The numbers of a porch made in one go by [`Structure::add_porch`].
#[derive(Debug, Clone, PartialEq)]
pub struct Porch {
    /// "South porch" when empty.
    pub name: String,
    /// Rise in 12.
    pub pitch: f64,
    /// Plate to roof at the wall line and at the beam, ft (match the main
    /// roof's heel so the porch meets its eave).
    pub heel_ft: f64,
    /// Wall face to the beam line, ft.
    pub depth_ft: f64,
    /// Roof past the beam line, ft.
    pub past_beam_ft: f64,
    /// Roof past the ends of the beam, ft.
    pub ends_ft: f64,
    pub beam_depth_ft: f64,
    pub posts: u32,
    /// Post base above grade (deck top), ft.
    pub base_ft: f64,
    /// Put a footing under the posts.
    pub footing: bool,
}

impl Default for Porch {
    fn default() -> Self {
        Self { name: String::new(), pitch: 4.0, heel_ft: 0.0, depth_ft: 8.0, past_beam_ft: 1.0, ends_ft: 0.0, beam_depth_ft: 1.0, posts: 3, base_ft: 0.0, footing: true }
    }
}

/// Which way a side faces, for labels.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_editor_relation_is_one_core_meaning() {
        for rel in Relation::ALL {
            let hit = ses_system::legacy(rel.legacy_source()).expect(rel.legacy_source());
            let (meaning, reversed) = rel.core();
            assert_eq!(meaning, hit.meaning);
            assert_eq!(reversed, hit.reversed);
        }
    }
}

pub fn ridge_label(a: Axis) -> &'static str {
    match a {
        Axis::X => "east-west",
        Axis::Y => "north-south",
    }
}
