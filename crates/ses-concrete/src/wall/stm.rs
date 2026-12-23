//! Strut-and-tie model of the concrete over an opening (ACI 318-19
//! Chapter 23), classified as a coupling beam by 18.10.7.
//!
//! The lintel carries a shear V with antisymmetric end moments (double
//! curvature). One diagonal strut runs from the top of one jamb to the
//! bottom of the other, between a top and a bottom chord tie. When that
//! strut would be flatter than 25° to the chords (23.2.7), the span is cut
//! into panels and C-hooks act as vertical ties at the panel points.
//! Shear reverses in an earthquake, so the mirror truss is the same and the
//! top and bottom chords are the same bars.

use crate::rebar::Bar;

use super::checks::development_length;
use super::demand_ratio;
use super::own::Factors;

/// φ for struts, ties and nodes (Table 21.2.1).
pub const PHI_STM: f64 = 0.75;
/// Least angle between a strut and a tie at a node (23.2.7), degrees.
pub const MIN_ANGLE_DEG: f64 = 25.0;
/// 23.11: struts and nodes in SDC D-F use 0.8 of fce; ties develop 1.25 fy.
pub const SEISMIC_FCE: f64 = 0.8;
pub const SEISMIC_TIE: f64 = 1.25;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LintelStmInput {
    /// Clear span (opening width), in.
    pub ln: f64,
    /// Depth of concrete over the opening, in.
    pub h: f64,
    /// Wall (core) thickness, in.
    pub t: f64,
    pub fc: f64,
    pub fy: f64,
    pub fyt: f64,
    pub lambda: f64,
    /// Clear cover to the C-hook, in.
    pub cover: f64,
    /// Chord bars, top and the same bottom.
    pub chord_count: u32,
    pub chord_bar: Bar,
    /// C-hooks (vertical ties). Spacing zero: none.
    pub hook_bar: Bar,
    pub hook_spacing: f64,
    /// Distributed web ratios through the lintel (horizontal, vertical).
    pub rho_h: f64,
    pub rho_v: f64,
    pub vu: f64,
    /// SDC D-F: apply 23.11.
    pub seismic: bool,
    pub factors: Factors,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LintelStm {
    pub ln: f64,
    pub h: f64,
    /// Chord centroid from the top or bottom face, in.
    pub d_prime: f64,
    /// Lever arm between chords, in.
    pub z: f64,
    pub panels: u32,
    /// Panel length, in.
    pub a: f64,
    /// Strut angle to the chords, degrees.
    pub theta_deg: f64,
    pub angle_ok: bool,
    pub strut_force: f64,
    /// Width of the strut where it meets the node, in.
    pub strut_width: f64,
    pub beta_s: f64,
    pub beta_n: f64,
    pub fce: f64,
    pub phi_fns: f64,
    pub strut_ratio: f64,
    pub chord_force: f64,
    pub chord_area: f64,
    pub phi_fnt: f64,
    pub chord_ratio: f64,
    /// Force in each vertical tie, lb. Zero with one panel.
    pub hook_force: f64,
    /// C-hook area inside one panel, in².
    pub hook_area: f64,
    pub hook_ratio: f64,
    /// 23.5.1: ρ ≥ 0.0025 each way, so βs = 0.75 is allowed.
    pub distributed_ok: bool,
    /// Straight extension of the chord past the jamb, in (ℓd at 1.25 fy in SDC D-F).
    pub anchorage: f64,
    /// 18.10.7: clear span / depth.
    pub span_over_depth: f64,
    /// 4 λ √f′c Acw, lb.
    pub v_diagonal: f64,
    /// 18.10.7.2: ℓn/h < 2 and Vu > 4 λ √f′c Acw.
    pub diagonal_required: bool,
    pub ratio: f64,
}

pub fn lintel_stm(i: LintelStmInput) -> LintelStm {
    let f = &i.factors;
    let db = i.chord_bar.dia();
    let hook_db = if i.hook_spacing > 0.0 {
        i.hook_bar.dia()
    } else {
        0.0
    };
    let d_prime = i.cover.max(0.0) + hook_db + db / 2.0;
    let z = (i.h - 2.0 * d_prime).max(0.0);
    let ln = i.ln.max(0.0);
    let vu = i.vu.abs();
    let min_tan = f.angle.to_radians().tan();

    // Fewest panels that keep each strut at least 25° from the chords.
    let mut panels = 1u32;
    if z > 1e-9 && ln > 1e-9 {
        while (z / (ln / panels as f64)) < min_tan - 1e-12 && panels < 50 {
            panels += 1;
        }
    }
    let a = if panels > 0 { ln / panels as f64 } else { ln };
    let theta = if a > 1e-9 {
        (z / a).atan()
    } else {
        std::f64::consts::FRAC_PI_2
    };
    let theta_deg = theta.to_degrees();
    // With vertical ties the strut also meets a vertical tie: 90° − θ ≥ 25°.
    let angle_ok = z > 1e-9
        && theta_deg >= f.angle - 1e-9
        && (panels == 1 || 90.0 - theta_deg >= f.angle - 1e-9);

    let sin = theta.sin().max(1e-9);
    let strut_force = vu / sin;
    let distributed_ok = i.rho_h >= 0.0025 - 1e-9 && i.rho_v >= 0.0025 - 1e-9;
    let beta_s: f64 = f.beta_s.unwrap_or(if distributed_ok { 0.75 } else { 0.4 });
    // End nodes anchor one chord: C-C-T.
    let beta_n = f.beta_n;
    let seismic = if i.seismic { f.fce_e } else { 1.0 };
    let fce = 0.85 * beta_s.min(beta_n) * i.fc.max(0.0) * seismic;
    // Node faces: the chord band (2 d′) and an equal bearing length at the jamb.
    let wt = 2.0 * d_prime;
    let lb = wt;
    let strut_width = wt * theta.cos() + lb * theta.sin();
    let phi_fns = f.phi_s * fce * strut_width * i.t.max(0.0);
    let strut_ratio = demand_ratio(strut_force, phi_fns);

    let chord_force = if z > 1e-9 {
        vu * (ln + a) / (2.0 * z)
    } else {
        f64::INFINITY
    };
    let chord_area = i.chord_count as f64 * i.chord_bar.area();
    let phi_fnt = f.phi_s * chord_area * i.fy.max(0.0);
    let chord_ratio = demand_ratio(chord_force, phi_fnt);

    let (hook_force, hook_area, hook_ratio) = if panels > 1 {
        let n = if i.hook_spacing > 0.0 {
            (a / i.hook_spacing).floor().max(1.0)
        } else {
            0.0
        };
        let area = n * i.hook_bar.area();
        let cap = f.phi_s * area * i.fyt.max(0.0);
        (vu, area, demand_ratio(vu, cap))
    } else {
        (0.0, 0.0, 0.0)
    };

    let tie_fy = i.fy * if i.seismic { f.fy_e } else { 1.0 };
    let anchorage = f
        .anchor
        .unwrap_or_else(|| development_length(tie_fy, i.lambda, i.fc, i.chord_bar, 6.0, i.cover + hook_db));

    let span_over_depth = if i.h > 1e-9 { ln / i.h } else { f64::INFINITY };
    let v_diagonal = f.v_diag * i.lambda * i.fc.max(0.0).sqrt() * i.h.max(0.0) * i.t.max(0.0);
    let diagonal_required = i.seismic && span_over_depth < 2.0 && vu > v_diagonal + 1e-6;

    let ratio = [
        strut_ratio,
        chord_ratio,
        hook_ratio,
        if angle_ok { 0.0 } else { 2.0 },
    ]
    .into_iter()
    .fold(0.0_f64, f64::max);

    LintelStm {
        ln,
        h: i.h,
        d_prime,
        z,
        panels,
        a,
        theta_deg,
        angle_ok,
        strut_force,
        strut_width,
        beta_s,
        beta_n,
        fce,
        phi_fns,
        strut_ratio,
        chord_force: super::finite(chord_force),
        chord_area,
        phi_fnt,
        chord_ratio,
        hook_force,
        hook_area,
        hook_ratio,
        distributed_ok,
        anchorage: super::finite(anchorage),
        span_over_depth: super::finite(span_over_depth),
        v_diagonal,
        diagonal_required,
        ratio,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> LintelStmInput {
        LintelStmInput {
            ln: 36.0,
            h: 24.0,
            t: 6.0,
            fc: 2500.0,
            fy: 60_000.0,
            fyt: 60_000.0,
            lambda: 1.0,
            cover: 1.5,
            chord_count: 2,
            chord_bar: Bar::N5,
            hook_bar: Bar::N4,
            hook_spacing: 8.0,
            rho_h: 0.003,
            rho_v: 0.003,
            vu: 10_000.0,
            seismic: true,
            factors: Factors::default(),
        }
    }

    #[test]
    fn one_strut_when_it_is_steep_enough() {
        let s = lintel_stm(base());
        let d = 1.5 + 0.5 + 0.625 / 2.0;
        assert!((s.d_prime - d).abs() < 1e-12);
        assert!((s.z - (24.0 - 2.0 * d)).abs() < 1e-12);
        assert_eq!(s.panels, 1);
        assert!(s.angle_ok);
        // One panel: T = V ln / z.
        assert!((s.chord_force - 10_000.0 * 36.0 / s.z).abs() < 1e-6);
        let theta = (s.z / 36.0).atan();
        assert!((s.strut_force - 10_000.0 / theta.sin()).abs() < 1e-6);
        assert_eq!(s.hook_ratio, 0.0);
        // βs 0.75 governs βn 0.80; 0.8 for 23.11.
        assert!((s.fce - 0.85 * 0.75 * 2500.0 * 0.8).abs() < 1e-9);
    }

    #[test]
    fn a_long_lintel_gets_panels_and_c_hooks_carry_v() {
        let mut i = base();
        i.ln = 72.0;
        i.h = 18.0;
        let s = lintel_stm(i);
        assert!(s.panels >= 2, "{}", s.panels);
        assert!(s.theta_deg >= 25.0 - 1e-9);
        assert_eq!(s.hook_force, 10_000.0);
        let n = (s.a / 8.0).floor();
        assert!((s.hook_area - n * Bar::N4.area()).abs() < 1e-12);
        i.hook_spacing = 0.0;
        assert!(lintel_stm(i).hook_ratio > 1.0);
    }

    #[test]
    fn short_deep_lintel_with_high_shear_needs_diagonals() {
        let mut i = base();
        i.ln = 30.0;
        i.h = 24.0;
        i.vu = 4.0 * 50.0 * 24.0 * 6.0 + 1.0;
        assert!(lintel_stm(i).diagonal_required);
        i.vu = 20_000.0;
        assert!(!lintel_stm(i).diagonal_required);
    }

    #[test]
    fn light_web_steel_drops_beta_s() {
        let mut i = base();
        i.rho_v = 0.001;
        let s = lintel_stm(i);
        assert!(!s.distributed_ok);
        assert_eq!(s.beta_s, 0.4);
    }
}
