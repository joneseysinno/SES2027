//! The column (material options) page as a bigraph (ADR 0100; plan stage F).
//!
//! The case loads at the top are the page's inputs; each material is one
//! sealed node with a plain name holding the Rust that sizes it. The
//! dedicated member sheets lay each material's math open.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::Kernels;
use ses_calc::page::{Compute, Page};
use ses_check::{CaseLoad, CaseLoads, ColumnDemand, LoadCase, MaterialId};

use super::{ColumnInput, ColumnResult, ID, column_options};

const MATERIALS: [(MaterialId, &str); 4] =
    [(MaterialId::Concrete, "concrete"), (MaterialId::Wood, "wood"), (MaterialId::Steel, "steel"), (MaterialId::ColdFormed, "cold_formed")];

/// The page of a stored run; `None` when the input or result does not read.
pub fn page(input: &Value, outcome: &Outcome) -> Option<Page> {
    let i: ColumnInput = serde_json::from_value(input.clone()).ok()?;
    let r: ColumnResult = serde_json::from_value(outcome.result.clone()).ok()?;
    Some(page_of(&i, &r))
}

/// The cases the column carries, in the order the demand holds them.
fn cases(r: &ColumnResult) -> Vec<LoadCase> {
    r.demand.loads.loads.iter().map(|l| l.case).collect()
}

pub fn page_of(i: &ColumnInput, r: &ColumnResult) -> Page {
    let mut p = Page::new(ID);
    p.pod("loads", "Loads at the top").pod("options", "Options by material");
    p.input("loads", "H", "ℓu", "Unbraced length", i.length_ft, "ft");
    let mut reads = vec!["H".to_string()];
    for c in cases(r) {
        let l = r.demand.loads.get(c);
        let s = c.symbol();
        let given = i.loads.get(c);
        p.input("loads", &format!("P{s}"), &format!("P{s}"), &format!("{} axial load", c.id()), given.axial, "lb");
        p.input("loads", &format!("V{s}"), &format!("V{s}"), &format!("{} shear", c.id()), l.shear, "lb");
        p.input("loads", &format!("M{s}"), &format!("M{s}"), &format!("{} moment", c.id()), l.moment, "ft·lb");
        reads.extend([format!("P{s}"), format!("V{s}"), format!("M{s}")]);
    }
    p.input("loads", "Pex", "Pex", "Extra dead load from the column's own tributary", i.extra_dead_lb, "lb");
    reads.push("Pex".into());
    let reads: Vec<&str> = reads.iter().map(String::as_str).collect();
    for (m, key) in MATERIALS {
        let ids: Vec<String> = r.options.iter().enumerate().filter(|(_, o)| o.option.material == m).map(|(k, _)| format!("ratio{k}")).collect();
        if ids.is_empty() {
            continue;
        }
        for (k, o) in r.options.iter().enumerate().filter(|(_, o)| o.option.material == m) {
            p.result("options", &format!("ratio{k}"), "ratio", &format!("{} {}", m.label(), o.option.section), o.option.ratio, "").note(o.option.message.clone());
        }
        let makes: Vec<&str> = ids.iter().map(String::as_str).collect();
        p.compute(
            Compute::sealed(key, &format!("{} options", m.label()), "options", &makes, &reads, &format!("Sizes the column in {} for the case loads with the combinations of the adopted ASCE 7 (extra dead added to dead), and gives each option's governing ratio.", m.label().to_lowercase()))
                .uses("the adopted ASCE 7 edition")
                .uses("the material's section tables"),
        );
    }
    p
}

/// The Rust inside the column page's sealed nodes.
pub fn kernels(i: &ColumnInput) -> Kernels {
    let mut k = Kernels::new();
    let mut order: Vec<LoadCase> = i.loads.loads.iter().map(|l| l.case).collect();
    if i.extra_dead_lb != 0.0 && !order.contains(&LoadCase::Dead) {
        order.push(LoadCase::Dead);
    }
    for (m, key) in MATERIALS {
        let asce7 = i.asce7.clone();
        let order = order.clone();
        k.add(key, move |r| {
            let mut loads = CaseLoads::default();
            for c in &order {
                let s = c.symbol();
                loads.push(CaseLoad::new(*c, r.get(&format!("P{s}"))?, r.get(&format!("V{s}"))?, r.get(&format!("M{s}"))?));
            }
            loads.push(CaseLoad::new(LoadCase::Dead, r.get("Pex")?, 0.0, 0.0));
            let d = ColumnDemand { length_ft: r.get("H")?, loads, asce7: asce7.clone() };
            Ok(column_options(&d).into_iter().filter(|o| o.option.material == m).map(|o| o.option.ratio).collect())
        });
    }
    k
}
