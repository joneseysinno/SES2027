//! The 3D model in the words the structural sheets are drawn by (ADR 0192).
//!
//! The model is the one drawing of the building. Its levels are not floors,
//! a truss bay in it is a `roof`, and a header is part of its opening. The
//! sheets' rule ([`super::holds`]) and symbols ([`super::plan`]) speak of
//! storeys, bays and headers, so this says the one in the words of the
//! other, each thing where it stands in the model now. Nothing here is
//! saved, so there is no second copy to fall behind.
//!
//! What the drawing set says of a thing beyond where it is (its mark, what a
//! schedule gives it, whether a wall bears) is kept on the thing itself, as
//! [`Said`].

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ses_system::{Body, Meaning, Model, Place, Pose, Solved, Thing, ThingId};
use ses_units::Length;
use ses_units::length::{Q_PER_FT, Q_PER_IN};

use super::takedown::{is_floor, is_one_truss, prop};
use super::{HEADER_BEARING, HEADER_DEPTH, PIECE_OF};
use crate::drawn::{LEVEL, world_box};

/// A thing's prop: what the set says of it, a [`Said`].
pub const SAID: &str = "scan.said";
/// An opening's prop: what the set says of the header over it.
pub const HEADER: &str = "scan.header";
/// What a header's id has after its opening's.
const OVER: &str = "#header";
/// What the id of a floor's joists has after the floor's.
const UNDER: &str = "#joists";

/// How much of a floor the set's own joists have to cover to be its joists.
const THEIRS: f64 = 0.5;

/// Framing whose bottom is this near its level stands on the walls below it.
const ON_WALLS: f64 = 4.0;

/// What a drawing set says of a thing drawn from it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Said {
    /// Its kind, its mark and its key in the set.
    pub name: String,
    /// The kind it was read as.
    pub kind: String,
    pub props: BTreeMap<String, String>,
}

impl Said {
    pub fn of(t: &Thing, at: &str) -> Option<Self> {
        serde_json::from_str(t.props.get(at)?).ok()
    }

    fn is(&self, role: &str) -> bool {
        self.props.get(role).is_some_and(|v| v == "true")
    }
}

/// A header's id on the sheets, by its opening.
pub fn header_id(opening: &ThingId) -> ThingId {
    ThingId::new(format!("{opening}{OVER}"))
}

/// The id on the sheets of the joists floor `floor` is made of (ADR 0209).
pub fn joists_id(floor: &ThingId) -> ThingId {
    ThingId::new(format!("{floor}{UNDER}"))
}

/// The drawn thing a sheet's piece is, and whether it is the header over it.
pub fn drawn_id(piece: &str) -> (&str, bool) {
    let (id, part) = part_of(piece);
    (id, part == Some("header"))
}

/// The drawn thing a sheet's piece is, and which part of it that is.
pub fn part_of(piece: &str) -> (&str, Option<&'static str>) {
    [(OVER, "header"), (UNDER, "joists")].into_iter().find_map(|(end, part)| Some((piece.strip_suffix(end)?, Some(part)))).unwrap_or((piece, None))
}

/// The id on the sheets of `part` of a drawn thing, or of the thing itself.
pub fn piece_id(drawn: ThingId, part: Option<&str>) -> ThingId {
    match part {
        Some("header") => header_id(&drawn),
        Some("joists") => joists_id(&drawn),
        _ => drawn,
    }
}

/// What is not written on the things themselves.
#[derive(Clone, Debug, Default)]
pub struct Known {
    /// What is in the bearing and in the lateral system.
    pub bearing: BTreeSet<ThingId>,
    pub lateral: BTreeSet<ThingId>,
    /// The axis (0: x) each sloped roof's own members run along.
    pub slopes: BTreeMap<ThingId, usize>,
    /// The joists each floor is made of.
    pub joists: BTreeMap<ThingId, Joists>,
}

/// The joists a floor's assembly lays out.
#[derive(Clone, Debug, PartialEq)]
pub struct Joists {
    /// The model's axis they run along (0: x).
    pub axis: usize,
    pub spacing_in: f64,
    /// What one is called: `2x10 DF-L No. 2`.
    pub size: String,
}

/// The model `sub` for the sheets: storeys stacked by their levels, and on
/// each what stands there.
pub fn for_sheets(sub: &Model, solved: &Solved, known: &Known) -> (Model, Solved) {
    let mut w = Words { sub, at: boxes(sub, solved), known, levels: Vec::new(), storeys: Vec::new(), out: Vec::new() };
    let mut levels: Vec<usize> = (0..sub.things.len()).filter(|&i| sub.things[i].kind.as_str() == LEVEL && w.at[i].is_some()).collect();
    levels.sort_by(|&a, &b| w.low(a).total_cmp(&w.low(b)));
    w.levels = levels;
    let on: Vec<Option<usize>> = (0..sub.things.len()).map(|i| w.level(i)).collect();
    // A level with nothing standing on it is not a storey.
    let used: BTreeSet<usize> = on.iter().flatten().copied().collect();
    let kept: Vec<usize> = (0..w.levels.len()).filter(|k| used.contains(k)).collect();
    w.levels = kept.iter().map(|&k| w.levels[k]).collect();
    let on: Vec<Option<usize>> = on.into_iter().map(|k| kept.iter().position(|x| Some(*x) == k)).collect();
    w.floors(&on);
    for i in 0..sub.things.len() {
        if let Some(k) = on[i] {
            w.stand(i, k);
        }
    }
    for i in 0..sub.things.len() {
        if let Some(k) = on[i].and_then(|k| k.checked_sub(1)) {
            w.joists(i, k, &on);
        }
    }
    let (things, boxes): (Vec<Thing>, Vec<Box3>) = w.out.into_iter().unzip();
    let solved = Solved { bodies: things.iter().map(|t| t.body.clone()).collect(), poses: boxes.iter().map(|b| Pose { pos: b.0.map(|v| (v * Q_PER_FT as f64).round() as i64), ..Pose::START }).collect(), flags: Vec::new() };
    (Model { things }, solved)
}

/// Low and high corner in the model, ft.
type Box3 = ([f64; 3], [f64; 3]);

fn boxes(sub: &Model, solved: &Solved) -> Vec<Option<Box3>> {
    let ft = |v: f64| v / Q_PER_FT as f64;
    (0..sub.things.len())
        .map(|i| {
            let (pose, body) = (solved.poses.get(i)?, solved.bodies.get(i)?);
            let (lo, hi) = world_box(pose, [0.0; 3], body.sizes().map(|l| l.quanta() as f64));
            Some((lo.map(ft), hi.map(ft)))
        })
        .collect()
}

fn feet_words(ft: f64) -> String {
    ses_units::exact(Length::from_quanta((ft * 12.0 * 4.0).round() as i64 * Q_PER_IN / 4))
}

struct Words<'a> {
    sub: &'a Model,
    at: Vec<Option<Box3>>,
    known: &'a Known,
    levels: Vec<usize>,
    /// What each storey's floor is called by.
    storeys: Vec<ThingId>,
    out: Vec<(Thing, Box3)>,
}

impl Words<'_> {
    fn low(&self, i: usize) -> f64 {
        self.at[i].map_or(0.0, |b| b.0[2])
    }

    fn area(&self, t: &Thing) -> bool {
        matches!(t.kind.as_str().split('/').next(), Some("roof" | "floor")) && t.kind.as_str() != "floor/deck"
    }

    /// Whether a floor or a roof is a bay of members and no diaphragm only.
    fn bay(&self, t: &Thing) -> bool {
        self.area(t) && (prop(t, "span").is_some() || is_one_truss(t) || self.known.slopes.contains_key(&t.id) || Said::of(t, SAID).is_some_and(|s| s.kind.starts_with("member/")))
    }

    /// The storey thing `i` belongs to: the level it was drawn on, whatever
    /// it stands on there; framing that sits at a level is on the walls of
    /// the one below. `None`: it is not a thing of its own.
    fn level(&self, i: usize) -> Option<usize> {
        let t = &self.sub.things[i];
        let b = self.at[i]?;
        if matches!(t.kind.as_str().split('/').next(), Some("" | "model" | LEVEL | "connection" | "covering")) {
            return None;
        }
        let of = |id: &ThingId| self.levels.iter().position(|&l| self.sub.things[l].id == *id);
        let mut on = t.place.as_ref().map(|p| &p.on);
        let mut k = None;
        for _ in 0..8 {
            let Some(id) = on else { break };
            k = of(id);
            if k.is_some() {
                break;
            }
            on = self.sub.get(id).and_then(|o| o.place.as_ref()).map(|p| &p.on);
        }
        let k = k.or_else(|| self.levels.iter().rposition(|&l| self.low(l) <= b.0[2] + 0.5))?;
        let framing = self.bay(t) || t.kind.as_str().contains("beam") || t.kind.as_str().contains("truss");
        Some(if framing && k > 0 && b.0[2] < self.low(self.levels[k]) + ON_WALLS { k - 1 } else { k })
    }

    /// One floor for each storey: its largest slab, else the level itself.
    /// A lowest one with no slab is the ground the foundation is in.
    fn floors(&mut self, on: &[Option<usize>]) {
        let slab = |i: &usize| {
            let t = &self.sub.things[*i];
            is_floor(t) && !self.bay(t)
        };
        let size = |i: usize| self.at[i].map_or(0.0, |(lo, hi)| (hi[0] - lo[0]) * (hi[1] - lo[1]));
        let main: Vec<Option<usize>> = (0..self.levels.len()).map(|k| (0..on.len()).filter(|&i| on[i] == Some(k)).filter(slab).max_by(|&a, &b| size(a).total_cmp(&size(b)))).collect();
        for (k, main) in main.into_iter().enumerate() {
            let i = main.unwrap_or(self.levels[k]);
            let t = &self.sub.things[i];
            self.storeys.push(t.id.clone());
            let mut f = t.clone();
            f.parent = None;
            f.place = k.checked_sub(1).map(|j| at_corner(&self.storeys[j]));
            if main.is_none() {
                f.kind = if k == 0 { "foundation" } else { "floor" }.into();
                // "Level 1 (Foundation Plan)": the plan's own title.
                f.name = f.name.split_once('(').and_then(|x| x.1.strip_suffix(')')).unwrap_or(&f.name).to_string();
            }
            if let Some(s) = Said::of(t, SAID) {
                f.name = s.name;
                f.props.extend(s.props);
                f.props.remove(PIECE_OF);
            }
            let at = self.at[i].expect("a level and what is on one have a place");
            self.put(f, at);
        }
    }

    fn put(&mut self, mut t: Thing, at: Box3) {
        let l = |k: usize| Length::from_ft_f64(at.1[k] - at.0[k]).max(Length::from_quanta(1));
        t.body = Body::new_box(l(0), l(1), l(2));
        self.out.push((t, at));
    }

    /// Thing `i` on storey `k`.
    fn stand(&mut self, i: usize, k: usize) {
        let t = &self.sub.things[i];
        let Some(mut at) = self.at[i] else { return };
        if self.storeys.contains(&t.id) {
            return;
        }
        let storey = self.storeys[k].clone();
        let said = Said::of(t, SAID);
        let mut out = t.clone();
        out.rels.retain(|r| r.meaning != Meaning::BearsOn);
        out.place = Some(at_corner(&storey));
        let kind = t.kind.as_str().to_string();
        let first = kind.split('/').next().unwrap_or_default();
        if matches!(first, "filler" | "void") {
            let wall = t.parent.as_ref().and_then(|p| self.sub.get(p)).filter(|p| p.kind.as_str().starts_with("wall") || p.kind.as_str() == "support/stem-wall").cloned();
            out.parent = Some(wall.as_ref().map_or_else(|| storey.clone(), |w| w.id.clone()));
            self.tell(&mut out, said, at);
            self.put(out, at);
            if let Some(w) = wall {
                self.header(i, &w, at, &storey);
            }
            return;
        }
        // A part of an assembly is drawn by it.
        if t.parent.as_ref().and_then(|p| self.sub.get(p)).is_some_and(|p| p.kind.as_str() != "model") {
            return;
        }
        out.parent = Some(storey.clone());
        if self.bay(t) {
            let joists = first == "floor";
            out.kind = if joists { "member/beam/joist" } else { "member/truss" }.into();
            if let Some(axis) = self.known.slopes.get(&t.id) {
                out.props.entry("span".into()).or_insert_with(|| if *axis == 0 { "x" } else { "y" }.into());
            }
            // What the set calls them is told below.
            if said.as_ref().is_none_or(|s| !s.props.contains_key("what")) {
                out.props.entry("what".into()).or_insert_with(|| if joists { "joist" } else { "roof framing" }.into());
            }
        } else if is_floor(t) {
            out.parent = None;
            out.props.insert(PIECE_OF.into(), storey.to_string());
            out.place = k.checked_sub(1).map(|j| at_corner(&self.storeys[j]));
        } else if first == "wall" || kind == "support/stem-wall" {
            let holds = self.known.bearing.contains(&t.id) || self.sub.things.iter().any(|o| (self.bay(o) || self.known.joists.contains_key(&o.id)) && o.rels.iter().any(|r| r.meaning == Meaning::BearsOn && r.to == t.id));
            // The set's word on a wall drawn from it: a truss bay is linked
            // to every wall it touches.
            let bears = said.as_ref().map_or(holds, |s| s.is("bearing") || self.known.bearing.contains(&t.id));
            out.props.insert("bearing".into(), bears.to_string());
            out.props.insert("shear".into(), (said.as_ref().is_some_and(|s| s.is("shear")) || self.known.lateral.contains(&t.id)).to_string());
            out.props.insert("run".into(), if at.1[0] - at.0[0] >= at.1[1] - at.0[1] { "x" } else { "y" }.into());
        } else if kind.contains("beam") {
            out.kind = "member/beam".into();
        } else if kind.contains("column") {
            out.kind = "member/column/post".into();
        }
        self.tell(&mut out, said, at);
        if out.kind.as_str() == "support/footing"
            && let Some(w) = out.props.get("width_in").and_then(|v| v.parse::<f64>().ok()).filter(|w| *w > 1.0)
            && out.props.get("form").map(String::as_str) != Some("spread")
        {
            // The schedule's width, about the line it was drawn on.
            let across = usize::from(at.1[0] - at.0[0] >= at.1[1] - at.0[1]);
            let mid = (at.0[across] + at.1[across]) / 2.0;
            (at.0[across], at.1[across]) = (mid - w / 24.0, mid + w / 24.0);
        }
        self.put(out, at);
    }

    /// The joists floor `i` is made of, up on the walls of storey `k`: the
    /// floor is the diaphragm on them, and its framing plan shows both. Where
    /// the set's own joists are drawn there, those are the ones.
    fn joists(&mut self, i: usize, k: usize, on: &[Option<usize>]) {
        let t = &self.sub.things[i];
        let (Some(j), Some(at)) = (self.known.joists.get(&t.id), self.at[i]) else { return };
        if !is_floor(t) || self.bay(t) {
            return;
        }
        let lap = |b: &Box3| (0..2).map(|x| (at.1[x].min(b.1[x]) - at.0[x].max(b.0[x])).max(0.0)).product::<f64>();
        let theirs: f64 = (0..on.len()).filter(|&o| on[o] == Some(k) && is_floor(&self.sub.things[o]) && self.bay(&self.sub.things[o])).filter_map(|o| self.at[o].as_ref().map(lap)).sum();
        if theirs > THEIRS * lap(&at) {
            return;
        }
        let storey = self.storeys[k].clone();
        let mut out = Thing::new(joists_id(&t.id), "member/beam/joist", ses_system::Level::Element);
        let said = Said::of(t, SAID);
        let name = said.as_ref().map_or(&t.name, |s| &s.name);
        // "Floor D1" is D1 on its plan.
        let key = said.as_ref().and_then(|s| s.props.get("scan.key").map(String::as_str).or(s.name.rsplit(' ').next())).unwrap_or(name);
        out.name = format!("Joists of {name}");
        (out.parent, out.place) = (Some(storey.clone()), Some(at_corner(&storey)));
        out.props = [("what", "joist"), ("plan", "floor"), ("scan.key", key), ("span", if j.axis == 0 { "x" } else { "y" }), ("joist", &j.size)].map(|(k, v)| (k.to_string(), v.to_string())).into();
        out.props.insert("spacing_in".into(), format!("{}", (j.spacing_in * 1000.0).round() / 1000.0));
        self.put(out, at);
    }

    /// Put what the set says on a thing, under what the model now says.
    fn tell(&self, t: &mut Thing, said: Option<Said>, at: Box3) {
        let long = feet_words((at.1[0] - at.0[0]).max(at.1[1] - at.0[1]));
        let own = std::mem::take(&mut t.props);
        if let Some(s) = said {
            t.kind = s.kind.as_str().into();
            t.name = s.name;
            t.props = s.props;
        }
        for (k, v) in own {
            let wins = matches!(k.as_str(), "span" | "spacing_in" | "what" | "bearing" | "shear" | "run" | "pitch") || k == PIECE_OF;
            if wins || !t.props.contains_key(&k) {
                t.props.insert(k, v);
            }
        }
        let beam = t.kind.as_str().starts_with("member/") && !t.kind.as_str().contains("column") && prop(t, "span").is_none();
        if beam && t.props.get("length_ft").is_none_or(|l| super::sheets::feet(l).is_none_or(|l| (l - (at.1[0] - at.0[0]).max(at.1[1] - at.0[1])).abs() > 1.0 / 12.0)) {
            t.props.insert("length_ft".into(), long);
        }
    }

    /// The header over opening `i` in `wall`: the set's, or in a wall that
    /// bears the one its framing has.
    fn header(&mut self, i: usize, wall: &Thing, at: Box3, storey: &ThingId) {
        let t = &self.sub.things[i];
        let said = Said::of(t, HEADER);
        let bears = self.known.bearing.contains(&wall.id) || Said::of(wall, SAID).is_some_and(|s| s.is("bearing"));
        if said.is_none() && (!bears || Said::of(t, SAID).is_some()) {
            return;
        }
        let run = usize::from(at.1[1] - at.0[1] > at.1[0] - at.0[0]);
        let wide = at.1[run] - at.0[run];
        let mut h = Thing::new(header_id(&t.id), "member/beam/header", ses_system::Level::Element);
        h.name = format!("Header over {}", t.name);
        (h.parent, h.place) = (Some(wall.id.clone()), Some(at_corner(storey)));
        let mut bx = at;
        (bx.0[run], bx.1[run]) = (at.0[run] - HEADER_BEARING, at.1[run] + HEADER_BEARING);
        (bx.0[2], bx.1[2]) = (at.1[2], at.1[2] + HEADER_DEPTH);
        self.tell(&mut h, said, bx);
        h.props.remove("length_ft");
        if h.props.get("span_ft").and_then(|s| super::sheets::feet(s)).is_none_or(|s| (s - wide).abs() > 1.0 / 12.0) {
            h.props.insert("span_ft".into(), feet_words(wide));
        }
        self.put(h, bx);
    }
}

fn at_corner(on: &ThingId) -> Place {
    Place { on: on.clone(), face: "top".into(), at: [Length::ZERO; 2], gap: Length::ZERO, turn: 0, flip: false, locked: false }
}
