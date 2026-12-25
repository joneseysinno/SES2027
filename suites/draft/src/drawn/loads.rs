//! Loads on a drawn thing, read from its links (ADR 0110, step 3).
//!
//! Nothing is typed: what a thing carries is what bears on it. A floor,
//! roof or deck that bears on it gives it a share of its area loads (the
//! project's Building criteria, psf) over a tributary width; a beam or a
//! column that bears on it gives it a point load, its share of what that
//! one carries; a wall or beam that bears on it lengthwise passes its
//! line loads straight down. Spans come from the drawing: the distance
//! between the middles of what the thing bears on, along it.
//!
//! The rules are a first pass and say so in each line's `why`: tributary
//! widths are half the distance to the next parallel support of the same
//! floor (or to its edge), at the place along the thing where that is most.
//! A wall takes load off the others only when it is sure to hold the floor
//! (ADR 0182): it is in the bearing system, or it is the outermost wall
//! under that floor. Any other wall may be a partition.
//!
//! A sloped roof (ADR 0189) says which way its members run. The walls across
//! them share its span and its eaves, a wall under its first member takes one
//! space of it, and the floor of an attic truss's room comes down with it.
//!
//! A hip on trusses (ADR 0194) has a girder truss in from each end. An end
//! wall takes half the jacks and their eave. A wall across the trusses takes
//! its share of the span between the girders, half a jack's length in the
//! corners, and at each girder the load of the hip end that hangs on it.
//!
//! Framing that says which way it spans is taken down as a drawing set's is (ADR 0164): foot by foot along what holds it,
//! with the loft floor inside attic trusses. A carried member brings each of two
//! supports its reaction, and more than two an equal share. An engineer reads
//! them before a size is accepted.

use std::collections::{BTreeMap, BTreeSet};

use ses_system::{Meaning, Model, Solved, ThingId};
use ses_units::Length;

use crate::scan::takedown::{self, Takedown, is_one_truss};

use super::roof::Runs;
use super::{LEVEL, MODEL, level_thickness, world_box};

/// The sloped roofs in the model that span one way.
pub type Roofs = BTreeMap<ThingId, Runs>;

/// One surface of the Building criteria: its kind (`roof`, `floor`,
/// `deck`) and its loads in psf by load type.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    /// Its id in the criteria, for a sheet's row that follows it.
    pub id: String,
    pub kind: String,
    pub name: String,
    pub psf: Vec<(String, f64)>,
}

/// The piece of a criteria surface a load comes from: psf over `width_in`
/// (and `length_in` on a column).
#[derive(Clone, Debug, PartialEq)]
pub struct Tributary {
    pub surface: String,
    pub width_in: f64,
    pub length_in: f64,
}

/// A load spread along the thing, pounds per foot.
#[derive(Clone, Debug, PartialEq)]
pub struct Uniform {
    pub load: String,
    pub plf: f64,
    pub from: ThingId,
    pub why: String,
    pub area: Option<Tributary>,
    /// Where it starts and ends, inches from the thing's start; `None`: all
    /// along it.
    pub part: Option<[f64; 2]>,
}

/// A load at one place along the thing, pounds, `at` inches from its
/// start (a column: at its top).
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub load: String,
    pub lb: f64,
    pub at_in: f64,
    pub from: ThingId,
    pub why: String,
    pub area: Option<Tributary>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loads {
    /// Between the middles of its supports along it (inches); its own
    /// length when it bears on fewer than two things. A column: its height.
    pub span_in: f64,
    pub length_in: f64,
    /// From its start to the middle of its first support, inches.
    pub first_in: f64,
    pub supports: Vec<ThingId>,
    /// How many places along it those are: two walls that meet at a corner
    /// under its end are one.
    pub places: usize,
    pub uniform: Vec<Uniform>,
    pub points: Vec<Point>,
    pub notes: Vec<String>,
    /// Every thing these were worked out from, itself included.
    pub read: BTreeSet<ThingId>,
}

impl Loads {
    /// Everything it carries by load type, pounds.
    pub fn totals(&self) -> BTreeMap<String, f64> {
        let mut out: BTreeMap<String, f64> = BTreeMap::new();
        for u in &self.uniform {
            *out.entry(u.load.clone()).or_default() += u.plf * u.length_in(self.length_in) / 12.0;
        }
        for p in &self.points {
            *out.entry(p.load.clone()).or_default() += p.lb;
        }
        out
    }

    /// The line loads at `at_in` from its start, pounds per foot by load.
    pub fn line_at(&self, at_in: f64) -> BTreeMap<String, f64> {
        let mut out: BTreeMap<String, f64> = BTreeMap::new();
        for u in self.uniform.iter().filter(|u| u.part.is_none_or(|[a, b]| a <= at_in && at_in <= b)) {
            *out.entry(u.load.clone()).or_default() += u.plf;
        }
        out
    }

    /// The middle of every stretch on which its line loads stay the same.
    pub fn stretches(&self) -> Vec<f64> {
        let mut cuts: Vec<f64> = self.uniform.iter().filter_map(|u| u.part).flatten().chain([0.0, self.length_in]).filter(|x| (0.0..=self.length_in).contains(x)).collect();
        cuts.sort_by(f64::total_cmp);
        cuts.windows(2).filter(|w| w[1] - w[0] > 0.1).map(|w| (w[0] + w[1]) / 2.0).collect()
    }

    /// Only the line loads on its heaviest foot, as if they were all along
    /// it: for a stud or a footing strip.
    pub fn heaviest_foot(mut self) -> Self {
        let sum = |x: &f64| self.line_at(*x).values().sum::<f64>();
        if let Some(at) = self.stretches().into_iter().max_by(|a, b| sum(a).total_cmp(&sum(b))) {
            self.uniform.retain(|u| u.part.is_none_or(|[a, b]| a <= at && at <= b));
            self.uniform.iter_mut().for_each(|u| u.part = None);
        }
        self
    }
}

/// The loads that govern a size used at all of `places`, as a drawing set
/// works out a mark ([`takedown::worst`]). One that is worst for shear, moment
/// and deflection speaks for all; otherwise the longest of the worst carries
/// the widest strip of each surface on them, end to end.
pub fn worst(places: Vec<Loads>) -> Option<Loads> {
    let heavy = |l: &Loads, k: i32| l.totals().values().sum::<f64>() * l.span_in.powi(k);
    let top = |k: i32| (0..places.len()).max_by(|&a, &b| heavy(&places[a], k).total_cmp(&heavy(&places[b], k)).then(places[a].span_in.total_cmp(&places[b].span_in)));
    let picks: BTreeSet<usize> = (0..3).filter_map(top).collect();
    let mut out = places.get(*picks.first()?)?.clone();
    if picks.len() > 1 {
        let span = picks.iter().map(|&i| places[i].span_in).fold(0.0, f64::max);
        let surfaces: BTreeSet<&str> = picks.iter().flat_map(|&i| &places[i].uniform).filter_map(|u| Some(u.area.as_ref()?.surface.as_str())).collect();
        let mut uniform = Vec::new();
        for s in surfaces {
            let mut widest: (f64, Vec<Uniform>) = (0.0, Vec::new());
            for l in picks.iter().map(|&i| &places[i]) {
                for x in l.stretches() {
                    let here: Vec<Uniform> = l.uniform.iter().filter(|u| u.area.as_ref().is_some_and(|a| a.surface == s) && u.part.is_none_or(|[a, b]| a <= x && x <= b)).map(|u| Uniform { part: None, ..u.clone() }).collect();
                    let plf = here.iter().map(|u| u.plf).sum::<f64>();
                    if plf > widest.0 {
                        widest = (plf, here);
                    }
                }
            }
            uniform.extend(widest.1);
        }
        out = Loads { span_in: span, length_in: span, first_in: 0.0, uniform, ..out };
    }
    out.read = places.into_iter().flat_map(|l| l.read).collect();
    Some(out)
}

impl Uniform {
    fn length_in(&self, whole: f64) -> f64 {
        self.part.map_or(whole, |[a, b]| b - a)
    }

    /// The same load seen by something `length` long that starts `from`
    /// inches along the `own` length it is on; `None` when it does not
    /// reach it.
    fn seen(&self, own: f64, from: f64, length: f64) -> Option<Uniform> {
        if self.part.is_none() && from >= -0.1 && from + length <= own + 0.1 {
            return Some(self.clone());
        }
        let [a, b] = self.part.unwrap_or([0.0, own]);
        let part = [(a - from).max(0.0), (b - from).min(length)];
        (part[1] - part[0] > 0.1).then(|| Uniform { part: Some(part), ..self.clone() })
    }
}

/// A thing's box in the model and the way it runs.
#[derive(Clone, Copy, Debug)]
struct Shape {
    lo: [f64; 3],
    hi: [f64; 3],
    /// 0 (x) or 1 (y) for a run, None for a column or an area.
    axis: Option<usize>,
    column: bool,
    area: bool,
}

impl Shape {
    fn mid(&self, k: usize) -> f64 {
        (self.lo[k] + self.hi[k]) / 2.0
    }
}

/// What of an area one support takes.
#[derive(Default)]
struct Share {
    width_in: f64,
    /// Walls it passes over because nobody said they bear.
    passed: BTreeSet<usize>,
    /// The middle of the next support each way, where it takes most.
    next: [Option<f64>; 2],
}

struct World<'a> {
    sub: &'a Model,
    shapes: Vec<Option<Shape>>,
    /// Who bears on whom: thing index -> the indexes it bears on.
    bears_on: Vec<Vec<usize>>,
    areas: &'a [Area],
    solved: &'a Solved,
    /// The framing as a drawing set would say it, when there is any.
    framing: Option<Model>,
    bearing: &'a BTreeSet<ThingId>,
    roofs: &'a Roofs,
}

/// Supports this close along a member are at one place, in.
const ONE_PLACE_IN: f64 = 12.0;
const Q_PER_IN: f64 = ses_units::length::Q_PER_IN as f64;

/// Walls this close to the outermost one under a floor are outermost too, in.
const OUTER_IN: f64 = 12.0;
/// How closely a thing's length is walked for its widest tributary, in.
const STEP_IN: f64 = 12.0;

/// The loads on `thing` from its links. `bearing`: the things in the
/// project's bearing system.
pub fn loads(sub: &Model, solved: &Solved, areas: &[Area], bearing: &BTreeSet<ThingId>, roofs: &Roofs, thing: &ThingId) -> Loads {
    let w = World::new(sub, solved, areas, bearing, roofs);
    let Some(i) = sub.index(thing) else {
        return Loads::default();
    };
    let mut seen = BTreeSet::new();
    w.of(i, &mut seen)
}

/// Whether wall `id` surely holds something up: framing that says it is on
/// it, or a floor or roof it is an outermost wall under.
pub fn surely_bears(sub: &Model, solved: &Solved, roofs: &Roofs, id: &ThingId) -> bool {
    let nobody = BTreeSet::new();
    let w = World::new(sub, solved, &[], &nobody, roofs);
    let Some((i, axis)) = sub.index(id).and_then(|i| Some((i, w.shapes[i]?.axis?))) else { return false };
    let on = |s: &usize| w.bears_on[*s].contains(&i);
    let sure = |s: usize| !w.shapes[s].is_some_and(|s| s.area) || sub.things[s].props.contains_key("span") || is_one_truss(&sub.things[s]) || w.holds(i, s, 1 - axis);
    (0..sub.things.len()).filter(on).any(sure)
}

/// What the header over `opening` carries from its wall: the wall's line
/// loads, the wall over it, and the point loads that land on it. The span is
/// the opening's width.
pub fn over_opening(sub: &Model, solved: &Solved, areas: &[Area], bearing: &BTreeSet<ThingId>, roofs: &Roofs, opening: &ThingId) -> Option<Loads> {
    let w = World::new(sub, solved, areas, bearing, roofs);
    let i = sub.index(opening)?;
    let wall = sub.index(sub.things[i].parent.as_ref()?)?;
    let (hole, host) = (w.shapes[i]?, w.shapes[wall]?);
    let axis = host.axis?;
    let on = w.of(wall, &mut BTreeSet::new());
    let from = (hole.lo[axis] - host.lo[axis]) / Q_PER_IN;
    let span_in = (hole.hi[axis] - hole.lo[axis]) / Q_PER_IN;
    let mut out = Loads { span_in, length_in: span_in, uniform: on.uniform.iter().filter_map(|u| u.seen(on.length_in, from, span_in)).collect(), notes: on.notes, read: on.read, ..Loads::default() };
    out.read.insert(opening.clone());
    out.points = on.points.into_iter().map(|p| Point { at_in: p.at_in - from, ..p }).filter(|p| p.at_in >= 0.0 && p.at_in <= span_in).collect();
    out.uniform.extend(w.own_weight(wall, (host.hi[2] - hole.hi[2]) / Q_PER_IN));
    Some(out)
}

/// How much of a room `wide_in` wide about `mid` a support at `c` takes, in:
/// between it and the `next` one each way, by the lever.
fn room_share(c: f64, next: [Option<f64>; 2], mid: f64, wide_in: f64) -> f64 {
    let (lo, hi) = (mid - wide_in * Q_PER_IN / 2.0, mid + wide_in * Q_PER_IN / 2.0);
    next.into_iter()
        .flatten()
        .map(|far| {
            let (a, b) = (c.min(far).max(lo), c.max(far).min(hi));
            if b > a { (b - a) * ((a + b) / 2.0 - far).abs() / (c - far).abs() / Q_PER_IN } else { 0.0 }
        })
        .sum()
}

impl<'a> World<'a> {
    fn new(sub: &'a Model, solved: &'a Solved, areas: &'a [Area], bearing: &'a BTreeSet<ThingId>, roofs: &'a Roofs) -> Self {
        let shapes = sub
            .things
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let k = t.kind.as_str();
                if k == LEVEL || k == MODEL || t.parent.is_none() {
                    return None;
                }
                let (pose, body) = (solved.poses.get(i)?, solved.bodies.get(i)?);
                let s = body.sizes().map(|l| l.quanta() as f64);
                let (lo, hi) = world_box(pose, [0.0; 3], s);
                let d = [0, 1, 2].map(|j| hi[j] - lo[j]);
                let area = k.starts_with("floor") || k.starts_with("roof");
                let column = k.contains("column");
                let axis = (!area && !column).then(|| if d[0] >= d[1] { 0 } else { 1 });
                Some(Shape {
                    lo,
                    hi,
                    axis,
                    column,
                    area,
                })
            })
            .collect();
        let bears_on = sub
            .things
            .iter()
            .map(|t| {
                t.rels
                    .iter()
                    .filter(|r| r.meaning == Meaning::BearsOn)
                    .filter_map(|r| sub.index(&r.to))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect()
            })
            .collect();
        World {
            sub,
            shapes,
            bears_on,
            areas,
            solved,
            framing: takedown::window(sub, solved),
            bearing,
            roofs,
        }
    }

    fn name(&self, i: usize) -> String {
        let t = &self.sub.things[i];
        if t.name.is_empty() {
            t.id.as_str().to_string()
        } else {
            t.name.clone()
        }
    }

    /// The things that bear on `i`.
    fn carried(&self, i: usize) -> Vec<usize> {
        (0..self.sub.things.len())
            .filter(|&s| self.bears_on[s].contains(&i))
            .collect()
    }

    /// The criteria surface a drawn area stands for.
    fn area_of(&self, i: usize) -> Option<&'a Area> {
        let k = self.sub.things[i].kind.as_str();
        let want = if k.starts_with("roof") {
            "roof"
        } else if k.starts_with("floor/deck") {
            "deck"
        } else {
            "floor"
        };
        self.areas.iter().find(|a| a.kind == want).or_else(|| {
            (want == "deck")
                .then(|| self.areas.iter().find(|a| a.kind == "floor"))
                .flatten()
        })
    }

    /// What `high_in` of wall `i` weighs, along it.
    fn own_weight(&self, i: usize, high_in: f64) -> Vec<Uniform> {
        let Some(area) = self.areas.iter().find(|a| a.kind == "wall").filter(|_| high_in > 0.0) else { return Vec::new() };
        let one = |(load, psf): &(String, f64)| Uniform {
            load: load.clone(),
            plf: psf * high_in / 12.0,
            from: self.sub.things[i].id.clone(),
            why: format!("{} ({}), {} high × {psf} psf", self.name(i), area.name, ft_in(high_in)),
            area: Some(Tributary { surface: area.id.clone(), width_in: high_in, length_in: 0.0 }),
            part: None,
        };
        area.psf.iter().filter(|(_, psf)| *psf != 0.0).map(one).collect()
    }

    /// The framing that says which way it spans, along wall or beam `i`.
    fn framed(&self, i: usize, out: &mut Loads) {
        let Some(model) = &self.framing else { return };
        let mut read = BTreeSet::new();
        let id = &self.sub.things[i].id;
        for s in Takedown::linked(model, self.solved).framing(id, &mut read) {
            // Named by the bay's id, then what of it.
            let (bay, rest) = s.label.split_once(", ").unwrap_or((&s.label, ""));
            let Some(b) = self.sub.index(&ThingId::new(bay)) else { continue };
            let called = if rest.is_empty() { self.name(b) } else { format!("{}, {rest}", self.name(b)) };
            let Some(area) = self.areas.iter().find(|a| a.kind == s.surface) else {
                out.notes.push(format!("{called} bears on it, but the Building criteria have no surface for it"));
                continue;
            };
            let whole = s.from < 0.01 && s.to * 12.0 > out.length_in - 0.1;
            let (part, place) = if whole { (None, String::new()) } else { (Some([s.from * 12.0, s.to * 12.0]), format!(", from {} to {}", ft_in(s.from * 12.0), ft_in(s.to * 12.0))) };
            for (load, psf) in area.psf.iter().filter(|(_, psf)| *psf != 0.0) {
                out.uniform.push(Uniform {
                    load: load.clone(),
                    plf: psf * s.width,
                    from: self.sub.things[b].id.clone(),
                    why: format!("{called} ({}), {} tributary × {psf} psf{place}", area.name, ft_in(s.width * 12.0)),
                    area: Some(Tributary { surface: area.id.clone(), width_in: s.width * 12.0, length_in: 0.0 }),
                    part,
                });
            }
        }
        out.read.extend(read);
    }

    /// What `theirs`, the loads of thing `s`, brings its support `i`, by
    /// load: the reaction between two supports, else an equal share.
    fn brings(&self, s: usize, i: usize, theirs: &Loads) -> BTreeMap<String, f64> {
        let on = &self.bears_on[s];
        let even = || theirs.totals().into_iter().map(|(k, v)| (k, v / on.len().max(1) as f64)).collect();
        let Some(axis) = self.shapes[s].and_then(|s| s.axis).filter(|_| theirs.places == 2) else { return even() };
        let start = self.shapes[s].map_or(0.0, |s| s.lo[axis]);
        let at = |k: usize| self.shapes[k].zip(self.shapes[s]).map(|(o, me)| (o.mid(axis).clamp(me.lo[axis], me.hi[axis]) - start) / Q_PER_IN);
        let Some(me) = at(i) else { return even() };
        // What stands at one place shares its reaction.
        let all: Vec<f64> = on.iter().filter_map(|&k| at(k)).collect();
        let (near, over): (Vec<f64>, Vec<f64>) = all.into_iter().partition(|x| (x - me).abs() <= ONE_PLACE_IN);
        let mid = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        let (here, far, n) = (mid(&near), mid(&over), near.len() as f64);
        if over.is_empty() || (here - far).abs() < 1.0 {
            return even();
        }
        let part = |x: f64| (x - far) / (here - far) / n;
        let mut out: BTreeMap<String, f64> = BTreeMap::new();
        for u in &theirs.uniform {
            let [a, b] = u.part.unwrap_or([0.0, theirs.length_in]);
            *out.entry(u.load.clone()).or_default() += u.plf * (b - a) / 12.0 * part((a + b) / 2.0);
        }
        for p in &theirs.points {
            *out.entry(p.load.clone()).or_default() += p.lb * part(p.at_in);
        }
        // An overhang the other way does not lift this end.
        out.values_mut().for_each(|v| *v = v.max(0.0));
        out
    }

    /// Whether support `u` of area `s` surely holds it across `k`. A beam or
    /// a column is drawn to; a wall may be a partition the floor only passes
    /// over, unless it is said to bear or nothing is under the floor past it.
    fn holds(&self, u: usize, s: usize, k: usize) -> bool {
        let t = &self.sub.things[u];
        if !t.kind.as_str().starts_with("wall") || self.bearing.contains(&t.id) {
            return true;
        }
        let Some(me) = self.shapes[u] else { return false };
        let mids = self.bears_on[s].iter().filter_map(|&o| self.shapes[o]).filter(|o| o.axis.is_none_or(|a| a != k)).map(|o| o.mid(k));
        let (lo, hi) = mids.fold((f64::MAX, f64::MIN), |(l, h), m| (l.min(m), h.max(m)));
        let near = OUTER_IN * Q_PER_IN;
        me.mid(k) <= lo + near || me.mid(k) >= hi - near
    }

    /// The width of area `s` across `k` that thing `i` carries, in: half way
    /// to the next support that holds it each way, else to its edge, where
    /// along `i` that is most. With it, the walls passed over because nobody
    /// said they bear.
    fn tributary(&self, i: usize, s: usize, k: usize) -> Share {
        let (Some(me), Some(sh)) = (self.shapes[i], self.shapes[s]) else { return Share::default() };
        // An eave brings its own to the wall it is past.
        let past = self.roofs.get(&self.sub.things[s].id).filter(|r| r.axis == k).map_or(0.0, |r| r.past_in * Q_PER_IN);
        let tol = level_thickness().quanta() as f64;
        let c = me.mid(k);
        let others: Vec<(usize, Shape, bool)> = self.bears_on[s].iter().filter(|&&u| u != i).filter_map(|&u| Some((u, self.shapes[u]?))).filter(|(_, u)| u.axis.is_none_or(|a| a != k)).map(|(u, o)| (u, o, self.holds(u, s, k))).collect();
        // The part of it that is under the area.
        let along = 1 - k;
        let (a, b) = (me.lo[along].max(sh.lo[along]), me.hi[along].min(sh.hi[along]));
        let n = ((b - a) / (STEP_IN * Q_PER_IN)).ceil().max(1.0) as usize;
        let mut most = Share::default();
        for j in 0..n {
            let at = if b > a { a + (j as f64 + 0.5) * (b - a) / n as f64 } else { me.mid(along) };
            let (mut left, mut right) = (None::<f64>, None::<f64>);
            let here = |o: &Shape| o.column || (o.lo[along] <= at && at <= o.hi[along]);
            for (_, o, _) in others.iter().filter(|(_, o, sure)| *sure && here(o)) {
                let m = o.mid(k);
                if m < c - tol {
                    left = Some(left.map_or(m, |l| l.max(m)));
                } else if m > c + tol {
                    right = Some(right.map_or(m, |r| r.min(m)));
                }
            }
            let l = left.map_or(c - sh.lo[k] + past, |l| (c - l) / 2.0).max(0.0);
            let r = right.map_or(sh.hi[k] - c + past, |r| (r - c) / 2.0).max(0.0);
            if (l + r) / Q_PER_IN > most.width_in {
                let (lo, hi) = (left.unwrap_or(sh.lo[k]), right.unwrap_or(sh.hi[k]));
                let passed = others.iter().filter(|(_, o, sure)| !sure && here(o) && o.mid(k) > lo && o.mid(k) < hi && (o.mid(k) - c).abs() > tol).map(|(u, ..)| *u).collect();
                most = Share { width_in: (l + r) / Q_PER_IN, passed, next: [left, right] };
            }
        }
        most
    }

    /// Whether something at `me` is under an end of area `sh` along `k`.
    fn at_an_end(&self, me: Shape, sh: Shape, k: usize) -> bool {
        let near = OUTER_IN * Q_PER_IN;
        me.mid(k) <= sh.lo[k] + near || me.mid(k) >= sh.hi[k] - near
    }

    /// Says which walls area `s` passes over because nobody said they bear.
    fn passed_over(&self, out: &mut Loads, s: usize, passed: &BTreeSet<usize>) {
        if !passed.is_empty() {
            let walls = passed.iter().map(|&u| self.name(u)).collect::<Vec<_>>().join(", ");
            out.notes.push(format!("{} also passes over {walls}, which nobody said is bearing, so it takes no load off this. If it holds {0} up, click Bearing on it.", self.name(s)));
        }
    }

    /// What roof `s`, a hip with a girder truss `g` in from each end, brings
    /// to `i`, which runs along `a`: under one end of it, or with a `share`
    /// of its span (and the next support each way) across its trusses.
    #[allow(clippy::too_many_arguments)]
    fn hip(&self, out: &mut Loads, i: usize, s: usize, area: &Area, r: &Runs, g: f64, a: usize, share: Option<(f64, [Option<f64>; 2])>) {
        let (Some(me), Some(sh)) = (self.shapes[i], self.shapes[s]) else { return };
        let from = &self.sub.things[s].id;
        // The roof's ends as seen along `i`, inches from its start.
        let (lo, hi) = ((sh.lo[a] - me.lo[a]) / Q_PER_IN, (sh.hi[a] - me.lo[a]) / Q_PER_IN);
        let whole = out.length_in;
        let corner = g / 2.0 + r.past_in;
        let half = format!("half of {} jacks and the eave", ft_in(g));
        let outer = share.is_none_or(|(_, next)| next.iter().any(Option::is_none));
        // Each stretch: from, to, how wide a strip, and of what.
        let strips = match share {
            // The corner rafters get shorter toward the corner; taken as full.
            None => vec![(0.0, whole, corner, half)],
            Some((t, _)) if outer => vec![(0.0, lo + g, corner, format!("{half} in the corner")), (lo + g, hi - g, t, "tributary".into()), (hi - g, whole, corner, format!("{half} in the corner"))],
            Some((t, _)) => vec![(lo + g, hi - g, t, "tributary".into())],
        };
        for (load, psf) in area.psf.iter().filter(|(_, psf)| *psf != 0.0) {
            for (x0, x1, wide, way) in &strips {
                let (x0, x1) = (x0.max(0.0), x1.min(whole));
                if x1 - x0 < 0.1 || *wide <= 0.0 {
                    continue;
                }
                let part = (x0 > 0.1 || x1 < whole - 0.1).then_some([x0, x1]);
                let place = part.map(|[a, b]| format!(", from {} to {}", ft_in(a), ft_in(b))).unwrap_or_default();
                out.uniform.push(Uniform {
                    load: load.clone(),
                    plf: psf * wide / 12.0,
                    from: from.clone(),
                    why: format!("{} ({}), {} {way} × {psf} psf{place}", self.name(s), area.name, ft_in(*wide)),
                    area: Some(Tributary { surface: area.id.clone(), width_in: *wide, length_in: 0.0 }),
                    part,
                });
            }
            let Some((t, next)) = share else { continue };
            // A girder shares its load as the trusses beside it do.
            let across = (sh.hi[1 - a] - sh.lo[1 - a]) / Q_PER_IN;
            let eaves = next.iter().filter(|n| n.is_none()).count() as f64 * r.past_in;
            let sf = super::roof::girder_sf(g, across) * ((t - eaves) / across).clamp(0.0, 1.0);
            for at_in in [lo + g, hi - g].into_iter().filter(|x| (0.0..=whole).contains(x)) {
                out.points.push(Point {
                    load: load.clone(),
                    lb: psf * sf,
                    at_in,
                    from: from.clone(),
                    why: format!("{} ({}), a girder truss's end: {sf:.0} sf of the hip end × {psf} psf", self.name(s), area.name),
                    area: None,
                });
            }
        }
    }

    fn of(&self, i: usize, seen: &mut BTreeSet<usize>) -> Loads {
        let mut out = Loads::default();
        let Some(me) = self.shapes[i] else { return out };
        if !seen.insert(i) {
            out.notes
                .push(format!("{} is carried in a circle; left out", self.name(i)));
            return out;
        }
        out.read.insert(self.sub.things[i].id.clone());
        out.read.extend(self.bears_on[i].iter().map(|&s| self.sub.things[s].id.clone()));
        // Its length and span along it.
        let axis = me.axis;
        out.length_in = match axis {
            Some(a) => (me.hi[a] - me.lo[a]) / Q_PER_IN,
            None => (me.hi[2] - me.lo[2]) / Q_PER_IN,
        };
        out.supports = self.bears_on[i]
            .iter()
            .map(|&s| self.sub.things[s].id.clone())
            .collect();
        out.span_in = match axis {
            Some(a) => {
                let mids: Vec<f64> = self.bears_on[i]
                    .iter()
                    .filter_map(|&s| self.shapes[s])
                    .map(|s| s.mid(a).clamp(me.lo[a], me.hi[a]))
                    .collect();
                out.places = {
                    let mut m = mids.clone();
                    m.sort_by(f64::total_cmp);
                    m.iter().zip(m.iter().skip(1)).filter(|(a, b)| *b - *a > ONE_PLACE_IN * Q_PER_IN).count() + usize::from(!m.is_empty())
                };
                if mids.len() >= 2 {
                    let (lo, hi) = mids
                        .iter()
                        .fold((f64::MAX, f64::MIN), |(a, b), &m| (a.min(m), b.max(m)));
                    out.first_in = (lo - me.lo[a]) / Q_PER_IN;
                    (hi - lo) / Q_PER_IN
                } else {
                    out.length_in
                }
            }
            None => out.length_in,
        };
        if axis.is_some() && self.bears_on[i].len() < 2 && !me.area {
            out.notes.push(format!(
                "{} bears on {} thing(s): span taken as its length",
                self.name(i),
                self.bears_on[i].len()
            ));
        }
        let start = axis.map(|a| me.lo[a]).unwrap_or(0.0);
        let carried = self.carried(i);
        let spans = |s: usize| axis.is_some() && self.framing.is_some() && self.shapes[s].is_some_and(|s| s.area) && self.sub.things[s].props.contains_key("span");
        if axis.is_some() && (self.sub.things[i].kind.as_str().contains("beam") || carried.iter().any(|&s| spans(s))) {
            self.framed(i, &mut out);
        }
        for s in carried {
            let Some(sh) = self.shapes[s] else { continue };
            if spans(s) {
                continue;
            }
            if sh.area && is_one_truss(&self.sub.things[s]) {
                out.notes.push(format!("{} is one truss of its own: add its reaction from the truss maker", self.name(s)));
                continue;
            }
            let from = self.sub.things[s].id.clone();
            out.read.insert(from.clone());
            if sh.area {
                let Some(area) = self.area_of(s) else {
                    out.notes.push(format!(
                        "{} bears on it, but the Building criteria have no surface for it",
                        self.name(s)
                    ));
                    continue;
                };
                // Its other supports share it.
                out.read.extend(self.bears_on[s].iter().map(|&u| self.sub.things[u].id.clone()));
                let mut passed = BTreeSet::new();
                let mut trib = |k: usize| {
                    let share = self.tributary(i, s, k);
                    passed.extend(share.passed);
                    (share.width_in, share.next)
                };
                let runs = self.roofs.get(&from);
                if let (Some(a), Some(r), Some(g)) = (axis, runs, runs.and_then(|r| r.girder_in)) {
                    let end = r.axis == a && self.at_an_end(me, sh, 1 - a);
                    if end || r.axis != a {
                        let share = (!end).then(|| trib(1 - a));
                        self.hip(&mut out, i, s, area, r, g, a, share);
                        self.passed_over(&mut out, s, &passed);
                        continue;
                    }
                }
                match axis {
                    Some(a) => {
                        let across = 1 - a;
                        // A wall that runs with a sloped roof's members is
                        // under the first of them.
                        let with = runs.filter(|r| r.axis == a);
                        let (t_in, next) = match with {
                            Some(r) => (r.spacing_in, [None, None]),
                            None => trib(across),
                        };
                        let way = if with.is_some() { "one space" } else { "tributary" };
                        let mut strip = |area: &Area, what: &str, t_in: f64, way: &str| {
                            for (load, psf) in area.psf.iter().filter(|(_, psf)| *psf != 0.0) {
                                out.uniform.push(Uniform {
                                    load: load.clone(),
                                    plf: psf * t_in / 12.0,
                                    from: from.clone(),
                                    why: format!("{what} ({}), {} {way} × {psf} psf", area.name, ft_in(t_in)),
                                    area: Some(Tributary { surface: area.id.clone(), width_in: t_in, length_in: 0.0 }),
                                    part: None,
                                });
                            }
                        };
                        strip(area, &self.name(s), t_in, way);
                        if let Some(room) = runs.and_then(|r| r.room_in) {
                            let t_in = match with {
                                Some(r) => r.spacing_in,
                                None => room_share(me.mid(across), next, sh.mid(across), room),
                            };
                            match self.areas.iter().find(|a| a.kind == "floor") {
                                Some(floor) if t_in > 0.5 => strip(floor, &format!("{}, the room in it", self.name(s)), t_in, way),
                                Some(_) => {}
                                None => out.notes.push(format!("{} has a room in it, but the Building criteria have no floor for it", self.name(s))),
                            }
                        }
                    }
                    None => {
                        let (tx, ty) = (trib(0).0, trib(1).0);
                        let sf = tx * ty / 144.0;
                        for (load, psf) in &area.psf {
                            if *psf == 0.0 {
                                continue;
                            }
                            out.points.push(Point {
                                load: load.clone(),
                                lb: psf * sf,
                                at_in: out.length_in,
                                from: from.clone(),
                                why: format!(
                                    "{} ({}), {} × {} = {sf:.1} sf × {psf} psf",
                                    self.name(s),
                                    area.name,
                                    ft_in(tx),
                                    ft_in(ty)
                                ),
                                area: Some(Tributary { surface: area.id.clone(), width_in: tx, length_in: ty }),
                            });
                        }
                    }
                }
                self.passed_over(&mut out, s, &passed);
                continue;
            }
            // A member or wall on it: its own loads, shared.
            let mut theirs = self.of(s, seen);
            if self.sub.things[s].kind.as_str().starts_with("wall") {
                theirs.uniform.extend(self.own_weight(s, (sh.hi[2] - sh.lo[2]) / Q_PER_IN));
            }
            out.read.extend(theirs.read.iter().cloned());
            out.notes.extend(theirs.notes.iter().cloned());
            // One that runs the same way but only ends on it brings its end's
            // reaction.
            let parallel = matches!((axis, sh.axis), (Some(a), Some(b)) if a == b && me.hi[a].min(sh.hi[a]) - me.lo[a].max(sh.lo[a]) > (sh.hi[a] - sh.lo[a]).min(me.hi[a] - me.lo[a]) / 2.0);
            if parallel && (sh.hi[2] - sh.lo[2]) > 0.0 && !sh.column {
                // Lengthwise on it: its line loads come straight down.
                let ahead = (start - sh.axis.map_or(0.0, |b| sh.lo[b])) / Q_PER_IN;
                for u in theirs.uniform.iter().filter_map(|u| u.seen(theirs.length_in, ahead, out.length_in)) {
                    out.uniform.push(Uniform {
                        why: format!("from {}: {}", self.name(s), u.why),
                        from: from.clone(),
                        ..u.clone()
                    });
                }
                for p in &theirs.points {
                    let at = sh.axis.map(|b| sh.lo[b]).unwrap_or(0.0) / Q_PER_IN + p.at_in
                        - start / Q_PER_IN;
                    out.points.push(Point {
                        at_in: at,
                        why: format!("from {}: {}", self.name(s), p.why),
                        from: from.clone(),
                        ..p.clone()
                    });
                }
                continue;
            }
            let n = self.bears_on[s].len().max(1) as f64;
            let brings = self.brings(s, i, &theirs);
            let at = match axis {
                Some(a) => (sh.mid(a).clamp(me.lo[a], me.hi[a]) - start) / Q_PER_IN,
                None => out.length_in,
            };
            for (load, lb) in theirs.totals() {
                let here = brings.get(&load).copied().unwrap_or(0.0);
                if here == 0.0 {
                    continue;
                }
                let even = (here - lb / n).abs() < 0.5;
                out.points.push(Point {
                    load: load.clone(),
                    lb: here,
                    at_in: at,
                    from: from.clone(),
                    why: if even {
                        format!("{}: {load} {lb:.0} lb shared by its {n} supports", self.name(s))
                    } else {
                        format!("{}: {here:.0} lb of its {load} {lb:.0} lb comes to this end", self.name(s))
                    },
                    area: None,
                });
            }
        }
        seen.remove(&i);
        out
    }
}

fn ft_in(inches: f64) -> String {
    ses_units::Format::default_for(ses_units::System::Imperial).format(Length::from_in_f64(inches))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_system::{Body, Constraint, Level, Place, Thing};

    /// A box standing in the model at `at` (in), `size` big, that bears on `on`.
    fn thing(id: &str, kind: &str, at: [f64; 3], size: [f64; 3], on: &[&str]) -> Thing {
        let l = Length::from_in_f64;
        let mut t = Thing::new(ThingId::new(id), kind, Level::System);
        t.body = Body::new_box(l(size[0]), l(size[1]), l(size[2]));
        if id != "m" {
            t.parent = Some(ThingId::new("m"));
            t.place = Some(Place { on: ThingId::new("m"), face: "bottom".into(), at: [l(at[0]), l(at[1])], gap: l(at[2]), turn: 0, flip: true, locked: false });
        }
        let bears = |to: &&str| Constraint { meaning: Meaning::BearsOn, own_face: "bottom".into(), to: ThingId::new(*to), face: "top".into(), offset: Length::ZERO, locked: false, said: BTreeMap::new() };
        t.rels = on.iter().map(bears).collect();
        t
    }

    /// A beam in line with a wall that only ends on it is a load at that
    /// end; one lying along part of it loads that part.
    #[test]
    fn a_beam_that_ends_on_a_wall_in_line_with_it_loads_only_its_end() {
        let look = |beam: [f64; 2]| {
            let sub = Model {
                things: vec![
                    thing("m", MODEL, [0.0; 3], [400.0, 100.0, 1.0], &[]),
                    thing("w", "wall", [0.0; 3], [120.0, 5.5, 108.0], &[]),
                    thing("p", "system/column", [beam[1] - 5.5, 0.0, 0.0], [5.5, 5.5, 108.0], &[]),
                    thing("b", "system/beam", [beam[0], 0.0, 108.0], [beam[1] - beam[0], 5.5, 12.0], &["w", "p"]),
                    thing("r", "roof", [beam[0], 0.0, 120.0], [beam[1] - beam[0], 24.0, 6.0], &["b"]),
                ],
            };
            let solved = ses_system::solve(&sub, &ses_system::builtin().unwrap());
            let area = Area { id: "r".into(), kind: "roof".into(), name: "Roof".into(), psf: vec![("dead".into(), 15.0)] };
            loads(&sub, &solved, &[area], &BTreeSet::new(), &Roofs::new(), &ThingId::new("w"))
        };
        let end = look([116.0, 216.0]);
        assert!(end.uniform.is_empty() && end.points.len() == 1, "{end:?}");
        assert!(end.points[0].at_in > 110.0 && end.points[0].lb > 0.0, "{end:?}");
        let along = look([60.0, 130.0]);
        assert!(along.points.is_empty(), "{along:?}");
        assert_eq!(along.uniform[0].part.map(|p| p.map(|x| x.round())), Some([60.0, 120.0]), "{along:?}");
    }
}
