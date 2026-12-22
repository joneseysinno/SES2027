//! Material hatches as short strokes inside a polygon.

use crate::style::Hatch;

/// Most strokes in one hatch, so a large region stays cheap to paint.
const MOST: f64 = 420.0;

pub fn inside(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let mut c = false;
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
        j = i;
    }
    c
}

/// A repeatable scatter in 0..1: the same picture always hatches the same.
fn scatter(i: i64, j: i64, k: i64) -> f64 {
    let mut h = (i.wrapping_mul(374_761_393) ^ j.wrapping_mul(668_265_263) ^ k.wrapping_mul(2_147_483_647)) as u64;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f64 / 65535.0
}

pub fn strokes(kind: Hatch, poly: &[[f64; 2]]) -> Vec<[[f64; 2]; 2]> {
    if kind == Hatch::None || poly.len() < 3 {
        return Vec::new();
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in poly {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
    if !(w > 14.0 && h > 14.0) {
        return Vec::new();
    }
    let base = if kind == Hatch::Concrete { 13.0 } else { 26.0 };
    let step = f64::max(base, (w * h / MOST).sqrt());
    let mut out = Vec::new();
    let mut keep = |a: [f64; 2], b: [f64; 2]| {
        if inside(a, poly) && inside(b, poly) {
            out.push([a, b]);
        }
    };
    for i in 0..=(w / step) as i64 {
        for j in 0..=(h / step) as i64 {
            let c = [
                lo[0] + (i as f64 + 0.15 + 0.7 * scatter(i, j, 1)) * step,
                lo[1] + (j as f64 + 0.15 + 0.7 * scatter(i, j, 2)) * step,
            ];
            match kind {
                Hatch::Concrete => {
                    let t = std::f64::consts::TAU * scatter(i, j, 3);
                    let r = if scatter(i, j, 4) > 0.75 { 2.4 } else { 0.7 };
                    keep([c[0] - r * t.cos(), c[1] - r * t.sin()], [c[0] + r * t.cos(), c[1] + r * t.sin()]);
                }
                Hatch::Earth => {
                    let flip = if (i + j) % 2 == 0 { 1.0 } else { -1.0 };
                    for k in 0..3 {
                        let x = c[0] + 4.0 * k as f64;
                        keep([x, c[1]], [x + flip * 5.0, c[1] - 5.0]);
                    }
                }
                Hatch::None => {}
            }
        }
    }
    out
}
