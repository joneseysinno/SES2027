//! Diaphragm statics on any number of wall lines, for partial-length loads
//! and point loads, with the load shared out to the wall lines either as a
//! flexible diaphragm (tributary: each bay a simple span, overhangs
//! cantilevered) or a rigid one (by wall-line rigidity, with torsion).
//!
//! The method is the beam analogy (SDPWS 2021 §4.2): the diaphragm is a deep
//! beam lying in plan, loaded along its length `x` and supported by the wall
//! lines. Once the wall-line reactions are known, the shear `V(x)` and moment
//! `M(x)` follow from equilibrium of the piece to the left of a cut, whatever
//! assumption produced the reactions. So both assumptions share one diagram:
//!
//! * `V(x) = Σ R_i (x_i ≤ x) − Σ loads left of x` (lb), unit shear `v = V / b`
//! * `M(x) = Σ R_i (x − x_i) − Σ load·(x − centroid)` (lb-ft), chord `T = M / W`

use serde::{Deserialize, Serialize};
use ses_check::CalcError;

/// A uniform line load `w` (plf, along the length) from `x0` to `x1` (ft).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub x0: f64,
    pub x1: f64,
    pub w: f64,
}

/// A concentrated load `p` (lb) at `x` (ft).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub p: f64,
}

/// A set of loads in one direction (+y), for one combination.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Loads {
    pub pieces: Vec<Piece>,
    pub points: Vec<Point>,
}

impl Loads {
    pub fn total(&self) -> f64 {
        self.pieces.iter().map(|p| p.w * (p.x1 - p.x0)).sum::<f64>()
            + self.points.iter().map(|p| p.p).sum::<f64>()
    }

    /// `Σ load · x` (lb-ft about x = 0).
    pub fn first_moment(&self) -> f64 {
        self.pieces
            .iter()
            .map(|p| p.w * (p.x1 - p.x0) * (p.x0 + p.x1) / 2.0)
            .sum::<f64>()
            + self.points.iter().map(|p| p.p * p.x).sum::<f64>()
    }

    /// Where the resultant acts (the centre of load), ft.
    pub fn centroid(&self) -> Option<f64> {
        let t = self.total();
        (t.abs() > 1e-9).then(|| self.first_moment() / t)
    }

    pub fn is_empty(&self) -> bool {
        self.total().abs() < 1e-9 && self.first_moment().abs() < 1e-9
    }

    pub fn scaled(&self, f: f64) -> Loads {
        Loads {
            pieces: self.pieces.iter().map(|p| Piece { w: p.w * f, ..*p }).collect(),
            points: self.points.iter().map(|p| Point { p: p.p * f, ..*p }).collect(),
        }
    }

    pub fn plus(&self, other: &Loads) -> Loads {
        let mut out = self.clone();
        out.pieces.extend(other.pieces.iter().copied());
        out.points.extend(other.points.iter().copied());
        out
    }

    /// Load left of the cut at `x` (points at exactly x count when `inclusive`).
    fn left_of(&self, x: f64, inclusive: bool) -> (f64, f64) {
        // Returns (force, force × lever arm to x).
        let mut f = 0.0;
        let mut m = 0.0;
        for p in &self.pieces {
            let a = p.x0.min(p.x1);
            let b = p.x0.max(p.x1).min(x);
            if b > a {
                let q = p.w * (b - a);
                f += q;
                m += q * (x - (a + b) / 2.0);
            }
        }
        for p in &self.points {
            if p.x < x - 1e-9 || (inclusive && (p.x - x).abs() <= 1e-9) {
                f += p.p;
                m += p.p * (x - p.x);
            }
        }
        (f, m)
    }
}

/// How the diaphragm shares its load among the wall lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Distribution {
    /// Tributary (simple spans between wall lines). Usual for wood panels.
    #[default]
    Flexible,
    /// By wall-line rigidity, with torsion about the centre of rigidity.
    Rigid,
    /// Both, and design for the larger of each force.
    Envelope,
}

impl Distribution {
    pub fn label(self) -> &'static str {
        match self {
            Self::Flexible => "Flexible (tributary)",
            Self::Rigid => "Rigid (by rigidity, with torsion)",
            Self::Envelope => "Envelope of flexible and rigid",
        }
    }
}

/// Reactions of a flexible diaphragm: each load goes to the two wall lines
/// either side of it (lever rule); a load on an end overhang goes to the end
/// bay's two lines as a cantilever (the far line can go negative).
/// `xs` must be sorted and distinct.
pub fn flexible_reactions(xs: &[f64], loads: &Loads) -> Vec<f64> {
    let n = xs.len();
    let mut r = vec![0.0; n];
    if n < 2 {
        return r;
    }
    let mut lever = |x: f64, p: f64| {
        // Bay index: the pair (k, k+1) containing x, end bays for overhangs.
        let k = match xs.iter().position(|&xi| xi > x) {
            None => n - 2,
            Some(0) => 0,
            Some(j) => (j - 1).min(n - 2),
        };
        let (a, b) = (xs[k], xs[k + 1]);
        r[k] += p * (b - x) / (b - a);
        r[k + 1] += p * (x - a) / (b - a);
    };
    for p in &loads.points {
        lever(p.x, p.p);
    }
    for piece in &loads.pieces {
        // Split at the wall lines so each sub-piece sits in one bay.
        let (a, b) = (piece.x0.min(piece.x1), piece.x0.max(piece.x1));
        let mut cuts = vec![a];
        cuts.extend(xs.iter().copied().filter(|&x| x > a && x < b));
        cuts.push(b);
        for w in cuts.windows(2) {
            let len = w[1] - w[0];
            if len > 0.0 {
                lever((w[0] + w[1]) / 2.0, piece.w * len);
            }
        }
    }
    r
}

/// The rigid-diaphragm quantities for one load set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigidShare {
    /// Centre of rigidity, ft.
    pub x_r: f64,
    /// Centre of load, ft.
    pub x_c: f64,
    /// Torsional stiffness about x_r from the wall lines in this direction, Σk·d².
    pub j: f64,
    /// Inherent torsion V·(x_c − x_r) plus any added (accidental) torsion, lb-ft.
    pub torsion_lbft: f64,
    pub reactions: Vec<f64>,
}

/// Reactions of a rigid diaphragm: direct shear `V·k_i/Σk` plus torsion
/// `T·k_i·d_i/J` with `d_i = x_i − x_r`, `J = Σ k_i d_i²`. Only the wall lines
/// in the load direction resist the torsion here (walls in the other
/// direction would add to J and lower the torsional share, so leaving them
/// out is conservative for these lines). `extra_torsion` adds accidental
/// torsion (signed, lb-ft). With two lines this gives the statically
/// determinate answer, the same as flexible, before accidental torsion.
pub fn rigid_reactions(
    xs: &[f64],
    k: &[f64],
    loads: &Loads,
    extra_torsion: f64,
) -> Result<RigidShare, CalcError> {
    let sum_k: f64 = k.iter().sum();
    if !(sum_k > 0.0) || k.iter().any(|v| !(v.is_finite() && *v >= 0.0)) {
        return Err(CalcError::Invalid(
            "Wall-line rigidities must be zero or more, and not all zero".into(),
        ));
    }
    let x_r = xs.iter().zip(k).map(|(x, k)| x * k).sum::<f64>() / sum_k;
    let v = loads.total();
    let x_c = loads.centroid().unwrap_or(x_r);
    let j: f64 = xs.iter().zip(k).map(|(x, k)| k * (x - x_r).powi(2)).sum();
    let t = v * (x_c - x_r) + extra_torsion;
    if j <= 1e-12 && t.abs() > 1e-9 {
        return Err(CalcError::Invalid(
            "A rigid diaphragm needs stiffness on at least two wall lines to resist torsion".into(),
        ));
    }
    let reactions = xs
        .iter()
        .zip(k)
        .map(|(x, k)| v * k / sum_k + if j > 1e-12 { t * k * (x - x_r) / j } else { 0.0 })
        .collect();
    Ok(RigidShare {
        x_r,
        x_c,
        j,
        torsion_lbft: t,
        reactions,
    })
}

/// One station of the shear and moment diagrams.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Station {
    pub x: f64,
    /// Beam shear just right of x, lb.
    pub v: f64,
    /// Moment at x, lb-ft (sagging positive between supports).
    pub m: f64,
}

/// Shear just right of `x` (or just left with `left_side`).
pub fn shear_at(xs: &[f64], r: &[f64], loads: &Loads, x: f64, left_side: bool) -> f64 {
    let mut up = 0.0;
    for (xi, ri) in xs.iter().zip(r) {
        if if left_side { *xi < x - 1e-9 } else { *xi <= x + 1e-9 } {
            up += ri;
        }
    }
    let (down, _) = loads.left_of(x, !left_side);
    up - down
}

pub fn moment_at(xs: &[f64], r: &[f64], loads: &Loads, x: f64) -> f64 {
    let mut m = 0.0;
    for (xi, ri) in xs.iter().zip(r) {
        if *xi < x {
            m += ri * (x - xi);
        }
    }
    let (_, ml) = loads.left_of(x, false);
    m - ml
}

/// The x values where the diagrams break: ends, wall lines, load ends, points
/// and any `extra` (opening edges).
pub fn breakpoints(length: f64, xs: &[f64], loads: &Loads, extra: &[f64]) -> Vec<f64> {
    let mut b = vec![0.0, length];
    b.extend(xs.iter().copied());
    for p in &loads.pieces {
        b.push(p.x0);
        b.push(p.x1);
    }
    b.extend(loads.points.iter().map(|p| p.x));
    b.extend(extra.iter().copied());
    b.retain(|x| x.is_finite() && *x >= -1e-9 && *x <= length + 1e-9);
    b.sort_by(|a, c| a.total_cmp(c));
    b.dedup_by(|a, c| (*a - *c).abs() < 1e-9);
    b
}

/// Shear and moment along the length: both sides of every breakpoint, the
/// zero-shear points (moment peaks) and `per_segment` points inside each
/// segment for drawing.
pub fn diagram(
    length: f64,
    xs: &[f64],
    r: &[f64],
    loads: &Loads,
    extra: &[f64],
    per_segment: usize,
) -> Vec<Station> {
    let b = breakpoints(length, xs, loads, extra);
    let mut out: Vec<Station> = Vec::new();
    let st = |x: f64, left: bool| Station {
        x,
        v: shear_at(xs, r, loads, x, left),
        m: moment_at(xs, r, loads, x),
    };
    for (i, &x) in b.iter().enumerate() {
        if i > 0 {
            out.push(st(x, true));
        }
        out.push(st(x, false));
        if let Some(&next) = b.get(i + 1) {
            let v0 = shear_at(xs, r, loads, x, false);
            let v1 = shear_at(xs, r, loads, next, true);
            let mut inner: Vec<f64> = (1..=per_segment)
                .map(|k| x + (next - x) * k as f64 / (per_segment + 1) as f64)
                .collect();
            if v0 * v1 < 0.0 {
                inner.push(x + (next - x) * v0 / (v0 - v1));
            }
            inner.sort_by(|a, c| a.total_cmp(c));
            out.extend(inner.into_iter().map(|xx| st(xx, false)));
        }
    }
    out
}

/// Sorted, distinct wall-line positions with each line's input index.
pub fn sorted_lines(xs: &[f64]) -> Result<Vec<(usize, f64)>, CalcError> {
    if xs.len() < 2 {
        return Err(CalcError::Invalid("At least two wall lines are required".into()));
    }
    let mut v: Vec<(usize, f64)> = xs.iter().copied().enumerate().collect();
    v.sort_by(|a, b| a.1.total_cmp(&b.1));
    for w in v.windows(2) {
        if !(w[1].1 > w[0].1 + 1e-9) {
            return Err(CalcError::Invalid(
                "Wall lines must have distinct positions along the length".into(),
            ));
        }
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uniform(l: f64, w: f64) -> Loads {
        Loads { pieces: vec![Piece { x0: 0.0, x1: l, w }], points: vec![] }
    }

    #[test]
    fn simple_span_reactions_and_diagram() {
        let xs = [0.0, 40.0];
        let loads = uniform(40.0, 100.0);
        let r = flexible_reactions(&xs, &loads);
        assert!((r[0] - 2000.0).abs() < 1e-9 && (r[1] - 2000.0).abs() < 1e-9);
        let d = diagram(40.0, &xs, &r, &loads, &[], 8);
        let vmax = d.iter().map(|s| s.v.abs()).fold(0.0, f64::max);
        let mmax = d.iter().map(|s| s.m.abs()).fold(0.0, f64::max);
        assert!((vmax - 2000.0).abs() < 1e-6);
        assert!((mmax - 100.0 * 1600.0 / 8.0).abs() < 1e-6, "{mmax}");
    }

    #[test]
    fn three_lines_tributary_and_zero_moment_at_middle_line() {
        let xs = [0.0, 30.0, 60.0];
        let loads = uniform(60.0, 100.0);
        let r = flexible_reactions(&xs, &loads);
        assert!((r[0] - 1500.0).abs() < 1e-9);
        assert!((r[1] - 3000.0).abs() < 1e-9);
        assert!((r[2] - 1500.0).abs() < 1e-9);
        assert!(moment_at(&xs, &r, &loads, 30.0).abs() < 1e-6);
    }

    #[test]
    fn overhang_point_load_lifts_the_far_line() {
        let xs = [0.0, 20.0];
        let loads = Loads { pieces: vec![], points: vec![Point { x: 30.0, p: 1000.0 }] };
        let r = flexible_reactions(&xs, &loads);
        assert!((r[1] - 1500.0).abs() < 1e-9);
        assert!((r[0] + 500.0).abs() < 1e-9);
        // Cantilever face: V = +1000 just right of the right support.
        assert!((shear_at(&xs, &r, &loads, 20.0, false) - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn rigid_two_lines_matches_statics() {
        let xs = [0.0, 40.0];
        let loads = Loads { pieces: vec![Piece { x0: 0.0, x1: 10.0, w: 200.0 }], points: vec![] };
        let flex = flexible_reactions(&xs, &loads);
        let rigid = rigid_reactions(&xs, &[3.0, 1.0], &loads, 0.0).unwrap();
        for (a, b) in flex.iter().zip(&rigid.reactions) {
            assert!((a - b).abs() < 1e-6, "{flex:?} {:?}", rigid.reactions);
        }
    }

    #[test]
    fn rigid_three_equal_lines_symmetric_load_shares_equally() {
        let xs = [0.0, 30.0, 60.0];
        let loads = uniform(60.0, 100.0);
        let rigid = rigid_reactions(&xs, &[1.0, 1.0, 1.0], &loads, 0.0).unwrap();
        for r in &rigid.reactions {
            assert!((r - 2000.0).abs() < 1e-6);
        }
        // Equilibrium in the diagram: shear back to zero past the last line.
        let v_end = shear_at(&xs, &rigid.reactions, &loads, 60.0, false);
        assert!(v_end.abs() < 1e-6);
        assert!(moment_at(&xs, &rigid.reactions, &loads, 60.0).abs() < 1e-6);
    }

    #[test]
    fn accidental_torsion_keeps_equilibrium() {
        let xs = [0.0, 30.0, 60.0];
        let loads = uniform(60.0, 100.0);
        let t = 0.05 * 60.0 * loads.total();
        let rigid = rigid_reactions(&xs, &[1.0, 2.0, 1.0], &loads, t).unwrap();
        let sum: f64 = rigid.reactions.iter().sum();
        assert!((sum - 6000.0).abs() < 1e-6);
        assert!(rigid.reactions[2] > rigid.reactions[0]);
    }
}
