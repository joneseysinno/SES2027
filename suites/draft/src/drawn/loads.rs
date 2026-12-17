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
//! floor (or to its edge); a carried member shares its load equally among
//! what it bears on. An engineer reads them before a size is accepted.

use std::collections::{BTreeMap, BTreeSet};

use ses_system::{Meaning, Model, Solved, ThingId};
use ses_units::Length;

use super::{LEVEL, MODEL, level_thickness, world_box};

/// One surface of the Building criteria: its kind (`roof`, `floor`,
/// `deck`) and its loads in psf by load type.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub kind: String,
    pub name: String,
    pub psf: Vec<(String, f64)>,
}

/// A load spread along the thing, pounds per foot.
#[derive(Clone, Debug, PartialEq)]
pub struct Uniform {
    pub load: String,
    pub plf: f64,
    pub from: ThingId,
    pub why: String,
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
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loads {
    /// Between the middles of its supports along it (inches); its own
    /// length when it bears on fewer than two things. A column: its height.
    pub span_in: f64,
    pub length_in: f64,
    pub supports: Vec<ThingId>,
    pub uniform: Vec<Uniform>,
    pub points: Vec<Point>,
    pub notes: Vec<String>,
}

impl Loads {
    /// Everything it carries by load type, pounds.
    pub fn totals(&self) -> BTreeMap<String, f64> {
        let mut out: BTreeMap<String, f64> = BTreeMap::new();
        for u in &self.uniform {
            *out.entry(u.load.clone()).or_default() += u.plf * self.length_in / 12.0;
        }
        for p in &self.points {
            *out.entry(p.load.clone()).or_default() += p.lb;
        }
        out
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
}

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

impl<'a> World<'a> {
    fn new(sub: &'a Model, solved: &Solved, areas: &'a [Area]) -> Self {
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

    fn of(&self, i: usize, seen: &mut BTreeSet<usize>) -> Loads {
        let mut out = Loads::default();
        let Some(me) = self.shapes[i] else { return out };
        if !seen.insert(i) {
            out.notes
                .push(format!("{} is carried in a circle; left out", self.name(i)));
            return out;
        }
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
                if mids.len() >= 2 {
                    let (lo, hi) = mids
                        .iter()
                        .fold((f64::MAX, f64::MIN), |(a, b), &m| (a.min(m), b.max(m)));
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
        for s in self.carried(i) {
            let Some(sh) = self.shapes[s] else { continue };
            let from = self.sub.things[s].id.clone();
            if sh.area {
                let Some(area) = self.area_of(s) else {
                    out.notes.push(format!(
                        "{} bears on it, but the Building criteria have no surface for it",
                        self.name(s)
                    ));
                    continue;
                };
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
                            });
                        }
                    }
                }
                continue;
            }
            // A member or wall on it: its own loads, shared.
            let theirs = self.of(s, seen);
            out.notes.extend(theirs.notes.iter().cloned());
            let parallel = matches!((axis, sh.axis), (Some(a), Some(b)) if a == b);
            if parallel && (sh.hi[2] - sh.lo[2]) > 0.0 && !sh.column {
                // Lengthwise on it: its line loads come straight down.
                for u in &theirs.uniform {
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
            let at = match axis {
                Some(a) => (sh.mid(a).clamp(me.lo[a], me.hi[a]) - start) / Q_PER_IN,
                None => out.length_in,
            };
            for (load, lb) in theirs.totals() {
                if lb == 0.0 {
                    continue;
                }
                out.points.push(Point {
                    load: load.clone(),
                    lb: lb / n,
                    at_in: at,
                    from: from.clone(),
                    why: format!(
                        "{}: {load} {lb:.0} lb shared by its {n} supports",
                        self.name(s)
                    ),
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
