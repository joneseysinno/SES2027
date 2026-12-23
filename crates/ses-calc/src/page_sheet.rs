//! The sheet drawn from the page graph (ADR 0107, plan stage E).
//!
//! Before this, a method printed its steps from strings it wrote by hand
//! beside its arithmetic (`formula: "fb = M×12/S"`, `subst: "..."`), and
//! nothing tied the printed line to the number. Here a step *is* a compute
//! node:
//!
//! * its formula is the node's own formula, printed with the page's symbols;
//! * the substitution is that formula with the numbers on the page's edges;
//! * the result is the value it makes.
//!
//! The printed line cannot differ from the calculation, because it is the
//! calculation. Steps come pod by pod (the page's place graph) and, within
//! a pod, in the order the page runs (its depth). A sealed node prints what
//! it does and what it makes.

use std::collections::BTreeMap;

use ses_formula::Expr;

use crate::page::{Page, ValueRole};
use crate::work::{StepCheck, WorkStep};

/// A number as a sheet prints it: four significant figures, thousands
/// separated, no trailing zeros.
pub fn fmt_num(x: f64) -> String {
    if !x.is_finite() {
        return if x.is_nan() { "-".into() } else { "∞".into() };
    }
    if x == 0.0 {
        return "0".into();
    }
    let mag = x.abs().log10().floor() as i32;
    let decimals = (3 - mag).clamp(0, 6) as usize;
    let s = format!("{:.*}", decimals, x);
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    // Thousands separators on the whole part.
    let (neg, body) = match s.strip_prefix('-') {
        Some(b) => (true, b.to_string()),
        None => (false, s),
    };
    let (whole, frac) = match body.split_once('.') {
        Some((w, f)) => (w.to_string(), Some(f.to_string())),
        None => (body, None),
    };
    let mut grouped = String::new();
    for (k, ch) in whole.chars().enumerate() {
        if k > 0 && (whole.len() - k) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let mut out = if neg { format!("-{grouped}") } else { grouped };
    if let Some(f) = frac {
        out.push('.');
        out.push_str(&f);
    }
    out
}

/// `e` with each name replaced by `f(name)`.
fn map_names(e: &Expr, f: &dyn Fn(&str) -> Expr) -> Expr {
    match e {
        Expr::Num(n) => Expr::Num(*n),
        Expr::Qty(n, u) => Expr::Qty(*n, u),
        Expr::Var(v) if v == "pi" => Expr::Var(v.clone()),
        Expr::Var(v) => f(v),
        Expr::Neg(a) => Expr::Neg(Box::new(map_names(a, f))),
        Expr::Bin(op, a, b) => Expr::Bin(*op, Box::new(map_names(a, f)), Box::new(map_names(b, f))),
        Expr::Call(func, args) => Expr::Call(*func, args.iter().map(|a| map_names(a, f)).collect()),
    }
}

/// A number placed into a printed formula, rounded as the sheet shows it.
fn placed(x: f64) -> Expr {
    let shown: f64 = fmt_num(x.abs()).replace(',', "").parse().unwrap_or(x.abs());
    if x < 0.0 { Expr::Neg(Box::new(Expr::Num(shown))) } else { Expr::Num(shown) }
}

/// `e` as a sheet prints it: in symbols, and again with the numbers in. A
/// name with no number stays a name.
pub fn printed_formula(e: &Expr, symbol: &dyn Fn(&str) -> String, number: &dyn Fn(&str) -> Option<f64>) -> (String, String) {
    // A symbol may hold a star of its own (Fb*), which is not a product.
    const STAR: &str = "\u{E000}";
    let name = |n: &str| Expr::Var(symbol(n).replace('*', STAR));
    let symbolic = map_names(e, &name);
    let numbers = map_names(e, &|n| number(n).map(placed).unwrap_or_else(|| name(n)));
    let shown = |e: Expr, times: &str| e.to_string().replace('*', times).replace(STAR, "*");
    (shown(symbolic, "·"), shown(numbers, " × "))
}

impl Page {
    /// The page's compute nodes as sheet steps, pod by pod.
    pub fn work_steps(&self) -> Vec<WorkStep> {
        let depth = self.depths();
        let sym: BTreeMap<&str, &str> = self.values.iter().map(|v| (v.id.as_str(), v.symbol.as_str())).collect();
        let num: BTreeMap<&str, f64> = self.values.iter().map(|v| (v.id.as_str(), v.value)).collect();
        let shown = |id: &str| -> String {
            match self.get(id) {
                Some(v) => format!("{} = {} {}", v.symbol, fmt_num(v.value), v.unit).trim_end().to_string(),
                None => id.to_string(),
            }
        };
        let mut out = Vec::new();
        for (pi, pod) in self.pods.iter().enumerate() {
            let mut here: Vec<_> = self.computes.iter().filter(|c| c.pod == pod.id).collect();
            here.sort_by_key(|c| depth.get(&format!("@{}", c.id)).copied().unwrap_or(0));
            for (k, c) in here.into_iter().enumerate() {
                let mut step = WorkStep {
                    n: format!("{}.{}", pi + 1, k + 1),
                    group: pod.title.clone(),
                    title: format!("{}, {}", pod.title, c.name),
                    refs: c.cites.iter().map(|r| r.label()).collect(),
                    ..Default::default()
                };
                let parsed = c.expr.as_deref().and_then(|src| ses_formula::parse(src).ok());
                match (parsed, c.makes.as_slice()) {
                    (Some(e), [made]) => {
                        let lhs = sym.get(made.as_str()).copied().unwrap_or(made);
                        let (symbolic, numbers) =
                            printed_formula(&e, &|n| sym.get(n).copied().unwrap_or(n).to_string(), &|n| num.get(n).copied());
                        step.formula = format!("{lhs} = {symbolic}");
                        step.subst = format!("{lhs} = {numbers}");
                        step.result = shown(made);
                    }
                    _ => {
                        let mut made: Vec<&str> = c.makes.iter().map(|m| sym.get(m.as_str()).copied().unwrap_or(m)).collect();
                        let mut seen = std::collections::BTreeSet::new();
                        made.retain(|m| seen.insert(*m));
                        step.formula = format!("{}: {}", c.name, made.join(", "));
                        step.subst = c.sealed.clone().unwrap_or_default();
                        step.result = c.makes.iter().map(|m| shown(m)).collect::<Vec<_>>().join(";  ");
                        if !c.uses.is_empty() {
                            step.note = format!("Also uses {}.", c.uses.join(", "));
                        }
                    }
                }
                // A result that is a ratio ends the step in a check.
                if let [made] = c.makes.as_slice()
                    && let Some(v) = self.get(made)
                    && v.role == ValueRole::Result
                {
                    let ok = v.value <= 1.0 + 1e-9;
                    step.check = Some(StepCheck {
                        ok,
                        text: format!("{} = {} {} 1.0", v.symbol, fmt_num(v.value), if ok { "≤" } else { ">" }),
                        ratio: Some(v.value),
                    });
                }
                out.push(step);
            }
        }
        out
    }

    /// The results (role `Result`) as `(label, value)`: the short summary.
    pub fn key_results(&self) -> Vec<(String, String)> {
        self.values
            .iter()
            .filter(|v| v.role == ValueRole::Result)
            .map(|v| (v.label.clone(), fmt_num(v.value)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::Compute;

    #[test]
    fn numbers_print_as_a_sheet_prints_them() {
        assert_eq!(fmt_num(1234567.0), "1,234,567");
        assert_eq!(fmt_num(0.98437), "0.9844");
        assert_eq!(fmt_num(2500.24), "2,500");
        assert_eq!(fmt_num(12.5), "12.5");
        assert_eq!(fmt_num(-3.0), "-3");
        assert_eq!(fmt_num(0.000123456), "0.000123");
    }

    #[test]
    fn a_step_is_its_compute_node() {
        let mut p = Page::new("t");
        p.pod("bending", "Bending");
        p.input("bending", "M", "M", "Moment", 12000.0, "ft·lb")
            .input("bending", "S", "S", "Section modulus", 73.83, "in³")
            .input("bending", "Fbp", "Fb′", "Allowed", 2500.0, "psi")
            .worked("bending", "fb", "fb", "Bending stress", 1950.4, "psi")
            .result("bending", "r", "fb/Fb′", "Bending ratio", 0.78, "");
        p.compute(Compute::formula("fb", "Bending stress", "bending", "fb", &["M", "S"], "M*12/S"));
        p.compute(Compute::formula("r", "Bending check", "bending", "r", &["fb", "Fbp"], "fb/Fbp"));
        let s = p.work_steps();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].n, "1.1");
        assert_eq!(s[0].title, "Bending, Bending stress");
        assert_eq!(s[0].formula, "fb = M·12/S");
        assert_eq!(s[0].subst, "fb = 12000 × 12/73.83");
        assert_eq!(s[0].result, "fb = 1,950 psi");
        assert_eq!(s[1].formula, "fb/Fb′ = fb/Fb′");
        assert!(s[1].check.as_ref().is_some_and(|c| c.ok));
        assert_eq!(p.key_results(), [("Bending ratio".to_string(), "0.78".to_string())]);
    }
}
