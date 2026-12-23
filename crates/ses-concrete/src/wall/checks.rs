//! Web reinforcement limits (ACI 318-19 18.10.2 and Table 11.6.1) and straight
//! development of a horizontal bar (25.4.2.4).

use crate::rebar::Bar;

use super::demand_ratio;
use super::own::Factors;

/// (ρℓ, ρt) from Table 11.6.1. Deformed bars only; welded wire is not a bar size here.
pub fn rho_table_11_6(bar: Bar, fy: f64) -> (f64, f64) {
    if bar.number() <= 5 && fy >= 60_000.0 {
        (0.0012, 0.0020)
    } else {
        (0.0015, 0.0025)
    }
}

pub struct ReinfInput {
    pub vu: f64,
    pub acv: f64,
    pub lambda: f64,
    pub fc: f64,
    pub fy: f64,
    pub curtains: u32,
    pub rho_l: f64,
    pub rho_t: f64,
    pub vertical_bar: Bar,
    pub horizontal_bar: Bar,
    pub vertical_spacing: f64,
    pub horizontal_spacing: f64,
    pub hw_over_lw: f64,
    pub factors: Factors,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReinforcementReport {
    pub rho_l_req: f64,
    pub rho_t_req: f64,
    pub rho_l_ratio: f64,
    pub rho_t_ratio: f64,
    pub spacing_l_ratio: f64,
    pub spacing_t_ratio: f64,
    /// Vu does not exceed Acv λ √f'c, so Table 11.6.1 may replace 0.0025.
    pub low_shear: bool,
    /// hw/ℓw ≤ 2, so ρℓ must be at least ρt.
    pub squat: bool,
    pub squat_ratio: f64,
    pub two_required: bool,
    /// Zero when the curtain count satisfies 18.10.2.2, otherwise above 1.
    pub two_ratio: f64,
    /// Above 10000 psi this is a failing ratio. Below 3000 psi the analysis
    /// still uses the entered strength; that case is `fc_below_minimum` and
    /// does not fail the check.
    pub fc_ratio: f64,
    pub fc_below_minimum: bool,
    pub fy_ratio: f64,
    pub ratio: f64,
}

impl ReinforcementReport {
    /// The governing ratio without 18.10.2.2 (two curtains). A wall with
    /// no solid cut is judged segment by segment, so the whole-wall
    /// hw/ℓw and Vu do not decide its curtain count.
    pub fn ratio_without_curtains(&self) -> f64 {
        [
            self.rho_l_ratio,
            self.rho_t_ratio,
            self.spacing_l_ratio,
            self.spacing_t_ratio,
            self.squat_ratio,
            self.fc_ratio,
            self.fy_ratio,
        ]
        .into_iter()
        .fold(0.0_f64, f64::max)
    }
}

pub fn reinforcement_report(i: ReinfInput) -> ReinforcementReport {
    let root = i.fc.max(0.0).sqrt();
    let low_shear = i.vu <= i.acv * i.lambda * root + 1e-6;
    let (vl, vt) = if low_shear {
        let (ll, _) = rho_table_11_6(i.vertical_bar, i.fy);
        let (_, ht) = rho_table_11_6(i.horizontal_bar, i.fy);
        // Each direction uses its own bar. The vertical column is ρℓ, the
        // horizontal column is ρt.
        (ll, ht)
    } else {
        (0.0025, 0.0025)
    };
    let (vl, vt) = (i.factors.rho_l.unwrap_or(vl), i.factors.rho_t.unwrap_or(vt));
    let rho_l_ratio = demand_ratio(vl, i.rho_l);
    let rho_t_ratio = demand_ratio(vt, i.rho_t);
    let spacing_l_ratio = demand_ratio(i.vertical_spacing, i.factors.s_max);
    let spacing_t_ratio = demand_ratio(i.horizontal_spacing, i.factors.s_max);
    let squat = i.hw_over_lw <= 2.0 + 1e-9;
    let squat_ratio = if squat {
        demand_ratio(i.rho_t, i.rho_l)
    } else {
        0.0
    };
    let two_required = i.hw_over_lw >= 2.0 - 1e-9 || i.vu > i.factors.v_two * i.acv * i.lambda * root;
    let two_ratio = if two_required && i.curtains < 2 {
        2.0
    } else {
        0.0
    };
    let fc_below_minimum = i.fc < 3000.0;
    let fc_ratio = if i.fc > i.factors.fc_max {
        demand_ratio(i.fc, i.factors.fc_max)
    } else {
        0.0
    };
    let fy_ratio = if i.fy > i.factors.fy_max {
        demand_ratio(i.fy, i.factors.fy_max)
    } else {
        0.0
    };
    let ratio = [
        rho_l_ratio,
        rho_t_ratio,
        spacing_l_ratio,
        spacing_t_ratio,
        squat_ratio,
        two_ratio,
        fc_ratio,
        fy_ratio,
    ]
    .into_iter()
    .fold(0.0_f64, f64::max);
    ReinforcementReport {
        rho_l_req: vl,
        rho_t_req: vt,
        rho_l_ratio,
        rho_t_ratio,
        spacing_l_ratio,
        spacing_t_ratio,
        low_shear,
        squat,
        squat_ratio,
        two_required,
        two_ratio,
        fc_ratio,
        fc_below_minimum,
        fy_ratio,
        ratio,
    }
}

/// Straight ℓd of a horizontal wall bar, inches, not less than 12.
/// ψt = 1 and ψe = 1 (a wall bar is not a top bar and is uncoated). Ktr = 0.
pub fn development_length(
    fy: f64,
    lambda: f64,
    fc: f64,
    bar: Bar,
    spacing: f64,
    cover: f64,
) -> f64 {
    let db = bar.dia();
    if db <= 0.0 || fc <= 0.0 || lambda <= 0.0 {
        return f64::INFINITY;
    }
    let psi_s = if bar.number() <= 6 { 0.8 } else { 1.0 };
    let psi_g = if fy <= 60_000.0 {
        1.0
    } else if fy <= 80_000.0 {
        1.15
    } else {
        1.3
    };
    let cb = (cover + db / 2.0).min(spacing / 2.0).max(0.0);
    let term = (cb / db).min(2.5).max(1e-6);
    let ld = (3.0 / 40.0) * (fy / (lambda * fc.sqrt())) * (psi_s * psi_g / term) * db;
    ld.max(12.0)
}
