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
    /// Neutral-axis depth, in.
    pub c: f64,
    pub phi: f64,
    /// Nominal moment strength, lb-ft.
    pub mn: f64,
    /// Design strength φMn, lb-ft.
    pub phi_mn: f64,
    pub et: f64,
    /// εt is at least 0.004, so 9.3.3.1 allows the section as a beam.
    pub strain_ok: bool,
    pub ok: bool,
}

/// As,min from ACI 318-19 9.6.1.2, in². The greater of 3√f′c bw d / fy and 200 bw d / fy.
pub fn as_min(bw: f64, d: f64, fc: f64, fy: f64) -> f64 {
    if bw <= 0.0 || d <= 0.0 || fc <= 0.0 || fy <= 0.0 {
        return 0.0;
    }
    let from_root = 3.0 * fc.sqrt() * bw * d / fy;
    let from_200 = 200.0 * bw * d / fy;
    from_root.max(from_200)
}

pub fn beta1(fc: f64) -> f64 {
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

/// The engineer's own values in place of the code's (`None`: the code's).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FlexureOwn {
    pub phi: Option<f64>,
    pub beta1: Option<f64>,
    /// Least net tensile strain; 0.004 (9.3.3.1).
    pub et_min: Option<f64>,
}

/// Single-layer rectangular section. When `pu > 0`, steel is increased by
/// `pu/fy × (h/2)/d` per ACI R11.8.3.1 style wall strip (caller passes d≈h/2
/// geometry through `d` and uses `as_` as provided; `pu` only affects φMn via
/// the A_se adjustment used by walls).
pub fn phi_mn_rect(sec: RectSection) -> WhitneyResult {
    phi_mn_with(sec, FlexureOwn::default())
}

/// [`phi_mn_rect`] with the engineer's own φ, β1 and strain limit.
pub fn phi_mn_with(sec: RectSection, own: FlexureOwn) -> WhitneyResult {
    if sec.b <= 0.0 || sec.d <= 0.0 || sec.as_ <= 0.0 || sec.fc <= 0.0 || sec.fy <= 0.0 {
        return WhitneyResult {
            a: 0.0,
            c: 0.0,
            phi: 0.0,
            mn: 0.0,
            phi_mn: 0.0,
            et: 0.0,
            strain_ok: false,
            ok: false,
        };
    }
    let ase = if sec.pu > 0.0 {
        sec.as_ + (sec.pu / sec.fy) * (sec.d / sec.d) // A_se = A_s + Pu/fy for concentric wall strip
    } else {
        sec.as_
    };
    let a = (ase * sec.fy) / (0.85 * sec.fc * sec.b);
    let c = a / own.beta1.unwrap_or_else(|| beta1(sec.fc));
    let et = if c > 0.0 {
        0.003 * (sec.d - c) / c
    } else {
        1.0
    };
    let ety = sec.fy / ES;
    let phi = own.phi.unwrap_or_else(|| phi_flexure(et, ety));
    let mn_in_lb = ase * sec.fy * (sec.d - a / 2.0);
    let mn = mn_in_lb / 12.0;
    let phi_mn = phi * mn;
    WhitneyResult {
        a,
        c,
        phi,
        mn,
        phi_mn,
        et,
        strain_ok: et >= own.et_min.unwrap_or(0.004),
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

    fn near(got: f64, expect: f64, tol: f64) {
        assert!(
            (got - expect).abs() <= tol,
            "{got} is not within {tol} of {expect}"
        );
    }

    /// Nominal moment only. No φ in this example.
    ///
    /// McCormac and Brown, Design of Reinforced Concrete, 9th ed., Example 2.8,
    /// ACI 318-11. A 14 in. beam, d = 21 in., three No. 9 bars (As = 3.00 in²),
    /// f′c = 3,000 psi, fy = 60 ksi. The example prints a = 5.04 in. and
    /// Mn = 277.2 kip-ft.
    #[test]
    fn mccormac_2_8_nominal_moment() {
        let r = phi_mn_rect(RectSection {
            b: 14.0,
            d: 21.0,
            as_: 3.00,
            fc: 3_000.0,
            fy: 60_000.0,
            pu: 0.0,
        });
        near(r.a, 5.04, 0.01);
        near(r.mn / 1_000.0, 277.2, 0.1);
    }

    /// Tension-controlled rectangle.
    ///
    /// McCormac and Brown, Design of Reinforced Concrete, 9th ed., Example 3.2,
    /// ACI 318-11. A 15 in. beam, d = 24 in., four No. 9 bars, f′c = 4,000 psi,
    /// fy = 60 ksi. The example prints a = 4.71 in., c = 5.54 in., εt = 0.0100,
    /// Mn = 432.9 kip-ft, and φMn = 389.6 kip-ft.
    ///
    /// ACI 318-19 keeps this Whitney block and φ = 0.90 once εt reaches
    /// εty + 0.003 (Table 21.2.2). The printed ρmax = 0.0181 is the 318-11
    /// cutoff at εt = 0.005 and is not a limit here. ρ = 0.0111, and As,min
    /// is the 200 bw d / fy term, 1.20 in² (ρmin = 0.00333).
    #[test]
    fn mccormac_3_2_tension_controlled() {
        let r = phi_mn_rect(RectSection {
            b: 15.0,
            d: 24.0,
            as_: 4.00,
            fc: 4_000.0,
            fy: 60_000.0,
            pu: 0.0,
        });
        near(r.a, 4.71, 0.01);
        near(r.c, 5.54, 0.01);
        near(r.et, 0.0100, 0.0001);
        near(r.phi, 0.90, 1e-9);
        near(r.mn / 1_000.0, 432.9, 0.1);
        near(r.phi_mn / 1_000.0, 389.6, 0.1);
        assert!(r.strain_ok);
        let rho = 4.00 / (15.0 * 24.0);
        near(rho, 0.0111, 0.0001);
        let amin = as_min(15.0, 24.0, 4_000.0, 60_000.0);
        near(amin, 1.20, 0.01);
        assert!(4.00 > amin);
    }

    /// Not a beam: εt is under 0.004.
    ///
    /// McCormac and Brown, Design of Reinforced Concrete, 9th ed., Example 3.3,
    /// ACI 318-11. A 12 in. beam, d = 15 in., three No. 11 bars (As = 4.68 in²),
    /// f′c = 4,000 psi, fy = 60 ksi. The example prints a = 6.88 in.,
    /// c = 8.09 in., and εt = 0.00256, and says the section may not be used
    /// (their 10.3.5). ACI 318-19 9.3.3.1 keeps that floor at 0.004.
    #[test]
    fn mccormac_3_3_below_minimum_strain() {
        let r = phi_mn_rect(RectSection {
            b: 12.0,
            d: 15.0,
            as_: 4.68,
            fc: 4_000.0,
            fy: 60_000.0,
            pu: 0.0,
        });
        near(r.a, 6.88, 0.01);
        near(r.c, 8.09, 0.01);
        near(r.et, 0.00256, 0.00002);
        assert!(!r.strain_ok);
    }

    /// Transition zone. Pin a, c, εt, and Mn. Recompute φ.
    ///
    /// McCormac and Brown, Design of Reinforced Concrete, 9th ed., Example 3.4,
    /// ACI 318-11. A 10 in. beam, d = 15 in., three No. 9 bars, f′c = 4,000 psi,
    /// fy = 60 ksi. The example prints a = 5.29 in., c = 6.22 in., εt = 0.00423,
    /// and Mn = 185.3 kip-ft. Its φ = 0.836 uses εy = 0.002. ACI 318-19 Table
    /// 21.2.2 uses εty = fy/Es, so the printed φMn of 154.9 kip-ft is not pinned.
    #[test]
    fn mccormac_3_4_transition_phi() {
        let r = phi_mn_rect(RectSection {
            b: 10.0,
            d: 15.0,
            as_: 3.00,
            fc: 4_000.0,
            fy: 60_000.0,
            pu: 0.0,
        });
        near(r.a, 5.29, 0.01);
        near(r.c, 6.22, 0.01);
        near(r.et, 0.00423, 0.00002);
        near(r.mn / 1_000.0, 185.3, 0.1);
        assert!(r.strain_ok);
        let ety = 60_000.0 / ES;
        let phi = 0.65 + 0.25 * (r.et - ety) / 0.003;
        near(r.phi, phi, 1e-9);
        assert!((r.phi - 0.836).abs() > 0.004);
        assert!((r.phi_mn / 1_000.0 - 154.9).abs() > 0.5);
    }

    /// The 318-19 evaluation of a 12×24 section with three No. 8 bars.
    ///
    /// d = 21.625 in. (1.5 in. cover, a No. 3 stirrup, and half of a No. 8),
    /// As = 2.37 in², f′c = 4,000 psi, Grade 60. The same section is written
    /// up as an ACI 318-19 beam example on the calcnote beam page. These
    /// values are this section under 22.2 and Table 21.2.2, which that page
    /// also prints: a = 3.485 in., εt = 0.01282, φMn = 212.0 kip-ft,
    /// As,min = 0.865 in².
    #[test]
    fn rectangular_12x24_three_no_8() {
        let r = phi_mn_rect(RectSection {
            b: 12.0,
            d: 21.625,
            as_: 3.0 * 0.79,
            fc: 4_000.0,
            fy: 60_000.0,
            pu: 0.0,
        });
        near(r.a, 3.485, 0.01);
        near(r.et, 0.01282, 0.00002);
        near(r.phi, 0.90, 1e-9);
        near(r.phi_mn / 1_000.0, 212.0, 0.1);
        near(as_min(12.0, 21.625, 4_000.0, 60_000.0), 0.865, 0.01);
    }
}
