//! What each beam, header, post and wall of a built set carries (ADR 0164),
//! worked out from where things stand in the drawing.
//!
//! A bay of trusses, rafters or joists is a box and the way it spans. It
//! bears on every bearing wall, beam and girder that crosses it, and each of
//! those carries half way to the next one, plus the overhang past the last.
//! A header carries what its wall does over the opening and the wall above
//! it. A post takes the ends of the beams that land on it.
//!
//! These are gravity areas only. Drift, sliding and unbalanced snow, and
//! wind uplift, are the engineer's to add on the sheet, and so is the
//! reaction of a girder truss (its maker gives it).

use std::collections::BTreeSet;

use ses_ports::SurfaceLoads;
use ses_system::{Model, Solved, Thing, ThingId};

use super::PIECE_OF;
use crate::drawn::world_box;

/// Two lines this close together are one support, ft (a beam drawn on the
/// face of its wall).
const SAME_LINE: f64 = 1.0;
/// A bay that stops short of a support by up to this much is hung from it
/// (a ledger), ft.
const HUNG: f64 = 1.5;
/// Past the last support by more than this a bay is not an overhang: it
/// has a support nobody drew, at its end, ft.
const EAVE: f64 = 3.0;
/// How closely a beam's line is walked, ft.
const STEP: f64 = 0.25;
/// A post is under a beam's end this near its middle, ft.
const ON_POST: f64 = 0.8;
/// A footing no longer than this either way is a pad, ft.
const SPOT: f64 = 5.0;

/// The surfaces a load can come from, as [`SurfaceLoads::kind`] says it.
pub const ROOF: &str = "roof";
pub const FLOOR: &str = "floor";
pub const WALL: &str = "wall";

/// One strip of a surface on a member: psf over `width` ft, from `from` to
/// `to` ft along it.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    pub label: String,
    pub surface: &'static str,
    pub width: f64,
    pub from: f64,
    pub to: f64,
}

/// What one beam or header carries over its span (ft).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carried {
    pub span: f64,
    /// The span is an opening's clear width.
    pub clear: bool,
    pub strips: Vec<Strip>,
    /// Everything it was read from, itself included.
    pub from: BTreeSet<ThingId>,
}

/// An area on a post: psf over `width` × `length` ft.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    pub label: String,
    pub surface: &'static str,
    pub width: f64,
    pub length: f64,
}

/// A thing's box where it stands in the model, ft.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub lo: [f64; 3],
    pub hi: [f64; 3],
}

impl Plan {
    pub fn mid(&self, k: usize) -> f64 {
        (self.lo[k] + self.hi[k]) / 2.0
    }
    pub fn long(&self) -> usize {
        usize::from(self.hi[1] - self.lo[1] > self.hi[0] - self.lo[0])
    }
    /// Its outline seen from above: x0, y0, x1, y1.
    pub fn flat(&self) -> [f64; 4] {
        [self.lo[0], self.lo[1], self.hi[0], self.hi[1]]
    }
    /// How far the two outlines share axis `k` (less than zero: the gap).
    pub fn overlap(&self, o: &Plan, k: usize) -> f64 {
        self.hi[k].min(o.hi[k]) - self.lo[k].max(o.lo[k])
    }
}

/// A bay of trusses, rafters or joists.
pub(crate) struct Bay {
    pub(crate) id: ThingId,
    name: String,
    at: Plan,
    /// The axis its members run along.
    span: usize,
    spacing: f64,
    pub(crate) roof: bool,
    pub(crate) attic: bool,
    pub(crate) on: Option<ThingId>,
}

/// A line that holds a bay up: a bearing wall, a beam, a girder truss.
struct Line {
    id: ThingId,
    at: Plan,
    axis: usize,
    on: Option<ThingId>,
}

pub struct Takedown<'a> {
    model: &'a Model,
    plans: Vec<Option<Plan>>,
    pub(crate) bays: Vec<Bay>,
    lines: Vec<Line>,
}

pub(crate) fn prop<'t>(t: &'t Thing, k: &str) -> Option<&'t str> {
    t.props.get(k).map(String::as_str)
}

fn num(t: &Thing, k: &str) -> Option<f64> {
    prop(t, k)?.trim().parse().ok()
}

/// The storey `t` stands on: a floor split where its elevation steps is one
/// storey still, called by its main piece (ADR 0173).
fn storey_of(model: &Model, t: &Thing) -> Option<ThingId> {
    let on = t.parent.clone()?;
    match model.get(&on).and_then(|f| f.props.get(PIECE_OF)) {
        Some(main) => Some(ThingId::new(main.clone())),
        None => Some(on),
    }
}

pub(crate) fn is_header(t: &Thing) -> bool {
    let k = t.kind.as_str();
    k.starts_with("member/beam/header") || k.starts_with("member/beam/lintel")
}

/// A beam of its own, not a bay of joists and not a header in a wall.
pub(crate) fn is_beam(t: &Thing) -> bool {
    let k = t.kind.as_str();
    k.starts_with("member/beam") && !is_header(t) && prop(t, "span").is_none() && !["joist", "rafter", "stringer"].iter().any(|w| k.contains(w))
}

pub(crate) fn is_wall(t: &Thing) -> bool {
    t.kind.as_str().split('/').next() == Some("wall")
}

/// A framed wall or the stem wall under it.
pub(crate) fn any_wall(t: &Thing) -> bool {
    is_wall(t) || t.kind.as_str() == "support/stem-wall"
}

pub(crate) fn is_floor(t: &Thing) -> bool {
    matches!(t.kind.as_str().split('/').next(), Some("floor" | "foundation")) && t.kind.as_str() != "floor/deck"
}

/// A member that frames: a beam, a truss, a bay, a ridge beam.
pub(crate) fn is_member(t: &Thing) -> bool {
    (t.kind.as_str().starts_with("member/") && !is_post(t)) || t.kind.as_str() == "system/beam"
}

pub(crate) fn is_post(t: &Thing) -> bool {
    t.kind.as_str().starts_with("member/column")
}

impl<'a> Takedown<'a> {
    /// `model` is one built set: its takeoff and what is in it.
    pub fn new(model: &'a Model, solved: &Solved) -> Self {
        let ft = |v: f64| v / (ses_units::length::Q_PER_IN as f64 * 12.0);
        let plans: Vec<Option<Plan>> = (0..model.things.len())
            .map(|i| {
                let (pose, body) = (solved.poses.get(i)?, solved.bodies.get(i)?);
                let (lo, hi) = world_box(pose, [0.0; 3], body.sizes().map(|l| l.quanta() as f64));
                Some(Plan { lo: lo.map(ft), hi: hi.map(ft) })
            })
            .collect();
        let (mut bays, mut lines) = (Vec::new(), Vec::new());
        for (t, at) in model.things.iter().zip(&plans) {
            let Some(at) = *at else { continue };
            let what = prop(t, "what").unwrap_or("");
            let span = prop(t, "span").and_then(|s| match s {
                "x" => Some(0),
                "y" => Some(1),
                _ => None,
            });
            let k = t.kind.as_str();
            let bay = ["member/truss", "member/beam/joist", "member/beam/rafter"].iter().any(|b| k.starts_with(b));
            if let (true, Some(span)) = (bay, span) {
                bays.push(Bay {
                    id: t.id.clone(),
                    name: t.name.clone(),
                    at,
                    span,
                    spacing: num(t, "spacing_in").filter(|s| *s > 0.0).unwrap_or(24.0) / 12.0,
                    roof: !k.contains("joist") && !what.contains("floor"),
                    attic: what.contains("attic"),
                    on: storey_of(model, t),
                });
            } else if (is_wall(t) && prop(t, "bearing") == Some("true")) || is_beam(t) || (bay && what.contains("girder")) {
                lines.push(Line { id: t.id.clone(), at, axis: at.long(), on: storey_of(model, t) });
            }
        }
        Takedown { model, plans, bays, lines }
    }

    pub fn plan(&self, id: &ThingId) -> Option<Plan> {
        self.plans[self.model.index(id)?]
    }

    /// The floor a thing stands on or hangs under: the nearest floor or
    /// foundation it is inside.
    pub fn storey(&self, id: &ThingId) -> Option<&ThingId> {
        let mut t = self.model.get(id)?;
        for _ in 0..8 {
            t = self.model.get(t.parent.as_ref()?)?;
            if is_floor(t) {
                return Some(self.main(&t.id));
            }
        }
        None
    }

    /// The whole floor that `floor` is a piece of, split where it steps;
    /// itself when it is not one.
    pub fn main<'b>(&'b self, floor: &'b ThingId) -> &'b ThingId {
        self.model.get(floor).and_then(|t| prop(t, "piece_of")).and_then(|m| self.model.get(&ThingId::new(m))).map_or(floor, |t| &t.id)
    }

    /// The floor under a floor: the one whose walls it stands on.
    pub fn below(&self, floor: &ThingId) -> Option<&ThingId> {
        let floor = self.main(floor);
        let on = &self.model.get(floor)?.place.as_ref()?.on;
        self.model.get(on).filter(|t| is_floor(t)).map(|t| self.main(&t.id))
    }

    /// The way a thing runs: as it was drawn, else the longer way.
    pub fn runs(&self, id: &ThingId) -> usize {
        match self.model.get(id).and_then(|t| prop(t, "run")) {
            Some("x") => 0,
            Some("y") => 1,
            _ => self.plan(id).map_or(0, |p| p.long()),
        }
    }

    /// What holds `id` up, one step down (ADR 0171): a bay's walls, beams
    /// and girders; what a beam or a single truss ends on or runs over; a
    /// header's wall; the wall, beam or footing under a wall or a post.
    pub fn under(&self, id: &ThingId) -> BTreeSet<ThingId> {
        let mut out = BTreeSet::new();
        let Some((t, at)) = self.model.get(id).zip(self.plan(id)) else { return out };
        if let Some(bay) = self.bays.iter().find(|b| b.id == *id) {
            let a = 1 - bay.span;
            let n = ((bay.at.hi[a] - bay.at.lo[a]) / STEP).ceil().max(1.0) as usize;
            for k in 0..n {
                let x = bay.at.lo[a] + (k as f64 + 0.5) * (bay.at.hi[a] - bay.at.lo[a]) / n as f64;
                out.extend(self.holds(bay, x).into_iter().flat_map(|(_, g)| g).map(|l| l.id.clone()));
            }
            // A bearing wall that runs with the bay has its end truss, or
            // one between, along its top.
            for l in self.lines.iter().filter(|l| l.on == bay.on && l.axis == bay.span) {
                let (lap, over) = (l.at.overlap(&bay.at, bay.span), l.at.overlap(&bay.at, a));
                if lap > 1.0 && over > -bay.spacing && self.model.get(&l.id).is_some_and(is_wall) {
                    out.insert(l.id.clone());
                }
            }
            out.remove(id);
            return out;
        }
        let parent = t.parent.as_ref().and_then(|p| self.model.get(p));
        if let Some(wall) = parent.filter(|p| is_header(t) && any_wall(p)) {
            out.insert(wall.id.clone());
            return out;
        }
        let axis = self.runs(id);
        let across = 1 - axis;
        let others = || self.model.things.iter().zip(&self.plans).filter(|(o, _)| o.id != *id).filter_map(|(o, p)| Some((o, (*p)?)));
        if any_wall(t) || is_post(t) {
            // Straight down: this floor's own footings, else the walls,
            // beams and footings of the floor under it.
            let Some(on) = self.storey(id) else { return out };
            let lower = self.below(on);
            for (o, p) in others() {
                let so = self.storey(&o.id);
                let footing = o.kind.as_str() == "support/footing";
                let here = footing && so == Some(on) || lower.is_some() && so == lower && (footing || any_wall(o) || is_beam(o));
                let along = is_post(t) || p.hi[0] - p.lo[0] < SPOT && p.hi[1] - p.lo[1] < SPOT || self.runs(&o.id) == axis;
                let lap = [at.overlap(&p, 0), at.overlap(&p, 1)];
                let meets = if is_post(t) { lap.iter().all(|l| *l > 0.0) } else { lap[axis] > 0.25 && lap[across] > -0.25 };
                if here && along && meets {
                    out.insert(o.id.clone());
                }
            }
            // A stem wall takes it to the footing.
            let footing = |i: &ThingId| self.model.get(i).is_some_and(|t| t.kind.as_str() == "support/footing");
            if out.iter().any(|i| !footing(i)) {
                out.retain(|i| !footing(i));
            }
            return out;
        }
        if !is_member(t) {
            return out;
        }
        // A beam, a single truss, a stair's header or stringers: what is
        // under each end, and what it runs along the top of.
        let line = at.mid(across);
        let mut partitions = Vec::new();
        let mut ends = [Vec::new(), Vec::new()];
        for (o, p) in others().filter(|(o, _)| o.parent == t.parent) {
            if is_post(o) {
                if (p.mid(across) - line).abs() < ON_POST && p.mid(axis) > at.lo[axis] - ON_POST && p.mid(axis) < at.hi[axis] + ON_POST {
                    out.insert(o.id.clone());
                }
                continue;
            }
            let bears = self.lines.iter().any(|l| l.id == o.id);
            if !(bears || any_wall(o)) {
                continue;
            }
            if bears && self.runs(&o.id) == axis && (p.mid(across) - line).abs() < SAME_LINE && at.overlap(&p, axis) > 1.0 && any_wall(o) {
                out.insert(o.id.clone());
                continue;
            }
            for (k, end) in [at.lo[axis], at.hi[axis]].into_iter().enumerate() {
                let off = |x: f64, a: usize| (p.lo[a] - x).max(x - p.hi[a]).max(0.0);
                let far = off(end, axis).max(off(line, across));
                if far < HUNG / 2.0 {
                    if bears { ends[k].push((far, o.id.clone())) } else { partitions.push(o.id.clone()) }
                }
            }
        }
        // At a corner two walls are near: the one it lands on is nearest.
        for e in ends {
            let least = e.iter().map(|x| x.0).fold(f64::MAX, f64::min);
            out.extend(e.into_iter().filter(|x| x.0 < least + 0.1).map(|x| x.1));
        }
        if out.is_empty() {
            // A wall nobody said bears still holds what ends on it.
            out.extend(partitions);
        }
        out
    }

    /// The lines that hold `bay` up at `t` across it, in order along its
    /// span, each a group of lines that are one support.
    fn holds(&self, bay: &Bay, t: f64) -> Vec<(f64, Vec<&Line>)> {
        let (s, a) = (bay.span, 1 - bay.span);
        let mut hit: Vec<&Line> = self
            .lines
            .iter()
            .filter(|l| l.axis == a && l.on == bay.on && l.at.lo[a] - 0.3 <= t && t <= l.at.hi[a] + 0.3)
            .filter(|l| l.at.mid(s) > bay.at.lo[s] - HUNG && l.at.mid(s) < bay.at.hi[s] + HUNG)
            .collect();
        hit.sort_by(|x, y| x.at.mid(s).total_cmp(&y.at.mid(s)));
        let mut out: Vec<(f64, Vec<&Line>)> = Vec::new();
        for l in hit {
            let m = l.at.mid(s);
            match out.last_mut() {
                Some((p, g)) if m - *p < SAME_LINE => g.push(l),
                _ => out.push((m, vec![l])),
            }
        }
        // A line just past the end holds it only where nothing nearer does.
        let (lo, hi) = (bay.at.lo[s] - 0.3, bay.at.hi[s] + 0.3);
        if out.len() > 1 && out[0].0 < lo && out[1].0 - bay.at.lo[s] <= EAVE {
            out.remove(0);
        }
        if out.len() > 1 && out[out.len() - 1].0 > hi && bay.at.hi[s] - out[out.len() - 2].0 <= EAVE {
            out.pop();
        }
        out
    }

    /// The width of `bay` that a line at `p` (across its span) carries at
    /// `t` along the line, ft, with the strip's ends, and what set it.
    fn share(&self, bay: &Bay, p: f64, t: f64, from: &mut BTreeSet<ThingId>) -> Option<(f64, f64)> {
        let s = bay.span;
        let holds = self.holds(bay, t);
        let i = holds.iter().position(|(m, _)| (m - p).abs() < SAME_LINE)?;
        for (_, g) in holds.iter().skip(i.saturating_sub(1)).take(if i == 0 { 2 } else { 3 }) {
            from.extend(g.iter().map(|l| l.id.clone()));
        }
        let end = |past: f64, at: f64| if (at - past).abs() > EAVE { (at + past) / 2.0 } else { past };
        let lo = if i > 0 { (holds[i - 1].0 + p) / 2.0 } else { end(bay.at.lo[s], p).min(p) };
        let hi = if i + 1 < holds.len() { (holds[i + 1].0 + p) / 2.0 } else { end(bay.at.hi[s], p).max(p) };
        Some((lo, hi))
    }

    /// The strips a line carries at `t`, on the floor `on`: `axis` is the
    /// way it runs and `p` its place across.
    fn strips_at(&self, on: Option<&ThingId>, axis: usize, p: f64, t: f64, from: &mut BTreeSet<ThingId>, depth: usize) -> Vec<(String, &'static str, f64)> {
        let across = 1 - axis;
        let mut out = Vec::new();
        for bay in self.bays.iter().filter(|b| b.on.as_ref() == on) {
            if bay.span != across {
                // Beside a bay that runs with it: the first member over it.
                let near = p > bay.at.lo[across] - bay.spacing && p < bay.at.hi[across] + bay.spacing;
                if near && t > bay.at.lo[axis] && t < bay.at.hi[axis] {
                    from.insert(bay.id.clone());
                    out.push((format!("{}, one space", bay.name), if bay.roof { ROOF } else { FLOOR }, bay.spacing));
                }
                continue;
            }
            // The first and last member stand at the box's edges.
            if t < bay.at.lo[axis] - bay.spacing / 2.0 || t > bay.at.hi[axis] + bay.spacing / 2.0 {
                continue;
            }
            let Some((lo, hi)) = self.share(bay, p, t, from) else { continue };
            if hi - lo < 0.05 {
                continue;
            }
            from.insert(bay.id.clone());
            out.push((bay.name.clone(), if bay.roof { ROOF } else { FLOOR }, hi - lo));
            if bay.attic {
                let w = self.attic(bay, p, t, from).unwrap_or(hi - lo);
                if w > 0.05 {
                    out.push((format!("{}, loft floor", bay.name), FLOOR, w));
                }
            }
        }
        // A bearing wall of the next storey on this line brings its own.
        if depth < 4
            && let Some(up) = self.above(on)
            && let Some(w) = self.lines.iter().find(|l| {
                l.on.as_ref() == Some(up) && l.axis == axis && (l.at.mid(across) - p).abs() < 0.5 && l.at.lo[axis] <= t && t <= l.at.hi[axis] && self.model.get(&l.id).is_some_and(is_wall)
            })
        {
            from.insert(w.id.clone());
            let name = self.model.get(&w.id).map(|t| t.name.clone()).unwrap_or_default();
            out.push((format!("{name} above"), WALL, w.at.hi[2] - w.at.lo[2]));
            out.extend(self.strips_at(Some(up), axis, w.at.mid(across), t, from, depth + 1));
        }
        out
    }

    /// The floor that stands on the walls of `on`.
    fn above(&self, on: Option<&ThingId>) -> Option<&ThingId> {
        let on = on?;
        self.model.things.iter().find(|t| t.kind.as_str().split('/').next() == Some("floor") && t.kind.as_str() != "floor/deck" && !t.props.contains_key(PIECE_OF) && t.place.as_ref().is_some_and(|p| p.on == *on)).map(|t| &t.id)
    }

    /// The loft floor inside attic trusses: it covers part of the span, so
    /// the end near it takes more, by the lever.
    fn attic(&self, bay: &Bay, p: f64, t: f64, from: &mut BTreeSet<ThingId>) -> Option<f64> {
        let up = self.above(bay.on.as_ref())?;
        let (f, s) = (self.plan(up)?, bay.span);
        let holds = self.holds(bay, t);
        let i = holds.iter().position(|(m, _)| (m - p).abs() < SAME_LINE)?;
        if holds.len() < 2 || t < f.lo[1 - s] || t > f.hi[1 - s] {
            return Some(0.0);
        }
        from.insert(up.clone());
        let mut w = 0.0;
        for (near, far) in [i.checked_sub(1).map(|j| (p, holds[j].0)), holds.get(i + 1).map(|h| (p, h.0))].into_iter().flatten() {
            let (a, b) = (near.min(far).max(f.lo[s]), near.max(far).min(f.hi[s]));
            if b > a {
                w += (b - a) * ((a + b) / 2.0 - far).abs() / (near - far).abs();
            }
        }
        Some(w)
    }

    /// What a beam or a header carries.
    pub fn beam(&self, id: &ThingId) -> Option<Carried> {
        let t = self.model.get(id)?;
        let at = self.plan(id)?;
        let axis = at.long();
        let (mut s0, mut s1) = (at.lo[axis], at.hi[axis]);
        let mut out = Carried { from: [id.clone()].into(), ..Default::default() };
        let mut on = storey_of(self.model, t);
        let mut line = at.mid(1 - axis);
        let mut over = 0.0;
        if is_header(t) {
            // Its wall carries the load to it, and the wall over it is its own.
            let wid = t.parent.clone()?;
            let wall = self.plan(&wid)?;
            let bearing = num(t, "bearing_in").unwrap_or(0.0) / 12.0;
            (s0, s1) = (s0 + bearing, s1 - bearing);
            line = wall.mid(1 - axis);
            over = (wall.hi[2] - at.lo[2]).max(0.0);
            on = storey_of(self.model, self.model.get(&wid)?);
            out.from.insert(wid);
            out.clear = true;
        }
        out.span = s1 - s0;
        if out.span <= 0.0 {
            return None;
        }
        // Walk the span; strips that go on unchanged are one.
        let n = (out.span / STEP).ceil().max(1.0) as usize;
        let step = out.span / n as f64;
        let mut open: Vec<Strip> = Vec::new();
        for k in 0..n {
            let (a, b) = (k as f64 * step, (k + 1) as f64 * step);
            for (label, surface, width) in self.strips_at(on.as_ref(), axis, line, s0 + (a + b) / 2.0, &mut out.from, 0) {
                match open.iter_mut().find(|s| s.label == label && s.surface == surface && (s.width - width).abs() < 0.05 && (s.to - a).abs() < 1e-6) {
                    Some(s) => s.to = b,
                    None => open.push(Strip { label, surface, width, from: a, to: b }),
                }
            }
        }
        if over > 0.05 {
            open.push(Strip { label: "Wall over".into(), surface: WALL, width: over, from: 0.0, to: out.span });
        }
        out.strips = open;
        Some(out)
    }

    /// The most a foot of `id` (a footing or a wall) carries from the wall
    /// that stands over it: the strips there, walls included.
    pub fn under_wall(&self, id: &ThingId, weigh: &dyn Fn(&[Strip]) -> f64) -> Option<Carried> {
        let at = self.plan(id)?;
        let axis = at.long();
        let across = 1 - axis;
        let line = at.mid(across);
        let mut best: Option<(f64, Carried)> = None;
        let floors: Vec<&Thing> = self.model.things.iter().filter(|t| t.kind.as_str().split('/').next() == Some("floor") && t.place.is_some() && !t.props.contains_key(PIECE_OF)).collect();
        let n = ((at.hi[axis] - at.lo[axis]) / 1.0).ceil().max(1.0) as usize;
        for k in 0..n {
            let t = at.lo[axis] + (k as f64 + 0.5) * (at.hi[axis] - at.lo[axis]) / n as f64;
            for f in &floors {
                let Some(w) = self.lines.iter().find(|l| {
                    l.on.as_ref() == Some(&f.id) && l.axis == axis && (l.at.mid(across) - line).abs() < SAME_LINE && l.at.lo[axis] <= t && t <= l.at.hi[axis] && self.model.get(&l.id).is_some_and(is_wall)
                }) else { continue };
                let mut from: BTreeSet<ThingId> = [id.clone(), w.id.clone()].into();
                let strip = |(label, surface, width): (String, &'static str, f64)| Strip { label, surface, width, from: 0.0, to: 1.0 };
                let mut strips: Vec<Strip> = self.strips_at(Some(&f.id), axis, w.at.mid(across), t, &mut from, 0).into_iter().map(strip).collect();
                let name = self.model.get(&w.id).map(|t| t.name.clone()).unwrap_or_default();
                strips.push(strip((name, WALL, w.at.hi[2] - w.at.lo[2])));
                let weight = weigh(&strips);
                if best.as_ref().is_none_or(|b| weight > b.0) {
                    best = Some((weight, Carried { span: 1.0, clear: false, strips, from }));
                }
                // The lowest floor with a wall there: what is above came with it.
                break;
            }
        }
        best.map(|b| b.1)
    }

    /// What lands on a post: each beam end over it, and the length of
    /// beam it takes.
    pub fn post(&self, id: &ThingId) -> Option<(Vec<Patch>, BTreeSet<ThingId>)> {
        let at = self.plan(id)?;
        let on = storey_of(self.model, self.model.get(id)?);
        let mut out = Vec::new();
        let mut from: BTreeSet<ThingId> = [id.clone()].into();
        for t in self.model.things.iter().filter(|t| is_beam(t) && storey_of(self.model, t) == on) {
            let Some(b) = self.plan(&t.id) else { continue };
            let axis = b.long();
            if (b.mid(1 - axis) - at.mid(1 - axis)).abs() > ON_POST {
                continue;
            }
            let first = (b.lo[axis] - at.mid(axis)).abs() < ON_POST;
            let last = (b.hi[axis] - at.mid(axis)).abs() < ON_POST;
            if first == last {
                continue;
            }
            let Some(c) = self.beam(&t.id) else { continue };
            for s in &c.strips {
                let far = if first { c.span - (s.from + s.to) / 2.0 } else { (s.from + s.to) / 2.0 };
                let length = (s.to - s.from) * far / c.span;
                if length > 0.01 {
                    out.push(Patch { label: format!("{}: {}", t.name, s.label), surface: s.surface, width: s.width, length });
                }
            }
            from.extend(c.from);
        }
        Some((out, from))
    }

    /// Whether posts hold the beam up at an end.
    pub fn on_posts(&self, id: &ThingId) -> bool {
        let Some((t, b)) = self.model.get(id).zip(self.plan(id)) else { return false };
        let axis = b.long();
        !is_header(t)
            && self.model.things.iter().zip(&self.plans).filter(|(p, _)| is_post(p) && storey_of(self.model, p) == storey_of(self.model, t)).filter_map(|(_, p)| *p).any(|p| {
                (p.mid(1 - axis) - b.mid(1 - axis)).abs() < ON_POST && [b.lo[axis], b.hi[axis]].iter().any(|e| (p.mid(axis) - e).abs() < ON_POST)
            })
    }

    /// Bays that cross a support between their first and their last: a
    /// truss that clear-spans there puts more on the outer two. (bay, the
    /// supports' names in order).
    pub fn passes_over(&self) -> Vec<(String, Vec<String>)> {
        let mut out = Vec::new();
        for bay in &self.bays {
            let holds = self.holds(bay, bay.at.mid(1 - bay.span));
            if holds.len() > 2 {
                let name = |g: &Vec<&Line>| g.first().and_then(|l| self.model.get(&l.id)).map(|t| t.name.clone()).unwrap_or_default();
                out.push((bay.name.clone(), holds.iter().map(|(_, g)| name(g)).collect()));
            }
        }
        out
    }

    /// Girder and drag trusses that end on the beam or header `id`.
    pub fn trusses_on(&self, id: &ThingId) -> Vec<String> {
        let Some((t, b)) = self.model.get(id).zip(self.plan(id)) else { return Vec::new() };
        let on = if is_header(t) { t.parent.as_ref().and_then(|w| self.model.get(w)).and_then(|w| storey_of(self.model, w)) } else { storey_of(self.model, t) };
        let axis = b.long();
        self.model
            .things
            .iter()
            .zip(&self.plans)
            .filter(|(x, _)| x.kind.as_str().starts_with("member/truss") && prop(x, "span").is_none() && storey_of(self.model, x) == on)
            .filter_map(|(x, p)| Some((x, (*p)?)))
            .filter(|(_, p)| {
                let across = 1 - axis;
                p.long() == across && p.mid(axis) > b.lo[axis] && p.mid(axis) < b.hi[axis] && [p.lo[across], p.hi[across]].iter().any(|e| (e - b.mid(across)).abs() < 1.5)
            })
            .map(|(x, _)| x.name.clone())
            .collect()
    }
}

/// The project's psf for a surface: its first of that kind.
pub fn surface<'s>(surfaces: &'s [SurfaceLoads], kind: &str) -> Option<&'s SurfaceLoads> {
    surfaces.iter().find(|s| s.kind == kind)
}

/// A surface's service load, psf: dead with the larger of its live, roof
/// live and snow. It only ranks places; the sheet runs every combination.
fn psf(surfaces: &[SurfaceLoads], kind: &str) -> f64 {
    // With no criteria yet, a square foot of anything counts the same.
    let Some(s) = surface(surfaces, kind) else { return 1.0 };
    let of = |k: &str| s.psf.iter().find(|p| p.0 == k).map_or(0.0, |p| p.1);
    of("dead") + of("live").max(of("roof_live")).max(of("snow"))
}

pub fn weight(strips: &[Strip], surfaces: &[SurfaceLoads]) -> f64 {
    strips.iter().map(|s| psf(surfaces, s.surface) * s.width * (s.to - s.from)).sum()
}

pub fn patches(p: &[Patch], surfaces: &[SurfaceLoads]) -> f64 {
    p.iter().map(|s| psf(surfaces, s.surface) * s.width * s.length).sum()
}

/// The place that governs a size used at all of `places`. One place that is
/// worst for shear (wL), moment (wL²) and deflection (wL³) speaks for all.
/// Otherwise the longest of the worst ones carries the widest strip of each
/// surface found on them, end to end: more than any one place, never less.
pub fn worst(places: &[Carried], surfaces: &[SurfaceLoads]) -> Option<Carried> {
    let top = |k: i32| {
        (0..places.len()).max_by(|a, b| {
            let v = |i: usize| weight(&places[i].strips, surfaces) * places[i].span.powi(k);
            v(*a).total_cmp(&v(*b)).then(places[*a].span.total_cmp(&places[*b].span))
        })
    };
    let picks: BTreeSet<usize> = (0..3).filter_map(top).collect();
    let mut from = BTreeSet::new();
    for p in places {
        from.extend(p.from.iter().cloned());
    }
    let mut out = places.get(*picks.first()?)?.clone();
    if picks.len() > 1 {
        out.span = picks.iter().map(|i| places[*i].span).fold(0.0, f64::max);
        out.clear = picks.iter().any(|i| places[*i].clear);
        out.strips = [ROOF, FLOOR, WALL]
            .into_iter()
            .filter_map(|surface| {
                // The widest it gets anywhere along any of them.
                let mut best = (0.0, String::new());
                for p in picks.iter().map(|i| &places[*i]) {
                    let on: Vec<&Strip> = p.strips.iter().filter(|s| s.surface == surface).collect();
                    for a in &on {
                        let here: Vec<&&Strip> = on.iter().filter(|b| b.from <= a.from + 1e-6 && b.to > a.from + 1e-6).collect();
                        let w: f64 = here.iter().map(|b| b.width).sum();
                        if w > best.0 {
                            best = (w, here.iter().map(|b| b.label.as_str()).collect::<Vec<_>>().join(" + "));
                        }
                    }
                }
                (best.0 > 0.0).then(|| Strip { label: format!("{} (widest place)", best.1), surface, width: best.0, from: 0.0, to: out.span })
            })
            .collect();
    }
    out.from = from;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_system::{Body, Level, Place};
    use ses_units::Length;

    fn thing(id: &str, kind: &str, parent: &str, at: [f64; 4], z: [f64; 2], props: &[(&str, &str)]) -> Thing {
        let l = |v: f64| Length::from_in_f64(v * 12.0);
        let mut t = Thing::new(id, kind, Level::Element);
        t.name = id.into();
        t.parent = Some(ThingId::new(parent));
        t.body = Body::new_box(l(at[2] - at[0]), l(at[3] - at[1]), l(z[1] - z[0]));
        t.place = Some(Place { on: ThingId::new(parent), face: "top".into(), at: [l(at[0]), l(at[1])], gap: l(z[0]), turn: 0, flip: false, locked: false });
        t.props = props.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        t
    }

    /// A 24 ft deep house (walls at 0 and 24, 1 ft eaves) with a porch
    /// beam 10 ft past the back wall, on posts at 0, 12 and 20.
    fn house() -> Model {
        let mut floor = Thing::new("f", "floor", Level::Assembly);
        floor.body = Body::new_box(Length::feet(20), Length::feet(24), Length::feet(1));
        let wall = [("bearing", "true")];
        let bay = |s: &'static str| [("span", s), ("spacing_in", "24"), ("what", "truss")];
        let mut things = vec![
            floor,
            thing("front", "wall", "f", [0.0, -0.25, 20.0, 0.25], [0.0, 9.0], &wall),
            thing("back", "wall", "f", [0.0, 23.75, 20.0, 24.25], [0.0, 9.0], &wall),
            thing("inside", "wall", "f", [0.0, 11.75, 20.0, 12.25], [0.0, 9.0], &[("bearing", "false")]),
            thing("bay", "member/truss", "f", [1.0, -1.0, 19.0, 35.0], [9.0, 10.0], &bay("y")),
            thing("b1", "member/beam", "f", [0.0, 33.85, 12.0, 34.15], [9.0, 10.0], &[("mark", "B1")]),
            thing("b2", "member/beam", "f", [12.0, 33.85, 20.0, 34.15], [9.0, 10.0], &[("mark", "B1")]),
        ];
        for (i, x) in [0.0, 12.0, 20.0].into_iter().enumerate() {
            things.push(thing(&format!("p{i}"), "member/column/post", "f", [x - 0.23, 33.77, x + 0.23, 34.23], [0.0, 9.0], &[]));
        }
        Model { things }
    }

    fn with<T>(m: &Model, f: impl FnOnce(&Takedown) -> T) -> T {
        let lib = ses_system::builtin().unwrap();
        f(&Takedown::new(m, &ses_system::solve(m, &lib)))
    }

    #[test]
    fn a_beam_carries_half_way_to_the_next_support_and_the_eave() {
        let m = house();
        with(&m, |t| {
            let b = t.beam(&ThingId::new("b1")).unwrap();
            assert!((b.span - 12.0).abs() < 0.01 && !b.clear);
            assert_eq!(b.strips.len(), 1, "{:?}", b.strips);
            // Half of the 10 ft porch and the 1 ft eave, from end to end.
            let s = &b.strips[0];
            assert!((s.width - 6.0).abs() < 0.02 && s.surface == ROOF && s.from == 0.0 && (s.to - 12.0).abs() < 1e-6, "{s:?}");
            for id in ["bay", "back", "b1"] {
                assert!(b.from.contains(&ThingId::new(id)), "{id} is what it was read from");
            }
            assert!(!b.from.contains(&ThingId::new("inside")), "a partition holds nothing up");
            assert!(t.on_posts(&ThingId::new("b1")));
            assert_eq!(t.passes_over(), [("bay".to_string(), vec!["front".to_string(), "back".into(), "b1".into()])]);
        });
    }

    #[test]
    fn a_post_takes_half_of_each_beam_on_it() {
        let m = house();
        with(&m, |t| {
            let (p, _) = t.post(&ThingId::new("p1")).unwrap();
            let area: f64 = p.iter().map(|a| a.width * a.length).sum();
            assert!((area - 6.0 * (6.0 + 4.0)).abs() < 0.3, "{p:?}");
            let (end, _) = t.post(&ThingId::new("p0")).unwrap();
            assert!((end.iter().map(|a| a.width * a.length).sum::<f64>() - 36.0).abs() < 0.2, "{end:?}");
        });
    }

    #[test]
    fn a_header_adds_the_wall_over_it() {
        let mut m = house();
        // A 6 ft opening in the back wall, its header's underside at 7 ft.
        let mut h = thing("h", "member/beam/header", "back", [4.875, 0.0, 11.125, 0.5], [0.0, 1.0], &[("bearing_in", "1.5")]);
        h.place.as_mut().unwrap().gap = Length::from_in_f64(-24.0);
        m.things.push(h);
        with(&m, |t| {
            let c = t.beam(&ThingId::new("h")).unwrap();
            assert!((c.span - 6.0).abs() < 0.01 && c.clear, "{c:?}");
            let of = |k: &str| c.strips.iter().filter(|s| s.surface == k).map(|s| s.width).sum::<f64>();
            assert!((of(ROOF) - 17.0).abs() < 0.02, "half of 24 and half of 10: {c:?}");
            assert!((of(WALL) - 2.0).abs() < 0.02, "{c:?}");
        });
    }

    #[test]
    fn one_worst_place_speaks_and_two_are_put_together() {
        let place = |span: f64, width: f64| Carried { span, clear: true, strips: vec![Strip { label: "r".into(), surface: ROOF, width, from: 0.0, to: span }], from: [ThingId::new(format!("{span}"))].into() };
        let w = worst(&[place(6.0, 10.0), place(4.0, 12.0), place(3.0, 2.0)], &[]).unwrap();
        assert_eq!((w.span, w.strips[0].width), (6.0, 10.0));
        assert_eq!(w.from.len(), 3, "any of them moving is a change");
        // A long light one and a short heavy one: neither speaks for both.
        let w = worst(&[place(8.0, 2.0), place(4.0, 10.0)], &[]).unwrap();
        assert_eq!((w.span, w.strips[0].width), (8.0, 10.0));
    }
}
