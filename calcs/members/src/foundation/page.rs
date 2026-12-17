//! The spread footing page as a bigraph (ADR 0100; plan stage F).
//!
//! Bearing, the strip's moment and shear at the column face, the stress
//! block and one-way shear are formula nodes. One sealed node holds the
//! Rust that picks the governing service and strength combinations of the
//! adopted ASCE 7 for the column's case loads.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::Kernels;
use ses_calc::page::{CodeRef, Compute, Page};
use ses_codes::combos::{Loads, Set, governing};

use super::{FoundationInput, FoundationResult, ID};

fn aci(loc: &str) -> CodeRef {
    CodeRef::new("ACI 318-19", loc)
}

/// The page of a stored run; `None` when the input or result does not read.
pub fn page(input: &Value, outcome: &Outcome) -> Option<Page> {
    let i: FoundationInput = serde_json::from_value(input.clone()).ok()?;
    let r: FoundationResult = serde_json::from_value(outcome.result.clone()).ok()?;
    page_of(&i, &r)
}

/// Service and factored column load, lb, and the rows that give them.
fn loads(i: &FoundationInput) -> Result<(f64, f64, String, String), String> {
    let g = Loads::axial(&i.loads);
    let asd = governing(&i.asce7, Set::Asd, &g)?;
    let lrfd = governing(&i.asce7, Set::Strength, &g)?;
    Ok((asd.apply(&g), lrfd.apply(&g), asd.name().to_string(), lrfd.name().to_string()))
}

pub fn page_of(i: &FoundationInput, r: &FoundationResult) -> Option<Page> {
    let s = &r.strip;
    let (pa, pu, asd, lrfd) = loads(i).ok()?;
    let mut p = Page::new(ID);
    p.pod("loads", "Column load")
        .pod("bearing", "Soil bearing (service)")
        .pod("strip", "1 ft strip at the column face (strength)")
        .pod("flexure", "Flexure")
        .pod("shear", "One-way shear")
        .pod("result", "Result");
    p.worked("loads", "Pa", "P", "Service column load", pa, "lb").note(asd.clone());
    p.worked("loads", "Pu", "Pu", "Factored column load", pu, "lb").note(lrfd.clone());
    let asce = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    p.compute(
        Compute::sealed("combos", "Governing combinations", "loads", &["Pa", "Pu"], &[], "Takes the column's case loads through every service and strength combination of the adopted ASCE 7 and keeps the largest of each.")
            .uses("the column's case loads and the adopted ASCE 7 edition")
            .cite(CodeRef::new(asce.clone(), "2.4.1"))
            .cite(CodeRef::new(asce, "2.3.1")),
    );

    // Bearing.
    p.input("bearing", "Lf", "L", "Footing length", i.length_ft, "ft");
    p.input("bearing", "B", "B", "Footing width", i.width_ft, "ft");
    p.input("bearing", "t", "t", "Footing thickness", i.thickness_in, "in");
    p.input("bearing", "qa", "qa", "Allowable soil pressure", i.allowable_pressure_psf, "psf");
    let wf = i.length_ft * i.width_ft * (i.thickness_in / 12.0) * 0.150;
    p.worked("bearing", "Wf", "Wf", "Footing weight", wf, "kips");
    p.compute(Compute::formula("Wf", "Footing weight", "bearing", "Wf", &["Lf", "B", "t"], "Lf*B*(t/12)*0.150"));
    p.worked("bearing", "Ptot", "P + Wf", "Total service load on the soil", r.service_load_kips, "kips");
    p.compute(Compute::formula("Ptot", "Total service load", "bearing", "Ptot", &["Pa", "Wf"], "max(Pa/1000, 0.001) + Wf"));
    p.worked("bearing", "q", "q", "Soil pressure", s.q_psf, "psf");
    p.compute(Compute::formula("q", "Soil pressure", "bearing", "q", &["Ptot", "Lf", "B"], "Ptot*1000/(Lf*B)"));
    p.result("bearing", "bearing_ratio", "q/qa", "Bearing", r.bearing_ratio, "");
    p.compute(Compute::formula("bearing_ratio", "Bearing check", "bearing", "bearing_ratio", &["q", "qa"], "q/qa"));

    // The strip.
    p.input("strip", "cw", "c", "Column width (assumed centred)", s.column_ft * 12.0, "in");
    p.worked("strip", "ell", "ℓ", "Cantilever to the column face", s.cantilever_ft, "ft");
    p.compute(Compute::formula("ell", "Cantilever", "strip", "ell", &["B", "cw"], "(B*12 - cw)/2/12"));
    p.worked("strip", "qu", "qu", "Factored net soil pressure", s.qu_psf, "psf");
    p.compute(Compute::formula("qu", "Factored net pressure", "strip", "qu", &["Pu", "Lf", "B"], "Pu/(Lf*B)"));
    p.worked("strip", "Mu", "Mu", "Factored moment per foot", s.mu_lb_ft, "lb·ft/ft");
    p.compute(Compute::formula("Mu", "Factored moment", "strip", "Mu", &["qu", "ell"], "qu*ell^2/2").cite(aci("13.2.7.1")));
    p.worked("strip", "d", "d", "Effective depth (3 in cover)", s.d_in, "in");
    p.compute(Compute::formula("d", "Effective depth", "strip", "d", &["t"], "t - 3").cite(aci("20.5.1.3")));

    // Flexure: #5 at 12 in, f′c 3,000, fy 60,000.
    p.input("flexure", "As", "As", "Steel per foot (#5 at 12 in)", 0.31, "in²");
    p.input("flexure", "fc", "f′c", "Concrete strength", 3000.0, "psi");
    p.input("flexure", "fy", "fy", "Steel yield", 60000.0, "psi");
    let a = 0.31 * 60000.0 / (0.85 * 3000.0 * 12.0);
    let c = a / 0.85;
    let et = 0.003 * (s.d_in - c) / c;
    let ety = 60000.0 / 29e6;
    let phi = if et >= ety + 0.003 { 0.9 } else if et <= ety { 0.65 } else { 0.65 + 0.25 * (et - ety) / 0.003 };
    for (id, sym, label, x, unit, reads, expr) in [
        ("a", "a", "Depth of the stress block", a, "in", &["As", "fy", "fc"][..], "As*fy/(0.85*fc*12)"),
        ("b1", "β1", "Stress block factor", 0.85, "", &["fc"][..], "if(fc <= 4000, 0.85, if(fc >= 8000, 0.65, 0.85 - 0.05*(fc - 4000)/1000))"),
        ("c", "c", "Neutral axis depth", c, "in", &["a", "b1"][..], "a/b1"),
        ("et", "εt", "Net tensile strain", et, "", &["d", "c"][..], "0.003*(d - c)/c"),
        ("phi", "φ", "Strength reduction factor", phi, "", &["et", "fy"][..], "if(et >= fy/29000000 + 0.003, 0.9, if(et <= fy/29000000, 0.65, 0.65 + 0.25*(et - fy/29000000)/0.003))"),
        ("phiMn", "φMn", "Design moment strength per foot", phi * 0.31 * 60000.0 * (s.d_in - a / 2.0) / 12.0, "lb·ft/ft", &["phi", "As", "fy", "d", "a"][..], "phi*As*fy*(d - a/2)/12"),
    ] {
        p.worked("flexure", id, sym, label, x, unit);
        p.compute(Compute::formula(id, label, "flexure", id, reads, expr).cite(aci("22.2")));
    }
    p.result("flexure", "flexure_ratio", "Mu/φMn", "Flexure", r.flexure_ratio, "");
    p.compute(Compute::formula("flexure_ratio", "Flexure check", "flexure", "flexure_ratio", &["Mu", "phiMn"], "Mu/phiMn"));

    // One-way shear at d from the face (λs = 1 on a shallow foundation).
    p.worked("shear", "Vu", "Vu", "Factored shear per foot", s.vu_lb, "lb/ft");
    p.compute(Compute::formula("Vu", "Factored shear", "shear", "Vu", &["qu", "ell", "d"], "qu*max(ell - d/12, 0)").cite(aci("13.2.7.2")));
    p.worked("shear", "phiVc", "φVc", "Design shear strength per foot", s.phi_vc_lb, "lb/ft");
    p.compute(Compute::formula("phiVc", "Design shear strength", "shear", "phiVc", &["fc", "d"], "0.75*2*sqrt(fc)*12*d").cite(aci("22.5.5.1")).cite(aci("13.2.6.2")));
    p.result("shear", "shear_ratio", "Vu/φVc", "Shear", r.shear_ratio, "");
    p.compute(Compute::formula("shear_ratio", "Shear check", "shear", "shear_ratio", &["Vu", "phiVc"], "Vu/phiVc"));

    p.result("result", "ratio", "ratio", "Governing ratio", r.bearing_ratio.max(r.flexure_ratio).max(r.shear_ratio), "");
    p.compute(Compute::formula("governs", "Governing ratio", "result", "ratio", &["bearing_ratio", "flexure_ratio", "shear_ratio"], "max(bearing_ratio, flexure_ratio, shear_ratio)"));
    Some(p)
}

/// The Rust inside the footing page's sealed node.
pub fn kernels(i: &FoundationInput) -> Kernels {
    let mut k = Kernels::new();
    let i = i.clone();
    k.add("combos", move |_| {
        let (pa, pu, _, _) = loads(&i)?;
        Ok(vec![pa, pu])
    });
    k
}
