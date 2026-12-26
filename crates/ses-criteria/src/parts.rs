//! The building's systems, stored under their older name (ADR 0013, ADR 0034).
//!
//! A foundation, a floor, one wall (one per side, so an L is more walls),
//! a roof, a beam, or a post line is a system: the structure the forces
//! act on. [`PartKind::thing`] says which [`ses_building::Thing`] that is.
//! A header, a window, or a joist is not one of these records. Criteria
//! (the site and the building specifics) determines the forces on a system
//! and does not define a second wall. A system holds only what is true of
//! it alone. **Where it is comes from its relationships**: walls sit on a
//! floor, a roof sits on walls, a porch roof is attached to a wall 1 ft
//! below the eave, a garage foundation is beside the house foundation.
//! Only a root foundation has a position of its own, and only when it is
//! locked (`at`); otherwise it is at the origin.
//!
//! [`Structure::resolve`] walks the relationships and gives every part a
//! box: plan rectangle, bottom and top elevation, and the number of stories
//! under it. The load sheets still read [`Block`]s; [`Structure::blocks`]
//! makes one block per roof from the resolved parts, so the sheets are the
//! same whether the engineer typed blocks or built the building from parts.
//! [`Structure::from_blocks`] turns saved blocks into parts.
//!
//! A part that cannot be placed (its support is missing, or the
//! relationships loop) or that two relationships place is flagged, never
//! guessed.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::geometry::{Axis, Block, RoofForm, Side, shared_edge};

pub mod drawn;
pub mod edit;
pub mod framing;
pub mod plan_import;
pub mod starters;
pub mod things;

pub use framing::{FloorFraming, SystemOn};
pub use plan_import::PlanProposal;

pub use edit::{Connection, Porch, Relation};

/// Roof overhang beyond each wall face, horizontal, ft.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Overhangs {
    #[serde(default)]
    pub north: f64,
    #[serde(default)]
    pub south: f64,
    #[serde(default)]
    pub east: f64,
    #[serde(default)]
    pub west: f64,
}

impl Overhangs {
    pub fn is_zero(&self) -> bool {
        *self == Self::default()
    }

    /// The same overhang on every side.
    pub fn all(v: f64) -> Self {
        Self { north: v, south: v, east: v, west: v }
    }

    /// `eave` on the eave sides of a roof whose ridge runs along `ridge`,
    /// `rake` on the gable ends.
    pub fn eave_rake(ridge: Axis, eave: f64, rake: f64) -> Self {
        match ridge {
            Axis::X => Self { north: eave, south: eave, east: rake, west: rake },
            Axis::Y => Self { north: rake, south: rake, east: eave, west: eave },
        }
    }

    pub fn get(&self, side: Side) -> f64 {
        match side {
            Side::North => self.north,
            Side::South => self.south,
            Side::East => self.east,
            Side::West => self.west,
        }
    }

    pub fn set(&mut self, side: Side, v: f64) {
        match side {
            Side::North => self.north = v,
            Side::South => self.south = v,
            Side::East => self.east = v,
            Side::West => self.west = v,
        }
    }
}

/// What a foundation is built as. A label for now (the sheets read only
/// its plan and top); foundation design reads it later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoundationForm {
    #[default]
    Slab,
    StemWall,
    Icf,
    Crawl,
    Basement,
}

impl FoundationForm {
    pub const ALL: [FoundationForm; 5] = [Self::Slab, Self::StemWall, Self::Icf, Self::Crawl, Self::Basement];

    pub fn id(self) -> &'static str {
        match self {
            Self::Slab => "slab",
            Self::StemWall => "stem_wall",
            Self::Icf => "icf",
            Self::Crawl => "crawl",
            Self::Basement => "basement",
        }
    }

    pub fn from_id(s: &str) -> Self {
        Self::ALL.into_iter().find(|f| f.id() == s).unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Slab => "Slab on grade",
            Self::StemWall => "Stem wall",
            Self::Icf => "ICF wall",
            Self::Crawl => "Crawl space",
            Self::Basement => "Basement",
        }
    }
}

/// Which system this record is, and the numbers that belong to it alone.
/// The stored name is still `kind` (ADR 0013). The catalog name is
/// [`ses_building::Thing`], from [`PartKind::thing`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PartKind {
    /// The bottom of a stack: the only part with a plan size of its own.
    Foundation {
        #[serde(default)]
        form: FoundationForm,
        length: f64,
        width: f64,
        /// Top above grade, ft.
        #[serde(default)]
        top_ft: f64,
        /// Locked south-west corner, ft. Without it the foundation is
        /// placed by a `beside` relationship, or at the origin.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<[f64; 2]>,
    },
    /// Continuous footing under a foundation; placed from the foundation
    /// that sits on it.
    Footing {
        width_ft: f64,
        thickness_ft: f64,
        /// Bottom below grade, ft (frost depth or deeper).
        bottom_ft: f64,
    },
    Floor {
        #[serde(default)]
        thickness_ft: f64,
    },
    /// One wall: one side of the floor it sits on.
    Wall {
        side: Side,
        /// Floor top to plate, ft.
        height_ft: f64,
        #[serde(default)]
        parapet_ft: f64,
    },
    Roof {
        #[serde(default)]
        form: RoofForm,
        /// Rise in 12.
        #[serde(default)]
        pitch: f64,
        #[serde(default)]
        ridge: Axis,
        #[serde(default)]
        reversed: bool,
        /// Plate to the underside of the roof at the wall line, ft.
        #[serde(default)]
        heel_ft: f64,
        #[serde(default)]
        overhang: Overhangs,
        /// The building surface (criteria `surfaces`) this roof carries.
        #[serde(default)]
        surface: Option<String>,
        /// Open below, like a porch: the walls under it only hold its place
        /// and height (ADR 0167). An attached roof is open without it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        open: bool,
    },
    /// A beam along the free edge of an attached roof (or under another
    /// beam's load), held up by what it is `held` by.
    Beam {
        #[serde(default)]
        depth_ft: f64,
    },
    /// A line of posts holding the free edge of an attached roof, or a
    /// beam. Placed by what it holds; it may also sit on a footing (pads
    /// or screws under each post) or on a floor or deck, which then sets
    /// its base.
    Posts {
        /// Number of posts on the line (0 = not given; read as one at each
        /// end).
        #[serde(default)]
        count: u32,
        /// Centre-to-centre spacing, first post to last, ft. Empty = equal
        /// spacing over the line. When given, the posts are centred on the
        /// line and the count is one more than the spacings.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bays_ft: Vec<f64>,
        /// Bottom of the posts above grade, ft (a deck or pier top), when
        /// they do not sit on a floor or deck part.
        #[serde(default)]
        base_ft: f64,
    },
}

impl PartKind {
    /// The one catalog entry for this system. A header is never a `PartKind`.
    pub fn thing(&self) -> ses_building::Thing {
        match self {
            Self::Foundation { .. } => ses_building::Thing::Foundation,
            Self::Footing { .. } => ses_building::Thing::Footing,
            Self::Floor { .. } => ses_building::Thing::Floor,
            Self::Wall { .. } => ses_building::Thing::Wall,
            Self::Roof { .. } => ses_building::Thing::Roof,
            Self::Beam { .. } => ses_building::Thing::Beam,
            Self::Posts { .. } => ses_building::Thing::PostLine,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Foundation { .. } => "Foundation",
            Self::Footing { .. } => "Footing",
            Self::Beam { .. } => "Beam",
            Self::Floor { .. } => "Floor",
            Self::Wall { .. } => "Wall",
            Self::Roof { .. } => "Roof",
            Self::Posts { .. } => "Posts",
        }
    }

    /// A post line of `count` equally spaced posts standing at grade.
    pub fn posts(count: u32) -> Self {
        Self::Posts { count, bays_ft: Vec::new(), base_ft: 0.0 }
    }
}

/// Where the posts stand along a line `len` ft long, measured from its
/// west or south end.
pub fn post_stations(count: u32, bays_ft: &[f64], len: f64) -> Vec<f64> {
    if !bays_ft.is_empty() {
        let total: f64 = bays_ft.iter().sum();
        let mut at = (len - total) / 2.0;
        let mut out = vec![r6(at)];
        for b in bays_ft {
            at += b;
            out.push(r6(at));
        }
        return out;
    }
    match count {
        0 | 2 => vec![0.0, r6(len)],
        1 => vec![r6(len / 2.0)],
        n => (0..n).map(|i| r6(len * i as f64 / (n - 1) as f64)).collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Part {
    /// Stable id; a roof's id is its block id (`block/{id}/…` values).
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(flatten)]
    pub kind: PartKind,
}

/// How one part is placed from another. These are the graph's
/// relationships (`part.on`, `part.attaches`, `part.held`, `part.beside`);
/// they carry the numbers of the relationship itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "rel", rename_all = "snake_case")]
pub enum Link {
    /// `upper` sits on every part in `lower` (a roof on its walls, walls on
    /// a floor, a floor on walls or a foundation, a foundation on its
    /// footing). Also the gravity path. A foundation keeps its own plan,
    /// so its `on` only carries load; its footing is placed under it.
    On { upper: String, lower: Vec<String> },
    /// A roof attached to a wall: its high edge `below_eave_ft` under the
    /// wall's top, projecting `depth_ft` out, starting `from_ft` along the
    /// wall (from its west or south end), `width_ft` wide (0 = the rest of
    /// the wall).
    Attached {
        part: String,
        host: String,
        #[serde(default)]
        below_eave_ft: f64,
        depth_ft: f64,
        #[serde(default)]
        from_ft: f64,
        #[serde(default)]
        width_ft: f64,
    },
    /// The free edge of `part` (an attached roof, or a beam) is held by
    /// `support` (a beam or a post line), which is placed along that edge.
    Held { part: String, support: String },
    /// Foundation `part` is against `side` of foundation `host`, shifted
    /// `offset_ft` along that side from its west or south end.
    Beside {
        part: String,
        host: String,
        side: Side,
        #[serde(default)]
        offset_ft: f64,
    },
}

impl Link {
    /// The part this relationship places.
    pub fn placed(&self) -> &str {
        match self {
            Self::On { upper, .. } => upper,
            Self::Attached { part, .. } | Self::Beside { part, .. } => part,
            // A post line is placed by the roof it holds.
            Self::Held { support, .. } => support,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::On { .. } => "sits on",
            Self::Attached { .. } => "attached to",
            Self::Held { .. } => "held by",
            Self::Beside { .. } => "beside",
        }
    }
}

/// A plan rectangle, ft: south-west corner and size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub length: f64,
    pub width: f64,
}

impl Rect {
    fn x1(&self) -> f64 {
        self.x + self.length
    }
    fn y1(&self) -> f64 {
        self.y + self.width
    }
    fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect { x, y, length: self.x1().max(o.x1()) - x, width: self.y1().max(o.y1()) - y }
    }
}

/// Where a part ended up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub rect: Rect,
    /// Elevations above grade, ft. For a roof, `bottom` is its low edge and
    /// `top` the edge it bears at (eave; the high edge of an attached roof).
    pub bottom: f64,
    pub top: f64,
    /// Stories of walls under the part (its own included for a wall).
    pub stories: u32,
}

/// The walls under one roof, by the side of the plan they face.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Faces {
    /// (side, wall part id), top story first.
    pub walls: Vec<(Side, String)>,
    /// Tallest story of wall (floor top to plate), ft.
    pub story_ft: f64,
}

impl Faces {
    /// Walls whose face is normal to `axis` (north and south walls face
    /// along y).
    pub fn facing(&self, axis: Axis) -> Vec<String> {
        self.walls.iter().filter(|(s, _)| s.axis() == axis).map(|(_, id)| id.clone()).collect()
    }

    pub fn all(&self) -> Vec<String> {
        self.walls.iter().map(|(_, id)| id.clone()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Resolved {
    pub placed: BTreeMap<String, Placed>,
    pub flags: Vec<String>,
}

/// Block sizes and heights are rounded to a millionth of a foot so a
/// stack of story heights gives back the eave it was split from.
fn r6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Structure {
    #[serde(default)]
    pub parts: Vec<Part>,
    #[serde(default)]
    pub links: Vec<Link>,
    /// Framing systems called out on parts (a floor's template and what
    /// it changes; ADR 0015). Members are derived, never stored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub systems: Vec<SystemOn>,
}

impl Structure {
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    pub fn part(&self, id: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }

    fn name<'a>(&'a self, id: &'a str) -> &'a str {
        match self.part(id) {
            Some(p) if !p.name.is_empty() => &p.name,
            _ => id,
        }
    }

    /// Place every part from its relationships.
    pub fn resolve(&self) -> Resolved {
        let mut out = Resolved::default();
        let mut seen = std::collections::HashSet::new();
        for p in &self.parts {
            if !seen.insert(p.id.as_str()) {
                out.flags.push(format!("Part id {} is used twice.", p.id));
            }
        }
        for l in &self.links {
            let mut ends = vec![l.placed()];
            match l {
                Link::On { lower, .. } => ends.extend(lower.iter().map(String::as_str)),
                Link::Attached { host, .. } | Link::Beside { host, .. } => ends.push(host),
                Link::Held { part, .. } => ends.push(part),
            }
            for e in ends {
                if self.part(e).is_none() {
                    out.flags.push(format!("A \"{}\" relationship names part {e}, which does not exist.", l.label()));
                }
            }
        }
        // The one relationship that places each part.
        let mut placer: HashMap<&str, &Link> = HashMap::new();
        for l in &self.links {
            let id = l.placed();
            if self.carries_only(l) {
                continue;
            }
            if placer.contains_key(id) {
                out.flags.push(format!("{} is placed by two relationships; the first one is used.", self.name(id)));
                continue;
            }
            placer.insert(id, l);
        }
        for p in &self.parts {
            if let PartKind::Foundation { at: Some(_), .. } = p.kind {
                if placer.contains_key(p.id.as_str()) {
                    out.flags.push(format!("{} is locked in place and also placed by a relationship; the lock is used.", self.name(&p.id)));
                }
            }
        }

        // Place in passes until nothing moves: each pass places what it can
        // from parts already placed. A loop never resolves and is flagged.
        loop {
            let mut moved = false;
            for p in &self.parts {
                if out.placed.contains_key(&p.id) {
                    continue;
                }
                if let Some(at) = self.place(p, placer.get(p.id.as_str()).copied(), &out.placed, &mut out.flags) {
                    out.placed.insert(p.id.clone(), at);
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
        for p in &self.parts {
            if !out.placed.contains_key(&p.id) && matches!(p.kind, PartKind::Posts { .. }) && !self.links.iter().any(|l| matches!(l, Link::Held { support, .. } if support == &p.id)) {
                out.flags.push(format!("{} hold nothing up yet: connect them to the beam or porch roof they hold (\"holds\").", self.name(&p.id)));
                continue;
            }
            if !out.placed.contains_key(&p.id) {
                out.flags.push(format!(
                    "{} could not be placed: it rests on a part that is not placed, or its relationships go in a loop.",
                    self.name(&p.id)
                ));
            }
        }
        out
    }

    /// A foundation sitting on its footing: the link carries load but does
    /// not place the foundation (it keeps its own plan).
    ///
    /// Posts are placed by what they hold; what they sit on (a footing, a
    /// deck, a floor) only sets their base and takes their load.
    fn carries_only(&self, l: &Link) -> bool {
        matches!(l, Link::On { upper, .. } if matches!(self.part(upper).map(|p| &p.kind), Some(PartKind::Foundation { .. } | PartKind::Posts { .. })))
    }

    /// The line along which `part` hands its load to what holds it: the
    /// free (low) edge of an attached roof, or a beam's own line.
    fn held_line(&self, part: &str, at: &Placed) -> Option<Rect> {
        let r = at.rect;
        match self.part(part).map(|p| &p.kind) {
            Some(PartKind::Roof { .. }) => Some(match self.attached_side(part)? {
                Side::South => Rect { x: r.x, y: r.y, length: r.length, width: 0.0 },
                Side::North => Rect { x: r.x, y: r.y1(), length: r.length, width: 0.0 },
                Side::West => Rect { x: r.x, y: r.y, length: 0.0, width: r.width },
                Side::East => Rect { x: r.x1(), y: r.y, length: 0.0, width: r.width },
            }),
            Some(PartKind::Beam { .. } | PartKind::Posts { .. }) => Some(r),
            _ => None,
        }
    }

    /// One part's box, once what it depends on is placed.
    fn place(&self, p: &Part, by: Option<&Link>, placed: &BTreeMap<String, Placed>, flags: &mut Vec<String>) -> Option<Placed> {
        if let PartKind::Footing { thickness_ft, bottom_ft, .. } = &p.kind {
            // Under the foundation (or post line) that sits on it.
            let fdn = self.links.iter().find_map(|l| match l {
                Link::On { upper, lower } if lower.iter().any(|x| x == &p.id) && self.carries_only(l) => Some(upper),
                _ => None,
            });
            let Some(fdn) = fdn else {
                flags.push(format!("{} has nothing sitting on it (a foundation or posts).", self.name(&p.id)));
                return None;
            };
            let f = placed.get(fdn)?;
            return Some(Placed { rect: f.rect, bottom: -bottom_ft, top: thickness_ft - bottom_ft, stories: 0 });
        }
        if let PartKind::Foundation { length, width, top_ft, at, .. } = &p.kind {
            let rect = match (at, by) {
                (Some([x, y]), _) => Rect { x: *x, y: *y, length: *length, width: *width },
                (None, Some(Link::Beside { host, side, offset_ft, .. })) => {
                    let h = placed.get(host)?.rect;
                    let (x, y) = match side {
                        Side::East => (h.x1(), h.y + offset_ft),
                        Side::West => (h.x - length, h.y + offset_ft),
                        Side::North => (h.x + offset_ft, h.y1()),
                        Side::South => (h.x + offset_ft, h.y - width),
                    };
                    Rect { x: r6(x), y: r6(y), length: *length, width: *width }
                }
                (None, None) => Rect { x: 0.0, y: 0.0, length: *length, width: *width },
                (None, Some(l)) => {
                    flags.push(format!("A foundation is placed by \"beside\" or a lock, not \"{}\" ({}).", l.label(), self.name(&p.id)));
                    return None;
                }
            };
            return Some(Placed { rect, bottom: 0.0, top: r6(*top_ft), stories: 0 });
        }
        match by? {
            Link::On { lower, .. } => {
                let below: Vec<&Placed> = lower.iter().map(|id| placed.get(id)).collect::<Option<_>>()?;
                let first = below.first()?;
                let rect = below.iter().skip(1).fold(first.rect, |r, b| r.union(&b.rect));
                let base = below.iter().map(|b| b.top).fold(f64::MIN, f64::max);
                let stories = below.iter().map(|b| b.stories).max().unwrap_or(0);
                Some(match &p.kind {
                    PartKind::Floor { thickness_ft } => Placed { rect, bottom: base, top: base + thickness_ft, stories },
                    PartKind::Wall { height_ft, .. } => Placed { rect, bottom: base, top: base + height_ft, stories: stories + 1 },
                    PartKind::Roof { heel_ft, .. } => {
                        let eave = base + heel_ft;
                        Placed { rect, bottom: eave, top: eave, stories }
                    }
                    PartKind::Posts { .. } | PartKind::Beam { .. } => Placed { rect, bottom: base, top: base, stories },
                    PartKind::Foundation { .. } | PartKind::Footing { .. } => unreachable!(),
                })
            }
            Link::Attached { host, below_eave_ft, depth_ft, from_ft, width_ft, .. } => {
                let PartKind::Roof { form, pitch, .. } = &p.kind else {
                    flags.push(format!("Only a roof can be attached to a wall ({}).", self.name(&p.id)));
                    return None;
                };
                let side = match self.part(host).map(|h| &h.kind) {
                    Some(PartKind::Wall { side, .. }) => *side,
                    _ => {
                        flags.push(format!("{} is attached to {}, which is not a wall.", self.name(&p.id), self.name(host)));
                        return None;
                    }
                };
                let h = placed.get(host)?;
                let w = h.rect;
                let along = match side.axis() {
                    Axis::Y => w.length,
                    Axis::X => w.width,
                };
                let span = if *width_ft > 0.0 { *width_ft } else { along - from_ft };
                let d = *depth_ft;
                let rect = match side {
                    Side::South => Rect { x: w.x + from_ft, y: w.y - d, length: span, width: d },
                    Side::North => Rect { x: w.x + from_ft, y: w.y1(), length: span, width: d },
                    Side::West => Rect { x: w.x - d, y: w.y + from_ft, length: d, width: span },
                    Side::East => Rect { x: w.x1(), y: w.y + from_ft, length: d, width: span },
                };
                let rect = Rect { x: r6(rect.x), y: r6(rect.y), length: r6(rect.length), width: r6(rect.width) };
                let PartKind::Roof { heel_ft, .. } = &p.kind else { unreachable!() };
                // The roof surface at the wall line, like a roof sitting on
                // walls: plate plus heel.
                let high = h.top - below_eave_ft + heel_ft;
                let rise = if *form == RoofForm::Flat { 0.0 } else { pitch.max(0.0) / 12.0 * d };
                Some(Placed { rect, bottom: high - rise, top: high, stories: 1 })
            }
            Link::Held { part, .. } => {
                // Along the held part's free edge, under it.
                let held = placed.get(part)?;
                let Some(rect) = self.held_line(part, held) else {
                    flags.push(format!("{} is held by {}, but only an attached roof or a beam is held.", self.name(part), self.name(&p.id)));
                    return None;
                };
                // Under the roof's framing (its heel) at the held line.
                let heel = match self.part(part).map(|x| &x.kind) {
                    Some(PartKind::Roof { heel_ft, .. }) => *heel_ft,
                    _ => 0.0,
                };
                let top = held.bottom - heel;
                Some(match &p.kind {
                    PartKind::Beam { depth_ft } => Placed { rect, bottom: top - depth_ft, top, stories: 0 },
                    PartKind::Posts { base_ft, .. } => {
                        let bottom = match self.posts_stand_on(&p.id) {
                            Some(on) => placed.get(on)?.top,
                            None => *base_ft,
                        };
                        Placed { rect, bottom, top, stories: 0 }
                    }
                    _ => {
                        flags.push(format!("{} holds {}, but only a beam or posts hold.", self.name(&p.id), self.name(part)));
                        return None;
                    }
                })
            }
            Link::Beside { .. } => {
                flags.push(format!("Only a foundation is placed \"beside\" another ({}).", self.name(&p.id)));
                None
            }
        }
    }

    /// The floor, deck or foundation a post line stands on (a footing under
    /// it does not set its base).
    fn posts_stand_on(&self, posts: &str) -> Option<&str> {
        self.links.iter().find_map(|l| match l {
            Link::On { upper, lower } if upper == posts => lower
                .iter()
                .find(|x| matches!(self.part(x).map(|p| &p.kind), Some(PartKind::Floor { .. } | PartKind::Foundation { .. })))
                .map(String::as_str),
            _ => None,
        })
    }

    /// Where each post of a post line stands, ft along its line from the
    /// west or south end, once placed.
    pub fn stations(&self, posts: &str, r: &Resolved) -> Vec<f64> {
        let (Some(PartKind::Posts { count, bays_ft, .. }), Some(at)) = (self.part(posts).map(|p| &p.kind), r.placed.get(posts)) else {
            return Vec::new();
        };
        post_stations(*count, bays_ft, at.rect.length.max(at.rect.width))
    }

    /// The spans of a beam between the posts that hold it, ft.
    pub fn beam_spans(&self, beam: &str, r: &Resolved) -> Vec<f64> {
        let posts = self.links.iter().find_map(|l| match l {
            Link::Held { part, support } if part == beam && matches!(self.part(support).map(|p| &p.kind), Some(PartKind::Posts { .. })) => Some(support),
            _ => None,
        });
        let Some(posts) = posts else { return Vec::new() };
        self.stations(posts, r).windows(2).map(|w| r6(w[1] - w[0])).collect()
    }

    /// The wall side an attached roof hangs from.
    pub fn attached_side(&self, roof: &str) -> Option<Side> {
        self.links.iter().find_map(|l| match l {
            Link::Attached { part, host, .. } if part == roof => match self.part(host).map(|h| &h.kind) {
                Some(PartKind::Wall { side, .. }) => Some(*side),
                _ => None,
            },
            _ => None,
        })
    }

    /// The walls under roof `roof`, every story down to the foundation,
    /// found by walking the `on` relationships (roof on walls, walls on a
    /// floor, the floor on the walls below...). The wind sheets link the
    /// pressures on a face to these parts.
    pub fn faces(&self, roof: &str) -> Faces {
        let mut out = Faces::default();
        let mut seen = std::collections::HashSet::new();
        let mut next = vec![roof.to_string()];
        while let Some(id) = next.pop() {
            for l in &self.links {
                let Link::On { upper, lower } = l else { continue };
                if *upper != id {
                    continue;
                }
                for low in lower {
                    if !seen.insert(low.clone()) {
                        continue;
                    }
                    match self.part(low).map(|p| &p.kind) {
                        Some(PartKind::Wall { side, height_ft, .. }) => {
                            out.walls.push((*side, low.clone()));
                            out.story_ft = out.story_ft.max(*height_ft);
                            next.push(low.clone());
                        }
                        Some(PartKind::Floor { .. }) => next.push(low.clone()),
                        _ => {}
                    }
                }
            }
        }
        out
    }

    /// One block per placed roof, in part order, and the flags.
    pub fn blocks(&self) -> (Vec<Block>, Vec<String>) {
        let r = self.resolve();
        let mut blocks = Vec::new();
        for p in &self.parts {
            let PartKind::Roof { form, pitch, ridge, reversed, surface, overhang, open, .. } = &p.kind else { continue };
            let Some(at) = r.placed.get(&p.id) else { continue };
            let mut b = Block::new(&p.id, if p.name.is_empty() { &p.id } else { &p.name });
            b.x = r6(at.rect.x);
            b.y = r6(at.rect.y);
            b.length = r6(at.rect.length);
            b.width = r6(at.rect.width);
            b.eave_ft = r6(at.bottom);
            b.roof = *form;
            b.pitch = *pitch;
            b.ridge = *ridge;
            b.reversed = *reversed;
            b.stories = at.stories.max(1);
            b.roof_surface = surface.clone();
            b.overhang = *overhang;
            b.parapet_ft = 0.0;
            b.porch = *open;
            match self.attached_side(&p.id) {
                Some(side) => {
                    // A porch roof slopes away from its wall: mono, high edge
                    // at the wall.
                    if *form != RoofForm::Flat {
                        b.roof = RoofForm::Mono;
                    }
                    let (ridge, reversed) = match side {
                        Side::South => (Axis::X, false),
                        Side::North => (Axis::X, true),
                        Side::West => (Axis::Y, false),
                        Side::East => (Axis::Y, true),
                    };
                    b.ridge = ridge;
                    b.reversed = reversed;
                    b.porch = true;
                }
                None => {
                    b.parapet_ft = self.walls_under(&p.id).iter().map(|w| match &w.kind {
                        PartKind::Wall { parapet_ft, .. } => *parapet_ft,
                        _ => 0.0,
                    }).fold(0.0, f64::max);
                }
            }
            blocks.push(b);
        }
        (blocks, r.flags)
    }

    /// The walls a part sits on directly.
    fn walls_under(&self, id: &str) -> Vec<&Part> {
        self.links
            .iter()
            .filter_map(|l| match l {
                Link::On { upper, lower } if upper == id => Some(lower),
                _ => None,
            })
            .flatten()
            .filter_map(|w| self.part(w))
            .filter(|w| matches!(w.kind, PartKind::Wall { .. }))
            .collect()
    }

    /// Parts from blocks: per block a foundation, a floor, four walls per
    /// story (stories split the eave height evenly, parapets on the top
    /// walls), floors between stories, and the roof (id = block id). A
    /// block that shares an edge with an earlier one is placed beside it;
    /// any other block is locked where it is.
    pub fn from_blocks(blocks: &[Block]) -> Structure {
        let mut s = Structure::default();
        for (j, b) in blocks.iter().enumerate() {
            let id = |tail: &str| format!("{}/{tail}", b.id);
            let beside = blocks[..j].iter().find_map(|a| {
                let (side, _, _) = shared_edge(a, b)?;
                let offset = match side.axis() {
                    Axis::X => b.y - a.y,
                    Axis::Y => b.x - a.x,
                };
                Some((a, side, offset))
            });
            let at = if beside.is_some() || (j == 0 && b.x == 0.0 && b.y == 0.0) { None } else { Some([b.x, b.y]) };
            s.parts.push(Part {
                id: id("fdn"),
                name: format!("{} foundation", b.name),
                kind: PartKind::Foundation { form: FoundationForm::Slab, length: b.length, width: b.width, top_ft: 0.0, at },
            });
            if let Some((a, side, offset)) = beside {
                s.links.push(Link::Beside { part: id("fdn"), host: format!("{}/fdn", a.id), side, offset_ft: r6(offset) });
            }
            let n = b.stories.max(1);
            let story = b.eave_ft / n as f64;
            let mut under = vec![id("fdn")];
            for i in 1..=n {
                let floor = id(&format!("f{i}"));
                s.parts.push(Part { id: floor.clone(), name: format!("{} floor {i}", b.name), kind: PartKind::Floor { thickness_ft: 0.0 } });
                s.links.push(Link::On { upper: floor.clone(), lower: std::mem::take(&mut under) });
                // The top story takes the remainder so the stack adds up.
                let h = if i == n { b.eave_ft - story * (n - 1) as f64 } else { story };
                for side in [Side::South, Side::East, Side::North, Side::West] {
                    let wall = id(&format!("w{i}{}", &side.label()[..1]));
                    s.parts.push(Part {
                        id: wall.clone(),
                        name: format!("{} {} wall {i}", b.name, side.label()),
                        kind: PartKind::Wall { side, height_ft: h, parapet_ft: if i == n { b.parapet_ft } else { 0.0 } },
                    });
                    s.links.push(Link::On { upper: wall.clone(), lower: vec![floor.clone()] });
                    under.push(wall);
                }
            }
            s.parts.push(Part {
                id: b.id.clone(),
                name: b.name.clone(),
                kind: PartKind::Roof {
                    form: b.roof,
                    pitch: b.pitch,
                    ridge: b.ridge,
                    reversed: b.reversed,
                    heel_ft: 0.0,
                    overhang: b.overhang,
                    surface: b.roof_surface.clone(),
                    open: b.porch,
                },
            });
            s.links.push(Link::On { upper: b.id.clone(), lower: under });
        }
        s
    }

    /// The stack under each roof, top down (`Roof`, `Walls 2 (4)`,
    /// `Floor 2`, …), with attached roofs and post lines after the wall
    /// they hang from: one line per entry, for the geometry screen.
    pub fn outline(&self) -> Vec<String> {
        let r = self.resolve();
        let mut out = Vec::new();
        let fmt = |v: f64| if (v - v.round()).abs() < 1e-9 { format!("{v:.0}") } else { format!("{v:.2}") };
        for p in &self.parts {
            let at = r.placed.get(&p.id);
            let line = match (&p.kind, at) {
                (PartKind::Foundation { form, length, width, .. }, Some(a)) => format!("{} · {}, {} × {} ft at ({}, {})", p.name, form.label(), fmt(*length), fmt(*width), fmt(a.rect.x), fmt(a.rect.y)),
                (PartKind::Footing { width_ft, bottom_ft, .. }, Some(_)) => format!("{} · {} ft wide, bottom {} ft below grade", p.name, fmt(*width_ft), fmt(*bottom_ft)),
                (PartKind::Beam { depth_ft }, Some(a)) => {
                    let spans = self.beam_spans(&p.id, &r);
                    let spans = if spans.is_empty() { String::new() } else { format!(", spans {} ft", spans.iter().map(|v| fmt(*v)).collect::<Vec<_>>().join(" / ")) };
                    format!("{} · {} ft deep, top {} ft{spans}", p.name, fmt(*depth_ft), fmt(a.top))
                }
                (PartKind::Floor { thickness_ft }, Some(a)) => format!("{} · top {} ft (thickness {} ft)", p.name, fmt(a.top), fmt(*thickness_ft)),
                (PartKind::Wall { height_ft, parapet_ft, .. }, Some(a)) => {
                    let par = if *parapet_ft > 0.0 { format!(", parapet {} ft", fmt(*parapet_ft)) } else { String::new() };
                    format!("{} · {} ft, top {} ft{par}", p.name, fmt(*height_ft), fmt(a.top))
                }
                (PartKind::Roof { form, pitch, .. }, Some(a)) => {
                    let how = self.links.iter().find(|l| l.placed() == p.id).map(|l| l.label()).unwrap_or("");
                    format!("{} · {} {} · eave {} ft · {how}", p.name, form.label(), if *form == RoofForm::Flat { String::new() } else { format!("{}:12", fmt(*pitch)) }, fmt(a.bottom))
                }
                (PartKind::Posts { .. }, Some(a)) => {
                    let n = self.stations(&p.id, &r).len();
                    format!("{} · {n} posts, {} ft high (from {} to {} ft)", p.name, fmt(a.top - a.bottom), fmt(a.bottom), fmt(a.top))
                }
                (k, None) => format!("{} · {} (not placed)", p.name, k.label()),
            };
            out.push(line);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{BuildingGeometry, steps};
    use ses_building::{Rank, Thing};

    #[test]
    fn every_stored_system_is_a_system_in_the_catalog() {
        let kinds = [
            PartKind::Foundation {
                form: FoundationForm::Slab,
                length: 1.0,
                width: 1.0,
                top_ft: 0.0,
                at: None,
            },
            PartKind::Footing { width_ft: 1.0, thickness_ft: 1.0, bottom_ft: 1.0 },
            PartKind::Floor { thickness_ft: 1.0 },
            PartKind::Wall { side: Side::South, height_ft: 9.0, parapet_ft: 0.0 },
            PartKind::Roof {
                form: RoofForm::Gable,
                pitch: 6.0,
                ridge: Axis::X,
                reversed: false,
                heel_ft: 0.0,
                overhang: Overhangs::default(),
                surface: None,
                open: false,
            },
            PartKind::Beam { depth_ft: 1.0 },
            PartKind::posts(2),
        ];
        for kind in &kinds {
            let one = matches!(kind, PartKind::Beam { .. } | PartKind::Footing { .. });
            let rank = if one { Rank::Element } else { Rank::Assembly };
            assert_eq!(kind.thing().rank(), rank, "{}", kind.label());
        }
        assert_eq!(kinds[3].thing(), Thing::Wall);
        assert_eq!(kinds[5].thing(), Thing::Beam);
        assert_eq!(kinds[6].thing(), Thing::PostLine);
    }

    fn house() -> Structure {
        let mut s = Structure::default();
        s.parts.push(Part { id: "fdn".into(), name: "Foundation".into(), kind: PartKind::Foundation { form: FoundationForm::Slab, length: 40.0, width: 28.0, top_ft: 0.0, at: None } });
        s.parts.push(Part { id: "f1".into(), name: "Floor 1".into(), kind: PartKind::Floor { thickness_ft: 0.0 } });
        s.links.push(Link::On { upper: "f1".into(), lower: vec!["fdn".into()] });
        let mut walls = Vec::new();
        for side in [Side::South, Side::East, Side::North, Side::West] {
            let id = format!("w1{}", &side.label()[..1]);
            s.parts.push(Part { id: id.clone(), name: format!("{} wall", side.label()), kind: PartKind::Wall { side, height_ft: 9.0, parapet_ft: 0.0 } });
            s.links.push(Link::On { upper: id.clone(), lower: vec!["f1".into()] });
            walls.push(id);
        }
        s.parts.push(Part { id: "f2".into(), name: "Floor 2".into(), kind: PartKind::Floor { thickness_ft: 1.0 } });
        s.links.push(Link::On { upper: "f2".into(), lower: walls });
        let mut walls = Vec::new();
        for side in [Side::South, Side::East, Side::North, Side::West] {
            let id = format!("w2{}", &side.label()[..1]);
            s.parts.push(Part { id: id.clone(), name: format!("{} wall 2", side.label()), kind: PartKind::Wall { side, height_ft: 8.0, parapet_ft: 0.0 } });
            s.links.push(Link::On { upper: id.clone(), lower: vec!["f2".into()] });
            walls.push(id);
        }
        s.parts.push(Part {
            id: "b1".into(),
            name: "House".into(),
            kind: PartKind::Roof { form: RoofForm::Gable, pitch: 6.0, ridge: Axis::X, reversed: false, heel_ft: 0.5, overhang: Overhangs::eave_rake(Axis::X, 2.0, 1.0), surface: Some("roof".into()), open: false },
        });
        s.links.push(Link::On { upper: "b1".into(), lower: walls });
        s
    }

    fn porch(s: &mut Structure, wall: &str) {
        s.parts.push(Part {
            id: "p1".into(),
            name: "Porch".into(),
            kind: PartKind::Roof { form: RoofForm::Gable, pitch: 3.0, ridge: Axis::X, reversed: false, heel_ft: 0.0, overhang: Overhangs::default(), surface: None, open: false },
        });
        s.links.push(Link::Attached { part: "p1".into(), host: wall.into(), below_eave_ft: 1.0, depth_ft: 8.0, from_ft: 10.0, width_ft: 20.0 });
        s.parts.push(Part { id: "posts".into(), name: "Porch posts".into(), kind: PartKind::posts(2) });
        s.links.push(Link::Held { part: "p1".into(), support: "posts".into() });
    }

    #[test]
    fn a_two_story_stack_adds_up() {
        let s = house();
        let r = s.resolve();
        assert!(r.flags.is_empty(), "{:?}", r.flags);
        let roof = r.placed["b1"];
        // 9 + 1 + 8 + 0.5 heel
        assert_eq!(roof.bottom, 18.5);
        assert_eq!(roof.stories, 2);
        let (blocks, _) = s.blocks();
        assert_eq!(blocks.len(), 1);
        let b = &blocks[0];
        assert_eq!((b.x, b.y, b.length, b.width, b.eave_ft, b.stories), (0.0, 0.0, 40.0, 28.0, 18.5, 2));
    }

    #[test]
    fn a_porch_hangs_off_its_wall_and_makes_a_step() {
        let mut s = house();
        porch(&mut s, "w1s");
        let r = s.resolve();
        assert!(r.flags.is_empty(), "{:?}", r.flags);
        let (blocks, _) = s.blocks();
        let p = blocks.iter().find(|b| b.id == "p1").unwrap();
        // South of the house, 10 ft in from the west end, 20 ft wide, 8 deep.
        assert_eq!((p.x, p.y, p.length, p.width), (10.0, -8.0, 20.0, 8.0));
        assert_eq!(p.roof, RoofForm::Mono);
        assert_eq!(p.mono_high_side(), Side::North);
        // High edge 1 ft under the level-1 wall top (9 ft); 3:12 over 8 ft.
        assert!((p.ridge_ft() - 8.0).abs() < 1e-9);
        assert!((p.eave_ft - 6.0).abs() < 1e-9);
        assert_eq!(r.placed["posts"].top, 6.0);
        // The house wall above the porch is a roof step.
        let g = BuildingGeometry { blocks, ..Default::default() };
        let st = steps(&g);
        assert_eq!(st.len(), 1);
        assert_eq!((st[0].upper.as_str(), st[0].lower.as_str(), st[0].side), ("b1", "p1", Side::South));
        assert!((st[0].height - (18.5 - 8.0)).abs() < 1e-9);
        assert_eq!((st[0].from, st[0].to), (10.0, 30.0));
    }

    #[test]
    fn a_north_porch_slopes_north() {
        let mut s = house();
        porch(&mut s, "w1n");
        let (blocks, flags) = s.blocks();
        assert!(flags.is_empty());
        let p = blocks.iter().find(|b| b.id == "p1").unwrap();
        assert_eq!((p.y, p.width), (28.0, 8.0));
        assert_eq!(p.mono_high_side(), Side::South);
        let st = steps(&BuildingGeometry { blocks: blocks.clone(), ..Default::default() });
        assert_eq!(st[0].side, Side::North);
    }

    #[test]
    fn moving_the_house_moves_the_porch() {
        let mut s = house();
        porch(&mut s, "w1e");
        if let PartKind::Foundation { at, .. } = &mut s.parts[0].kind {
            *at = Some([100.0, 50.0]);
        }
        let (blocks, _) = s.blocks();
        let p = blocks.iter().find(|b| b.id == "p1").unwrap();
        assert_eq!((p.x, p.y, p.length, p.width), (140.0, 60.0, 8.0, 20.0));
    }

    #[test]
    fn loops_missing_parts_and_double_placement_are_flagged() {
        let mut s = house();
        s.links.push(Link::On { upper: "f1".into(), lower: vec!["b1".into()] });
        let r = s.resolve();
        assert!(r.flags.iter().any(|f| f.contains("placed by two")), "{:?}", r.flags);

        let mut s = Structure::default();
        s.parts.push(Part { id: "a".into(), name: "A".into(), kind: PartKind::Floor { thickness_ft: 0.0 } });
        s.parts.push(Part { id: "b".into(), name: "B".into(), kind: PartKind::Floor { thickness_ft: 0.0 } });
        s.links.push(Link::On { upper: "a".into(), lower: vec!["b".into()] });
        s.links.push(Link::On { upper: "b".into(), lower: vec!["a".into(), "ghost".into()] });
        let r = s.resolve();
        assert!(r.flags.iter().any(|f| f.contains("ghost")));
        assert!(r.flags.iter().any(|f| f.starts_with("A could not be placed")));
        assert!(r.placed.is_empty());
    }

    #[test]
    fn blocks_round_trip_through_parts() {
        let main = Block { length: 40.0, width: 60.0, eave_ft: 20.0, pitch: 4.0, ridge: Axis::Y, roof: RoofForm::Gable, stories: 3, ..Block::new("b1", "Main") };
        let wing = Block { x: 40.0, y: 10.0, length: 50.0, width: 30.0, eave_ft: 10.0, parapet_ft: 3.0, roof: RoofForm::Flat, pitch: 0.0, roof_surface: None, ..Block::new("b2", "Wing") };
        let shed = Block { x: -30.0, y: 100.0, length: 10.0, width: 10.0, eave_ft: 8.0, roof: RoofForm::Mono, pitch: 2.0, reversed: true, ..Block::new("b3", "Shed") };
        let blocks = vec![main, wing, shed];
        let s = Structure::from_blocks(&blocks);
        assert!(s.links.iter().any(|l| matches!(l, Link::Beside { part, host, side: Side::East, offset_ft } if part == "b2/fdn" && host == "b1/fdn" && *offset_ft == 10.0)));
        let (back, flags) = s.blocks();
        assert!(flags.is_empty(), "{flags:?}");
        assert_eq!(back, blocks);
        // 3 stories: foundation, 3 floors, 12 walls, roof.
        assert_eq!(s.parts.iter().filter(|p| p.id.starts_with("b1")).count(), 17);
    }

    #[test]
    fn parts_serialize_flat() {
        let s = house();
        let v = serde_json::to_value(&s.parts[2]).unwrap();
        assert_eq!(v["kind"], "wall");
        assert_eq!(v["side"], "south");
        let back: Structure = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
        assert_eq!(back, s);
    }
}
