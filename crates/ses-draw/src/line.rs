//! Lining up with another piece: **in line**, **flush**, or a distance
//! from it, on the ground or on a face (ADR 0140).
//!
//! [`Keep::With`] says which piece, which part of it (its middle or one of
//! its sides, by the box round it) and which part of this one meets there.
//! It is one answer one way along the face, like any other [`Keep`].

use std::collections::BTreeMap;

use glam::DVec3;
use serde::{Deserialize, Serialize};
use ses_units::Length;
use ses_view::Frame;

use crate::drawing::{Drawing, On, Piece, Plane, Shape};
use crate::keep::Keep;
use crate::upto::section;

/// A part of a piece, one way along a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Low,
    Mid,
    High,
}

impl Part {
    pub const ALL: [Part; 3] = [Part::Low, Part::Mid, Part::High];
    pub fn name(self) -> &'static str {
        match self {
            Part::Low => "low",
            Part::Mid => "mid",
            Part::High => "high",
        }
    }
    pub fn from_name(s: &str) -> Option<Part> {
        Part::ALL.into_iter().find(|p| p.name() == s)
    }
}

/// From where to where something runs one way along a face, in quanta.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub low: f64,
    pub high: f64,
}

impl Run {
    pub fn part(self, p: Part) -> f64 {
        match p {
            Part::Low => self.low,
            Part::Mid => (self.low + self.high) / 2.0,
            Part::High => self.high,
        }
    }
    pub fn size(self) -> f64 {
        self.high - self.low
    }
    fn over(points: impl Iterator<Item = f64>) -> Run {
        points.fold(Run { low: f64::INFINITY, high: f64::NEG_INFINITY }, |r, x| Run {
            low: r.low.min(x),
            high: r.high.max(x),
        })
    }
}

fn q(l: Length) -> f64 {
    l.quanta() as f64
}

/// The corners of the box round a piece's outline, in its own axes. A point
/// or a line that is not a face yet counts by its points.
fn corners(p: &Piece) -> Vec<[f64; 2]> {
    if let Some((lo, hi)) = section(p) {
        return vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
    }
    match &p.shape {
        Shape::Drawn { pts, .. } => pts.iter().map(|v| v.map(q)).collect(),
        _ => vec![[0.0; 2]],
    }
}

/// Where a piece runs each way along `plane`, from the plane's zero.
pub fn runs(p: &Piece, frame: &Frame, plane: &Plane) -> [Run; 2] {
    let from = (frame.pos - plane.frame.pos).q();
    let c = corners(p);
    [plane.u(), plane.v()].map(|axis| {
        Run::over(c.iter().flat_map(|v| {
            [0.0, q(p.pull)].map(|z| (from + frame.rot * DVec3::new(v[0], v[1], z)).dot(axis))
        }))
    })
}

/// Where a piece's own foot runs each way, from its spot on the face: what
/// lines up with others. A laid one is taken at its start, whatever length
/// it has.
pub fn foot(p: &Piece) -> [Run; 2] {
    let mut p = Piece { at: [Length::ZERO; 2], pull: Length::ZERO, ..p.clone() };
    if p.lay.is_some() && section(&p).is_none() {
        p.lay = None;
    }
    runs(&p, &p.frame_on(Plane::GROUND), &Plane::GROUND)
}

impl Drawing {
    /// The plane `p` was put on, once what it sits on is placed.
    pub(crate) fn base_of(&self, on: Option<On>, frames: &BTreeMap<u32, Frame>) -> Option<Plane> {
        let Some(on) = on else { return Some(Plane::GROUND) };
        let face = self.get(on.piece)?.face(on.face)?;
        Some(Plane { frame: frames.get(&on.piece)?.then(face.frame) })
    }

    /// Where [`Keep::With`] puts `p`, way `k` along its face.
    pub(crate) fn lined_up(&self, p: &Piece, k: usize, keep: Keep, frames: &BTreeMap<u32, Frame>) -> Option<Length> {
        let Keep::With { piece, its, mine, by } = keep else { return None };
        let plane = self.base_of(p.on, frames)?;
        let there = runs(self.get(piece)?, frames.get(&piece)?, &plane)[k].part(its);
        Some(Length::from_quanta((there - foot(p)[k].part(mine)).round() as i64) + by)
    }
}
