//! One-way and punching shear (ACI 318-19 §22.5).

/// φVc for a rectangular section without shear reinforcement, lb.
///
/// Folds λs into 2λ√f′c. That is not Table 22.5.5.1. Foundations still call
/// this. A beam uses [`one_way_shear`], which keeps λs on equation (c) only.
/// When `shallow_foundation` is true, λ_s = 1.0 per 13.2.6.2.
pub fn phi_vc_one_way(bw: f64, d: f64, fc: f64, shallow_foundation: bool) -> f64 {
    if bw <= 0.0 || d <= 0.0 || fc <= 0.0 {
        return 0.0;
    }
    let lambda = 1.0;
    let lambda_s = if shallow_foundation {
        1.0
    } else {
        (2.0 / (1.0 + d / 10.0)).sqrt().min(1.0)
    };
    let vc = 2.0 * lambda * lambda_s * fc.sqrt() * bw * d;
    0.75 * vc
}

/// φVc for two-way punching on a square critical section, lb.
/// Simplified: boc = 4*(c + d), Vc = 4λ√f'c boc d.
pub fn phi_vc_punching(column_side: f64, d: f64, fc: f64) -> f64 {
    if column_side <= 0.0 || d <= 0.0 || fc <= 0.0 {
        return 0.0;
    }
    let boc = 4.0 * (column_side + d);
    let vc = 4.0 * fc.sqrt() * boc * d;
    0.75 * vc
}

/// Size effect factor, ACI 318-19 Eq. 22.5.5.1.3. 1.0 when d is 10 in. or less.
pub fn lambda_s(d: f64) -> f64 {
    if !(d.is_finite() && d > 0.0) {
        return 0.0;
    }
    (2.0 / (1.0 + d / 10.0)).sqrt().min(1.0)
}

/// One-way shear on a rectangular beam. Forces in pounds, lengths in inches.
///
/// Table 22.5.5.1: equation (a), 2λ√f′c bw d, when Av is at least Av,min.
/// Equation (c), with λs and ρw, when it is not. Equation (b) is permitted
/// in place of (a); the published beam examples print (a), and so does this.
/// Nu is zero. Vc is not taken above 5λ√f′c bw d (22.5.5.1.1). Vs is
/// Av fyt d / s and is not taken above 8√f′c bw d (22.5.1.2).
#[derive(Debug, Clone, Copy)]
pub struct OneWayShear {
    pub bw: f64,
    pub d: f64,
    /// Overall height, in. A beam with h of 10 in. or less may omit Av,min until Vu exceeds φVc (Table 9.6.3.1).
    pub h: f64,
    pub fc: f64,
    pub fyt: f64,
    pub as_: f64,
    /// Stirrup area within one spacing, in². Zero means none.
    pub av: f64,
    /// Stirrup spacing, in. Zero means none.
    pub spacing: f64,
    pub lambda: f64,
    /// Factored shear at the section, lb.
    pub vu: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OneWayShearResult {
    pub lambda_s: f64,
    pub rho_w: f64,
    pub av_min_per_length: f64,
    pub av_per_length: f64,
    /// Equation (a) was used, so λs is not in Vc.
    pub equation_a: bool,
    pub vc: f64,
    pub vs: f64,
    pub vs_limit: f64,
    pub phi_vc: f64,
    pub phi_vn: f64,
    pub smax: f64,
    pub strength_ratio: f64,
    pub ratio: f64,
    pub ok: bool,
}

const PHI_V: f64 = 0.75;

/// The engineer's own values in place of the code's (`None`: the code's).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ShearOwn {
    pub phi: Option<f64>,
    pub lambda_s: Option<f64>,
}

pub fn one_way_shear(i: OneWayShear) -> OneWayShearResult {
    one_way_shear_with(i, ShearOwn::default())
}

/// [`one_way_shear`] with the engineer's own φ and λs.
pub fn one_way_shear_with(i: OneWayShear, own: ShearOwn) -> OneWayShearResult {
    let phi = own.phi.unwrap_or(PHI_V);
    let bad = !(i.bw > 0.0 && i.d > 0.0 && i.fc > 0.0 && i.fyt > 0.0 && i.lambda > 0.0);
    if bad {
        return OneWayShearResult {
            lambda_s: 0.0,
            rho_w: 0.0,
            av_min_per_length: 0.0,
            av_per_length: 0.0,
            equation_a: false,
            vc: 0.0,
            vs: 0.0,
            vs_limit: 0.0,
            phi_vc: 0.0,
            phi_vn: 0.0,
            smax: 0.0,
            strength_ratio: f64::INFINITY,
            ratio: f64::INFINITY,
            ok: false,
        };
    }
    let root = i.fc.sqrt();
    let ls = own.lambda_s.unwrap_or_else(|| lambda_s(i.d));
    let rho_w = if i.bw * i.d > 0.0 {
        (i.as_ / (i.bw * i.d)).max(0.0)
    } else {
        0.0
    };
    let av_per_length = if i.spacing > 0.0 && i.av > 0.0 {
        i.av / i.spacing
    } else {
        0.0
    };
    let av_min_per_length = (0.75 * root * i.bw / i.fyt).max(50.0 * i.bw / i.fyt);
    let meets = av_per_length + 1e-9 >= av_min_per_length;
    let vc_raw = if meets {
        2.0 * i.lambda * root * i.bw * i.d
    } else {
        8.0 * ls * i.lambda * rho_w.cbrt() * root * i.bw * i.d
    };
    let vc_cap = 5.0 * i.lambda * root * i.bw * i.d;
    let vc = vc_raw.clamp(0.0, vc_cap);
    let vs = if i.spacing > 0.0 && i.av > 0.0 {
        i.av * i.fyt * i.d / i.spacing
    } else {
        0.0
    };
    let vs_limit = 8.0 * root * i.bw * i.d;
    let vs_ok = vs <= vs_limit * (1.0 + 1e-9);
    let phi_vc = phi * vc;
    let phi_vn = phi * (vc + vs);
    let heavy = vs > 4.0 * root * i.bw * i.d;
    let smax = if heavy {
        (i.d / 4.0).min(12.0)
    } else {
        (i.d / 2.0).min(24.0)
    };
    let stirrups = i.spacing > 0.0 && i.av > 0.0;
    let spacing_ok = !stirrups || i.spacing <= smax + 1e-6;
    let threshold = if i.h > 0.0 && i.h <= 10.0 {
        phi_vc
    } else {
        0.5 * phi_vc
    };
    let min_required = i.vu > threshold + 1e-6;
    let min_ok = !min_required || meets;
    let strength_ratio = if phi_vn > 0.0 {
        i.vu.max(0.0) / phi_vn
    } else if i.vu <= 0.0 {
        0.0
    } else {
        f64::INFINITY
    };
    let spacing_ratio = if spacing_ok || smax <= 0.0 {
        0.0
    } else {
        i.spacing / smax
    };
    let vs_ratio = if vs_ok || vs_limit <= 0.0 {
        0.0
    } else {
        vs / vs_limit
    };
    let min_ratio = if min_ok {
        0.0
    } else if av_per_length > 0.0 {
        av_min_per_length / av_per_length
    } else {
        f64::INFINITY
    };
    let ratio = strength_ratio
        .max(spacing_ratio)
        .max(vs_ratio)
        .max(min_ratio);
    OneWayShearResult {
        lambda_s: ls,
        rho_w,
        av_min_per_length,
        av_per_length,
        equation_a: meets,
        vc,
        vs,
        vs_limit,
        phi_vc,
        phi_vn,
        smax,
        strength_ratio,
        ratio,
        ok: strength_ratio <= 1.0 && spacing_ok && vs_ok && min_ok,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_way_positive() {
        let v = phi_vc_one_way(12.0, 17.5, 4000.0, false);
        assert!(v > 10_000.0);
    }

    fn near(got: f64, expect: f64, tol: f64) {
        assert!(
            (got - expect).abs() <= tol,
            "{got} is not within {tol} of {expect}"
        );
    }

    /// λs is 1 at d of 10 in. and 0.707 at d of 30 in.
    ///
    /// S.K. Ghosh, PCI Journal, March–April 2024, states those two values for
    /// Eq. 22.5.5.1.3. Kuchma, Wei, Sanders, Belarbi, and Novak, ACI Structural
    /// Journal 116, no. 4 (2019), and ACI's FAQ on Table 22.5.5.1: Av of zero
    /// does not mean Av is at least Av,min, so equation (c) applies and λs
    /// stays off equation (a).
    #[test]
    fn size_effect_at_10_and_30_inches() {
        near(lambda_s(10.0), 1.0, 1e-9);
        near(lambda_s(8.0), 1.0, 1e-9);
        near(lambda_s(30.0), 0.707, 0.001);
    }

    /// Equation (c) for a beam with no stirrups. Equation (a) is larger and is not used.
    ///
    /// b = 12 in., d = 20 in., As = 1.20 in² (ρw = 0.005), f′c = 4,000 psi.
    /// λs = √(2/3) = 0.8165. Vc from equation (c) is 16,954 lb. Equation (a)
    /// would be 30,358 lb. A later edit that puts λs onto equation (a), or
    /// that uses equation (a) with no stirrups, misses one of these two.
    #[test]
    fn equation_c_without_stirrups() {
        let r = one_way_shear(OneWayShear {
            bw: 12.0,
            d: 20.0,
            h: 22.0,
            fc: 4_000.0,
            fyt: 60_000.0,
            as_: 1.20,
            av: 0.0,
            spacing: 0.0,
            lambda: 1.0,
            vu: 1_000.0,
        });
        assert!(!r.equation_a);
        near(r.lambda_s, 0.8165, 0.0001);
        near(r.vc, 16_954.0, 2.0);
        let equation_a = 2.0 * 4_000.0_f64.sqrt() * 12.0 * 20.0;
        near(equation_a, 30_358.0, 2.0);
        assert!((r.vc - equation_a).abs() > 10_000.0);
    }

    /// φVc from equation (a), because the stirrups meet Av,min.
    ///
    /// StructurePoint, "Simply Supported Reinforced Concrete Beam Analysis
    /// and Design (ACI 318-14)," after Chaallal. 12×20 beam, d = 17.56 in.,
    /// f′c = 4.35 ksi. The example prints φVc = 20.85 kip from 0.75 × 2√f′c bw d.
    /// That is equation (a) of Table 22.5.5.1, which ACI 318-19 still allows
    /// when Av is at least Av,min. The extract's stirrup spacing is not pinned.
    /// Av,min/s and smax below are recomputed from 318-19.
    #[test]
    fn structurepoint_phi_vc_equation_a() {
        let r = one_way_shear(OneWayShear {
            bw: 12.0,
            d: 17.56,
            h: 20.0,
            fc: 4_350.0,
            fyt: 60_000.0,
            as_: 3.0,
            av: 0.22,
            spacing: 8.0,
            lambda: 1.0,
            vu: 28_520.0,
        });
        assert!(r.equation_a, "stirrups meet Av,min, so λs stays out of Vc");
        near(r.lambda_s, lambda_s(17.56), 1e-12);
        near(r.phi_vc / 1_000.0, 20.85, 0.02);
        near(r.av_min_per_length, 0.010, 0.0005);
        let smax = (17.56_f64 / 2.0).min(24.0);
        near(r.smax, smax, 0.01);
        assert!(r.vs < 4.0 * 4_350.0_f64.sqrt() * 12.0 * 17.56);
    }

    /// Stirrups on the 12×24 section. Vc has no λs.
    ///
    /// Same section as the flexure case: d = 21.625 in., three No. 8,
    /// f′c = 4,000 psi, Grade 60, No. 3 two-leg stirrups at 8 in. (Av = 0.22 in²).
    /// Vu = 30 kip is at the section. Equation (a) gives Vc = 32.82 kip,
    /// Vs = 35.68 kip, φVn = 51.38 kip. λs at this d is about 0.795; it is
    /// not applied.
    #[test]
    fn stirrups_on_12x24_use_equation_a() {
        let r = one_way_shear(OneWayShear {
            bw: 12.0,
            d: 21.625,
            h: 24.0,
            fc: 4_000.0,
            fyt: 60_000.0,
            as_: 2.37,
            av: 0.22,
            spacing: 8.0,
            lambda: 1.0,
            vu: 30_000.0,
        });
        assert!(r.equation_a);
        near(r.vc / 1_000.0, 32.82, 0.02);
        near(r.vs / 1_000.0, 35.68, 0.02);
        near(r.phi_vn / 1_000.0, 51.38, 0.02);
        assert!(r.ok);
        let with_size_effect = r.vc * lambda_s(21.625);
        assert!((r.vc - with_size_effect).abs() > 5_000.0);
    }
}
