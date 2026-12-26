//! The first dual run (ADR 0100): every compute node on a page that is a
//! formula is computed again from the values it reads, and every node that
//! implements a library equation is computed again with the library's own
//! formula. The page's number (from the method's Rust) must agree with
//! both. A disagreement means the Rust, the printed formula or the library
//! is wrong, and the node editor shows it on the node.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ses_calc::page::{CodeRef, FormulaUnits, Page};

use crate::expr;
use crate::outline::catalog;

/// Relative tolerance of a dual run (0.1 %).
pub const TOLERANCE: f64 = 1e-3;

/// What a node was computed again with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Against {
    /// Its own printed formula.
    Own { formula: String },
    /// The code library's formula for what it makes.
    Library { code: CodeRef, formula: String },
}

/// One recomputation of one node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Agreement {
    pub compute: String,
    pub value: String,
    pub against: Against,
    /// What the page says (the method's Rust).
    pub page: f64,
    /// What the formula gives; `None` when it could not be evaluated.
    pub recomputed: Option<f64>,
    pub agrees: bool,
    /// Why it could not be checked, or how far apart.
    pub note: String,
}

fn close(a: f64, b: f64) -> bool {
    // Equal, including the same infinity (a sheathed axis never buckles).
    a == b || (a - b).abs() <= TOLERANCE * a.abs().max(b.abs()) + 1e-9
}

fn run(
    compute: &str,
    value: &str,
    against: Against,
    src: &str,
    vars: &HashMap<String, f64>,
    allowed: Option<&[String]>,
    page: f64,
) -> Agreement {
    let e = match expr::parse(src) {
        Ok(e) => e,
        Err(err) => {
            return compare(
                compute,
                value,
                against,
                page,
                Err(format!("formula does not parse: {err}")),
            );
        }
    };
    if let Some(allowed) = allowed {
        let stray: Vec<String> = e
            .names()
            .into_iter()
            .filter(|v| !allowed.contains(v))
            .collect();
        if !stray.is_empty() {
            let why = format!("formula reads {} but the node does not", stray.join(", "));
            return compare(compute, value, against, page, Err(why));
        }
    }
    compare(compute, value, against, page, e.eval(vars))
}

/// `page` against what a formula gave.
fn compare(
    compute: &str,
    value: &str,
    against: Against,
    page: f64,
    got: Result<f64, String>,
) -> Agreement {
    let mut a = Agreement {
        compute: compute.into(),
        value: value.into(),
        against,
        page,
        recomputed: None,
        agrees: false,
        note: String::new(),
    };
    match got {
        Ok(x) => {
            a.recomputed = Some(x);
            a.agrees = close(page, x);
            if !a.agrees {
                let rel = if x != 0.0 {
                    (page - x).abs() / x.abs() * 100.0
                } else {
                    f64::INFINITY
                };
                a.note = format!("page {page} vs {x} ({rel:.2} % apart)");
            }
        }
        Err(err) => a.note = err,
    }
    a
}

/// Every formula and library equation on `page`, computed again.
pub fn check_page(page: &Page) -> Vec<Agreement> {
    let vars: HashMap<String, f64> = page.numbers().into_iter().collect();
    let mut out = Vec::new();
    for c in &page.computes {
        let [made] = c.makes.as_slice() else { continue };
        let Some(v) = page.get(made) else { continue };
        if let Some(src) = &c.expr {
            let against = Against::Own {
                formula: format!("{made} = {src}"),
            };
            if c.units != FormulaUnits::Plain {
                let got = page.work_out(c, &|n| vars.get(n).copied());
                out.push(compare(&c.id, made, against, v.value, got));
            } else {
                out.push(run(
                    &c.id,
                    made,
                    against,
                    src,
                    &vars,
                    Some(&c.reads),
                    v.value,
                ));
            }
        }
        if let Some(code) = &c.implements {
            let formula = catalog()
                .edition(&code.edition)
                .and_then(|e| e.provision(&code.loc))
                .and_then(|p| p.formulas.iter().find(|f| f.formula.output == *made));
            match formula {
                Some(f) => {
                    let rhs = f
                        .src
                        .split_once('=')
                        .map(|(_, r)| r.trim())
                        .unwrap_or(&f.src);
                    out.push(run(
                        &c.id,
                        made,
                        Against::Library {
                            code: code.clone(),
                            formula: f.src.clone(),
                        },
                        rhs,
                        &vars,
                        None,
                        v.value,
                    ));
                }
                None => out.push(Agreement {
                    compute: c.id.clone(),
                    value: made.clone(),
                    against: Against::Library {
                        code: code.clone(),
                        formula: String::new(),
                    },
                    page: v.value,
                    recomputed: None,
                    agrees: false,
                    note: format!("{} has no formula for {made}", code.label()),
                }),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_calc::page::Compute;

    #[test]
    fn a_page_agrees_with_the_nds_beam_stability_equation() {
        let mut p = Page::new("t");
        p.pod("b", "Bending");
        p.input("b", "FbE", "FbE", "", 1410.8, "psi")
            .input("b", "Fbs", "Fb*", "", 1000.0, "psi");
        p.worked("b", "CL", "CL", "", 0.9154, "");
        p.compute(
            Compute::formula(
                "cl",
                "Beam stability factor CL",
                "b",
                "CL",
                &["FbE", "Fbs"],
                "(1 + FbE/Fbs)/1.9 - sqrt(((1 + FbE/Fbs)/1.9)^2 - (FbE/Fbs)/0.95)",
            )
            .implements(CodeRef::new("NDS 2024", "Eq. 3.3-6")),
        );
        let a = check_page(&p);
        assert_eq!(a.len(), 2);
        assert!(a.iter().all(|a| a.agrees), "{a:?}");
    }

    #[test]
    fn a_wrong_number_or_a_hidden_read_is_caught() {
        let mut p = Page::new("t");
        p.pod("b", "B");
        p.input("b", "x", "x", "", 2.0, "")
            .input("b", "y", "y", "", 3.0, "");
        p.worked("b", "s", "s", "", 6.0, "");
        p.worked("b", "t", "t", "", 5.0, "");
        p.compute(Compute::formula(
            "add",
            "Add",
            "b",
            "s",
            &["x", "y"],
            "x + y",
        ));
        p.compute(Compute::formula("sneaky", "Add", "b", "t", &["x"], "x + y"));
        let a = check_page(&p);
        assert!(!a[0].agrees && a[0].note.contains("apart"), "{:?}", a[0]);
        assert!(!a[1].agrees && a[1].note.contains("does not"), "{:?}", a[1]);
    }
}
