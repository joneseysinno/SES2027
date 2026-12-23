//! The special wall's own-value list ([`ses_calc::own`], ADR 0138): every
//! factor and limit the check takes from ACI 318-19 or ASCE 7 or works out,
//! and the set the checks read ([`Factors`]).

use ses_calc::own_values;

own_values! {
    // In-plane shear.
    alpha_c: Any, "αc", "Shear coefficient of the concrete", "";
    phi_v: Any, "φv", "Strength reduction factor, shear", "";
    fy_v: Any, "fy,v", "Most yield strength counted in shear", "psi";
    vn_max: Any, "Vn,max", "Shear strength limit, over Acv √f′c", "";
    // The web.
    rho_l: Any, "ρℓ,min", "Minimum vertical steel ratio", "";
    rho_t: Any, "ρt,min", "Minimum horizontal steel ratio", "";
    s_max_in: Any, "s,max", "Maximum bar spacing", "in";
    /// Over Acv λ √f′c.
    v_two: Any, "V, two", "Shear that asks for two curtains, over Acv λ√f′c", "";
    t_two_in: Any, "tw, two", "Thickness that asks for two layers", "in";
    fc_max: Any, "f′c,max", "Maximum concrete strength", "psi";
    fy_max: Any, "fy,max", "Maximum yield strength", "psi";
    // Axial force and moment.
    phi_t: Any, "φt", "Strength reduction factor, tension-controlled", "";
    phi_c: Any, "φc", "Strength reduction factor, compression-controlled", "";
    ecu: Any, "εcu", "Crushing strain of the concrete", "";
    beta1: Any, "β1", "Stress block depth factor", "";
    block: Any, "α1", "Stress block intensity, over f′c", "";
    cap: Any, "Pn,max", "Axial strength limit, over Po", "";
    // The edges.
    delta_min: Any, "δu/hw,min", "Least drift ratio", "";
    drift_x: Any, "1.5", "Factor on the drift ratio", "";
    c_over: Any, "600", "Divisor of the neutral axis limit", "";
    sigma: Any, "σ/f′c", "Edge stress that asks for a boundary element", "";
    rho_edge: Any, "ρ edge", "End steel ratio above which ties are needed", "";
    be_in: Any, "ℓbe", "Length of the boundary element", "in";
    b_in: Any, "b", "Least width of the boundary element", "in";
    hx_max_in: Any, "hx,max", "Maximum spacing of tied bars", "in";
    s_tie_in: Any, "s ties", "Maximum tie spacing", "in";
    ash_area: Any, "0.3", "Tie steel coefficient on Ag/Ach − 1", "";
    ash_min: Any, "0.09", "Tie steel coefficient, least", "";
    zone_ft: Any, "height", "Height of the boundary element", "ft";
    ld_in: Any, "ℓd", "Development length of the horizontal bar", "in";
    // Concrete over openings.
    phi_s: Any, "φs", "Strength reduction factor, strut and tie", "";
    angle: Any, "θ,min", "Least strut angle", "deg";
    beta_s: Any, "βs", "Strut coefficient", "";
    beta_n: Any, "βn", "Node coefficient", "";
    fce_e: Any, "0.8", "Seismic factor on strut and node strength", "";
    fy_e: Any, "1.25", "Seismic factor on tie yield strength", "";
    /// Over λ √f′c Acw.
    v_diag: Any, "V, diagonal", "Shear that asks for diagonal bars, over λ√f′c Acw", "";
    anchor_in: Any, "ℓd chord", "Extension of the lintel bars past the jamb", "in";
    // Under a point load.
    phi_b: Any, "φb", "Strength reduction factor, bearing", "";
    root: Any, "√(A2/A1)", "Bearing increase", "";
    phi_w: Any, "φw", "Strength reduction factor, wall axial", "";
    wall: Any, "0.55", "Wall axial strength coefficient", "";
    k: Any, "k", "Effective length factor", "";
    lc_ft: Any, "ℓc", "Clear height for the axial check", "ft";
    /// Wall thicknesses added to the bearing length.
    spread: Any, "4 tw", "Spread of a point load, wall thicknesses", "";
    // Load combinations.
    f_d: Any, "D", "Load factor, dead", "";
    f_d_min: Any, "D least", "Load factor, dead that resists", "";
    f_d_only: Any, "D alone", "Load factor, dead alone", "";
    f_l: Any, "L", "Load factor, live with another load", "";
    f_l_main: Any, "L main", "Load factor, live as the main load", "";
    f_lr: Any, "Lr", "Load factor, roof live with another load", "";
    f_lr_main: Any, "Lr main", "Load factor, roof live as the main load", "";
    f_s_e: Any, "S with E", "Load factor, snow with seismic", "";
    f_s_w: Any, "S with W", "Load factor, snow with wind", "";
    f_s_l: Any, "S with L", "Load factor, snow with live", "";
    f_s_main: Any, "S main", "Load factor, snow as the main load", "";
    /// Of a linked diaphragm line, back to strength level.
    asd_w: Any, "W ASD", "ASD factor of a diaphragm wind force", "";
    asd_e: Any, "E ASD", "ASD factor of a diaphragm seismic force", "";
}

/// `skip_serializing_if` of the input's field.
pub fn is_blank(o: &OwnValues) -> bool {
    o.is_blank()
}

/// Load factors and coefficients that may be zero.
const FROM_ZERO: &[&str] = &[
    "alpha_c", "rho_l", "rho_t", "delta_min", "rho_edge", "ash_area", "ash_min", "spread", "f_d", "f_d_min", "f_d_only", "f_l", "f_l_main",
    "f_lr", "f_lr_main", "f_s_e", "f_s_w", "f_s_l", "f_s_main",
];

/// A value no check can work with.
pub fn refuse(o: &OwnValues) -> Result<(), String> {
    for (name, _, symbol, label, _) in OwnValues::FIELDS {
        let Some(v) = o.get(name) else { continue };
        let zero = FROM_ZERO.contains(name);
        if !v.is_finite() || v < 0.0 || (!zero && v == 0.0) {
            return Err(format!("{label} ({symbol}) must be {}.", if zero { "zero or more" } else { "greater than zero" }));
        }
    }
    if o.angle.is_some_and(|v| v >= 90.0) {
        return Err("The least strut angle must be under 90 degrees.".into());
    }
    Ok(())
}

/// What the checks read. `None`: worked out for each piece of the wall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Factors {
    pub alpha_c: Option<f64>,
    pub phi_v: Option<f64>,
    pub fy_v: f64,
    pub vn_max: f64,
    pub rho_l: Option<f64>,
    pub rho_t: Option<f64>,
    pub s_max: f64,
    pub v_two: f64,
    pub t_two: f64,
    pub fc_max: f64,
    pub fy_max: f64,
    pub phi_t: f64,
    pub phi_c: f64,
    pub ecu: f64,
    pub beta1: Option<f64>,
    pub block: f64,
    pub cap: f64,
    pub delta_min: f64,
    pub drift_x: f64,
    pub c_over: f64,
    pub sigma: f64,
    pub rho_edge: Option<f64>,
    pub be: Option<f64>,
    pub b: Option<f64>,
    pub hx_max: Option<f64>,
    pub s_tie: Option<f64>,
    pub ash_area: f64,
    pub ash_min: f64,
    /// in.
    pub zone: Option<f64>,
    pub ld: Option<f64>,
    pub phi_s: f64,
    /// Degrees.
    pub angle: f64,
    pub beta_s: Option<f64>,
    pub beta_n: f64,
    pub fce_e: f64,
    pub fy_e: f64,
    pub v_diag: f64,
    pub anchor: Option<f64>,
    pub phi_b: f64,
    pub root: Option<f64>,
    pub phi_w: f64,
    pub wall: f64,
    pub spread: f64,
}

impl Default for Factors {
    fn default() -> Self {
        Self {
            alpha_c: None,
            phi_v: None,
            fy_v: 60_000.0,
            vn_max: 8.0,
            rho_l: None,
            rho_t: None,
            s_max: super::MAX_WEB_SPACING_IN,
            v_two: 2.0,
            t_two: 10.0,
            fc_max: 10_000.0,
            fy_max: 80_000.0,
            phi_t: 0.90,
            phi_c: super::section::PHI_COMPRESSION,
            ecu: super::section::ECU,
            beta1: None,
            block: 0.85,
            cap: 0.80,
            delta_min: 0.005,
            drift_x: 1.5,
            c_over: 600.0,
            sigma: 0.2,
            rho_edge: None,
            be: None,
            b: None,
            hx_max: None,
            s_tie: None,
            ash_area: 0.3,
            ash_min: 0.09,
            zone: None,
            ld: None,
            phi_s: super::PHI_STM,
            angle: super::MIN_ANGLE_DEG,
            beta_s: None,
            beta_n: 0.80,
            fce_e: super::SEISMIC_FCE,
            fy_e: super::SEISMIC_TIE,
            v_diag: 4.0,
            anchor: None,
            phi_b: super::PHI_BEARING,
            root: None,
            phi_w: super::PHI_WALL_AXIAL,
            wall: 0.55,
            spread: 4.0,
        }
    }
}

impl From<&OwnValues> for Factors {
    fn from(o: &OwnValues) -> Self {
        let c = Self::default();
        Self {
            alpha_c: o.alpha_c,
            phi_v: o.phi_v,
            fy_v: o.fy_v.unwrap_or(c.fy_v),
            vn_max: o.vn_max.unwrap_or(c.vn_max),
            rho_l: o.rho_l,
            rho_t: o.rho_t,
            s_max: o.s_max_in.unwrap_or(c.s_max),
            v_two: o.v_two.unwrap_or(c.v_two),
            t_two: o.t_two_in.unwrap_or(c.t_two),
            fc_max: o.fc_max.unwrap_or(c.fc_max),
            fy_max: o.fy_max.unwrap_or(c.fy_max),
            phi_t: o.phi_t.unwrap_or(c.phi_t),
            phi_c: o.phi_c.unwrap_or(c.phi_c),
            ecu: o.ecu.unwrap_or(c.ecu),
            beta1: o.beta1,
            block: o.block.unwrap_or(c.block),
            cap: o.cap.unwrap_or(c.cap),
            delta_min: o.delta_min.unwrap_or(c.delta_min),
            drift_x: o.drift_x.unwrap_or(c.drift_x),
            c_over: o.c_over.unwrap_or(c.c_over),
            sigma: o.sigma.unwrap_or(c.sigma),
            rho_edge: o.rho_edge,
            be: o.be_in,
            b: o.b_in,
            hx_max: o.hx_max_in,
            s_tie: o.s_tie_in,
            ash_area: o.ash_area.unwrap_or(c.ash_area),
            ash_min: o.ash_min.unwrap_or(c.ash_min),
            zone: o.zone_ft.map(|v| v * 12.0),
            ld: o.ld_in,
            phi_s: o.phi_s.unwrap_or(c.phi_s),
            angle: o.angle.unwrap_or(c.angle),
            beta_s: o.beta_s,
            beta_n: o.beta_n.unwrap_or(c.beta_n),
            fce_e: o.fce_e.unwrap_or(c.fce_e),
            fy_e: o.fy_e.unwrap_or(c.fy_e),
            v_diag: o.v_diag.unwrap_or(c.v_diag),
            anchor: o.anchor_in,
            phi_b: o.phi_b.unwrap_or(c.phi_b),
            root: o.root,
            phi_w: o.phi_w.unwrap_or(c.phi_w),
            wall: o.wall.unwrap_or(c.wall),
            spread: o.spread.unwrap_or(c.spread),
        }
    }
}

impl Factors {
    pub(super) fn beta1(&self, fc: f64) -> f64 {
        self.beta1.unwrap_or_else(|| super::beta1(fc))
    }
}
