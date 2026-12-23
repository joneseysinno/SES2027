//! The concrete beam's own-value list ([`ses_calc::own`], ADR 0138): every
//! factor, material property and limit the check works out or takes from
//! ACI 318-19, and what it uses where the engineer sets none.

use ses_calc::own::{Assumed, Replaced};
use ses_calc::own_values;

use super::{ConcreteBeamInput, StiffnessBasis, demand, depth_of, flexure_of, immediate_deflection_with, shear_of, steel_of, stirrup_area};
use crate::flexure::{as_min, beta1};
use crate::shear::lambda_s;

/// The unit weight of normalweight concrete the sheet takes, pcf.
pub const WC: f64 = 150.0;
/// The least net tensile strain of a beam (9.3.3.1).
pub const ET_MIN: f64 = 0.004;
/// Time-dependent factor at five years or more (Table 24.2.4.1.3).
pub const XI: f64 = 2.0;
/// The deflection limit's divisor of the span (Table 24.2.2).
pub const DEFLECTION: f64 = 240.0;
/// Clear span over depth at which a beam is deep (9.9.1.1).
pub const DEEP: f64 = 4.0;

own_values! {
    phi_m: Any, "φ", "Strength reduction factor, moment", "";
    phi_v: Any, "φv", "Strength reduction factor, shear", "";
    beta1: Any, "β1", "Stress block factor", "";
    lambda: Any, "λ", "Lightweight concrete factor", "";
    lambda_s: Any, "λs", "Size effect factor", "";
    wc_pcf: Any, "wc", "Unit weight of the concrete", "pcf";
    ec: Any, "Ec", "Modulus of elasticity of the concrete", "psi";
    fr: Any, "fr", "Modulus of rupture", "psi";
    /// Of the stirrups, where it is not the bars'.
    fyt: Any, "fyt", "Yield strength of the stirrups", "psi";
    d_in: Any, "d", "Effective depth", "in";
    /// From the support centre.
    x_in: Any, "x", "Where shear is taken", "in";
    as_min: Any, "As,min", "Minimum flexural steel", "in²";
    et_min: Any, "εt,min", "Least net tensile strain", "";
    deep: Any, "ℓn/h", "Clear span over depth of a deep beam", "";
    deflection: Any, "L/Δ", "Deflection limit, span over", "";
    xi: Any, "ξ", "Time-dependent factor", "";
    /// Of compression steel, for the long-term factor only.
    rho_prime: Any, "ρ′", "Compression steel ratio at midspan", "";
    /// Of the service live, roof live and snow load.
    sustained: Any, "share", "Part of the transient load that stays", "";
}

pub(super) fn is_blank(o: &OwnValues) -> bool {
    o.is_blank()
}

/// Values that may be zero.
const FROM_ZERO: &[&str] = &["xi", "rho_prime", "sustained", "x_in"];

/// A value no check can work with.
pub(super) fn refuse(o: &OwnValues) -> Result<(), String> {
    for (name, _, symbol, label, _) in OwnValues::FIELDS {
        let Some(v) = o.get(name) else { continue };
        let low = if FROM_ZERO.contains(name) { v < 0.0 } else { v <= 0.0 };
        if !v.is_finite() || low {
            return Err(format!("{label} ({symbol}) must be {}.", if FROM_ZERO.contains(name) { "zero or more" } else { "greater than zero" }));
        }
    }
    if o.sustained.is_some_and(|v| v > 1.0) {
        return Err("The part of the transient load that stays is 1 at most.".into());
    }
    Ok(())
}

/// What the calculator uses for each value, whether or not the engineer
/// replaced it: worked with the engineer's other values. Empty when the
/// inputs do not check. A value with no part in the check is left out.
pub fn assumed(i: &ConcreteBeamInput) -> Vec<Assumed> {
    let mut out = Vec::new();
    let mut add = |name: &'static str, value: f64, why: &str| {
        if value.is_finite() {
            out.push(Assumed { name, value, why: why.into() });
        }
    };
    let without = |clear: fn(&mut OwnValues)| {
        let mut t = i.clone();
        clear(&mut t.own);
        t
    };
    let d = depth_of(i);
    if !(d > 0.0) || !(i.fc > 0.0 && i.fy > 0.0 && i.b_in > 0.0) {
        return out;
    }
    let (as_, stirrups) = (steel_of(i), stirrup_area(i) > 0.0);
    let Ok(parts) = demand(i, d) else { return out };

    let free = without(|o| o.phi_m = None);
    add("phi_m", flexure_of(&free, d, as_).phi, "ACI Table 21.2.2, from the net tensile strain");
    add("phi_v", 0.75, "ACI Table 21.2.1");
    add("beta1", beta1(i.fc), "ACI Table 22.2.2.4.3, from f′c");
    add("lambda", 1.0, "ACI 19.2.4: normalweight concrete");
    if !shear_of(i, d, as_, parts.vu).equation_a {
        add("lambda_s", lambda_s(d), "ACI 22.5.5.1.3, from d");
    }
    add("wc_pcf", WC, "normalweight concrete with its steel");
    let free = StiffnessBasis { ec: None, fr: None, ..StiffnessBasis::of(i) };
    let k = immediate_deflection_with(i.b_in, i.h_in, d, as_, i.fc, parts.span_in, parts.w_service, &free);
    add("ec", k.ec, "ACI Eq. 19.2.2.1.a, from wc and f′c");
    add("fr", k.fr, "ACI Eq. 19.2.3.1, from λ and f′c");
    if stirrups {
        add("fyt", i.fy, "the same steel as the bars");
    }
    add("d_in", depth_of(&without(|o| o.d_in = None)), "h less cover, stirrup and half a bar");
    if let Ok(p) = demand(&without(|o| o.x_in = None), d) {
        add("x_in", p.x, "ACI 9.4.3.2: d from the face of the support");
    }
    add("as_min", as_min(i.b_in, d, i.fc, i.fy), "ACI 9.6.1.2");
    add("et_min", ET_MIN, "ACI 9.3.3.1 as this sheet applies it");
    add("deep", DEEP, "ACI 9.9.1.1");
    add("deflection", DEFLECTION, "ACI Table 24.2.2");
    add("xi", XI, "ACI Table 24.2.4.1.3: five years or more");
    add("rho_prime", 0.0, "no compression steel is counted");
    add("sustained", 0.0, "only dead load is taken as sustained");
    out
}

pub(super) fn replaced(i: &ConcreteBeamInput) -> Vec<Replaced> {
    if i.own.is_blank() { Vec::new() } else { i.own.replaced(&assumed(i)) }
}

#[cfg(test)]
mod tests {
    use super::super::{ConcreteBeamInput, ConcreteBeamResult, check_beam};
    use super::*;

    fn set(i: &ConcreteBeamInput, name: &str, v: f64) -> ConcreteBeamInput {
        let mut t = i.clone();
        *t.own.slot(name).expect("a field") = Some(v);
        t
    }

    /// No stirrups and light enough to need none, so λs has a part.
    fn slab_like() -> ConcreteBeamInput {
        ConcreteBeamInput { stirrup_spacing_in: 0.0, b_in: 36.0, dead_plf: 300.0, live_plf: 200.0, ..ConcreteBeamInput::default() }
    }

    fn numbers(r: &ConcreteBeamResult) -> Vec<f64> {
        vec![r.flexure_ratio, r.shear_ratio, r.steel_ratio, r.strain_ratio, r.deflection_ratio, r.deep_ratio]
    }

    #[test]
    fn typing_the_calculators_own_value_changes_nothing() {
        for i in [ConcreteBeamInput::default(), slab_like(), ConcreteBeamInput { lintel: true, ..ConcreteBeamInput::default() }] {
            let base = numbers(&check_beam(&i).unwrap());
            for a in assumed(&i) {
                let r = numbers(&check_beam(&set(&i, a.name, a.value)).unwrap());
                for (x, y) in r.iter().zip(&base) {
                    assert!((x - y).abs() < 1e-9 || x == y, "{}: {x} against {y}", a.name);
                }
            }
        }
    }

    #[test]
    fn every_value_reaches_a_check() {
        let mut seen = Vec::new();
        for i in [ConcreteBeamInput::default(), slab_like()] {
            let base = numbers(&check_beam(&i).unwrap());
            for a in assumed(&i) {
                let v = if a.value == 0.0 { 0.5 } else { a.value * 0.5 };
                let v = if a.name == "rho_prime" { 0.01 } else { v };
                // fr governs only near cracking: raise it instead.
                let v = if a.name == "fr" { a.value * 3.0 } else { v };
                if numbers(&check_beam(&set(&i, a.name, v)).unwrap()).iter().zip(&base).any(|(x, y)| (x - y).abs() > 1e-9) {
                    seen.push(a.name);
                }
            }
        }
        for (name, ..) in OwnValues::FIELDS {
            assert!(seen.contains(name), "{name} moves nothing");
        }
    }

    #[test]
    fn a_value_set_is_on_the_record_and_a_bad_one_is_refused() {
        let mut i = set(&ConcreteBeamInput::default(), "lambda", 0.85);
        i.own.why = "sand-lightweight mix".into();
        let r = check_beam(&i).unwrap();
        assert!(r.steps.iter().any(|s| s.title == ses_calc::own::OWN_STEP && s.result.contains("0.85") && s.result.contains("sand-lightweight")));
        assert!(r.notes.iter().any(|n| n.contains("sand-lightweight mix")));
        assert!(check_beam(&set(&i, "ec", 0.0)).is_err(), "no stiffness is not a pass");
        assert!(check_beam(&set(&i, "sustained", 1.5)).is_err());
    }

    /// 25% of the live load sustained adds ξ times its deflection.
    #[test]
    fn a_sustained_part_of_the_live_load_creeps() {
        let i = ConcreteBeamInput::default();
        let (none, some) = (check_beam(&i).unwrap(), check_beam(&set(&i, "sustained", 0.25)).unwrap());
        assert!(some.deflection_in > none.deflection_in);
        assert_eq!(some.mu_kip_ft, none.mu_kip_ft);
    }
}
