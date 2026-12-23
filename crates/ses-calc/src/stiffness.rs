//! A straight beam solved by the direct stiffness method: the electronic
//! audit's second look at a beam sheet (ADR 0148).
//!
//! [`crate::continuous`] solves the same beam by statics and the
//! three-moment equation and integrates M/EI for the deflection. This
//! module shares nothing with it but the description of the loads: it cuts
//! the beam into short elements, assembles their stiffness and solves for
//! the displacement of every node, so a slip in either shows as a
//! difference. No sheet takes a number from here.

use crate::continuous::{Line, Piece, Point};

/// What the stiffness solution gives, for the numbers a sheet prints.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Solved {
    /// Up positive, lb, at each support, left to right.
    pub reactions: Vec<f64>,
    /// The largest sagging and the largest hogging moment, ft·lb, both
    /// positive.
    pub sagging: f64,
    pub hogging: f64,
    /// The most any point goes down, and up, in.
    pub down: f64,
    pub up: f64,
}

/// Elements in the length of the beam, before the cuts at the loads.
const ELEMENTS: usize = 160;

/// Solves `line` under `pieces` and `points` (ft, plf, lb, down positive).
/// `ei` is in lb·in²; `kga` (lb) adds shear deflection. `None` when the
/// beam has fewer than two supports or no stiffness.
pub fn solve(line: &Line, pieces: &[Piece], points: &[Point], ei: f64, kga: Option<f64>) -> Option<Solved> {
    if line.supports.len() < 2 || ei.is_nan() || ei <= 0.0 {
        return None;
    }
    // Nodes at every support, load end and point load, and evenly between.
    let l = line.length();
    let mut x: Vec<f64> = (0..=ELEMENTS).map(|k| line.start + l * k as f64 / ELEMENTS as f64).collect();
    x.extend(line.supports.iter().copied());
    x.extend(points.iter().map(|p| p.x));
    x.extend(pieces.iter().flat_map(|p| [p.x0, p.x1]));
    x.retain(|v| *v >= line.start - 1e-9 && *v <= line.end + 1e-9);
    x.sort_by(f64::total_cmp);
    x.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let node = |at: f64| (0..x.len()).min_by(|a, b| (x[*a] - at).abs().total_cmp(&(x[*b] - at).abs())).unwrap_or(0);

    // Two unknowns a node: down (in) and slope. Half bandwidth 3.
    let n = 2 * x.len();
    let mut k = vec![[0.0f64; 7]; n];
    let mut f = vec![0.0f64; n];
    let element = |e: usize| -> ([[f64; 4]; 4], [f64; 4]) {
        let h = (x[e + 1] - x[e]) * 12.0;
        let phi = kga.filter(|g| *g > 0.0).map_or(0.0, |g| 12.0 * ei / (g * h * h));
        let c = ei / (h * h * h * (1.0 + phi));
        let (a, b, near, far) = (12.0 * c, 6.0 * h * c, (4.0 + phi) * h * h * c, (2.0 - phi) * h * h * c);
        let stiff = [[a, b, -a, b], [b, near, -b, far], [-a, -b, a, -b], [b, far, -b, near]];
        // The line load over the element, lb/in at its ends.
        let (mut w0, mut w1) = (0.0, 0.0);
        let mid = (x[e] + x[e + 1]) / 2.0;
        for p in pieces.iter().filter(|p| mid > p.x0 && mid < p.x1) {
            w0 += p.at(x[e]) / 12.0;
            w1 += p.at(x[e + 1]) / 12.0;
        }
        let load = [
            h * (7.0 * w0 + 3.0 * w1) / 20.0,
            h * h * (3.0 * w0 + 2.0 * w1) / 60.0,
            h * (3.0 * w0 + 7.0 * w1) / 20.0,
            -h * h * (2.0 * w0 + 3.0 * w1) / 60.0,
        ];
        (stiff, load)
    };
    for e in 0..x.len() - 1 {
        let (stiff, load) = element(e);
        for r in 0..4 {
            f[2 * e + r] += load[r];
            for c in 0..4 {
                k[2 * e + r][3 + c - r] += stiff[r][c];
            }
        }
    }
    for p in points {
        f[2 * node(p.x)] += p.p;
    }
    let (whole, loads) = (k.clone(), f.clone());

    // Held nodes do not move: their rows say so.
    let held: Vec<usize> = line.supports.iter().map(|s| 2 * node(*s)).collect();
    for &h in &held {
        for (r, row) in k.iter_mut().enumerate().take((h + 4).min(n)).skip(h.saturating_sub(3)) {
            row[3 + h - r] = 0.0;
        }
        k[h] = [0.0; 7];
        k[h][3] = 1.0;
        f[h] = 0.0;
    }
    for p in 0..n {
        for r in p + 1..(p + 4).min(n) {
            let m = k[r][3 + p - r] / k[p][3];
            if m == 0.0 {
                continue;
            }
            for c in p..(p + 4).min(n) {
                k[r][3 + c - r] -= m * k[p][3 + c - p];
            }
            f[r] -= m * f[p];
        }
    }
    let mut u = vec![0.0f64; n];
    for r in (0..n).rev() {
        let rest: f64 = (r + 1..(r + 4).min(n)).map(|c| k[r][3 + c - r] * u[c]).sum();
        u[r] = (f[r] - rest) / k[r][3];
    }

    // What holds each support still is its reaction.
    let force = |r: usize| (r.saturating_sub(3)..(r + 4).min(n)).map(|c| whole[r][3 + c - r] * u[c]).sum::<f64>();
    let reactions = held.iter().map(|&h| loads[h] - force(h)).collect();
    let mut out = Solved { reactions, ..Default::default() };
    for e in 0..x.len() - 1 {
        let (stiff, load) = element(e);
        for (r, sign) in [(1, 1.0), (3, -1.0)] {
            let end: f64 = (0..4).map(|c| stiff[r][c] * u[2 * e + c]).sum::<f64>() - load[r];
            // The end moments of the element to a sagging moment, lb·in to ft·lb.
            let m = sign * end / 12.0;
            out.sagging = out.sagging.max(m);
            out.hogging = out.hogging.max(-m);
        }
    }
    for q in u.iter().step_by(2) {
        out.down = out.down.max(*q);
        out.up = out.up.max(-q);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs().max(1e-9)
    }

    #[test]
    fn a_simple_span_gives_the_table_formulas() {
        let (l, w, ei) = (12.0, 300.0, 5.0e8);
        let s = solve(&Line::simple(l), &[Piece::uniform(0.0, l, w)], &[], ei, None).unwrap();
        assert!(near(s.sagging, w * l * l / 8.0, 1e-5), "{}", s.sagging);
        assert!(s.hogging < 1.0);
        assert!(s.reactions.iter().all(|r| near(*r, w * l / 2.0, 1e-5)), "{:?}", s.reactions);
        assert!(near(s.down, 5.0 * (w / 12.0) * (l * 12.0).powi(4) / (384.0 * ei), 1e-4), "{}", s.down);
        let p = solve(&Line::simple(l), &[], &[Point { x: 4.0, p: 900.0 }], ei, None).unwrap();
        assert!(near(p.sagging, 900.0 * 4.0 * 8.0 / 12.0, 1e-5) && near(p.reactions[0], 600.0, 1e-5));
    }

    /// Shear deflection of a uniform load on a simple span: wL²/(8κGA).
    #[test]
    fn shear_deflection_adds_the_moment_over_kga() {
        let (l, w, ei, kga) = (10.0, 500.0, 6.0e8, 2.0e6);
        let at = |g| solve(&Line::simple(l), &[Piece::uniform(0.0, l, w)], &[], ei, g).unwrap().down;
        assert!(near(at(Some(kga)) - at(None), w / 12.0 * (l * 12.0).powi(2) / (8.0 * kga), 1e-3));
    }

    /// Two equal spans, a tapered load and an overhang, against the other
    /// solver.
    #[test]
    fn agrees_with_the_three_moment_solution() {
        use crate::continuous::SpanLoads;
        let line = Line { start: 0.0, end: 27.0, supports: vec![0.0, 13.0, 23.0] };
        let loads = SpanLoads {
            pieces: vec![Piece::uniform(0.0, 27.0, 220.0), Piece::tapered(3.0, 11.0, 400.0, 50.0)],
            points: vec![Point { x: 5.0, p: 1500.0 }, Point { x: 26.0, p: 300.0 }],
        };
        let a = loads.solve(&line);
        let b = solve(&line, &loads.pieces, &loads.points, 7.0e8, None).unwrap();
        for (x, y) in a.reactions.iter().zip(&b.reactions) {
            assert!(near(*y, *x, 1e-4), "{:?} {:?}", a.reactions, b.reactions);
        }
        assert!(near(b.hogging, -a.moment(13.0), 1e-4), "{} {}", b.hogging, a.moment(13.0));
    }
}
