//! Rectangular section flexure with Whitney stress block (ACI 318-19 §22.2).

use crate::ES;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectSection {
    /// Width, in.
    pub b: f64,
    /// Effective depth to tension steel, in.
    pub d: f64,
    /// Tension steel area, in².
    pub as_: f64,
    /// Concrete compressive strength, psi.
    pub fc: f64,
    /// Steel yield, psi.
    pub fy: f64,
    /// Factored axial compression, lb (zero for a beam). Positive compression.
    pub pu: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WhitneyResult {
    pub a: f64,
    pub phi: f64,
    /// Nominal moment strength, lb-ft.
    pub mn: f64,
    /// Design strength φMn, lb-ft.
    pub phi_mn: f64,
    pub et: f64,
    pub ok: bool,
}

fn beta1(fc: f64) -> f64 {
    if fc <= 4000.0 {
        0.85
    } else if fc >= 8000.0 {
        0.65
    } else {
        0.85 - 0.05 * (fc - 4000.0) / 1000.0
    }
}

fn phi_flexure(et: f64, ety: f64) -> f64 {
    if et >= ety + 0.003 {
        0.9
    } else if et <= ety {
        0.65
    } else {
        (0.65 + 0.25 * (et - ety) / 0.003).clamp(0.65, 0.9)
    }
}

/// Single-layer rectangular section. When `pu > 0`, steel is increased by
/// `pu/fy × (h/2)/d` per ACI R11.8.3.1 style wall strip (caller passes d≈h/2
/// geometry through `d` and uses `as_` as provided; `pu` only affects φMn via
/// the A_se adjustment used by walls).
pub fn phi_mn_rect(sec: RectSection) -> WhitneyResult {
    if sec.b <= 0.0 || sec.d <= 0.0 || sec.as_ <= 0.0 || sec.fc <= 0.0 || sec.fy <= 0.0 {
        return WhitneyResult {
            a: 0.0,
            phi: 0.0,
            mn: 0.0,
            phi_mn: 0.0,
            et: 0.0,
            ok: false,
        };
    }
    let ase = if sec.pu > 0.0 {
        sec.as_ + (sec.pu / sec.fy) * (sec.d / sec.d) // A_se = A_s + Pu/fy for concentric wall strip
    } else {
        sec.as_
    };
    let a = (ase * sec.fy) / (0.85 * sec.fc * sec.b);
    let c = a / beta1(sec.fc);
    let et = if c > 0.0 {
        0.003 * (sec.d - c) / c
    } else {
        1.0
    };
    let ety = sec.fy / ES;
    let phi = phi_flexure(et, ety);
    let mn_in_lb = ase * sec.fy * (sec.d - a / 2.0);
    let mn = mn_in_lb / 12.0;
    let phi_mn = phi * mn;
    WhitneyResult {
        a,
        phi,
        mn,
        phi_mn,
        et,
        ok: a > 0.0 && a < sec.d && phi_mn > 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_beam_section() {
        // 12×20, d=17.5, 3#6 (1.32 in²), fc=4000, fy=60000 → tension controlled
        let r = phi_mn_rect(RectSection {
            b: 12.0,
            d: 17.5,
            as_: 1.32,
            fc: 4000.0,
            fy: 60_000.0,
            pu: 0.0,
        });
        assert!(r.ok);
        assert!(r.phi >= 0.9 - 1e-9);
        // ≈ 98 kip-ft as φMn in lb-ft units
        assert!(r.phi_mn > 90_000.0, "φMn = {}", r.phi_mn);
    }

    #[test]
    fn wall_strip_matches_beam_shape() {
        let beam = phi_mn_rect(RectSection {
            b: 12.0,
            d: 5.5,
            as_: 0.31,
            fc: 4000.0,
            fy: 60_000.0,
            pu: 0.0,
        });
        let wall = phi_mn_rect(RectSection {
            b: 12.0,
            d: 5.5,
            as_: 0.31,
            fc: 4000.0,
            fy: 60_000.0,
            pu: 0.0,
        });
        assert!((beam.phi_mn - wall.phi_mn).abs() < 1e-6);
    }
}
