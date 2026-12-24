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
//! floor (or to its edge). Framing that says which way it spans is taken
//! down as a drawing set's is (ADR 0164): foot by foot along what holds it,
//! with the loft floor inside attic trusses. A carried member brings each of
//! two supports its reaction, and more than two an equal share. An engineer reads them before a size is accepted.

use std::collections::{BTreeMap, BTreeSet};

use ses_system::{Meaning, Model, Solved, ThingId};
use ses_units::Length;

use crate::scan::takedown::{self, Takedown, is_one_truss};

use super::{LEVEL, MODEL, level_thickness, world_box};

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

impl Uniform {
    fn length_in(&self, whole: f64) -> f64 {
        self.part.map_or(whole, |[a, b]| b - a)
    }

    /// The same load seen by something `length` long that starts `from`
    /// inches along; `None` when it does not reach it.
    fn seen(&self, from: f64, length: f64) -> Option<Uniform> {
        let Some([a, b]) = self.part else { return Some(self.clone()) };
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

struct World<'a> {
    sub: &'a Model,
    shapes: Vec<Option<Shape>>,
    /// Who bears on whom: thing index -> the indexes it bears on.
    bears_on: Vec<Vec<usize>>,
    areas: &'a [Area],
    solved: &'a Solved,
    /// The framing as a drawing set would say it, when there is any.
    framing: Option<Model>,
}

/// Supports this close along a member are at one place, in.
const ONE_PLACE_IN: f64 = 12.0;
const Q_PER_IN: f64 = ses_units::length::Q_PER_IN as f64;

/// The loads on `thing` from its links.
pub fn loads(sub: &Model, solved: &Solved, areas: &[Area], thing: &ThingId) -> Loads {
    let w = World::new(sub, solved, areas);
    let Some(i) = sub.index(thing) else {
        return Loads::default();
    };
    let mut seen = BTreeSet::new();
    w.of(i, &mut seen)
}

/// What the header over `opening` carries from its wall: the wall's line
/// loads, the wall over it, and the point loads that land on it. The span is
/// the opening's width.
pub fn over_opening(sub: &Model, solved: &Solved, areas: &[Area], opening: &ThingId) -> Option<Loads> {
    let w = World::new(sub, solved, areas);
    let i = sub.index(opening)?;
    let wall = sub.index(sub.things[i].parent.as_ref()?)?;
    let (hole, host) = (w.shapes[i]?, w.shapes[wall]?);
    let axis = host.axis?;
    let on = w.of(wall, &mut BTreeSet::new());
    let from = (hole.lo[axis] - host.lo[axis]) / Q_PER_IN;
    let span_in = (hole.hi[axis] - hole.lo[axis]) / Q_PER_IN;
    let mut out = Loads { span_in, length_in: span_in, uniform: on.uniform.iter().filter_map(|u| u.seen(from, span_in)).collect(), notes: on.notes, read: on.read, ..Loads::default() };
    out.read.insert(opening.clone());
    out.points = on.points.into_iter().map(|p| Point { at_in: p.at_in - from, ..p }).filter(|p| p.at_in >= 0.0 && p.at_in <= span_in).collect();
    out.uniform.extend(w.own_weight(wall, (host.hi[2] - hole.hi[2]) / Q_PER_IN));
    Some(out)
}

impl<'a> World<'a> {
    fn new(sub: &'a Model, solved: &'a Solved, areas: &'a [Area]) -> Self {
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
        let tol = level_thickness().quanta() as f64;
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
                // Tributary across this support, from the area's other
                // supports parallel to it (or its edges).
                let trib = |k: usize| -> f64 {
                    let c = me.mid(k);
                    let others: Vec<f64> = self.bears_on[s]
                        .iter()
                        .filter(|&&u| u != i)
                        .filter_map(|&u| self.shapes[u])
                        .filter(|u| u.axis.is_none_or(|ua| ua != k))
                        .map(|u| u.mid(k))
                        .collect();
                    let left = others
                        .iter()
                        .filter(|&&o| o < c - tol)
                        .fold(f64::MIN, |a, &b| a.max(b));
                    let right = others
                        .iter()
                        .filter(|&&o| o > c + tol)
                        .fold(f64::MAX, |a, &b| a.min(b));
                    let l = if left > f64::MIN {
                        (c - left) / 2.0
                    } else {
                        c - sh.lo[k]
                    };
                    let r = if right < f64::MAX {
                        (right - c) / 2.0
                    } else {
                        sh.hi[k] - c
                    };
                    (l.max(0.0) + r.max(0.0)) / Q_PER_IN
                };
                match axis {
                    Some(a) => {
                        let across = 1 - a;
                        let t_in = trib(across);
                        for (load, psf) in &area.psf {
                            if *psf == 0.0 {
                                continue;
                            }
                            out.uniform.push(Uniform {
                                load: load.clone(),
                                plf: psf * t_in / 12.0,
                                from: from.clone(),
                                why: format!(
                                    "{} ({}), {} tributary × {psf} psf",
                                    self.name(s),
                                    area.name,
                                    ft_in(t_in)
                                ),
                                area: Some(Tributary { surface: area.id.clone(), width_in: t_in, length_in: 0.0 }),
                                part: None,
                            });
                        }
                    }
                    None => {
                        let (tx, ty) = (trib(0), trib(1));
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
                continue;
            }
            // A member or wall on it: its own loads, shared.
            let mut theirs = self.of(s, seen);
            if self.sub.things[s].kind.as_str().starts_with("wall") {
                theirs.uniform.extend(self.own_weight(s, (sh.hi[2] - sh.lo[2]) / Q_PER_IN));
            }
            out.read.extend(theirs.read.iter().cloned());
            out.notes.extend(theirs.notes.iter().cloned());
            let parallel = matches!((axis, sh.axis), (Some(a), Some(b)) if a == b);
            if parallel && (sh.hi[2] - sh.lo[2]) > 0.0 && !sh.column {
                // Lengthwise on it: its line loads come straight down.
                let ahead = (start - sh.axis.map_or(0.0, |b| sh.lo[b])) / Q_PER_IN;
                for u in theirs.uniform.iter().filter_map(|u| u.seen(ahead, out.length_in)) {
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
