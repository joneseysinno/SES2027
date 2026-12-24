//! The footing's own-value list ([`ses_calc::own`], ADR 0138): every factor,
//! weight and limit the check takes from a code or from habit, and what it
//! uses where the engineer sets none.

use ses_calc::own::{Assumed, Replaced};
use ses_calc::own_values;

use super::{FootingInput, FootingKind};

own_values! {
    cover_in: Any, "cover", "Clear cover under the bottom bars", "in";
    gamma_c: Any, "γc", "Unit weight of the concrete", "pcf";
    gamma_s: Any, "γs", "Unit weight of the soil over the footing", "pcf";
    lateral_increase: Any, "Cq", "Bearing increase, wind or seismic", "";
    stability: Any, "FS", "Extra factor on uplift, overturning and sliding", "";
    mu: Any, "μ", "Friction, footing on soil", "";
    q_lat: Any, "qlat", "Lateral bearing per foot of depth", "pcf";
    phi_f: Any, "φf", "Strength reduction factor, bending with bars", "";
    phi_v: Any, "φv", "Strength reduction factor, shear with bars", "";
    phi_p: Any, "φp", "Strength reduction factor, plain concrete", "";
    phi_b: Any, "φb", "Strength reduction factor, bearing on concrete", "";
    lambda: Any, "λ", "Lightweight concrete factor", "";
    lambda_s: Any, "λs", "Size effect factor in shear", "";
    h_loss_in: Any, "Δh", "Thickness left out where cast on soil, plain concrete", "in";
    alpha_s: Any, "αs", "Column location factor in two-way shear", "";
    ld_in: Any, "ld", "Development length of the bottom bars", "in";
    d_min_in: Any, "d,min", "Least depth to the bottom bars", "in";
    t_min_in: Any, "t,min", "Least thickness of a plain footing", "in";
    s_max_in: Any, "s,max", "Widest bar spacing", "in";
    rho_min: Any, "ρ,min", "Least steel ratio, bars across the bend", "";
    rho_long: Any, "ρ,long", "Least steel ratio, lengthwise bars", "";
    b_min_in: Any, "B,min", "Least footing width", "in";
    depth_min_in: Any, "D,min", "Least depth of the bottom below grade", "in";
}

pub(super) fn is_blank(o: &OwnValues) -> bool {
    o.is_blank()
}

/// The numbers the check works with: the engineer's, or the code's.
/// `ld` and `s_max` follow the bar and the thickness, so a blank one is
/// worked where it is used.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Basis {
    pub cover: f64,
    pub gamma_c: f64,
    pub gamma_s: f64,
    pub lateral_increase: f64,
    pub stability: f64,
    pub mu: f64,
    pub q_lat: f64,
    pub phi_v: f64,
    pub phi_p: f64,
    pub phi_b: f64,
    pub lambda: f64,
    pub lambda_s: f64,
    pub h_loss: f64,
    pub alpha_s: f64,
    pub d_min: f64,
    pub t_min: f64,
    pub s_max: f64,
    pub rho_min: f64,
    pub rho_long: f64,
    pub b_min: f64,
    pub depth_min: f64,
}

impl Basis {
    pub fn of(i: &FootingInput) -> Self {
        let o = &i.own;
        Self {
            cover: o.cover_in.unwrap_or(3.0),
            gamma_c: o.gamma_c.unwrap_or(150.0),
            gamma_s: o.gamma_s.unwrap_or(110.0),
            lateral_increase: o.lateral_increase.unwrap_or(1.0),
            stability: o.stability.unwrap_or(1.0),
            mu: o.mu.unwrap_or(0.25),
            q_lat: o.q_lat.unwrap_or(100.0),
            phi_v: o.phi_v.unwrap_or(0.75),
            phi_p: o.phi_p.unwrap_or(0.60),
            phi_b: o.phi_b.unwrap_or(0.65),
            lambda: o.lambda.unwrap_or(1.0),
            lambda_s: o.lambda_s.unwrap_or(1.0),
            h_loss: o.h_loss_in.unwrap_or(2.0),
            alpha_s: o.alpha_s.unwrap_or(40.0),
            d_min: o.d_min_in.unwrap_or(6.0),
            t_min: o.t_min_in.unwrap_or(8.0),
            s_max: o.s_max_in.unwrap_or((3.0 * i.thickness_in).min(18.0)),
            rho_min: o.rho_min.unwrap_or(0.0018),
            rho_long: o.rho_long.unwrap_or(0.002),
            b_min: o.b_min_in.unwrap_or(12.0),
            depth_min: o.depth_min_in.unwrap_or(12.0),
        }
    }
}

/// Values that may be zero.
const FROM_ZERO: &[&str] = &["mu", "q_lat", "gamma_s", "h_loss_in", "d_min_in", "t_min_in", "rho_min", "rho_long", "b_min_in", "depth_min_in"];

/// A value no check can work with.
pub(super) fn refuse(o: &OwnValues) -> Result<(), String> {
    for (name, _, symbol, label, _) in OwnValues::FIELDS {
        let Some(v) = o.get(name) else { continue };
        let zero = FROM_ZERO.contains(name);
        if !v.is_finite() || v < 0.0 || (v == 0.0 && !zero) {
            return Err(format!("{label} ({symbol}) must be {}.", if zero { "zero or more" } else { "greater than zero" }));
        }
    }
    Ok(())
}

/// What the calculator uses for each value, whether or not the engineer
/// replaced it.
pub fn assumed(i: &FootingInput) -> Vec<Assumed> {
    let bare = FootingInput { own: OwnValues::default(), ..i.clone() };
    let b = Basis::of(&bare);
    let spot = i.kind == FootingKind::Spot;
    let mut out = Vec::new();
    let mut add = |name: &'static str, value: f64, why: &str| {
        if value.is_finite() {
            out.push(Assumed { name, value, why: why.into() });
        }
    };
    add("cover_in", b.cover, "ACI Table 20.5.1.3.1, cast against earth");
    add("gamma_c", b.gamma_c, "normalweight concrete with its steel");
    add("gamma_s", b.gamma_s, "loose backfill, on the light side for uplift");
    add("lateral_increase", b.lateral_increase, "none: ASCE 7 2.4.1 rows already combine the loads");
    add("stability", b.stability, "none: 0.6D in ASCE 7 2.4.1 is the margin");
    add("mu", b.mu, "IBC Table 1806.2, sand or silty sand");
    add("q_lat", b.q_lat, "IBC Table 1806.2, clay or silt, the lowest row");
    add("phi_f", 0.9, "ACI Table 21.2.2, where the steel yields first");
    add("phi_v", b.phi_v, "ACI Table 21.2.1");
    add("phi_p", b.phi_p, "ACI Table 21.2.1, plain concrete");
    add("phi_b", b.phi_b, "ACI Table 21.2.1, bearing");
    add("lambda", b.lambda, "ACI 19.2.4: normalweight concrete");
    add("lambda_s", b.lambda_s, "ACI 13.2.6.2: neglected for shallow footings");
    add("h_loss_in", b.h_loss, "ACI 14.5.1.7, cast against soil");
    if spot {
        add("alpha_s", b.alpha_s, "ACI 22.6.5.3, column inside the footing");
    }
    add("ld_in", super::development(&bare), if i.hooked { "ACI 25.4.3.1, hooked" } else { "ACI 25.4.2.4, straight" });
    add("d_min_in", b.d_min, "ACI 13.3.1.2");
    add("t_min_in", b.t_min, "ACI 14.3.2.1");
    add("s_max_in", b.s_max, "ACI 7.7.2.3: 3t, at most 18 in");
    add("rho_min", b.rho_min, "ACI 7.6.1.1 and 8.6.1.1");
    if !spot {
        add("rho_long", b.rho_long, "ACI 14.1.4, in Seismic Design Category D to F");
    }
    add("b_min_in", b.b_min, "IBC 1809.4");
    add("depth_min_in", b.depth_min, "IBC 1809.4");
    out
}

pub(super) fn replaced(i: &FootingInput) -> Vec<Replaced> {
    if i.own.is_blank() { Vec::new() } else { i.own.replaced(&assumed(i)) }
}
