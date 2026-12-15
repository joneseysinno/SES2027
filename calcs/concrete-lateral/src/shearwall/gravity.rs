//! Concentrated gravity loads on the wall: how each is factored, where it
//! goes (the wall section, the piers, the lintels), and the local checks
//! under it (bearing, 22.8; effective length, 11.2.3.1; simplified axial,
//! 11.5.3.1).

use ses_concrete::wall::{
    Bearing, LintelForce, PierForce, RectOpening, WallAxial, bearing, effective_length,
    simplified_axial,
};

use super::{LoadKind, PointLoadInput, SpecialWallInput};
use ses_codes::combos::SnowFactors;

/// A point load factored for one use. `max` and `min` go with a lateral
/// case (most and least compression); `alone` is the gravity combination.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Factored {
    pub max_lb: f64,
    pub min_lb: f64,
}

/// ASCE 7 strength combinations of the wall's edition (snow factors from
/// the code library: ASCE 7-22 snow is strength level, so 0.3S with W where
/// 7-16 had 0.5S, 0.15S with E where it had 0.2S). The 0.5 on L (2.3.1
/// exception, L₀ ≤ 100 psf, not a garage or assembly) is used with W and E.
/// Ev is not added.
pub fn with_lateral(p: &PointLoadInput, kind: LoadKind, sn: &SnowFactors) -> Factored {
    let (d, l) = (p.dead_kips * 1000.0, p.live_kips * 1000.0);
    let (lr, s) = (p.roof_live_kips * 1000.0, p.snow_kips * 1000.0);
    let max = match kind {
        // 1.2D + 1.0E + 0.5L + 0.15S (7-22)
        LoadKind::Seismic => 1.2 * d + 0.5 * l + sn.seismic * s,
        // 1.2D + 1.0W + 0.5L + 0.5Lr or 0.3S (7-22)
        LoadKind::Wind => 1.2 * d + 0.5 * l + (0.5 * lr).max(sn.with_wind * s),
        // 1.2D + 1.6L + 0.5Lr or 0.3S (7-22) + 1.6H
        LoadKind::Earth => 1.2 * d + 1.6 * l + (0.5 * lr).max(sn.with_live * s),
    };
    Factored {
        max_lb: max,
        // 0.9D + 1.0E (or 1.0W, 1.6H)
        min_lb: 0.9 * d,
    }
}

fn f(x: f64) -> String {
    let mut n = format!("{x:.2}");
    if n.ends_with('0') {
        n.pop();
    }
    n
}

pub fn label_with(kind: LoadKind, sn: &SnowFactors) -> String {
    match kind {
        LoadKind::Seismic => format!("1.2D + 0.5L + {}S with E; 0.9D with E ({} 2.3.6)", f(sn.seismic), sn.edition),
        LoadKind::Wind => format!("1.2D + 0.5L + (0.5Lr or {}S) with W; 0.9D with W ({} 2.3.1)", f(sn.with_wind), sn.edition),
        LoadKind::Earth => format!("1.2D + 1.6L + (0.5Lr or {}S) with 1.6H; 0.9D with 1.6H ({} 2.3.1)", f(sn.with_live), sn.edition),
    }
}

/// Gravity alone: the largest of 1.4D, 1.2D + 1.6L + (0.5Lr or 0.3S) and
/// 1.2D + (1.6Lr or 1.0S) + 0.5L (ASCE 7-22 factors; the edition's from the
/// code library; 0.5L by the 2.3.1 exception, as with W and E). Returns the
/// force, lb, and which one.
pub fn alone(p: &PointLoadInput, sn: &SnowFactors) -> (f64, String) {
    let (d, l) = (p.dead_kips * 1000.0, p.live_kips * 1000.0);
    let (lr, s) = (p.roof_live_kips * 1000.0, p.snow_kips * 1000.0);
    let options = [
        (1.4 * d, "1.4D".to_string()),
        (1.2 * d + 1.6 * l + 0.5 * lr, "1.2D + 1.6L + 0.5Lr".to_string()),
        (1.2 * d + 1.6 * l + sn.with_live * s, format!("1.2D + 1.6L + {}S", f(sn.with_live))),
        (1.2 * d + 1.6 * lr + 0.5 * l, "1.2D + 1.6Lr + 0.5L".to_string()),
        (1.2 * d + sn.primary * s + 0.5 * l, format!("1.2D + {}S + 0.5L", f(sn.primary))),
    ];
    options
        .into_iter()
        .fold((f64::MIN, String::new()), |a, b| if b.0 > a.0 + 1e-9 { b } else { a })
}

fn overlaps(a: &PierForce, b: &PierForce) -> bool {
    a.y0 < b.y1 - 1e-6 && b.y0 < a.y1 - 1e-6
}

/// The share of a load at `x` (in) that reaches pier `i`. The piers beside
/// it in the same band split it by the lever rule when it sits over an
/// opening; a pier under the load takes all of it.
fn share(piers: &[PierForce], i: usize, x: f64) -> f64 {
    let me = &piers[i];
    let band: Vec<&PierForce> = piers.iter().filter(|p| overlaps(p, me)).collect();
    if let Some(under) = band.iter().find(|p| x >= p.x0 - 1e-6 && x <= p.x1 + 1e-6) {
        return if std::ptr::eq(*under, me) { 1.0 } else { 0.0 };
    }
    let left = band
        .iter()
        .filter(|p| p.x1 <= x)
        .max_by(|a, b| a.x1.total_cmp(&b.x1));
    let right = band
        .iter()
        .filter(|p| p.x0 >= x)
        .min_by(|a, b| a.x0.total_cmp(&b.x0));
    match (left, right) {
        (Some(l), Some(r)) => {
            let span = (r.x0 - l.x1).max(1e-9);
            if std::ptr::eq(*l, me) {
                (r.x0 - x) / span
            } else if std::ptr::eq(*r, me) {
                (x - l.x1) / span
            } else {
                0.0
            }
        }
        (Some(only), None) | (None, Some(only)) if std::ptr::eq(*only, me) => 1.0,
        _ => 0.0,
    }
}

/// Gravity on each pier, lb, compression positive: the point loads at
/// `loads` (x in, force lb) and the entered axial `pu_lb` shared by pier
/// length across the band.
pub fn on_piers(piers: &[PierForce], loads: &[(f64, f64)], pu_lb: f64) -> Vec<f64> {
    (0..piers.len())
        .map(|i| {
            let me = &piers[i];
            let band_len: f64 = piers
                .iter()
                .filter(|p| overlaps(p, me))
                .map(|p| (p.x1 - p.x0).max(0.0))
                .sum();
            let own = if band_len > 0.0 {
                pu_lb * (me.x1 - me.x0).max(0.0) / band_len
            } else {
                0.0
            };
            own + loads.iter().map(|(x, p)| p * share(piers, i, *x)).sum::<f64>()
        })
        .collect()
}

/// Gravity on a lintel from the loads over its opening, when no other
/// opening sits between it and the top of the wall at that point: the
/// larger end reaction, lb, and the simple-span moment, lb-in.
pub fn on_lintel(l: &LintelForce, rects: &[RectOpening], loads: &[(f64, f64)]) -> (f64, f64) {
    let (x0, x1) = (l.x0, l.x0 + l.width);
    let mut v = 0.0_f64;
    let mut m = 0.0;
    for (x, p) in loads {
        if *x <= x0 + 1e-6 || *x >= x1 - 1e-6 {
            continue;
        }
        let above = rects
            .iter()
            .any(|r| *x > r.x && *x < r.x + r.width && r.sill >= l.head + l.depth - 1e-6);
        if above {
            continue;
        }
        let (a, b) = (x - x0, x1 - x);
        v += p * a.max(b) / l.width.max(1e-9);
        m += p * a * b / l.width.max(1e-9);
    }
    (v, m)
}

/// In-plane moment of the point loads about the middle of the wall, lb-in.
/// Taken as a magnitude: it adds to the lateral moment in one direction.
pub fn moment_about_middle(loads: &[(f64, f64)], lw: f64) -> f64 {
    loads.iter().map(|(x, p)| p * (x - lw / 2.0)).sum::<f64>().abs()
}

/// Local checks under one point load.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalCheck {
    pub name: String,
    pub x_in: f64,
    /// Gravity combination that governs, and its force, lb.
    pub combo: String,
    pub pu_lb: f64,
    /// The share of the entered axial Pu inside the effective length, lb.
    pub pu_wall_lb: f64,
    pub be_in: f64,
    pub spacing_in: Option<f64>,
    pub lc_in: f64,
    pub k: f64,
    pub axial: WallAxial,
    pub depth_in: f64,
    pub bearing: Bearing,
    pub near_opening: bool,
}

pub fn local_checks(input: &SpecialWallInput, rects: &[RectOpening]) -> Vec<LocalCheck> {
    let sn = super::snow(input);
    let lw = input.lw_ft * 12.0;
    let tw = input.tw_in;
    let lc = if input.hu_ft > 0.0 {
        input.hu_ft * 12.0
    } else {
        input.hw_ft * 12.0
    };
    let k = input.wall_ends.k();
    let xs: Vec<f64> = input.point_loads.iter().map(|p| p.x_ft * 12.0).collect();
    input
        .point_loads
        .iter()
        .enumerate()
        .map(|(n, p)| {
            let x = xs[n];
            let spacing = xs
                .iter()
                .enumerate()
                .filter(|(m, _)| *m != n)
                .map(|(_, o)| (o - x).abs())
                .filter(|d| *d > 1e-6)
                .fold(None, |a: Option<f64>, d| Some(a.map_or(d, |a| a.min(d))));
            let len = p.bearing_in.max(0.0);
            let be = effective_length(len, tw, spacing, x, lw - x);
            let (pu, combo) = alone(p, &sn);
            let pu_wall = input.pu_kips.unwrap_or(0.0).max(0.0) * 1000.0 * be / lw.max(1e-9);
            let axial = simplified_axial(input.fc_psi, be, tw, k, lc, pu + pu_wall);
            let depth = p.bearing_depth_in.filter(|d| *d > 0.0).unwrap_or(tw).min(tw);
            let edge_l = (x - len / 2.0).max(0.0);
            let edge_r = (lw - x - len / 2.0).max(0.0);
            let bearing = bearing(input.fc_psi, len, depth, tw, edge_l, edge_r, pu);
            let near_opening = rects
                .iter()
                .any(|r| r.x < x + be / 2.0 && r.x + r.width > x - be / 2.0);
            LocalCheck {
                name: if p.name.trim().is_empty() {
                    format!("Point load {}", n + 1)
                } else {
                    p.name.trim().to_string()
                },
                x_in: x,
                combo,
                pu_lb: pu,
                pu_wall_lb: pu_wall,
                be_in: be,
                spacing_in: spacing,
                lc_in: lc,
                k,
                axial,
                depth_in: depth,
                bearing,
                near_opening,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pier(x0: f64, x1: f64, y0: f64, y1: f64) -> PierForce {
        PierForce {
            x0,
            x1,
            y0,
            y1,
            v: 0.0,
            m: 0.0,
            axial: 0.0,
            shear_stress: 0.0,
            sigma_max: 0.0,
            sigma_min: 0.0,
            wall_pier: false,
        }
    }

    #[test]
    fn a_load_over_an_opening_splits_by_the_lever_rule() {
        // Piers 0-48 and 96-144, opening 48-96; load at 60 in.
        let piers = [pier(0.0, 48.0, 0.0, 84.0), pier(96.0, 144.0, 0.0, 84.0)];
        let g = on_piers(&piers, &[(60.0, 1000.0)], 0.0);
        assert!((g[0] - 750.0).abs() < 1e-9, "{g:?}");
        assert!((g[1] - 250.0).abs() < 1e-9, "{g:?}");
    }

    #[test]
    fn a_load_over_a_pier_stays_there_and_pu_shares_by_length() {
        let piers = [pier(0.0, 48.0, 0.0, 84.0), pier(96.0, 120.0, 0.0, 84.0)];
        let g = on_piers(&piers, &[(100.0, 1000.0)], 7200.0);
        assert!((g[0] - 4800.0).abs() < 1e-9, "{g:?}");
        assert!((g[1] - 3400.0).abs() < 1e-9, "{g:?}");
    }

    #[test]
    fn gravity_alone_takes_the_largest() {
        let p = PointLoadInput {
            name: String::new(),
            x_ft: 0.0,
            bearing_in: 3.5,
            bearing_depth_in: None,
            dead_kips: 2.0,
            live_kips: 3.0,
            roof_live_kips: 0.0,
            snow_kips: 1.0,
        };
        let sn = ses_codes::combos::snow_factors("asce-7-22").unwrap();
        let (f, which) = alone(&p, &sn);
        // 1.2·2 + 1.6·3 + 0.3·1 = 7.5 kip (ASCE 7-22: snow is strength level)
        assert!((f - 7500.0).abs() < 1e-9);
        assert_eq!(which, "1.2D + 1.6L + 0.3S");
        let s = with_lateral(&p, LoadKind::Seismic, &sn);
        // 1.2·2 + 0.5·3 + 0.15·1 = 4.05 kip
        assert!((s.max_lb - 4050.0).abs() < 1e-9);
        let old = ses_codes::combos::snow_factors("asce-7-16").unwrap();
        assert!((alone(&p, &old).0 - 7700.0).abs() < 1e-9);
        assert!((s.min_lb - 1800.0).abs() < 1e-9);
    }
}
