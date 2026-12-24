//! Math expressions for engineer inputs, with US customary units.
//!
//! The reading itself is the one formula language, `ses_formula::units`
//! (ADR 0104, and the EngineerInput plan of 2026-12-21): minus is always
//! minus, and feet and inches join by sitting side by side (`8' 6"`).
//! This module keeps the names the input box has always used.

pub use ses_formula::units::{SLOPE_UNIT, explain};

/// Format a number the way idle engineer fields show it: up to three decimals,
/// trailing zeros and a trailing point removed.
pub fn format_number(v: f64) -> String {
    if !v.is_finite() {
        return String::new();
    }
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Evaluate a user expression into a finite number in `field_unit`, or an error.
///
/// Bare numbers are treated as already in the field unit. Unit literals convert
/// and combine with dimensional arithmetic (`12ft*15psf` → 180 on a `plf` field).
pub fn evaluate(src: &str, field_unit: &str) -> Result<f64, String> {
    ses_formula::units::read(src, field_unit, &ses_formula::units::NoNames)
}

/// [`evaluate`] with names: each `(name, value, unit)` is a number on the
/// sheet that the expression may use (`L/2` with `L` = 12 ft).
pub fn evaluate_with(src: &str, field_unit: &str, names: &[(&str, f64, &str)]) -> Result<f64, String> {
    use ses_formula::units::{Qty, unit};
    let look = |n: &str| -> Option<Qty> {
        let (_, v, u) = names.iter().find(|(name, _, _)| *name == n)?;
        // SDS and the like are fractions of gravity, used as plain numbers.
        Some(match unit(u).filter(|u| u.name != "g") {
            Some(u) => Qty::of(*v, u),
            None => Qty::plain(*v),
        })
    };
    ses_formula::units::read(src, field_unit, &look)
}

#[cfg(test)]
mod tests {
    use super::{SLOPE_UNIT, evaluate, format_number};

    fn ev(src: &str) -> f64 {
        evaluate(src, "").unwrap()
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert_eq!(ev("2*3+1"), 7.0);
        assert_eq!(ev("(2+3)*4"), 20.0);
        assert_eq!(ev("2^3^2"), 512.0);
        assert_eq!(ev("-(2+3)"), -5.0);
        assert!((ev("2*pi") - 2.0 * std::f64::consts::PI).abs() < 1e-12);
    }

    #[test]
    fn feet_and_inches() {
        // Minus is always minus (aj, 2026-12-21).
        assert!((evaluate("8' 6\"", "ft").unwrap() - 8.5).abs() < 1e-9);
        assert!((evaluate("8'6\"", "ft").unwrap() - 8.5).abs() < 1e-9);
        assert!((evaluate("8'-6\"", "ft").unwrap() - 7.5).abs() < 1e-9);
        assert!((evaluate("10ft+6in", "ft").unwrap() - 10.5).abs() < 1e-9);
        assert_eq!(evaluate("12", "ft").unwrap(), 12.0);
    }

    #[test]
    fn units_slopes_and_errors() {
        assert!((evaluate("12ft*15psf", "plf").unwrap() - 180.0).abs() < 1e-6);
        assert!((evaluate("6:12", SLOPE_UNIT).unwrap() - 6.0).abs() < 1e-9);
        assert!((evaluate("0.2g", "g").unwrap() - 0.2).abs() < 1e-12);
        for bad in ["", "2*", "ft", "1/0", "12ft*15psf"] {
            assert!(evaluate(bad, "ft").is_err(), "{bad}");
        }
    }

    #[test]
    fn sds_reads_in_a_box_with_no_unit() {
        let names = [("seismic_sds", 0.52, "g")];
        assert_eq!(super::evaluate_with("seismic_sds", "", &names), Ok(0.52));
        assert_eq!(super::evaluate_with("seismic_sds", "g", &names), Ok(0.52));
        assert!(super::evaluate_with("seismic_sds + 1 ft", "ft", &names).is_err());
    }

    #[test]
    fn format_trims() {
        assert_eq!(format_number(7.0), "7");
        assert_eq!(format_number(12.5), "12.5");
        assert_eq!(format_number(1.2346), "1.235");
        assert_eq!(format_number(0.0), "0");
    }
}
