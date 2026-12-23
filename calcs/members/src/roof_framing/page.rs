//! The roof framing page as a bigraph (ADR 0100): loads by case to the two
//! reactions, then a formula for each check. The Rust stays in sealed nodes
//! with plain names: statics of the load strips, the search over the
//! combinations, table values and the ridge beam's own check.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::Kernels;
use ses_calc::page::{CodeRef, Compute, Page};
use ses_wood::joist::NDS;
use ses_wood::roof::{RoofInput, RoofResult, check, resolved};

use super::ID;
use super::describe::{worst_down, worst_up};

fn nds(loc: &str) -> CodeRef {
    CodeRef::new(NDS, loc)
}

pub fn page(input: &Value, outcome: &Outcome) -> Option<Page> {
    let i: RoofInput = serde_json::from_value(input.clone()).ok()?;
    let r: RoofResult = serde_json::from_value(outcome.result.clone()).ok()?;
    Some(page_of(&resolved(&i), &r))
}

/// The numbers the statics read: page id, symbol, label, unit, value.
type Read = (&'static str, &'static str, &'static str, &'static str, fn(&mut RoofInput) -> &mut f64);

const READS: &[Read] = &[
    ("L", "L", "Span between bearings", "ft", |i| &mut i.span_ft),
    ("a", "a", "Overhang, low or left end", "ft", |i| &mut i.overhang_ft),
    ("rise", "rise", "Slope, rise in 12", "", |i| &mut i.slope_in12),
    ("s", "s", "Spacing", "in", |i| &mut i.spacing_in),
    ("qD", "D", "Roof dead load", "psf", |i| &mut i.dead_psf),
    ("qLr", "Lr", "Roof live load", "psf", |i| &mut i.roof_live_psf),
    ("qS", "ps", "Balanced roof snow", "psf", |i| &mut i.snow_psf),
    ("qW", "p", "Wind uplift (strength)", "psf", |i| &mut i.wind_up_psf),
];

const SUM: [(&str, &str, &str); 5] = [("D", "dead", "D"), ("L", "attic live", "L"), ("S", "snow", "S"), ("Lr", "roof live", "Lr"), ("W", "wind", "W")];

/// Factors and reactions of combination `c` at bearing `end`, k then R.
fn terms(r: &RoofResult, c: usize, end: usize) -> [(f64, f64); 5] {
    let c = &r.combos[c];
    std::array::from_fn(|j| (c.k[j], c.sets[j].map_or(0.0, |s| [r.sets[s].low, r.sets[s].high][end])))
}

fn flat(t: [(f64, f64); 5]) -> Vec<f64> {
    t.iter().map(|t| t.0).chain(t.iter().map(|t| t.1)).collect()
}

pub fn page_of(i: &RoofInput, r: &RoofResult) -> Page {
    let mut p = Page::new(ID);
    p.pod("frame", "Member and span").pod("down", "Largest downward reaction").pod("up", "Net uplift");
    if r.rafter.is_some() {
        p.pod("rafter", "Rafter");
    }
    if r.ridge.is_some() {
        p.pod("ridge", "Ridge beam");
    }
    if r.ledger.is_some() {
        p.pod("ledger", "Ledger");
    }
    p.pod("result", "Result");
    let ends = i.kind.ends();

    let mut copy = i.clone();
    for (id, symbol, label, unit, at) in READS {
        p.input("frame", id, symbol, label, *at(&mut copy), unit);
    }
    p.worked("frame", "cos", "cosθ", "Cosine of the slope", r.cos, "");
    p.compute(Compute::formula("cos", "Cosine of the slope", "frame", "cos", &["rise"], "12/sqrt(144 + rise^2)"));
    let reads: Vec<&str> = READS.iter().map(|r| r.0).collect();

    // The two reactions, each a sum over the cases.
    let mut sum = |pod: &str, what: &str, x: &str, c: usize, end: usize, why: &str| {
        let t = terms(r, c, end);
        let mut makes = Vec::new();
        for (j, (id, name, sym)) in SUM.iter().enumerate() {
            p.worked(pod, &format!("k{x}{id}"), &format!("k{sym}"), &format!("Factor on {name}"), t[j].0, "");
            makes.push(format!("k{x}{id}"));
        }
        for (j, (id, name, sym)) in SUM.iter().enumerate() {
            p.worked(pod, &format!("R{x}{id}"), &format!("R{sym}"), &format!("Reaction from {name}, unfactored"), t[j].1, "lb");
            makes.push(format!("R{x}{id}"));
        }
        let m: Vec<&str> = makes.iter().map(String::as_str).collect();
        p.compute(
            Compute::sealed(&format!("statics{x}"), &format!("{what}: the governing combination"), pod, &m, &reads, why)
                .uses("the overhangs, attic, overbuild, unbalanced, drift and sliding loads entered")
                .uses("the adopted ASCE 7 edition")
                .cite(CodeRef::new(ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone()), "2.4.1")),
        );
        let expr = SUM.iter().map(|(id, ..)| format!("k{x}{id}*R{x}{id}")).collect::<Vec<_>>().join(" + ");
        (makes, expr)
    };
    let (ed, eu) = (worst_down(i, r), worst_up(i, r));
    let why = "Works out both reactions of every load case with its overhangs and tapered loads, tries every ASD combination with every arrangement of snow and wind, and gives the one that governs.";
    let (rd, xd) = sum("down", "Down", "d", r.down[ed], ed, why);
    let (ru, xu) = sum("up", "Up", "u", r.up[eu], eu, why);
    let c = &r.combos[r.down[ed]];
    let down = [c.low, c.high][ed];
    fn slice(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }
    p.worked("down", "Rdown", "R", &format!("Largest reaction, {}", ends[ed]), down, "lb").note(c.name.clone());
    p.compute(Compute::formula("rdown", "Largest downward reaction", "down", "Rdown", &slice(&rd), &xd));
    let mut ratios: Vec<String> = Vec::new();
    let item = |name: &str| r.item(name);

    if let Some(it) = item("Bearing on the plate") {
        p.worked("down", "bb", "b", "Width that bears", r.bearing_b, "in");
        p.compute(Compute::sealed("bears", "Width that bears", "down", &["bb"], &[], "1.5 in for each ply.").uses("the number of plies"));
        p.input("down", "lb", "ℓb", "Bearing length", i.seat_in, "in");
        p.worked("down", "Fcp", "Fc⊥", "Bearing stress allowed on the plate", r.fc_perp, "psi");
        p.compute(Compute::sealed("fcp", "Bearing value of the plate", "down", &["Fcp"], &[], "Reads Fc⊥ of a No.2 plate from Table 4A, or takes the engineer's.").uses("the plate species").cite(nds("Table 4A")));
        p.worked("down", "fcp", "fc⊥", "Bearing stress", it.demand, "psi");
        p.compute(Compute::formula("fc", "Bearing stress", "down", "fcp", &["Rdown", "bb", "lb"], "max(Rdown, 0)/(bb*lb)").cite(nds("3.10.2")));
        p.result("down", "uBear", "ratio", "Bearing on the plate", it.ratio, "");
        p.compute(Compute::formula("uBear", "Bearing check", "down", "uBear", &["fcp", "Fcp"], "fcp/Fcp").cite(nds("3.10.2")));
        ratios.push("uBear".into());
    }

    let up = r.uplift[eu];
    p.worked("up", "Rup", "U", &format!("Net uplift, {}", ends[eu]), up, "lb").note(r.combos[r.up[eu]].name.clone());
    p.compute(Compute::formula("rup", "Net uplift", "up", "Rup", &slice(&ru), &format!("max(0, -({xu}))")));
    if let Some(it) = item("Uplift tie") {
        p.worked("up", "T", "T", "Allowable uplift of one tie", r.tie.up, "lb").note(r.tie.model.clone());
        p.compute(Compute::sealed("tie", "The tie", "up", &["T"], &["Rup"], "Takes the lightest tie of the maker's table that holds the uplift and any lateral load, or the tie picked, and reads its 160 column.").uses("the tie, plies and species picked, and the lateral loads on it"));
        p.input("up", "nT", "n", "Ties on each member", r.tie.each, "");
        p.worked("up", "lat", "Σ F/F′", "Lateral part of the unity equation", it.ratio - up / (r.tie.up * r.tie.each), "");
        p.compute(Compute::sealed("lat", "Lateral loads on the tie", "up", &["lat"], &["nT"], "F1 over its allowable load plus F2 over its own, each for n ties. 0 when the ties take no lateral load.").uses("the lateral loads entered and the tie's F1 and F2"));
        p.result("up", "uTie", "ratio", "Uplift tie", it.ratio, "");
        p.compute(Compute::formula("uTie", "Tie check (unity equation)", "up", "uTie", &["Rup", "T", "nT", "lat"], "Rup/(T*nT) + lat"));
        ratios.push("uTie".into());
    }

    rafter_page(&mut p, i, r, &reads, &mut ratios);

    if let Some(k) = &r.ridge {
        p.input("ridge", "Lr_span", "Lr", "Ridge beam span", k.span_ft, "ft");
        p.worked("ridge", "wR", "w", "Line load, governing combination", k.w_total, "plf").note(k.combo.clone());
        p.worked("ridge", "uRidgeAll", "ratio", "Largest ratio of the wood beam check", k.ratio, "").note(k.label.clone());
        let mut rr = reads.clone();
        rr.push("Lr_span");
        p.compute(Compute::sealed("ridge", "Ridge beam section", "ridge", &["wR", "uRidgeAll"], &rr, "Takes the rafters' top reactions as line loads, runs the wood beam check on each stock size and keeps the lightest that passes.").uses("the ridge material, bearing and depth limit").cite(nds("3.3")).cite(nds("3.4")).cite(nds("3.5")));
        p.worked("ridge", "MR", "M", "Moment", k.w_total * k.span_ft * k.span_ft / 8.0, "lb·ft");
        p.compute(Compute::formula("MR", "Moment of the ridge beam", "ridge", "MR", &["wR", "Lr_span"], "wR*Lr_span^2/8"));
        p.result("ridge", "uRidge", "ratio", "Ridge beam", k.ratio, "");
        p.compute(Compute::formula("uRidge", "Ridge beam check", "ridge", "uRidge", &["uRidgeAll"], "uRidgeAll/1"));
        ratios.push("uRidge".into());
    }

    if let Some(k) = &r.ledger {
        p.worked("ledger", "Z", "Z", "One nail, lateral, CD = 1", k.z, "lb");
        p.compute(Compute::sealed("nail", "Ledger nail value", "ledger", &["Z"], &[], "The least of the six NDS yield modes through the ledger into the stud, or the engineer's fastener value.").uses("the nail, sheathing thickness and species").cite(nds("Table 12.3.1A")));
        p.worked("ledger", "Pst", "P", "Load at a stud, down", k.down, "lb");
        p.worked("ledger", "Ust", "Pu", "Load at a stud, up", k.up, "lb");
        p.worked("ledger", "nn", "n", "Nails in each stud", k.per_stud, "");
        p.worked("ledger", "CDl", "CD", "Load duration, down", k.cd, "");
        p.compute(Compute::sealed("stud_load", "Load at each stud and its nails", "ledger", &["Pst", "Ust", "nn", "CDl"], &reads, "The jack's top reaction shared by stud spacing over jack spacing, down and up, and the nails that needs (or the number entered).").uses("the stud spacing").cite(nds("Table 2.3.2")));
        if let (Some(a), Some(b)) = (item("Ledger nails, down"), item("Ledger nails, uplift")) {
            p.worked("ledger", "CDwl", "CD", "Load duration, wind", b.capacity / (k.per_stud * k.z), "");
            p.compute(Compute::sealed("cdw", "Load duration for wind", "ledger", &["CDwl"], &[], "CD for ten minutes from Table 2.3.2, or the engineer's.").cite(nds("Table 2.3.2")));
            p.result("ledger", "uLd", "ratio", "Ledger nails, down", a.ratio, "");
            p.compute(Compute::formula("uLd", "Ledger nails, down", "ledger", "uLd", &["Pst", "nn", "Z", "CDl"], "Pst/(nn*Z*CDl)").cite(nds("Table 11.3.1")));
            p.result("ledger", "uLu", "ratio", "Ledger nails, uplift", b.ratio, "");
            p.compute(Compute::formula("uLu", "Ledger nails, uplift", "ledger", "uLu", &["Ust", "nn", "Z", "CDwl"], "Ust/(nn*Z*CDwl)").cite(nds("Table 11.3.1")));
            p.worked("ledger", "need", "need", "Depth of the jack's cut end", k.need, "in");
            p.worked("ledger", "dl", "d", "Depth of the ledger", k.d, "in").note(k.nominal.clone());
            p.compute(Compute::sealed("depth", "Ledger size", "ledger", &["need", "dl"], &["cos"], "The jack's plumb cut, or the heel entered for a manufactured jack, and the least 2x that covers it.").uses("the jack size"));
            ratios.extend(["uLd".into(), "uLu".into()]);
            if let Some(d) = item("Ledger depth") {
                p.result("ledger", "uLz", "ratio", "Ledger depth", d.ratio, "");
                p.compute(Compute::formula("uLz", "Ledger depth", "ledger", "uLz", &["need", "dl"], "need/dl"));
                ratios.push("uLz".into());
            }
        }
    }

    let read = slice(&ratios);
    p.result("result", "ratio", "ratio", "Governing ratio", r.ratio, "");
    p.compute(Compute::formula("governs", "Governing ratio", "result", "ratio", &read, &format!("max({}, 0)", ratios.join(", "))));
    p
}

fn rafter_page(p: &mut Page, i: &RoofInput, r: &RoofResult, reads: &[&str], ratios: &mut Vec<String>) {
    let Some(k) = &r.rafter else { return };
    let g = "rafter";
    let item = |name: &str| r.item(name);
    for (id, sym, label, v, unit) in [("b", "b", "Width", k.b, "in"), ("d", "d", "Depth", k.d, "in"), ("Fb", "Fb", "Bending value", k.fb, "psi"), ("Fv", "Fv", "Shear value", k.fv, "psi"), ("Emin", "Emin", "Modulus for stability", k.e_min, "psi"), ("CF", "CF", "Size factor", k.cf, ""), ("Cr", "Cr", "Repetitive member factor", k.cr, "")] {
        p.worked(g, id, sym, label, v, unit);
    }
    p.compute(Compute::sealed("section", "Section and lumber values", g, &["b", "d", "Fb", "Fv", "Emin", "CF", "Cr"], &["s"], "Dressed size, Table 4A or 4B values and size factor of the rafter, and Cr for its spacing; or the engineer's.").uses("the size, species and grade").cite(nds("Table 4A")).cite(nds("4.3.9")));
    let made = ["M", "CDm", "Vb", "CDb", "Vt", "CDt", "dL", "dT", "Mu", "CDu", "Mt", "CDtl"];
    for (id, sym, label, v, unit) in [
        ("M", "M", "Largest sagging moment", k.m, "lb·ft"),
        ("CDm", "CD", "Its load duration factor", k.m_cd, ""),
        ("Vb", "V", "Shear at the birdsmouth", k.v_low, "lb"),
        ("CDb", "CD", "Its load duration factor", k.v_low_cd, ""),
        ("Vt", "V", "Shear at the top", k.v_high, "lb"),
        ("CDt", "CD", "Its load duration factor", k.v_high_cd, ""),
        ("dL", "ΔL", "Live deflection", k.live_in, "in"),
        ("dT", "ΔT", "Total deflection", k.total_in, "in"),
        ("Mu", "Mu", "Uplift moment", k.m_up, "lb·ft"),
        ("CDu", "CD", "Its load duration factor", k.cd_up, ""),
        ("Mt", "Mt", "Moment of the tail at the wall", k.m_tail, "lb·ft"),
        ("CDtl", "CD", "Its load duration factor", k.m_tail_cd, ""),
    ] {
        p.worked(g, id, sym, label, v, unit);
    }
    p.compute(Compute::sealed("forces", "Moment, shear and deflection", g, &made, reads, "Cuts the rafter at 240 places under every combination, wind square to the slope, and keeps the worst of each over its CD. Deflection integrates the moment diagram twice.").uses("the loads entered, the section and E").cite(nds("3.3")).cite(nds("3.5")).cite(nds("Table 2.3.2")));
    p.worked(g, "Sx", "S", "Section modulus", k.s, "in³");
    p.compute(Compute::formula("Sx", "Section modulus", g, "Sx", &["b", "d"], "b*d^2/6"));

    let bend = item("Rafter bending").expect("a rafter has a bending check");
    p.worked(g, "fb", "fb", "Bending stress", bend.demand, "psi");
    p.compute(Compute::formula("fb", "Bending stress", g, "fb", &["M", "Sx"], "12*M/Sx").cite(nds("3.3")));
    p.worked(g, "Fbp", "Fb′", "Adjusted bending value", k.fb_adj, "psi");
    p.compute(Compute::formula("Fbp", "Adjusted bending value", g, "Fbp", &["Fb", "CDm", "CF", "Cr"], "Fb*CDm*CF*Cr").cite(nds("Table 4.3.1")));
    p.result(g, "uM", "ratio", "Rafter bending", bend.ratio, "");
    p.compute(Compute::formula("uM", "Rafter bending", g, "uM", &["fb", "Fbp"], "fb/Fbp"));

    p.input(g, "seat", "seat", "Birdsmouth seat cut", i.cut_in, "in");
    p.worked(g, "notch", "cut", "Depth of the cut, square to the rafter", k.notch, "in");
    p.compute(Compute::formula("notch", "Depth of the birdsmouth", g, "notch", &["seat", "cos"], "seat*sqrt(max(0, 1 - cos^2))"));
    p.worked(g, "dn", "dn", "Depth left", k.dn, "in");
    p.compute(Compute::formula("dn", "Depth left at the birdsmouth", g, "dn", &["d", "notch"], "d - notch"));
    p.result(g, "uN", "ratio", "Birdsmouth depth", item("Birdsmouth depth").map_or(0.0, |x| x.ratio), "");
    p.compute(Compute::formula("uN", "Birdsmouth depth", g, "uN", &["notch", "d"], "4*notch/d").cite(nds("4.4.3")));
    p.worked(g, "Vr", "Vr′", "Shear allowed at the birdsmouth", item("Shear at the birdsmouth").map_or(0.0, |x| x.capacity), "lb");
    p.compute(Compute::formula("Vr", "Shear allowed at the birdsmouth", g, "Vr", &["Fv", "CDb", "b", "dn", "d"], "2/3*Fv*CDb*b*dn*(dn/d)^2").cite(nds("Eq. 3.4-3")).cite(nds("3.4.3.2")));
    p.result(g, "uVb", "ratio", "Shear at the birdsmouth", item("Shear at the birdsmouth").map_or(0.0, |x| x.ratio), "");
    p.compute(Compute::formula("uVb", "Shear at the birdsmouth", g, "uVb", &["Vb", "Vr"], "Vb/Vr"));
    p.result(g, "uVt", "ratio", "Shear at the top", item("Shear at the top").map_or(0.0, |x| x.ratio), "");
    p.compute(Compute::formula("uVt", "Shear at the top", g, "uVt", &["Vt", "Fv", "CDt", "b", "d"], "1.5*Vt/(b*d)/(Fv*CDt)").cite(nds("Eq. 3.4-2")));
    for (id, nid, what, n, at) in [("uL", "nL", "Rafter live deflection", i.live_limit, "dL"), ("uT", "nTt", "Rafter total deflection", i.total_limit, "dT")] {
        p.input(g, nid, "n", &format!("{what} limit, L over"), n, "");
        p.result(g, id, "ratio", what, item(what).map_or(0.0, |x| x.ratio), "");
        p.compute(Compute::formula(id, what, g, id, &[at, nid, "L", "cos"], &format!("{at}*{nid}*cos/(12*L)")).cite(nds("3.5")));
    }
    ratios.extend(["uM", "uN", "uVb", "uVt", "uL", "uT"].map(String::from));
    if let Some(it) = item("Rafter tail") {
        p.result(g, "uTl", "ratio", "Rafter tail", it.ratio, "");
        p.compute(Compute::formula("uTl", "Rafter tail", g, "uTl", &["Mt", "b", "dn", "Fb", "CDtl", "CF", "Cr"], "12*Mt/(b*dn^2/6)/(Fb*CDtl*CF*Cr)").cite(nds("3.3")));
        ratios.push("uTl".into());
    }
    if let Some(it) = item("Rafter bending in uplift") {
        p.worked(g, "lu", "ℓu", "Bottom edge unbraced length", k.lu_up_ft, "ft");
        p.compute(Compute::sealed("lu", "Bottom edge unbraced length", g, &["lu"], &["L", "cos"], "The whole sloped length, or the engineer's.").cite(nds("4.4.1")));
        p.worked(g, "le", "ℓe", "Effective length", k.le_in, "in");
        p.compute(Compute::formula("le", "Effective length", g, "le", &["lu", "d"], "if(12*lu/d < 7, 2.06*12*lu, 1.63*12*lu + 3*d)").cite(nds("Table 3.3.3")));
        p.worked(g, "Fbs", "Fb*", "Fb with every factor but CL", k.fb_star_up, "psi");
        p.compute(Compute::formula("Fbs", "Fb* in uplift", g, "Fbs", &["Fb", "CDu", "CF", "Cr"], "Fb*CDu*CF*Cr").cite(nds("Table 4.3.1")));
        if k.le_in > 0.0 {
            p.worked(g, "RB", "RB", "Slenderness ratio", k.rb, "");
            p.compute(Compute::formula("RB", "Slenderness ratio", g, "RB", &["le", "d", "b"], "sqrt(le*d/b^2)").implements(nds("Eq. 3.3-5")));
            p.worked(g, "FbE", "FbE", "Critical buckling value", k.fbe, "psi");
            p.compute(Compute::formula("FbE", "Critical buckling value", g, "FbE", &["Emin", "RB"], "1.20*Emin/RB^2").cite(nds("Eq. 3.3-6")));
            p.worked(g, "CL", "CL", "Beam stability factor", k.cl, "");
            p.compute(Compute::formula("CL", "Beam stability factor", g, "CL", &["FbE", "Fbs"], "(1 + FbE/Fbs)/1.9 - sqrt(((1 + FbE/Fbs)/1.9)^2 - (FbE/Fbs)/0.95)").implements(nds("Eq. 3.3-6")));
        } else {
            p.worked(g, "CL", "CL", "Beam stability factor", k.cl, "");
            p.compute(Compute::sealed("CL", "Beam stability factor", g, &["CL"], &["lu"], "1.0: the bottom edge is held.").cite(nds("3.3.3")));
        }
        p.result(g, "uUp", "ratio", "Rafter bending in uplift", it.ratio, "");
        p.compute(Compute::formula("uUp", "Rafter bending in uplift", g, "uUp", &["Mu", "Sx", "Fbs", "CL"], "12*Mu/Sx/(Fbs*CL)").cite(nds("3.3.3")));
        ratios.push("uUp".into());
        if let Some(it) = item("Slenderness in uplift") {
            p.result(g, "uRB", "ratio", "Slenderness in uplift", it.ratio, "");
            p.compute(Compute::formula("uRB", "Slenderness in uplift", g, "uRB", &["RB"], "RB/50").cite(nds("3.3.3")));
            ratios.push("uRB".into());
        }
    }
    if let (Some(h), Some(a), Some(b)) = (&r.hanger, item("Hanger, down"), item("Hanger, uplift")) {
        p.worked(g, "Rt", "R", "Top reaction, down", a.demand, "lb");
        p.worked(g, "Ut", "U", "Top reaction, up", b.demand, "lb");
        p.compute(Compute::sealed("top", "Reactions at the top", g, &["Rt", "Ut"], reads, "The top reaction that uses the most of the hanger at its own load duration, and the net uplift there.").uses("the loads entered"));
        p.worked(g, "Hd", "Hdn", "Hanger, down", h.down, "lb").note(h.model.clone());
        p.worked(g, "Hu", "Hup", "Hanger, uplift", h.up, "lb");
        p.compute(Compute::sealed("hanger", "Hanger value", g, &["Hd", "Hu"], reads, "Reads the maker's table for the rafter size at the load duration of the combination, or takes the engineer's.").uses("the rafter size and species"));
        p.result(g, "uHd", "ratio", "Hanger, down", a.ratio, "");
        p.compute(Compute::formula("uHd", "Hanger, down", g, "uHd", &["Rt", "Hd"], "Rt/Hd"));
        p.result(g, "uHu", "ratio", "Hanger, uplift", b.ratio, "");
        p.compute(Compute::formula("uHu", "Hanger, uplift", g, "uHu", &["Ut", "Hu"], "Ut/Hu"));
        ratios.extend(["uHd".into(), "uHu".into()]);
    }
}

/// The Rust inside the page's sealed nodes: each runs the sheet's own check
/// with the numbers the page gives it.
pub fn kernels(i: &RoofInput, _r: &RoofResult) -> Kernels {
    let mut k = Kernels::new();
    let base = i.clone();
    let mut add = |node: &str, take: fn(&RoofInput, &RoofResult) -> Option<Vec<f64>>| {
        let base = base.clone();
        let node_name = node.to_string();
        k.add(node, move |reads| {
            let mut i = base.clone();
            for (id, _, _, _, at) in READS {
                if let Ok(v) = reads.get(id) {
                    *at(&mut i) = v;
                }
            }
            if let Ok(v) = reads.get("Lr_span") {
                i.ridge_span_ft = v;
            }
            let r = check(&i)?;
            take(&i, &r).ok_or_else(|| format!("{node_name} has nothing to give"))
        });
    };
    add("staticsd", |i, r| Some(flat(terms(r, r.down[worst_down(i, r)], worst_down(i, r)))));
    add("staticsu", |i, r| Some(flat(terms(r, r.up[worst_up(i, r)], worst_up(i, r)))));
    add("bears", |_, r| Some(vec![r.bearing_b]));
    add("fcp", |_, r| Some(vec![r.fc_perp]));
    add("tie", |_, r| Some(vec![r.tie.up]));
    add("lat", |i, r| r.item("Uplift tie").map(|it| vec![it.ratio - r.uplift[worst_up(i, r)] / (r.tie.up * r.tie.each)]));
    if i.sizes_member() {
        add("section", |_, r| r.rafter.as_ref().map(|k| vec![k.b, k.d, k.fb, k.fv, k.e_min, k.cf, k.cr]));
        add("forces", |_, r| r.rafter.as_ref().map(|k| vec![k.m, k.m_cd, k.v_low, k.v_low_cd, k.v_high, k.v_high_cd, k.live_in, k.total_in, k.m_up, k.cd_up, k.m_tail, k.m_tail_cd]));
        add("lu", |_, r| r.rafter.as_ref().map(|k| vec![k.lu_up_ft]));
        add("CL", |_, r| r.rafter.as_ref().map(|k| vec![k.cl]));
        add("top", |_, r| Some(vec![r.item("Hanger, down")?.demand, r.item("Hanger, uplift")?.demand]));
        add("hanger", |_, r| r.hanger.as_ref().map(|h| vec![h.down, h.up]));
    }
    add("ridge", |_, r| r.ridge.as_ref().map(|k| vec![k.w_total, k.ratio]));
    add("nail", |_, r| r.ledger.as_ref().map(|k| vec![k.z]));
    add("stud_load", |_, r| r.ledger.as_ref().map(|k| vec![k.down, k.up, k.per_stud, k.cd]));
    add("cdw", |_, r| r.ledger.as_ref().and_then(|k| Some(vec![r.item("Ledger nails, uplift")?.capacity / (k.per_stud * k.z)])));
    add("depth", |_, r| r.ledger.as_ref().map(|k| vec![k.need, k.d]));
    k
}
