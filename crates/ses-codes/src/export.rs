//! Write the library as `.code` text: a generated view of the database.
//!
//! The database is the master copy (ADR 0007). This is how a release is
//! packaged and how a change is reviewed in a pull request: export,
//! commit, read the diff. Comments in hand-written files are not kept; the
//! output is canonical (one layout, `gone` lines in the predecessor's
//! order), so exporting twice gives the same bytes.

use std::fmt::Write;

use crate::outline::{Catalog, EditionDoc, Kind, Provision, Was};

fn word(kind: Kind) -> &'static str {
    match kind {
        Kind::Chapter => "ch",
        Kind::Appendix => "app",
        Kind::Section => "sec",
        Kind::Table => "tab",
        Kind::Equation => "eq",
        Kind::Figure => "fig",
    }
}

/// `(file name, text)` for every file of the library, in load order.
pub fn export(cat: &Catalog) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut q = String::from("# Quantity concepts. Exported from the SES code library.\n");
    for x in &cat.quantities {
        let _ = writeln!(q, "q {} | {} | {}", x.id, x.unit, x.name);
    }
    out.push(("quantities.code".to_string(), q));
    for ed in &cat.editions {
        out.push((format!("{}.code", ed.key), edition(cat, ed)));
    }
    let mut a = String::from("# Adoption bundles. Exported from the SES code library.\n");
    for b in &cat.bundles {
        let _ = writeln!(a, "adopt {} = {}", b.id, b.editions.join(", "));
    }
    out.push(("adoptions.code".to_string(), a));
    out
}

fn edition(cat: &Catalog, ed: &EditionDoc) -> String {
    let mut s = String::new();
    let w = &mut s;
    let _ = writeln!(
        w,
        "# {}. Exported from the SES code library: numbers, paraphrased",
        ed.id
    );
    let _ = writeln!(
        w,
        "# titles and our own math only. `?` = check against the printed standard."
    );
    let _ = writeln!(w, "edition {}", ed.id);
    let _ = writeln!(w, "key {}", ed.key);
    let _ = writeln!(w, "title {}", ed.title);
    if let Some(p) = &ed.supersedes {
        let _ = writeln!(w, "supersedes {p}");
    }
    if ed.units != "in-lb" {
        let _ = writeln!(w, "units {}", ed.units);
    }
    if let Some(sc) = &ed.scope {
        let _ = writeln!(w, "scope {sc}");
    }
    if !ed.symbols.is_empty() {
        let _ = writeln!(w);
    }
    for sy in &ed.symbols {
        let _ = writeln!(w, "sym {} {} {}", sy.var, sy.text, sy.quantity);
    }
    let pred = ed.supersedes.as_deref().and_then(|p| cat.edition(p));
    if !ed.gone.is_empty() {
        let _ = writeln!(w);
    }
    let at = |loc: &str| {
        pred.and_then(|p| p.provisions.iter().position(|x| x.loc == loc))
            .unwrap_or(usize::MAX)
    };
    let mut gone: Vec<_> = ed.gone.iter().collect();
    gone.sort_by_key(|g| at(&g.loc));
    for g in gone {
        // The locator names a predecessor provision; write it as kind + number.
        match pred.and_then(|p| p.provision(&g.loc)) {
            Some(old) => {
                let _ = writeln!(w, "gone {} {} | {}", word(old.kind), old.num, g.note);
            }
            None => {
                let _ = writeln!(w, "# gone {} (not in the predecessor) | {}", g.loc, g.note);
            }
        }
    }
    for p in &ed.provisions {
        if matches!(p.kind, Kind::Chapter | Kind::Appendix) {
            let _ = writeln!(w);
        }
        provision(
            w,
            p,
            pred.and_then(|o| o.provision(&p.loc))
                .is_some_and(|o| o.kind == p.kind),
        );
    }
    s
}

fn provision(w: &mut String, p: &Provision, pred_has_same: bool) {
    let flag = if p.verify { " ?" } else { "" };
    let _ = writeln!(w, "{} {} | {}{flag}", word(p.kind), p.num, p.title);
    match &p.was {
        Was::Loc(l) => {
            let _ = writeln!(w, "  was {l}");
        }
        Was::New if pred_has_same => {
            let _ = writeln!(w, "  was none");
        }
        _ => {}
    }
    if let Some(c) = &p.change {
        let _ = writeln!(w, "  change {c}");
    }
    if let Some(n) = &p.note {
        let _ = writeln!(w, "  note {n}");
    }
    for f in &p.formulas {
        let ip = if f.unit_system.as_deref() == Some("in-lb") {
            " !ip"
        } else {
            ""
        };
        let _ = writeln!(w, "  expr {}{ip}", f.src);
        for g in &f.goldens {
            let ins: Vec<String> = g.inputs.iter().map(|(k, v)| format!("{k}={v}")).collect();
            let tol = if (g.tol - 1e-3).abs() > f64::EPSILON {
                format!(" ~{}", g.tol)
            } else {
                String::new()
            };
            let _ = writeln!(
                w,
                "  golden {} -> {}={}{tol}",
                ins.join(" "),
                f.formula.output,
                g.output
            );
        }
    }
    for l in &p.lookups {
        let _ = writeln!(
            w,
            "  lookup {} -> {}",
            l.axes.join(" "),
            l.outputs.join(" ")
        );
        for r in &l.rows {
            let mut flagged = !r.verify;
            let vals: Vec<String> = r
                .values
                .iter()
                .map(|v| match v {
                    Some(x) if !flagged => {
                        flagged = true;
                        format!("{x}?")
                    }
                    Some(x) => x.to_string(),
                    None => "-".into(),
                })
                .collect();
            let _ = writeln!(w, "  row {} | {}", r.keys.join(" "), vals.join(" "));
        }
    }
}
