//! Formulas: the small language a prototype or a library item uses for
//! sizes and positions ("depth + cover", "ceil((L - b) / spacing)").
//!
//! Lengths are inches. Names are the item's parameters plus `i` (the index
//! inside a repeat) and `pi`; a dotted name (`level1.cover.d`) reads a
//! value of another node, which is how values are linked by edges.
//!
//! The language is `ses_formula` (ADR 0104), the one formula language
//! shared with the code library and analysis pages, so a prototype can use
//! `if(span > 20*12, 2, 1)` and a code equation can use `ceil`.

use std::collections::BTreeMap;

pub use ses_formula::{Expr, Func, Op};

pub type Env = BTreeMap<String, f64>;

/// Parse and evaluate in one step; the result must be a finite number.
pub fn eval(s: &str, env: &Env) -> Result<f64, String> {
    ses_formula::eval_finite(s, env)
}

/// Feet and inches to the nearest 1/16": 9'-1 1/4".
pub fn ft_in(inches: f64) -> String {
    let neg = inches < 0.0;
    let sixteenths = (inches.abs() * 16.0).round() as i64;
    let ft = sixteenths / (12 * 16);
    let rem = sixteenths - ft * 12 * 16;
    let whole = rem / 16;
    let frac = rem % 16;
    let frac_s = if frac == 0 {
        String::new()
    } else {
        let mut n = frac;
        let mut d = 16;
        while n % 2 == 0 {
            n /= 2;
            d /= 2;
        }
        format!(" {n}/{d}")
    };
    format!("{}{ft}'-{whole}{frac_s}\"", if neg { "-" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_read_like_arithmetic() {
        let mut env = Env::new();
        env.insert("depth_d".into(), 11.875);
        env.insert("cover_t".into(), 0.75);
        assert_eq!(eval("depth_d + cover_t", &env).unwrap(), 12.625);
        assert_eq!(eval("-2 * (1 + 2)", &env).unwrap(), -6.0);
        assert_eq!(eval("2^3^2", &env).unwrap(), 512.0);
        assert_eq!(eval("max(1, 4, 2) - min(3, 2)", &env).unwrap(), 2.0);
        assert!((eval("deg(atan(12 / 12))", &env).unwrap() - 45.0).abs() < 1e-9);
        assert!(eval("depth_d +", &env).is_err());
        assert!(eval("nope * 2", &env).unwrap_err().contains("nope"));
        assert!(eval("1 / 0", &env).is_err());
    }

    #[test]
    fn feet_and_inches() {
        assert_eq!(ft_in(109.25), "9'-1 1/4\"");
        assert_eq!(ft_in(12.625), "1'-0 5/8\"");
        assert_eq!(ft_in(-6.0), "-0'-6\"");
        assert_eq!(ft_in(334.0), "27'-10\"");
    }
}
