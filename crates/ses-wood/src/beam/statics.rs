//! Statics of one simple span: reactions, shear, moment and deflection
//! under partial uniform loads and point loads.
//!
//! Lengths in ft, line loads in plf, point loads in lb, moments in ft·lb.
//! Loads act down. Shear and moment use the usual beam sign convention
//! (sagging moment positive). Each load case is solved on its own and
//! combinations are sums, because a linear elastic beam superposes.

use serde::{Deserialize, Serialize};

/// A uniform line load `w` (plf) from `x0` to `x1` (ft).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub x0: f64,
    pub x1: f64,
    pub w: f64,
}

/// A point load `p` (lb) at `x` (ft).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub p: f64,
}

/// Everything one load case puts on the span.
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
        self.pieces.iter().map(|p| p.w * (p.x1 - p.x0)).sum::<f64>()
            + self.points.iter().map(|p| p.p).sum::<f64>()
    }

    /// The same loads with every load closer than `a` to either support
    /// removed (NDS 3.4.3.1(a): loads within d of the support face may be
    /// neglected for shear).
    pub fn without_ends(&self, span: f64, a: f64) -> SpanLoads {
        let (lo, hi) = (a, span - a);
        if hi <= lo {
            return SpanLoads::default();
        }
        SpanLoads {
            pieces: self
                .pieces
                .iter()
                .filter_map(|p| {
                    let (x0, x1) = (p.x0.max(lo), p.x1.min(hi));
                    (x1 > x0).then_some(Piece { x0, x1, w: p.w })
                })
                .collect(),
            points: self
                .points
                .iter()
                .filter(|p| p.x >= lo && p.x <= hi)
                .copied()
                .collect(),
        }
    }

    /// Left and right reactions, lb.
    pub fn reactions(&self, span: f64) -> (f64, f64) {
        let total = self.total();
        // Moment about the left support.
        let m: f64 = self
            .pieces
            .iter()
            .map(|p| p.w * (p.x1 - p.x0) * (p.x0 + p.x1) / 2.0)
            .sum::<f64>()
            + self.points.iter().map(|p| p.p * p.x).sum::<f64>();
        let right = if span > 0.0 { m / span } else { 0.0 };
        (total - right, right)
    }

    /// Shear just right of `x` (`left_of` takes the value just left of a
    /// point load at `x`).
    pub fn shear(&self, span: f64, x: f64, left_of: bool) -> f64 {
        let (rl, _) = self.reactions(span);
        let mut v = rl;
        for p in &self.pieces {
            let len = (x.min(p.x1) - p.x0).max(0.0);
            v -= p.w * len;
        }
        for p in &self.points {
            if p.x < x || (!left_of && p.x <= x) {
                v -= p.p;
            }
        }
        v
    }

    /// Moment at `x`, ft·lb.
    pub fn moment(&self, span: f64, x: f64) -> f64 {
        let (rl, _) = self.reactions(span);
        let mut m = rl * x;
        for p in &self.pieces {
            let end = x.min(p.x1);
            let len = (end - p.x0).max(0.0);
            if len > 0.0 {
                m -= p.w * len * (x - (p.x0 + end) / 2.0);
            }
        }
        for p in &self.points {
            if p.x < x {
                m -= p.p * (x - p.x);
            }
        }
        m
    }

    /// Where the shear can jump or the moment can peak.
    fn breaks(&self) -> Vec<f64> {
        let mut out: Vec<f64> = self.points.iter().map(|p| p.x).collect();
        for p in &self.pieces {
            out.push(p.x0);
            out.push(p.x1);
        }
        out
    }
}

/// One station of a diagram. A point load gives two stations at the same
/// `x` so the shear jump is drawn square.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Station {
    pub x: f64,
    /// Shear, lb.
    pub v: f64,
    /// Moment, ft·lb.
    pub m: f64,
}

/// A combination of cases: `(loads, factor)` pairs.
pub type Combo<'a> = Vec<(&'a SpanLoads, f64)>;

/// Stations along the span for a combination: an even grid plus every
/// load edge, so the extremes are exact.
pub fn stations(span: f64, combo: &Combo<'_>) -> Vec<Station> {
    let n = 200;
    let mut xs: Vec<f64> = (0..=n).map(|k| span * k as f64 / n as f64).collect();
    for (loads, _) in combo {
        xs.extend(loads.breaks().into_iter().filter(|x| *x >= 0.0 && *x <= span));
    }
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let point_at = |x: f64| {
        combo
            .iter()
            .any(|(l, f)| *f != 0.0 && l.points.iter().any(|p| (p.x - x).abs() < 1e-9 && p.p != 0.0))
    };
    let mut out = Vec::with_capacity(xs.len() + 8);
    for x in xs {
        let m: f64 = combo.iter().map(|(l, f)| f * l.moment(span, x)).sum();
        if point_at(x) {
            let v: f64 = combo.iter().map(|(l, f)| f * l.shear(span, x, true)).sum();
            out.push(Station { x, v, m });
        }
        let v: f64 = combo.iter().map(|(l, f)| f * l.shear(span, x, false)).sum();
        out.push(Station { x, v, m });
    }
    // Close the shear diagram at the right support.
    if let Some(last) = out.last().copied() {
        out.push(Station { x: last.x, v: 0.0, m: last.m });
    }
    out
}

/// Largest |moment| and where.
pub fn max_moment(st: &[Station]) -> (f64, f64) {
    st.iter().fold((0.0, 0.0), |acc, s| if s.m.abs() > acc.0 { (s.m.abs(), s.x) } else { acc })
}

/// Largest |shear|.
pub fn max_shear(st: &[Station]) -> f64 {
    st.iter().map(|s| s.v.abs()).fold(0.0, f64::max)
}

/// Deflected shape of one case for EI = 1 lb·in², as `(x ft, Δ in)`
/// pairs, positive down. Divide by the real EI to get inches.
///
/// Δ'' = −M/EI with Δ(0) = Δ(L) = 0, integrated twice on a fine grid
/// (trapezoid rule; M is piecewise quadratic, so 600 steps is well inside
/// a tenth of a percent).
pub fn unit_deflection(span: f64, loads: &SpanLoads) -> Vec<(f64, f64)> {
    let n = 600;
    let h = span / n as f64;
    let xs: Vec<f64> = (0..=n).map(|k| k as f64 * h).collect();
    let m: Vec<f64> = xs.iter().map(|x| loads.moment(span, *x)).collect();
    // First and second integrals of M.
    let mut i1 = vec![0.0; n + 1];
    let mut i2 = vec![0.0; n + 1];
    for k in 1..=n {
        i1[k] = i1[k - 1] + h * (m[k - 1] + m[k]) / 2.0;
        i2[k] = i2[k - 1] + h * (i1[k - 1] + i1[k]) / 2.0;
    }
    let end = i2[n];
    // ft·lb·ft² = lb·ft³; × 1728 in³/ft³ gives lb·in³, over EI (lb·in²) = in.
    xs.iter()
        .enumerate()
        .map(|(k, x)| {
            let y = i2[k] - x / span * end;
            (*x, -y * 1728.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uniform(span: f64, w: f64) -> SpanLoads {
        SpanLoads { pieces: vec![Piece { x0: 0.0, x1: span, w }], points: vec![] }
    }

    #[test]
    fn a_uniform_load_gives_the_textbook_numbers() {
        let l = 12.0;
        let loads = uniform(l, 100.0);
        assert_eq!(loads.reactions(l), (600.0, 600.0));
        let st = stations(l, &vec![(&loads, 1.0)]);
        let (m, x) = max_moment(&st);
        assert!((m - 100.0 * 144.0 / 8.0).abs() < 1e-6);
        assert!((x - 6.0).abs() < 1e-9);
        assert!((max_shear(&st) - 600.0).abs() < 1e-9);
        // 5wL⁴/384 with w in lb/in and L in in, for EI = 1.
        let d = unit_deflection(l, &loads);
        let peak = d.iter().map(|p| p.1).fold(0.0, f64::max);
        let exact = 5.0 * (100.0 / 12.0) * (l * 12.0).powi(4) / 384.0;
        assert!((peak / exact - 1.0).abs() < 1e-4, "{peak} vs {exact}");
    }

    #[test]
    fn a_point_load_off_center() {
        let l = 10.0;
        let loads = SpanLoads { pieces: vec![], points: vec![Point { x: 3.0, p: 1000.0 }] };
        let (rl, rr) = loads.reactions(l);
        assert!((rl - 700.0).abs() < 1e-9 && (rr - 300.0).abs() < 1e-9);
        assert!((loads.moment(l, 3.0) - 2100.0).abs() < 1e-9);
        assert!((loads.shear(l, 3.0, true) - 700.0).abs() < 1e-9);
        assert!((loads.shear(l, 3.0, false) + 300.0).abs() < 1e-9);
        // P·a·(L² − a²)^1.5 / (9√3·L·EI), a = distance to the nearer support, in.
        let a: f64 = 36.0;
        let li: f64 = 120.0;
        let exact = 1000.0 * a * (li * li - a * a).powf(1.5) / (9.0 * 3f64.sqrt() * li);
        let peak = unit_deflection(l, &loads).iter().map(|p| p.1).fold(0.0, f64::max);
        assert!((peak / exact - 1.0).abs() < 1e-3, "{peak} vs {exact}");
    }

    #[test]
    fn loads_near_the_supports_drop_out_for_shear() {
        let l = 10.0;
        let loads = SpanLoads {
            pieces: vec![Piece { x0: 0.0, x1: 10.0, w: 100.0 }],
            points: vec![Point { x: 0.5, p: 500.0 }],
        };
        let near = loads.without_ends(l, 1.0);
        assert_eq!(near.points.len(), 0);
        assert!((near.total() - 800.0).abs() < 1e-9);
    }
}
