//! In-plane shear of a special structural wall (ACI 318-19 18.10.4 and 21.2.4).

use super::demand_ratio;
use super::own::Factors;

/// αc from hw/ℓw: 3 at 1.5 and below, 2 at 2 and above, linear between.
pub fn alpha_c(hw_over_lw: f64) -> f64 {
    if hw_over_lw <= 1.5 {
        3.0
    } else if hw_over_lw >= 2.0 {
        2.0
    } else {
        3.0 - 2.0 * (hw_over_lw - 1.5)
    }
}

pub struct ShearInput {
    pub hw_over_lw: f64,
    pub acv: f64,
    pub lambda: f64,
    pub fc: f64,
    pub rho_t: f64,
    pub fyt: f64,
    pub vu: f64,
    /// Nominal flexural strength at this axial force, lb-in.
    pub mn: f64,
    /// Factored moment, lb-in.
    pub mu: f64,
    pub factors: Factors,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShearReport {
    pub alpha_c: f64,
    /// fy counted in Vn, not above 60 ksi.
    pub fy_used: f64,
    pub vn_formula: f64,
    pub vn_cap: f64,
    pub vn: f64,
    pub phi: f64,
    pub phi_vn: f64,
    /// Shear that develops Mn, Vu·Mn/Mu. Zero when Mu is zero.
    pub v_at_mn: f64,
    pub ratio: f64,
}

pub fn shear_report(i: ShearInput) -> ShearReport {
    let alpha = i.factors.alpha_c.unwrap_or_else(|| alpha_c(i.hw_over_lw));
    let fy_used = i.fyt.min(i.factors.fy_v).max(0.0);
    let root = i.fc.max(0.0).sqrt();
    let vn_formula = i.acv * (alpha * i.lambda * root + i.rho_t.max(0.0) * fy_used);
    let vn_cap = i.factors.vn_max * i.acv * root;
    let vn = vn_formula.min(vn_cap).max(0.0);
    let v_at_mn = if i.mu > 1.0 && i.mn > 0.0 {
        i.vu.max(0.0) * (i.mn / i.mu)
    } else {
        0.0
    };
    // 21.2.4.1: φ = 0.60 when Vn is below the shear that develops Mn.
    let phi = if let Some(phi) = i.factors.phi_v {
        phi
    } else if i.mn > 0.0 && i.mu > 1.0 && vn < v_at_mn {
        0.60
    } else {
        0.75
    };
    let phi_vn = phi * vn;
    ShearReport {
        alpha_c: alpha,
        fy_used,
        vn_formula,
        vn_cap,
        vn,
        phi,
        phi_vn,
        v_at_mn,
        ratio: demand_ratio(i.vu.max(0.0), phi_vn),
    }
}
