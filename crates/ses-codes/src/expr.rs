//! Our own encoding of a provision's mathematics (plan §3.2, D-CG5).
//!
//! A formula is stored as a short expression over the edition's symbol
//! variables (`pf = 0.7*Ce*Ct*pg`), never as code text. Encodings are
//! admitted only with passing golden cases (D-CG16), and their variables
//! are listed so a port-signature diff between editions is computed, not
//! typed (D-CG7).
//!
//! The language itself is `ses_formula` (ADR 0104), the one formula
//! language shared with analysis pages and prototypes; this module adds
//! the stored `output = expression` form.

use std::collections::BTreeSet;

pub use ses_formula::{is_name, parse, Expr, Func, Op, Values};

/// `output = expression`, as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Formula {
    pub output: String,
    pub expr: Expr,
}

impl Formula {
    pub fn parse(src: &str) -> Result<Self, String> {
        let (lhs, rhs) = src
            .split_once('=')
            .ok_or_else(|| format!("`{src}`: expected `name = expression`"))?;
        let output = lhs.trim();
        if !is_name(output) {
            return Err(format!("`{src}`: `{output}` is not a variable name"));
        }
        Ok(Formula {
            output: output.into(),
            expr: parse(rhs)?,
        })
    }

    /// The input variables, sorted.
    pub fn inputs(&self) -> BTreeSet<String> {
        self.expr.names()
    }

    /// Numeric constants, in order of appearance (for diffs).
    pub fn constants(&self) -> Vec<f64> {
        self.expr.constants()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn ev(src: &str, vars: &[(&str, f64)]) -> f64 {
        let m: HashMap<String, f64> = vars.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        parse(src).unwrap().eval(&m).unwrap()
    }

    #[test]
    fn precedence_and_power() {
        assert_eq!(ev("1 + 2*3", &[]), 7.0);
        assert_eq!(ev("2^3^2", &[]), 512.0);
        assert_eq!(ev("-2^2", &[]), -4.0);
        assert_eq!(ev("(1+2)*3", &[]), 9.0);
        assert!((ev("2*pi", &[]) - std::f64::consts::TAU).abs() < 1e-12);
    }

    #[test]
    fn functions_and_conditions() {
        assert_eq!(ev("min(3, 1, 2)", &[]), 1.0);
        assert_eq!(ev("if(x <= 2, 10, 20)", &[("x", 2.0)]), 10.0);
        assert_eq!(ev("if(x <= 2, 10, 20)", &[("x", 2.5)]), 20.0);
        assert_eq!(ev("1.5e3", &[]), 1500.0);
    }

    #[test]
    fn formula_lists_its_inputs() {
        let f = Formula::parse("pf = 0.7*Ce*Ct*Is*pg").unwrap();
        assert_eq!(f.output, "pf");
        assert_eq!(
            f.inputs().into_iter().collect::<Vec<_>>(),
            ["Ce", "Ct", "Is", "pg"]
        );
        assert_eq!(f.constants(), [0.7]);
    }

    #[test]
    fn errors_name_the_problem() {
        assert!(parse("1 +").unwrap_err().contains("ends too soon"));
        assert!(parse("foo(1)").unwrap_err().contains("unknown function"));
        let e = parse("a*b").unwrap().eval(&HashMap::new()).unwrap_err();
        assert!(e.contains("`a`"));
    }
}
