//! The crane pad's own-value list ([`ses_calc::own`], ADR 0138), and the
//! pressure under a pad loaded off its centre.

use ses_calc::own::{Assumed, Replaced};
use ses_calc::own_values;

use crate::CranePadInput;

own_values! {
    impact: Any, "I", "Impact factor on the reaction", "";
    contact: Any, "η", "Part of the pad that bears", "";
    e_l_ft: Any, "eL", "Load off centre, along L", "ft";
    e_w_ft: Any, "eW", "Load off centre, along W", "ft";
}

pub(crate) fn is_blank(o: &OwnValues) -> bool {
    o.is_blank()
}

/// A value the check cannot work with.
pub(crate) fn refuse(i: &CranePadInput) -> Result<(), String> {
    let o = &i.own;
    for (name, _, symbol, label, _) in OwnValues::FIELDS {
        let Some(v) = o.get(name) else { continue };
        let off = name.starts_with("e_");
        if !v.is_finite() || v < 0.0 || (v == 0.0 && !off) {
            return Err(format!("{label} ({symbol}) must be {}.", if off { "zero or more" } else { "greater than zero" }));
        }
    }
    if o.contact.is_some_and(|v| v > 1.0) {
        return Err("The part of the pad that bears is 1 at most.".into());
    }
    for (e, side, name) in [(o.e_l_ft, i.pad_length_ft, "L"), (o.e_w_ft, i.pad_width_ft, "W")] {
        if e.is_some_and(|e| e >= side / 2.0) {
            return Err(format!("The load is off the pad: e{name} must be less than half of {name}."));
        }
    }
    Ok(())
}

pub fn assumed(_: &CranePadInput) -> Vec<Assumed> {
    let a = |name, value, why: &str| Assumed { name, value, why: why.into() };
    vec![
        a("impact", 1.0, "the reaction is used as entered"),
        a("contact", 1.0, "a rigid pad bears over its whole area"),
        a("e_l_ft", 0.0, "the outrigger is at the centre of the pad"),
        a("e_w_ft", 0.0, "the outrigger is at the centre of the pad"),
    ]
}

pub(crate) fn replaced(i: &CranePadInput) -> Vec<Replaced> {
    if i.own.is_blank() { Vec::new() } else { i.own.replaced(&assumed(i)) }
}

/// Edge pressure over average pressure for a load off centre by `a` of one
/// side: 1 + 6a while the whole side bears, else the triangle that
/// balances the load.
pub fn one_way(a: f64) -> f64 {
    if a <= 1.0 / 6.0 { 1.0 + 6.0 * a } else { 2.0 / (3.0 * (0.5 - a)) }
}

/// Corner pressure over average pressure, off centre by `a` and `b` of the
/// two sides. Where part of the pad lifts both ways, the product of the two
/// is used: it is never less than the exact value.
pub fn peak(a: f64, b: f64) -> f64 {
    if a + b <= 1.0 / 6.0 {
        1.0 + 6.0 * (a + b)
    } else {
        one_way(a) * one_way(b)
    }
}

/// The smallest square side, ft: a pad with the same load, the same
/// distances off centre and the same part bearing. `p` in lb.
pub(crate) fn square(p: f64, qa: f64, contact: f64, el: f64, ew: f64) -> f64 {
    let centred = (p / (contact * qa)).sqrt();
    if el == 0.0 && ew == 0.0 {
        return centred;
    }
    let over = |b: f64| peak(el / b, ew / b) * p / (contact * b * b) > qa;
    // Wide enough that the load is all but centred.
    let (mut lo, mut hi) = (centred.max(2.0 * el.max(ew) * 1.000_001), 2.0 * centred + 20.0 * (el + ew));
    if !over(lo) {
        return lo;
    }
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        if over(mid) { lo = mid } else { hi = mid }
    }
    hi
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CranePadResult, evaluate_crane_pad};

    fn numbers(r: &CranePadResult) -> [f64; 3] {
        [r.total_load_kips, r.demand_capacity_ratio, r.min_square_pad_side_ft]
    }

    fn set(name: &str, v: f64) -> CranePadInput {
        let mut i = CranePadInput::default();
        *i.own.slot(name).expect("a field") = Some(v);
        i
    }

    #[test]
    fn typing_the_calculators_own_value_changes_nothing_and_another_reaches_the_check() {
        let base = numbers(&evaluate_crane_pad(&CranePadInput::default()).unwrap());
        for a in assumed(&CranePadInput::default()) {
            assert_eq!(numbers(&evaluate_crane_pad(&set(a.name, a.value)).unwrap()), base, "{}", a.name);
            let v = if a.value == 0.0 { 0.4 } else { 0.8 };
            assert_ne!(numbers(&evaluate_crane_pad(&set(a.name, v)).unwrap())[1], base[1], "{}", a.name);
        }
    }

    #[test]
    fn a_load_off_centre_presses_harder_on_the_near_edge() {
        // e = L/6: the far edge just reaches zero and the near edge doubles.
        assert!((one_way(1.0 / 6.0) - 2.0).abs() < 1e-12);
        // Past it, a triangle 3(L/2 − e) long: e = L/4 gives 2 / 0.75.
        assert!((one_way(0.25) - 2.0 / 0.75).abs() < 1e-12);
        // Over a corner the exact pressure is a pyramid 4 × the edge
        // distance on each side: q = 6P / (that area). The product is above.
        for (a, b) in [(0.25, 0.25), (0.3, 0.4), (0.45, 0.26)] {
            let exact = 6.0 / (16.0 * (0.5 - a) * (0.5 - b));
            assert!(peak(a, b) >= exact, "{a} {b}");
        }
    }

    #[test]
    fn the_smallest_square_pad_just_passes() {
        for name in ["impact", "contact", "e_l_ft"] {
            let mut i = set(name, if name == "contact" { 0.7 } else { 0.9 });
            let side = evaluate_crane_pad(&i).unwrap().min_square_pad_side_ft;
            (i.pad_length_ft, i.pad_width_ft) = (side, side);
            let r = evaluate_crane_pad(&i).unwrap();
            assert!((r.demand_capacity_ratio - 1.0).abs() < 1e-6, "{name}: {}", r.demand_capacity_ratio);
        }
    }

    #[test]
    fn a_value_set_is_on_the_record_and_a_bad_one_is_refused() {
        let mut i = set("impact", 1.25);
        i.own.why = "lift plan".into();
        let r = evaluate_crane_pad(&i).unwrap();
        assert!(r.steps.iter().any(|s| s.title == ses_calc::own::OWN_STEP && s.result.contains("1.25") && s.result.contains("lift plan")));
        for (name, v) in [("impact", 0.0), ("contact", 1.2), ("e_l_ft", 2.0), ("e_w_ft", -0.1), ("impact", f64::NAN)] {
            assert!(evaluate_crane_pad(&set(name, v)).is_err(), "{name} = {v}");
        }
    }
}
