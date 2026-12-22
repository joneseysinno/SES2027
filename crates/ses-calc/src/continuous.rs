//! Statics of a straight beam on any number of supports: reactions, shear,
//! moment and deflection under partial uniform, tapered and point loads,
//! with or without overhangs past the end supports.
//!
//! Shared by every beam sheet that has a table of supports (ADR 0127); it
//! knows nothing about wood, steel or concrete.
//!
//! Lengths in ft, line loads in plf, point loads in lb, moments in ft·lb.
//! Loads act down. Sagging moment is positive, so the moment over an
//! interior support is negative. The beam is prismatic and linear elastic
//! on unyielding supports, so load cases are solved one at a time and
//! combinations are sums. The moments over the supports come from the
//! three-moment equation (exact for these loads); two supports need no
//! such equation and give the simple-span formulas.

use serde::{Deserialize, Serialize};

/// A line load from `x0` to `x1` (ft): `w` (plf) at `x0`, `w1` at `x1` and
/// a straight line between. Equal ends are a uniform load.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub x0: f64,
    pub x1: f64,
    pub w: f64,
    pub w1: f64,
}

impl Piece {
    pub fn uniform(x0: f64, x1: f64, w: f64) -> Piece {
        Piece { x0, x1, w, w1: w }
    }

    pub fn tapered(x0: f64, x1: f64, w: f64, w1: f64) -> Piece {
        Piece { x0, x1, w, w1 }
    }

    pub fn is_uniform(&self) -> bool {
        self.w == self.w1
    }

    /// The load at `x`, plf.
    pub fn at(&self, x: f64) -> f64 {
        if self.is_uniform() || self.x1 <= self.x0 {
            return self.w;
        }
        self.w + (self.w1 - self.w) * (x - self.x0) / (self.x1 - self.x0)
    }

    /// The part between `lo` and `hi`, each end at the load it has there.
    pub fn clip(&self, lo: f64, hi: f64) -> Option<Piece> {
        let (x0, x1) = (self.x0.max(lo), self.x1.min(hi));
        (x1 > x0).then(|| Piece { x0, x1, w: self.at(x0), w1: self.at(x1) })
    }

    /// The resultant, lb.
    pub fn total(&self) -> f64 {
        let l = self.x1 - self.x0;
        if self.is_uniform() { self.w * l } else { (self.w + self.w1) / 2.0 * l }
    }

    /// `∫ w·(x − about) dx`, ft·lb: the resultant times its arm.
    pub fn first_moment(&self, about: f64) -> f64 {
        let l = self.x1 - self.x0;
        if self.is_uniform() {
            return self.w * l * ((self.x0 + self.x1) / 2.0 - about);
        }
        self.total() * (self.x0 - about) + l * l * (self.w + 2.0 * self.w1) / 6.0
    }

    /// Where the resultant acts, ft. `None` when the two ends cancel.
    pub fn centroid(&self) -> Option<f64> {
        let t = self.total();
        (t.abs() > 1e-12).then(|| self.first_moment(0.0) / t)
    }
}

/// A point load `p` (lb) at `x` (ft).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub p: f64,
}

/// Where the supports are and where the beam starts and stops, ft, all on
/// one axis. `start` is at or left of the first support, `end` at or right
/// of the last.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Line {
    pub supports: Vec<f64>,
    pub start: f64,
    pub end: f64,
}

/// One length of beam between supports, or past an end support.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub x0: f64,
    pub x1: f64,
    /// Held at one end only.
    pub overhang: bool,
}

impl Segment {
    pub fn length(&self) -> f64 {
        self.x1 - self.x0
    }

    pub fn holds(&self, x: f64) -> bool {
        x >= self.x0 - 1e-9 && x <= self.x1 + 1e-9
    }
}

impl Line {
    /// One simple span from 0 to `l`.
    pub fn simple(l: f64) -> Line {
        Line { supports: vec![0.0, l], start: 0.0, end: l }
    }

    pub fn length(&self) -> f64 {
        self.end - self.start
    }

    /// The spans and overhangs, left to right.
    pub fn segments(&self) -> Vec<Segment> {
        let mut out = Vec::new();
        let (Some(first), Some(last)) = (self.supports.first(), self.supports.last()) else { return out };
        if first - self.start > 1e-9 {
            out.push(Segment { x0: self.start, x1: *first, overhang: true });
        }
        for w in self.supports.windows(2) {
            out.push(Segment { x0: w[0], x1: w[1], overhang: false });
        }
        if self.end - last > 1e-9 {
            out.push(Segment { x0: *last, x1: self.end, overhang: true });
        }
        out
    }

    /// Distance from `x` to the nearest support.
    pub fn to_support(&self, x: f64) -> f64 {
        self.supports.iter().map(|s| (x - s).abs()).fold(f64::INFINITY, f64::min)
    }
}

/// Everything one load case puts on the beam.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SpanLoads {
    pub pieces: Vec<Piece>,
    pub points: Vec<Point>,
}

impl SpanLoads {
    pub fn is_empty(&self) -> bool {
        self.total() == 0.0
    }

    /// Total load, lb.
    pub fn total(&self) -> f64 {
        self.pieces.iter().map(Piece::total).sum::<f64>() + self.points.iter().map(|p| p.p).sum::<f64>()
    }

    /// The part of the loads on `s`. A point load on a support goes with
    /// the length to its right (the last one keeps its far end): it goes
    /// straight into the support either way.
    pub fn on(&self, s: &Segment, last: bool) -> SpanLoads {
        SpanLoads {
            pieces: self.clip(s.x0, s.x1),
            points: self.points.iter().filter(|p| p.x >= s.x0 && (p.x < s.x1 || (last && p.x <= s.x1 + 1e-9))).copied().collect(),
        }
    }

    fn clip(&self, lo: f64, hi: f64) -> Vec<Piece> {
        self.pieces.iter().filter_map(|p| p.clip(lo, hi)).collect()
    }

    /// The loads the shear check of a wood beam counts (NDS 3.4.3.1(a)):
    /// distributed load within `d` of a support face is left out, and a point
    /// load at `x` from the face, `x < d`, counts as `x/d` of itself.
    /// `face` is from the support's reaction to its face; all in ft.
    pub fn for_shear(&self, line: &Line, face: f64, d: f64) -> SpanLoads {
        let a = face + d;
        let mut pieces = Vec::new();
        for s in line.segments() {
            let held = |x: f64| line.supports.iter().any(|p| (p - x).abs() < 1e-9);
            let lo = if held(s.x0) { s.x0 + a } else { s.x0 };
            let hi = if held(s.x1) { s.x1 - a } else { s.x1 };
            pieces.extend(self.clip(lo, hi));
        }
        let points = self
            .points
            .iter()
            .filter_map(|p| {
                let part = if d > 0.0 { ((line.to_support(p.x) - face) / d).clamp(0.0, 1.0) } else { 1.0 };
                // A hair short of d is d: a load placed there counts whole.
                let part = if part > 1.0 - 1e-9 { 1.0 } else { part };
                (part > 0.0).then_some(Point { x: p.x, p: p.p * part })
            })
            .collect();
        SpanLoads { pieces, points }
    }

    /// Where the shear can jump or the moment can peak.
    pub fn breaks(&self) -> Vec<f64> {
        let mut out: Vec<f64> = self.points.iter().map(|p| p.x).collect();
        for p in &self.pieces {
            out.push(p.x0);
            out.push(p.x1);
        }
        out
    }

    /// The reactions of `line` under these loads.
    pub fn solve(&self, line: &Line) -> Solved {
        Solved { loads: self.clone(), at: line.supports.clone(), reactions: self.reactions(line) }
    }

    fn reactions(&self, line: &Line) -> Vec<f64> {
        let xs = &line.supports;
        let n = xs.len();
        if n < 2 {
            return vec![self.total(); n];
        }
        let first_moment = |about: f64| -> f64 {
            self.pieces.iter().map(|p| p.first_moment(about)).sum::<f64>()
                + self.points.iter().map(|p| p.p * (p.x - about)).sum::<f64>()
        };
        if n == 2 {
            // Statics alone: moments about the left support.
            let span = xs[1] - xs[0];
            let right = if span > 0.0 { first_moment(xs[0]) / span } else { 0.0 };
            return vec![self.total() - right, right];
        }
        let m = self.support_moments(line);
        // Each span as a free body: its load as on a simple span, plus the
        // couple of its two end moments. An overhang goes to its support.
        let mut r = vec![0.0; n];
        for k in 0..n - 1 {
            let l = xs[k + 1] - xs[k];
            let on = SpanLoads { pieces: self.clip(xs[k], xs[k + 1]), points: self.points.iter().filter(|p| p.x > xs[k] && p.x < xs[k + 1]).copied().collect() };
            let about: f64 = on.pieces.iter().map(|p| p.first_moment(xs[k])).sum::<f64>()
                + on.points.iter().map(|p| p.p * (p.x - xs[k])).sum::<f64>();
            let right = about / l;
            let couple = (m[k + 1] - m[k]) / l;
            r[k] += on.total() - right + couple;
            r[k + 1] += right - couple;
        }
        for (k, x) in xs.iter().enumerate() {
            r[k] += self.points.iter().filter(|p| p.x == *x).map(|p| p.p).sum::<f64>();
        }
        let past = |lo: f64, hi: f64| self.clip(lo, hi).iter().map(Piece::total).sum::<f64>();
        r[0] += past(f64::NEG_INFINITY, xs[0]) + self.points.iter().filter(|p| p.x < xs[0]).map(|p| p.p).sum::<f64>();
        r[n - 1] += past(xs[n - 1], f64::INFINITY) + self.points.iter().filter(|p| p.x > xs[n - 1]).map(|p| p.p).sum::<f64>();
        r
    }

    /// Moment over each support, by the three-moment equation:
    /// `M₋·L₁ + 2M(L₁ + L₂) + M₊·L₂ = −Σ P·a·b(L₁ + a)/L₁ − Σ P·a·b(L₂ + b)/L₂`,
    /// `a` from the left end of the load's span and `b` from its right. A
    /// line load is the integral of the same terms.
    fn support_moments(&self, line: &Line) -> Vec<f64> {
        let xs = &line.supports;
        let n = xs.len();
        let mut m = vec![0.0; n];
        m[0] = self.clip(f64::NEG_INFINITY, xs[0]).iter().map(|p| p.first_moment(xs[0])).sum::<f64>()
            - self.points.iter().filter(|p| p.x < xs[0]).map(|p| p.p * (xs[0] - p.x)).sum::<f64>();
        m[n - 1] = -self.clip(xs[n - 1], f64::INFINITY).iter().map(|p| p.first_moment(xs[n - 1])).sum::<f64>()
            - self.points.iter().filter(|p| p.x > xs[n - 1]).map(|p| p.p * (p.x - xs[n - 1])).sum::<f64>();
        if n == 2 {
            return m;
        }
        // Load term of a span at one of its ends; `s` measures from the
        // other end.
        let term = |k: usize, at_right: bool| -> f64 {
            let (x0, x1) = (xs[k], xs[k + 1]);
            let l = x1 - x0;
            let from = |x: f64| if at_right { x - x0 } else { x1 - x };
            let pts: f64 = self.points.iter().filter(|p| p.x > x0 && p.x < x1).map(|p| {
                let s = from(p.x);
                p.p * s * (l * l - s * s) / l
            }).sum();
            let int = |s: f64| s * s * l / 2.0 - s.powi(4) / (4.0 * l);
            // A tapered load is w = a + b·s, so it adds the integral of the
            // same terms times s.
            let int_s = |s: f64| s.powi(3) * l / 3.0 - s.powi(5) / (5.0 * l);
            let lines: f64 = self.clip(x0, x1).iter().map(|p| {
                let (s0, s1) = (from(p.x0), from(p.x1));
                if p.is_uniform() {
                    return p.w * (int(s1) - int(s0)).abs();
                }
                let b = (p.w1 - p.w) / (s1 - s0);
                let a = p.w - b * s0;
                let (lo, hi) = (s0.min(s1), s0.max(s1));
                a * (int(hi) - int(lo)) + b * (int_s(hi) - int_s(lo))
            }).sum();
            pts + lines
        };
        // Thomas algorithm on the interior supports.
        let k = n - 2;
        let (mut c, mut d) = (vec![0.0; k], vec![0.0; k]);
        for j in 0..k {
            let i = j + 1;
            let (l1, l2) = (xs[i] - xs[i - 1], xs[i + 1] - xs[i]);
            let mut rhs = -term(i - 1, true) - term(i, false);
            if j == 0 {
                rhs -= m[0] * l1;
            }
            if j == k - 1 {
                rhs -= m[n - 1] * l2;
            }
            let below = if j == 0 { 0.0 } else { l1 };
            let den = 2.0 * (l1 + l2) - if j == 0 { 0.0 } else { below * c[j - 1] };
            c[j] = l2 / den;
            d[j] = (rhs - if j == 0 { 0.0 } else { below * d[j - 1] }) / den;
        }
        for j in (0..k).rev() {
            m[j + 1] = d[j] - if j == k - 1 { 0.0 } else { c[j] * m[j + 2] };
        }
        m
    }
}

/// A load case with the reactions that hold it up.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Solved {
    pub loads: SpanLoads,
    at: Vec<f64>,
    pub reactions: Vec<f64>,
}

impl Solved {
    /// Shear just right of `x` (`left_of` takes the value just left of a
    /// support or a point load at `x`).
    pub fn shear(&self, x: f64, left_of: bool) -> f64 {
        let past = |at: f64| at < x - 1e-9 || (!left_of && at <= x + 1e-9);
        let mut v = 0.0;
        for (s, r) in self.at.iter().zip(&self.reactions) {
            if past(*s) {
                v += r;
            }
        }
        for p in &self.loads.pieces {
            v -= p.clip(f64::NEG_INFINITY, x).map_or(0.0, |p| p.total());
        }
        for p in &self.loads.points {
            if past(p.x) {
                v -= p.p;
            }
        }
        v
    }

    /// Moment at `x`, ft·lb.
    pub fn moment(&self, x: f64) -> f64 {
        let mut m = 0.0;
        for (s, r) in self.at.iter().zip(&self.reactions) {
            if *s < x {
                m += r * (x - s);
            }
        }
        for p in &self.loads.pieces {
            if let Some(p) = p.clip(f64::NEG_INFINITY, x) {
                m += p.first_moment(x);
            }
        }
        for p in &self.loads.points {
            if p.x < x {
                m -= p.p * (x - p.x);
            }
        }
        m
    }

    /// Deflected shape for EI = 1 lb·in², at [`shape_grid`]'s stations, in
    /// inches, positive down. Divide by the real EI.
    ///
    /// Δ″ = −M/EI with Δ = 0 at every support, integrated twice on a fine
    /// grid (trapezoid rule; M is piecewise quadratic or cubic, so this is well
    /// inside a tenth of a percent). An overhang starts from the slope of
    /// the span beside it.
    pub fn unit_deflection(&self, line: &Line) -> Vec<f64> {
        // ft·lb·ft² = lb·ft³; × 1728 in³/ft³ gives lb·in³, over EI = in.
        const K: f64 = 1728.0;
        let segs = line.segments();
        let steps = shape_steps(segs.len());
        // First and second integrals of M from one end of a segment.
        let integrals = |from: f64, to: f64| -> (Vec<f64>, Vec<f64>) {
            let h = (to - from) / steps as f64;
            let m: Vec<f64> = (0..=steps).map(|k| self.moment(from + k as f64 * h)).collect();
            let h = h.abs();
            let (mut i1, mut i2) = (vec![0.0; steps + 1], vec![0.0; steps + 1]);
            for k in 1..=steps {
                i1[k] = i1[k - 1] + h * (m[k - 1] + m[k]) / 2.0;
                i2[k] = i2[k - 1] + h * (i1[k - 1] + i1[k]) / 2.0;
            }
            (i1, i2)
        };
        let mut out = Vec::with_capacity(segs.len() * (steps + 1));
        let spans: Vec<(Vec<f64>, Vec<f64>)> = segs.iter().filter(|s| !s.overhang).map(|s| integrals(s.x0, s.x1)).collect();
        let mut j = 0;
        for (k, s) in segs.iter().enumerate() {
            let l = s.length();
            if !s.overhang {
                let (_, i2) = &spans[j];
                j += 1;
                let end = i2[steps];
                out.extend(i2.iter().enumerate().map(|(q, v)| (q as f64 / steps as f64 * end - v) * K));
            } else if k == 0 {
                // Outward (to the left) from the first support.
                let near = segs.get(1).map(|n| n.length()).unwrap_or(1.0);
                let slope = -spans.first().map(|(_, i2)| i2[steps] / near).unwrap_or(0.0);
                let (_, i2) = integrals(s.x1, s.x0);
                out.extend((0..=steps).rev().map(|q| (slope * l * q as f64 / steps as f64 - i2[q]) * K));
            } else {
                let near = segs[k - 1].length();
                let slope = spans.last().map(|(i1, i2)| i2[steps] / near - i1[steps]).unwrap_or(0.0);
                let (_, i2) = integrals(s.x0, s.x1);
                out.extend((0..=steps).map(|q| (slope * l * q as f64 / steps as f64 - i2[q]) * K));
            }
        }
        out
    }

    /// Shear deflection for κGA = 1 lb at [`shape_grid`]'s stations, in
    /// inches, positive down: γ = V/κGA, so it follows the moment diagram,
    /// measured from the chord between the supports of each span.
    pub fn unit_shear_deflection(&self, line: &Line) -> Vec<f64> {
        let segs = line.segments();
        let steps = shape_steps(segs.len());
        let mut out = Vec::with_capacity(segs.len() * (steps + 1));
        for (k, s) in segs.iter().enumerate() {
            let (ma, mb) = match (s.overhang, k) {
                (false, _) => (self.moment(s.x0), self.moment(s.x1)),
                (true, 0) => (self.moment(s.x1), self.moment(s.x1)),
                (true, _) => (self.moment(s.x0), self.moment(s.x0)),
            };
            out.extend((0..=steps).map(|q| {
                let t = q as f64 / steps as f64;
                (self.moment(s.x0 + t * s.length()) - (ma + (mb - ma) * t)) * 12.0
            }));
        }
        out
    }
}

/// Steps per segment of the deflected shape.
fn shape_steps(segments: usize) -> usize {
    if segments <= 1 { 600 } else { 240 }
}

/// The stations of a deflected shape: every segment from its left end to
/// its right end, so each interior support appears twice. The second number
/// is the segment.
pub fn shape_grid(line: &Line) -> Vec<(f64, usize)> {
    let segs = line.segments();
    let n = shape_steps(segs.len());
    segs.iter()
        .enumerate()
        .flat_map(|(k, s)| (0..=n).map(move |q| (s.x0 + s.length() * q as f64 / n as f64, k)))
        .collect()
}

/// One station of a diagram. A point load or an interior support gives two
/// stations at the same `x` so the shear jump is drawn square.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Station {
    pub x: f64,
    /// Shear, lb.
    pub v: f64,
    /// Moment, ft·lb.
    pub m: f64,
}

/// Where a diagram is read: `x`, and whether just left of it.
pub type Spot = (f64, bool);

/// Stations along the beam: an even grid over each segment plus every
/// support and every load edge, so the extremes are exact.
pub fn spots<'a>(line: &Line, loads: impl Iterator<Item = &'a SpanLoads>) -> Vec<Spot> {
    let segs = line.segments();
    let n = if segs.len() <= 1 { 200 } else { 120 };
    let mut xs: Vec<f64> = segs.iter().flat_map(|s| (0..=n).map(|k| s.x0 + s.length() * k as f64 / n as f64)).collect();
    let mut jumps: Vec<f64> = line.supports.clone();
    for l in loads {
        xs.extend(l.breaks().into_iter().filter(|x| *x >= line.start && *x <= line.end));
        jumps.extend(l.points.iter().filter(|p| p.p != 0.0).map(|p| p.x));
    }
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let mut out = Vec::with_capacity(xs.len() + 8);
    for x in xs {
        let at_end = (x - line.end).abs() < 1e-9;
        let jump = jumps.iter().any(|j| (j - x).abs() < 1e-9);
        if jump && x > line.start + 1e-9 {
            out.push((x, true));
        }
        if !(jump && at_end) {
            out.push((x, false));
        }
    }
    out
}

/// A sum of solved cases, each times its factor.
pub type Combo<'a> = Vec<(&'a Solved, f64)>;

/// The shear and moment diagram of a combination, closed at the right end.
pub fn stations(line: &Line, combo: &Combo<'_>) -> Vec<Station> {
    let mut out: Vec<Station> = spots(line, combo.iter().filter(|(_, f)| *f != 0.0).map(|(s, _)| &s.loads))
        .into_iter()
        .map(|(x, left)| Station {
            x,
            v: combo.iter().map(|(s, f)| f * s.shear(x, left)).sum(),
            m: combo.iter().map(|(s, f)| f * s.moment(x)).sum(),
        })
        .collect();
    if let Some(last) = out.last().copied() {
        out.push(Station { x: last.x, v: 0.0, m: last.m });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uniform(a: f64, b: f64, w: f64) -> SpanLoads {
        SpanLoads { pieces: vec![Piece::uniform(a, b, w)], points: vec![] }
    }

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol * b.abs().max(1.0), "{a} vs {b}");
    }

    fn peak(line: &Line, s: &Solved) -> f64 {
        s.unit_deflection(line).into_iter().fold(0.0, f64::max)
    }

    #[test]
    fn a_uniform_load_gives_the_textbook_numbers() {
        let line = Line::simple(12.0);
        let s = uniform(0.0, 12.0, 100.0).solve(&line);
        assert_eq!(s.reactions, vec![600.0, 600.0]);
        let st = stations(&line, &vec![(&s, 1.0)]);
        close(st.iter().map(|p| p.m).fold(0.0, f64::max), 1800.0, 1e-9);
        close(st[0].v, 600.0, 1e-9);
        assert_eq!(st.last().unwrap().v, 0.0);
        // 5wL⁴/384 with w in lb/in and L in in, for EI = 1.
        close(peak(&line, &s), 5.0 * (100.0 / 12.0) * 144f64.powi(4) / 384.0, 1e-4);
    }

    #[test]
    fn a_point_load_off_center() {
        let line = Line::simple(10.0);
        let s = SpanLoads { pieces: vec![], points: vec![Point { x: 3.0, p: 1000.0 }] }.solve(&line);
        close(s.reactions[0], 700.0, 1e-12);
        close(s.moment(3.0), 2100.0, 1e-12);
        close(s.shear(3.0, true), 700.0, 1e-12);
        close(s.shear(3.0, false), -300.0, 1e-12);
        // P·a·(L² − a²)^1.5 / (9√3·L·EI), a = distance to the nearer support, in.
        let (a, l): (f64, f64) = (36.0, 120.0);
        close(peak(&line, &s), 1000.0 * a * (l * l - a * a).powf(1.5) / (9.0 * 3f64.sqrt() * l), 1e-3);
    }

    /// Two and three equal spans under full uniform load: the coefficients
    /// every beam table prints.
    #[test]
    fn equal_spans_match_the_beam_tables() {
        let two = Line { supports: vec![0.0, 10.0, 20.0], start: 0.0, end: 20.0 };
        let s = uniform(0.0, 20.0, 100.0).solve(&two);
        close(s.reactions[0], 0.375 * 1000.0, 1e-9);
        close(s.reactions[1], 1.25 * 1000.0, 1e-9);
        close(s.moment(10.0), -0.125 * 10_000.0, 1e-9);
        close(s.moment(3.75), 0.0703125 * 10_000.0, 1e-9);
        // Δmax = wL⁴/185EI.
        close(peak(&two, &s), (100.0 / 12.0) * 120f64.powi(4) / 184.6, 2e-3);
        let three = Line { supports: vec![0.0, 10.0, 20.0, 30.0], start: 0.0, end: 30.0 };
        let s = uniform(0.0, 30.0, 100.0).solve(&three);
        for (r, c) in s.reactions.iter().zip([0.4, 1.1, 1.1, 0.4]) {
            close(*r, c * 1000.0, 1e-9);
        }
        close(s.moment(10.0), -1000.0, 1e-9);
        close(s.moment(15.0), 250.0, 1e-9);
        // First span only: M over B = −0.0667 wL², over C = +0.0167 wL².
        let s = uniform(0.0, 10.0, 100.0).solve(&three);
        close(s.moment(10.0), -10_000.0 / 15.0, 1e-9);
        close(s.moment(20.0), 10_000.0 / 60.0, 1e-9);
        close(s.reactions[2], -100.0, 1e-9);
    }

    fn taper(a: f64, b: f64, w: f64, w1: f64) -> SpanLoads {
        SpanLoads { pieces: vec![Piece::tapered(a, b, w, w1)], points: vec![] }
    }

    /// A triangle from zero to w over a simple span: wL/6 and wL/3,
    /// M = wL²/(9√3) at L/√3, Δ = 0.00652 wL⁴/EI.
    #[test]
    fn a_triangle_gives_the_textbook_numbers() {
        let line = Line::simple(12.0);
        let s = taper(0.0, 12.0, 0.0, 300.0).solve(&line);
        close(s.reactions[0], 600.0, 1e-12);
        close(s.reactions[1], 1200.0, 1e-12);
        let x = 12.0 / 3f64.sqrt();
        close(s.moment(x), 300.0 * 144.0 / (9.0 * 3f64.sqrt()), 1e-12);
        close(s.shear(x, false), 0.0, 1e-9);
        // The stations find the peak between them.
        close(stations(&line, &vec![(&s, 1.0)]).iter().map(|p| p.m).fold(0.0, f64::max), s.moment(x), 1e-4);
        close(peak(&line, &s), 0.006522 * (300.0 / 12.0) * 144f64.powi(4), 1e-3);
        // Mirrored, it is the same beam from the other end.
        let m = taper(0.0, 12.0, 300.0, 0.0).solve(&line);
        close(m.moment(12.0 - x), s.moment(x), 1e-12);
    }

    /// Two spans with a triangle on the first: the closed form of the
    /// three-moment load term, 8wL³/60 toward the full end and 7wL³/60
    /// toward the empty one.
    #[test]
    fn a_triangle_on_one_of_two_spans() {
        let two = Line { supports: vec![0.0, 10.0, 20.0], start: 0.0, end: 20.0 };
        let toward = taper(0.0, 10.0, 0.0, 100.0).solve(&two);
        close(toward.moment(10.0), -(8.0 / 60.0) * 100.0 * 1000.0 / 40.0, 1e-12);
        let away = taper(0.0, 10.0, 100.0, 0.0).solve(&two);
        close(away.moment(10.0), -(7.0 / 60.0) * 100.0 * 1000.0 / 40.0, 1e-12);
    }

    /// Any taper is as good as many thin uniform strips, on spans and
    /// overhangs, cut anywhere.
    #[test]
    fn a_taper_equals_many_thin_strips() {
        let line = Line { supports: vec![0.0, 9.0, 22.0], start: -3.0, end: 26.0 };
        for (w, w1) in [(50.0, 400.0), (400.0, 0.0), (0.0, 250.0)] {
            let whole = Piece::tapered(-2.0, 25.0, w, w1);
            let n = 4000;
            let h = 27.0 / n as f64;
            let strips = (0..n).map(|k| {
                let a = -2.0 + k as f64 * h;
                Piece::uniform(a, a + h, whole.at(a + h / 2.0))
            }).collect();
            let a = SpanLoads { pieces: vec![whole], points: vec![] };
            let b = SpanLoads { pieces: strips, points: vec![] };
            for (a, b) in [(a.clone(), b.clone()), (a.for_shear(&line, 0.2, 0.9), b.for_shear(&line, 0.2, 0.9))] {
                close(a.total(), b.total(), 1e-5);
                let (a, b) = (a.solve(&line), b.solve(&line));
                for (x, y) in a.reactions.iter().zip(&b.reactions) {
                    close(*x, *y, 1e-4);
                }
                for x in [-1.0, 0.0, 4.0, 9.0, 15.5, 22.0, 24.0] {
                    assert!((a.moment(x) - b.moment(x)).abs() < 0.5, "{} vs {}", a.moment(x), b.moment(x));
                    assert!((a.shear(x, false) - b.shear(x, false)).abs() < 0.5);
                }
                close(a.moment(26.0), 0.0, 1e-6);
            }
        }
    }

    #[test]
    fn a_cut_taper_keeps_its_slope_and_its_resultant() {
        let p = Piece::tapered(2.0, 10.0, 80.0, 0.0);
        assert_eq!(p.clip(0.0, 6.0), Some(Piece::tapered(2.0, 6.0, 80.0, 40.0)));
        let (a, b) = (p.clip(0.0, 5.0).unwrap(), p.clip(5.0, 20.0).unwrap());
        close(a.total() + b.total(), p.total(), 1e-12);
        close(p.centroid().unwrap(), 2.0 + 8.0 / 3.0, 1e-12);
        assert_eq!(Piece::tapered(0.0, 1.0, 5.0, -5.0).centroid(), None);
    }

    #[test]
    fn unequal_spans_partial_loads_and_overhangs_stay_in_balance() {
        let line = Line { supports: vec![2.0, 14.0, 22.0, 37.0], start: -1.0, end: 41.0 };
        let l = SpanLoads {
            pieces: vec![Piece::uniform(-1.0, 41.0, 80.0), Piece::uniform(5.0, 17.0, 150.0)],
            points: vec![Point { x: -0.5, p: 400.0 }, Point { x: 9.0, p: 900.0 }, Point { x: 14.0, p: 700.0 }, Point { x: 40.0, p: 500.0 }],
        };
        let s = l.solve(&line);
        close(s.reactions.iter().sum(), l.total(), 1e-12);
        // The moment dies out at both free ends, and Δ is zero at every support
        // with one slope through it (what the three-moment equation promises).
        close(s.moment(41.0), 0.0, 1e-6);
        close(s.shear(41.0, false), 0.0, 1e-6);
        let grid = shape_grid(&line);
        let d = s.unit_deflection(&line);
        for w in 1..grid.len() - 1 {
            if (grid[w].0 - grid[w + 1].0).abs() < 1e-9 {
                assert!(d[w].abs() < 1e-3 && d[w + 1].abs() < 1e-3);
                let left = (d[w] - d[w - 1]) / (grid[w].0 - grid[w - 1].0);
                let right = (d[w + 2] - d[w + 1]) / (grid[w + 2].0 - grid[w + 1].0);
                let scale = d.iter().fold(0.0f64, |a, b| a.max(b.abs()));
                assert!((left - right).abs() < 0.02 * scale, "slope {left} vs {right} at {}", grid[w].0);
            }
        }
    }

    #[test]
    fn an_overhang_matches_the_formula() {
        // Uniform load on the overhang a only, span L: Δ at the tip =
        // w·a³(4L + 3a)/24EI, and the span bows up.
        let line = Line { supports: vec![0.0, 10.0], start: 0.0, end: 14.0 };
        let s = uniform(10.0, 14.0, 100.0).solve(&line);
        close(s.reactions[0], -80.0, 1e-9);
        close(s.reactions[1], 480.0, 1e-9);
        let d = s.unit_deflection(&line);
        let (w, a, l): (f64, f64, f64) = (100.0 / 12.0, 48.0, 120.0);
        close(*d.last().unwrap(), w * a.powi(3) * (4.0 * l + 3.0 * a) / 24.0, 1e-3);
        assert!(d.iter().fold(0.0f64, |m, x| m.min(*x)) < 0.0);
        // The mirror image is the same beam.
        let mirror = Line { supports: vec![4.0, 14.0], start: 0.0, end: 14.0 };
        let m = uniform(0.0, 4.0, 100.0).solve(&mirror).unit_deflection(&mirror);
        close(m[0], *d.last().unwrap(), 1e-9);
    }

    #[test]
    fn shear_loads_near_a_support() {
        let line = Line::simple(10.0);
        let loads = SpanLoads { pieces: vec![Piece::uniform(0.0, 10.0, 100.0)], points: vec![Point { x: 0.2, p: 500.0 }, Point { x: 0.75, p: 500.0 }, Point { x: 5.0, p: 500.0 }] };
        // Face 0.25 ft from the reaction, d = 1 ft.
        let near = loads.for_shear(&line, 0.25, 1.0);
        close(near.pieces.iter().map(|p| p.w * (p.x1 - p.x0)).sum(), 750.0, 1e-12);
        // Over the bearing: nothing. Half of d from the face: half. Mid-span: all.
        assert_eq!(near.points, vec![Point { x: 0.75, p: 250.0 }, Point { x: 5.0, p: 500.0 }]);
    }
}
