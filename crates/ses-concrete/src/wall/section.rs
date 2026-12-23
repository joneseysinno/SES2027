//! Strain compatibility for a wall section (ACI 318-19 22.2 and 22.4).
//!
//! Concrete uses the Whitney block. The neutral axis is where φPn = Pu. A bar inside the block contributes
//! `(fs − 0.85 f'c) As`, so uniform compression recovers Po = 0.85 f'c (Ag − Ast) + Σ fy As.

use crate::ES;

use super::own::Factors;

/// Crushing strain of the concrete (22.2.2.1).
pub(super) const ECU: f64 = 0.003;
/// φ for a compression-controlled section with ties (Table 21.2.2).
pub const PHI_COMPRESSION: f64 = 0.65;

/// A rectangular concrete piece, x along the wall from the left end, inches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConcreteSlice {
    pub x0: f64,
    pub x1: f64,
    pub t: f64,
}

/// Vertical reinforcement concentrated at one station along the wall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarAt {
    pub x: f64,
    pub area: f64,
    pub fy: f64,
}

/// Nominal strength with compression on one face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DirectionStrength {
    pub c: f64,
    pub a: f64,
    /// Nominal axial at that neutral axis: φ·pn = Pu.
    pub pn: f64,
    pub mn_lb_in: f64,
    pub phi: f64,
    pub phi_mn_lb_in: f64,
    /// Neutral axis where the nominal axial Pn equals Pu: the c of
    /// 18.10.6.2 ("factored axial force and nominal moment strength").
    pub c_nominal: f64,
    /// Extreme-steel tension strain, positive in tension.
    pub eps_t: f64,
    /// A neutral axis was found for this axial force.
    pub equilibrated: bool,
}

/// Both directions, plus the axial limits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionStrength {
    pub ag: f64,
    pub ig: f64,
    pub xg: f64,
    pub ast: f64,
    pub po: f64,
    pub phi_pn_max: f64,
    pub phi_pn_tension: f64,
    /// Compression at x = 0.
    pub from_start: DirectionStrength,
    /// Compression at x = ℓw.
    pub from_end: DirectionStrength,
}

/// Gross area, centroid from the left end, and moment of inertia.
pub fn gross(slices: &[ConcreteSlice]) -> (f64, f64, f64) {
    let mut ag = 0.0;
    let mut moment = 0.0;
    for s in slices {
        let w = (s.x1 - s.x0).max(0.0);
        let a = s.t.max(0.0) * w;
        ag += a;
        moment += a * 0.5 * (s.x0 + s.x1);
    }
    if ag <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let xg = moment / ag;
    let mut ig = 0.0;
    for s in slices {
        let w = (s.x1 - s.x0).max(0.0);
        let a = s.t.max(0.0) * w;
        let xc = 0.5 * (s.x0 + s.x1);
        ig += s.t.max(0.0) * w.powi(3) / 12.0 + a * (xc - xg).powi(2);
    }
    (ag, xg, ig)
}

pub fn beta1(fc: f64) -> f64 {
    (0.85 - 0.05 * (fc - 4000.0) / 1000.0).clamp(0.65, 0.85)
}

/// φ for ties, from the extreme tension strain (Table 21.2.2).
fn phi_flexure(eps_t: f64, fy: f64, f: &Factors) -> f64 {
    let ety = fy / ES;
    if eps_t >= ety + 0.003 {
        f.phi_t
    } else if eps_t <= ety {
        f.phi_c
    } else {
        f.phi_c + (f.phi_t - f.phi_c) * (eps_t - ety) / 0.003
    }
}

struct Point {
    pn: f64,
    mn: f64,
    eps_t: f64,
    fy_t: f64,
}

fn forces(c: f64, fc: f64, xg: f64, slices: &[ConcreteSlice], bars: &[BarAt], f: &Factors) -> Point {
    let a = f.beta1(fc) * c;
    let mut pn = 0.0;
    let mut mn = 0.0;
    for s in slices {
        let x0 = s.x0.max(0.0);
        let x1 = s.x1.min(a);
        if x1 <= x0 {
            continue;
        }
        let w = x1 - x0;
        let force = f.block * fc * s.t.max(0.0) * w;
        let xc = 0.5 * (x0 + x1);
        pn += force;
        mn += force * (xg - xc);
    }
    let mut min_strain = f64::MAX;
    let mut fy_t = bars.first().map(|b| b.fy).unwrap_or(60_000.0);
    for bar in bars {
        if bar.area <= 0.0 {
            continue;
        }
        let eps = if c > 1e-8 {
            f.ecu * (c - bar.x) / c
        } else {
            -f.ecu
        };
        let fs = (ES * eps).clamp(-bar.fy, bar.fy);
        let in_block = bar.x <= a + 1e-9;
        let force = if in_block {
            (fs - f.block * fc) * bar.area
        } else {
            fs * bar.area
        };
        pn += force;
        mn += force * (xg - bar.x);
        if eps < min_strain {
            min_strain = eps;
            fy_t = bar.fy;
        }
    }
    let eps_t = if min_strain.is_finite() {
        -min_strain
    } else {
        -f.ecu
    };
    Point {
        pn,
        mn,
        eps_t,
        fy_t,
    }
}

fn direction(
    lw: f64,
    fc: f64,
    slices: &[ConcreteSlice],
    bars: &[BarAt],
    pu: f64,
    f: &Factors,
) -> DirectionStrength {
    let (ag, xg, _) = gross(slices);
    let ast: f64 = bars.iter().map(|b| b.area).sum();
    let po = f.block * fc * (ag - ast) + bars.iter().map(|b| b.fy * b.area).sum::<f64>();
    let c_hi = (lw / f.beta1(fc)).max(lw) * 4.0;
    let p_lo = forces(1e-3, fc, xg, slices, bars, f);
    let p_hi = forces(c_hi, fc, xg, slices, bars, f);
    // Pure compression is Po, which the large-c Whitney point approaches.
    // The section is found where φPn = Pu (the point of the φPn–φMn
    // interaction diagram at the factored axial force), not where Pn = Pu.
    let phi_pn = |p: &Point| phi_flexure(p.eps_t, p.fy_t, f) * p.pn;
    let hi_cap = phi_pn(&p_hi).max(f.phi_c * po).min(f.phi_c * f.cap * po);
    let lo_cap = phi_pn(&p_lo).min(-f.phi_t * bars.iter().map(|b| b.fy * b.area).sum::<f64>());
    if pu > hi_cap + 1.0 || pu < lo_cap - 1.0 {
        return empty();
    }

    let mut lo = 1e-3;
    let mut hi = c_hi;
    for _ in 0..64 {
        let mid = 0.5 * (lo + hi);
        if phi_pn(&forces(mid, fc, xg, slices, bars, f)) < pu {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let mut c = 0.5 * (lo + hi);
    let mut best = forces(c, fc, xg, slices, bars, f);
    let scale = pu.abs().max(po.abs()).max(1.0);
    if (phi_pn(&best) - pu).abs() > scale * 0.002 + 50.0 {
        let steps = 600;
        let mut best_err = (phi_pn(&best) - pu).abs();
        for i in 0..=steps {
            let cc = 1e-3 + (c_hi - 1e-3) * (i as f64) / steps as f64;
            let p = forces(cc, fc, xg, slices, bars, f);
            let err = (phi_pn(&p) - pu).abs();
            if err < best_err - 1.0 || ((err - best_err).abs() <= 1.0 && p.mn > best.mn) {
                best_err = err;
                c = cc;
                best = p;
            }
        }
    }
    if (phi_pn(&best) - pu).abs() > scale * 0.02 + 2_000.0 {
        return empty();
    }
    let phi = phi_flexure(best.eps_t, best.fy_t, f);
    let mn = best.mn.abs();
    // 18.10.6.2 asks for c at Pn = Pu, a separate point.
    let c_nominal = {
        let (mut lo, mut hi) = (1e-3, c_hi);
        for _ in 0..64 {
            let mid = 0.5 * (lo + hi);
            if forces(mid, fc, xg, slices, bars, f).pn < pu {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    };
    DirectionStrength {
        c,
        c_nominal,
        a: f.beta1(fc) * c,
        pn: best.pn,
        mn_lb_in: mn,
        phi,
        phi_mn_lb_in: phi * mn,
        eps_t: best.eps_t,
        equilibrated: true,
    }
}

fn empty() -> DirectionStrength {
    DirectionStrength {
        c: 0.0,
        c_nominal: 0.0,
        a: 0.0,
        pn: 0.0,
        mn_lb_in: 0.0,
        phi: 0.0,
        phi_mn_lb_in: 0.0,
        eps_t: 0.0,
        equilibrated: false,
    }
}

fn mirror_slices(slices: &[ConcreteSlice], lw: f64) -> Vec<ConcreteSlice> {
    slices
        .iter()
        .map(|s| ConcreteSlice {
            x0: lw - s.x1,
            x1: lw - s.x0,
            t: s.t,
        })
        .collect()
}

fn mirror_bars(bars: &[BarAt], lw: f64) -> Vec<BarAt> {
    bars.iter()
        .map(|b| BarAt {
            x: lw - b.x,
            area: b.area,
            fy: b.fy,
        })
        .collect()
}

/// Strength at `pu` (lb, compression positive), compression tried on each end.
/// One bar at neutral-axis depth `c` (compression from x = 0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarState {
    pub x: f64,
    pub area: f64,
    /// Compression positive.
    pub strain: f64,
    /// psi, compression positive, capped at ±fy.
    pub stress: f64,
    /// lb, compression positive (the displaced concrete is not taken off).
    pub force: f64,
}

/// Strain, stress and force in each bar with the neutral axis at `c`, for
/// drawing the strain-compatibility picture of a flexure step.
pub fn bar_states(c: f64, bars: &[BarAt], f: &Factors) -> Vec<BarState> {
    bars.iter()
        .filter(|b| b.area > 0.0)
        .map(|b| {
            let strain = if c > 1e-8 { f.ecu * (c - b.x) / c } else { -f.ecu };
            let stress = (ES * strain).clamp(-b.fy, b.fy);
            BarState { x: b.x, area: b.area, strain, stress, force: stress * b.area }
        })
        .collect()
}

/// The design interaction diagram with compression from x = 0:
/// `(φMn, φPn)` points, lb-in and lb, from pure tension to φPn,max.
pub fn interaction(fc: f64, slices: &[ConcreteSlice], bars: &[BarAt], f: &Factors) -> Vec<(f64, f64)> {
    let (ag, xg, _) = gross(slices);
    let lw = slices.iter().map(|s| s.x1).fold(0.0, f64::max);
    let ast: f64 = bars.iter().map(|b| b.area).sum();
    let steel: f64 = bars.iter().map(|b| b.fy * b.area).sum();
    let po = f.block * fc * (ag - ast) + steel;
    let cap = f.phi_c * f.cap * po;
    let mut out = vec![(0.0, -f.phi_t * steel)];
    let n = 60;
    for k in 1..=n {
        // Dense near small c, where the curve turns.
        let c = lw * 1.5 * (k as f64 / n as f64).powi(2);
        let p = forces(c, fc, xg, slices, bars, f);
        let phi = phi_flexure(p.eps_t, p.fy_t, f);
        let pn = (phi * p.pn).min(cap);
        out.push(((phi * p.mn).max(0.0), pn));
        if phi * p.pn >= cap {
            break;
        }
    }
    out.push((0.0, cap));
    out
}

pub fn section_at(
    lw: f64,
    fc: f64,
    slices: &[ConcreteSlice],
    bars: &[BarAt],
    pu: f64,
    f: &Factors,
) -> SectionStrength {
    let (ag, xg, ig) = gross(slices);
    let ast: f64 = bars.iter().map(|b| b.area).sum();
    let steel: f64 = bars.iter().map(|b| b.fy * b.area).sum();
    let po = f.block * fc * (ag - ast) + steel;
    SectionStrength {
        ag,
        ig,
        xg,
        ast,
        po,
        // Table 22.4.2.1 gives Pn,max = 0.80 Po; φ for a compression-controlled
        // tied section is 0.65 (Table 21.2.2).
        phi_pn_max: f.phi_c * f.cap * po,
        phi_pn_tension: f.phi_t * steel,
        from_start: direction(lw, fc, slices, bars, pu, f),
        from_end: direction(
            lw,
            fc,
            &mirror_slices(slices, lw),
            &mirror_bars(bars, lw),
            pu,
            f,
        ),
    }
}
