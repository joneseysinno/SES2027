//! **Up to**: an end that runs up to another piece (ADR 0140).
//!
//! A pulled end that stops at another piece's face is kept as that face
//! ([`Piece::upto`]), not as the length it came to. [`Drawing::settle`]
//! works the length out again whenever either piece moves. A piece never
//! runs up to one that is placed by it, so the walk always ends.

use std::collections::BTreeMap;

use glam::DVec3;
use ses_units::Length;
use ses_view::Frame;

use crate::drawing::{Drawing, FaceId, On, Piece, Plane};
use crate::profile::Profile;

/// Why an end no longer meets what it runs up to.
pub type Unmet = &'static str;

const PAST: Unmet = "leaves no room for it";
const ASTRAY: Unmet = "passes beside it";

/// A face square enough to the pull to stop it (within 70 degrees).
const FACING: f64 = 0.34;

fn q(l: Length) -> f64 {
    l.quanta() as f64
}
fn l(q: f64) -> Length {
    Length::from_quanta(q.round() as i64)
}

/// The part of `outline` inside a box, by its area.
fn overlap(outline: &[[f64; 2]], lo: [f64; 2], hi: [f64; 2]) -> f64 {
    let mut poly = outline.to_vec();
    for k in 0..2 {
        for (edge, s) in [(lo[k], 1.0), (hi[k], -1.0)] {
            let inside = |p: &[f64; 2]| (p[k] - edge) * s >= 0.0;
            let mut out = Vec::with_capacity(poly.len() + 2);
            for i in 0..poly.len() {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                if inside(&a) {
                    out.push(a);
                }
                if inside(&a) != inside(&b) {
                    let t = (edge - a[k]) / (b[k] - a[k]);
                    let mut p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                    p[k] = edge;
                    out.push(p);
                }
            }
            poly = out;
        }
    }
    let twice: f64 = (0..poly.len())
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    twice.abs() / 2.0
}

/// The box round a piece's cross-section, in its own axes.
pub(crate) fn section(p: &Piece) -> Option<([f64; 2], [f64; 2])> {
    match p.profile()? {
        Profile::Section(s) => Some((s.half.map(|h| -q(h)), s.half.map(q))),
        Profile::Polygon(pts) => {
            let mut b = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for v in pts {
                for k in 0..2 {
                    b.0[k] = b.0[k].min(q(v[k]));
                    b.1[k] = b.1[k].max(q(v[k]));
                }
            }
            Some(b)
        }
    }
}

/// How far along its own pull a piece at `frame` meets `plane`.
fn meets(frame: &Frame, plane: &Plane) -> Option<f64> {
    let (z, n) = (frame.rot * DVec3::Z, plane.normal());
    let slope = z.dot(n);
    (slope.abs() > FACING).then(|| (plane.frame.pos - frame.pos).q().dot(n) / slope)
}

impl Drawing {
    /// Whether where `id` is, or how long it is, depends on `other`.
    pub fn leans_on(&self, id: u32, other: u32) -> bool {
        let mut seen = vec![id];
        let mut i = 0;
        while i < seen.len() {
            if let Some(p) = self.get(seen[i]) {
                for o in self.leans(p) {
                    if o == other {
                        return true;
                    }
                    if !seen.contains(&o) {
                        seen.push(o);
                    }
                }
            }
            i += 1;
        }
        false
    }

    /// The thickness of the plate that sits between the end of `p` and `to`.
    fn plate_between(&self, p: &Piece, to: On) -> f64 {
        let end = Some(On { piece: p.id, face: FaceId::End });
        self.pieces.iter().find(|j| j.on == end && j.over == Some(to)).map_or(0.0, |j| q(j.pull))
    }

    /// How long `p` is to reach the face it runs up to.
    fn length_to(&self, p: &Piece, to: On, frames: &BTreeMap<u32, Frame>) -> Result<Length, Unmet> {
        let there = || {
            let face = self.get(to.piece)?.face(to.face)?;
            meets(frames.get(&p.id)?, &Plane { frame: frames.get(&to.piece)?.then(face.frame) })
        };
        let far = there().ok_or(ASTRAY)?;
        // Out the way it was pulled, short of a plate between them.
        let way = if p.pull < Length::ZERO { -1.0 } else { 1.0 };
        let long = l(far - way * self.plate_between(p, to));
        if q(long) * way < 1.0 { Err(PAST) } else { Ok(long) }
    }

    /// Bring the end of piece `i` to what it runs up to. One that cannot
    /// reach stays as long as it was.
    pub(crate) fn run_up(&mut self, i: usize, frames: &BTreeMap<u32, Frame>) {
        let p = &self.pieces[i];
        if let Some(to) = p.upto
            && let Ok(long) = self.length_to(p, to, frames)
        {
            self.pieces[i].pull = long;
        }
    }

    /// Whether the end of `p` at `frame` has any of the face `on` (whose
    /// plane is `plane`) in front of it.
    fn faces(&self, p: &Piece, frame: &Frame, on: On, plane: &Plane) -> bool {
        let (Some((lo, hi)), Some(f)) = (section(p), self.flat(on)) else { return false };
        let mut b = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        let (z, n) = (frame.rot * DVec3::Z, plane.normal());
        for c in [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]] {
            // The corner slid along the pull onto the face.
            let from = (frame.pos - plane.frame.pos).q() + frame.rot * DVec3::new(c[0], c[1], 0.0);
            let at = from - z * (from.dot(n) / z.dot(n));
            for (k, axis) in [plane.u(), plane.v()].into_iter().enumerate() {
                b.0[k] = b.0[k].min(at.dot(axis));
                b.1[k] = b.1[k].max(at.dot(axis));
            }
        }
        // More than a sliver, so brushing past an edge is not a meeting.
        let sliver = q(Length::inch_fraction(1, 4)).powi(2);
        overlap(&f.outline, b.0, b.1) > sliver
    }

    /// Every face the end of `id` could run up to going `way` (1 or -1),
    /// nearest first, with how long that makes it.
    pub fn stops(&self, id: u32, way: f64) -> Vec<(On, Length)> {
        let Some(p) = self.get(id) else { return Vec::new() };
        let frames = self.frames();
        let frame = frames[&id];
        let z = frame.rot * DVec3::Z * way;
        let mut out = Vec::new();
        for o in self.pieces.iter().filter(|o| o.id != id && o.detail().is_none() && !self.leans_on(o.id, id)) {
            let sides = o.corners().len() as u16;
            for face in [FaceId::Start, FaceId::End].into_iter().chain((0..sides).map(FaceId::Side)) {
                let Some(own) = o.face(face) else { continue };
                let plane = Plane { frame: frames[&o.id].then(own.frame) };
                if z.dot(plane.normal()) > -FACING {
                    continue;
                }
                let on = On { piece: o.id, face };
                let Some(far) = meets(&frame, &plane) else { continue };
                let long = far - way * self.plate_between(p, on);
                if long * way >= 1.0 && self.faces(p, &frame, on, &plane) {
                    out.push((on, l(long)));
                }
            }
        }
        out.sort_by_key(|(_, long)| long.abs());
        out
    }

    /// What is wrong where the end of `id` should meet another piece.
    pub fn unmet(&self, id: u32) -> Option<Unmet> {
        let p = self.get(id)?;
        let to = p.upto?;
        let frames = self.frames();
        if let Err(e) = self.length_to(p, to, &frames) {
            return Some(e);
        }
        let plane = Plane { frame: frames.get(&to.piece)?.then(self.get(to.piece)?.face(to.face)?.frame) };
        (!self.faces(p, &frames[&id], to, &plane)).then_some(ASTRAY)
    }

    /// What is held by a piece that is gone, or would go round in a circle,
    /// stays as it is now. Answers how many ends and places that was.
    pub(crate) fn let_ends_go(&mut self) -> usize {
        let mut n = 0;
        for i in 0..self.pieces.len() {
            let p = &self.pieces[i];
            if p.upto.is_some_and(|to| self.get(to.piece).is_none() || self.leans_on(p.id, p.id)) {
                self.pieces[i].upto = None;
                n += 1;
            }
            for k in 0..2 {
                let p = &self.pieces[i];
                let lost = p.kept[k].and_then(|k| k.with()).is_some_and(|o| self.get(o).is_none() || self.leans_on(p.id, p.id));
                if lost {
                    // On a face it is as far from the edge as it was.
                    let field = self.measured_on(p).and_then(|on| self.flat(on));
                    let far = field.and_then(|f| f.kept(p.at.map(q), [true; 2])[k]);
                    self.pieces[i].kept[k] = far;
                    n += 1;
                }
            }
        }
        n
    }
}

#[cfg(test)]
mod tests;
