//! The beam (material options) page as a bigraph (ADR 0100; plan stage F).
//!
//! Line loads and the unfactored reactions passed on are formula nodes. Each
//! material is one sealed node with a plain name holding the Rust that
//! sizes it (`ses_concrete`, `ses_wood`, `ses_steel`, `ses_cfs`); the
//! dedicated member sheets are where each material's math is laid open.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::Kernels;
use ses_calc::page::{Compute, Page};
use ses_check::{BeamDemand, CaseLoad, CaseLoads, LoadCase, MaterialId};

use super::{BeamInput, BeamResult, ID, beam_options};

const MATERIALS: [(MaterialId, &str); 4] =
    [(MaterialId::Concrete, "concrete"), (MaterialId::Wood, "wood"), (MaterialId::Steel, "steel"), (MaterialId::ColdFormed, "cold_formed")];
const CASES: [(LoadCase, &str, &str); 4] =
    [(LoadCase::Dead, "D", "Dead"), (LoadCase::Live, "L", "Live"), (LoadCase::Snow, "S", "Snow"), (LoadCase::RoofLive, "Lr", "Roof live")];

/// The page of a stored run; `None` when the input or result does not read.
pub fn page(input: &Value, outcome: &Outcome) -> Option<Page> {
    let i: BeamInput = serde_json::from_value(input.clone()).ok()?;
    let r: BeamResult = serde_json::from_value(outcome.result.clone()).ok()?;
    Some(page_of(&i, &r))
}

fn amount(i: &BeamInput, c: LoadCase) -> f64 {
    match c {
        LoadCase::Dead => i.dead,
        LoadCase::Live => i.live,
        LoadCase::Snow => i.snow,
        _ => i.roof_live,
    }
}

pub fn page_of(i: &BeamInput, r: &BeamResult) -> Page {
    let trib = if i.line_loads { 1.0 } else { i.tributary_ft };
    let unit = if i.line_loads { "plf" } else { "psf" };
    let mut p = Page::new(ID);
    p.pod("loads", "Loads").pod("options", "Options by material");
    p.input("loads", "L", "L", "Span", i.span_ft, "ft");
    p.input("loads", "t", "t", if i.line_loads { "Loads are line loads (1)" } else { "Tributary width" }, trib, "ft");
    p.input("loads", "Lb", "Lb", "Unbraced length (0: braced)", i.unbraced_ft, "ft");
    for (c, s, name) in CASES {
        p.input("loads", &format!("q{s}"), &format!("q{s}"), &format!("{name} load"), amount(i, c), unit);
        p.worked("loads", &format!("w{s}"), &format!("w{s}"), &format!("{name} line load"), amount(i, c) * trib, "plf");
        p.compute(Compute::formula(&format!("w{s}"), &format!("{name} line load"), "loads", &format!("w{s}"), &[&format!("q{s}"), "t"], &format!("q{s}*t")));
        p.worked("loads", &format!("R{s}"), &format!("R{s}"), &format!("{name} reaction passed on (unfactored)"), r.link.axial(c), "lb");
        p.compute(Compute::formula(&format!("R{s}"), &format!("{name} reaction"), "loads", &format!("R{s}"), &[&format!("w{s}"), "L"], &format!("w{s}*L/2")));
    }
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
            Compute::sealed(key, &format!("{} options", m.label()), "options", &makes, &["L", "wD", "wL", "wS", "wLr", "Lb"], &format!("Sizes the beam in {} for the line loads with the combinations of the adopted ASCE 7, and gives each option's governing ratio.", m.label().to_lowercase()))
                .uses("the adopted ASCE 7 edition")
                .uses("the material's section tables"),
        );
    }
    p
}

/// The Rust inside the beam page's sealed nodes.
pub fn kernels(i: &BeamInput) -> Kernels {
    let mut k = Kernels::new();
    for (m, key) in MATERIALS {
        let asce7 = i.asce7.clone();
        k.add(key, move |r| {
            let mut loads = CaseLoads::default();
            for (c, s, _) in CASES {
                loads.push(CaseLoad::new(c, r.get(&format!("w{s}"))?, 0.0, 0.0));
            }
            let d = BeamDemand { span_ft: r.get("L")?, loads_plf: loads, unbraced_ft: r.get("Lb")?, asce7: asce7.clone() };
            Ok(beam_options(&d).into_iter().filter(|o| o.option.material == m).map(|o| o.option.ratio).collect())
        });
    }
    k
}
