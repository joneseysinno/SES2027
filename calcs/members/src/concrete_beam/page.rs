//! The concrete beam page as a bigraph (ADR 0100; plan stage F, concrete
//! family).
//!
//! Section, Whitney block, φ from strain, As,min, all of one-way shear
//! (Table 22.5.5.1, Av,min, spacing, the Vs cap) and the Ie deflection are
//! formula nodes, several checked against the code library's own
//! equations. One sealed node holds the Rust that turns the loads into the
//! factored moment and shear (load combinations, arching on a lintel).

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::Kernels;
use ses_calc::page::{CodeRef, Compute, Page};
use ses_concrete::beam::{StiffnessBasis, demands, immediate_deflection_with, own};
use ses_concrete::{ConcreteBeamInput, ConcreteBeamResult};

use super::ID;

const ACI: &str = "ACI 318-19";

fn aci(loc: &str) -> CodeRef {
    CodeRef::new(ACI, loc)
}

/// The page of a stored run; `None` when the input or result does not read.
pub fn page(input: &Value, outcome: &Outcome) -> Option<Page> {
    let i: ConcreteBeamInput = serde_json::from_value(input.clone()).ok()?;
    let r: ConcreteBeamResult = serde_json::from_value(outcome.result.clone()).ok()?;
    Some(page_of(&i, &r))
}

fn stirrups(i: &ConcreteBeamInput) -> bool {
    i.stirrup_spacing_in > 0.0 && i.stirrup_legs > 0.0
}

/// A value the sheet works out by `how`, or the engineer's own typed one.
#[allow(clippy::too_many_arguments)]
fn set_or(p: &mut Page, pod: &str, id: &str, symbol: &str, label: &str, typed: Option<f64>, value: f64, unit: &str, how: Compute) {
    if typed.is_some() {
        p.input(pod, id, symbol, &format!("{label}, set by the engineer"), value, unit);
    } else {
        p.worked(pod, id, symbol, label, value, unit);
        p.compute(how);
    }
}

pub fn page_of(i: &ConcreteBeamInput, r: &ConcreteBeamResult) -> Page {
    let st = stirrups(i);
    let o = &i.own;
    let fyt = o.fyt.unwrap_or(i.fy);
    let d = r.d_in;
    let as_ = r.as_in2;
    let [mu, vu, ws, wsus] = demands(i, d).unwrap_or([f64::NAN; 4]);
    let mut p = Page::new(ID);
    p.pod("section", "Section")
        .pod("loads", "Span and loads")
        .pod("flexure", "Flexural strength")
        .pod("steel", "Minimum steel")
        .pod("shear", "One-way shear")
        .pod("deflection", "Deflection")
        .pod("result", "Result");

    // Section (20.5.1.3).
    p.input("section", "bw", "b", "Width", i.b_in, "in");
    p.input("section", "h", "h", "Overall height", i.h_in, "in");
    p.input("section", "cv", "cover", "Clear cover", i.cover_in, "in");
    p.input("section", "ds", "ds", "Stirrup diameter (0: none)", if st { i.stirrup.dia() } else { 0.0 }, "in");
    p.input("section", "db", "db", &format!("Diameter of a {}", i.bar.label()), i.bar.dia(), "in");
    p.input("section", "nb", "n", "Tension bars", i.bar_count, "");
    p.input("section", "Ab", "Ab", "Area of one bar", i.bar.area(), "in²");
    p.input("section", "fc", "f′c", "Concrete strength", i.fc, "psi");
    p.input("section", "fy", "fy", "Steel yield (bars and stirrups)", i.fy, "psi");
    set_or(&mut p, "section", "d", "d", "Effective depth", o.d_in, d, "in", Compute::formula("d", "Effective depth", "section", "d", &["h", "cv", "ds", "db"], "h - cv - ds - db/2").cite(aci("20.5.1.3")));
    p.worked("section", "As", "As", "Tension steel", as_, "in²");
    p.compute(Compute::formula("As", "Tension steel", "section", "As", &["nb", "Ab"], "nb*Ab"));

    // Span and loads.
    p.input("loads", "L", "L", "Span, centre to centre", i.span_ft, "ft");
    p.input("loads", "brg", "brg", "Bearing at each end (a lintel's; 0 for a beam)", if i.lintel { i.bearing_in.max(0.0) } else { 0.0 }, "in");
    p.worked("loads", "span", "L", "Span", r.span_in, "in");
    p.compute(Compute::formula("span", "Span in inches", "loads", "span", &["L"], "L*12"));
    p.worked("loads", "clear", "ℓn", "Clear span", r.clear_in, "in");
    p.compute(Compute::formula("clear", "Clear span", "loads", "clear", &["span", "brg"], "span - brg"));
    set_or(&mut p, "loads", "x", "x", "Where shear is taken, from the support centre", o.x_in, r.x_shear_in, "in", Compute::formula("x", "Critical section for shear", "loads", "x", &["brg", "d"], "brg/2 + d").cite(aci("9.4.3.2")));
    p.worked("loads", "Mu", "Mu", "Factored moment", mu, "lb·in");
    p.worked("loads", "Vu", "Vu", "Factored shear at the critical section", vu, "lb");
    p.worked("loads", "ws", "w", "Equivalent uniform service load (D + L + Lr + S)", ws, "plf");
    p.worked("loads", "wsus", "wD", "Equivalent uniform sustained load (dead, and the part of the rest that stays)", wsus, "plf");
    let asce = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    let what = if i.lintel {
        "Adds the lintel's weight and the wall above (or the arching triangle when the wall arches over the opening), the loads typed or linked, then takes the governing strength combination for Mu and Vu at x and the governing service combination for the deflection loads."
    } else {
        "Adds the loads typed or linked by case, then takes the governing strength combination for Mu and Vu at x and the governing service combination for the deflection loads."
    };
    let mut demand = Compute::sealed("demand", "Factored moment and shear", "loads", &["Mu", "Vu", "ws", "wsus"], &["L", "bw", "h", "d"], what)
        .uses("the loads by case, the part that stays, and the adopted ASCE 7 edition")
        .cite(CodeRef::new(asce.clone(), "2.3.1"))
        .cite(CodeRef::new(asce, "2.4.1"));
    if i.lintel {
        demand = demand.uses("the wall above and whether it arches").cite(CodeRef::new("TMS 402", "5.2.1.1"));
    }
    p.compute(demand);
    p.worked("loads", "Muk", "Mu", "Factored moment", r.mu_kip_ft, "kip·ft");
    p.compute(Compute::formula("Muk", "Factored moment in kip·ft", "loads", "Muk", &["Mu"], "Mu/12000"));
    p.worked("loads", "Vuk", "Vu", "Factored shear", r.vu_kip, "kip");
    p.compute(Compute::formula("Vuk", "Factored shear in kip", "loads", "Vuk", &["Vu"], "Vu/1000"));
    p.input("loads", "deepat", "ℓn/h", "Clear span over h at which a beam is deep", o.deep.unwrap_or(own::DEEP), "");
    p.result("loads", "deep_ratio", "limit/(ℓn/h)", "Deep beam: clear span over h against the limit", r.deep_ratio, "");
    p.compute(Compute::formula("deep", "Deep beam check", "loads", "deep_ratio", &["clear", "h", "deepat"], "if(clear/h <= deepat, max(deepat/(clear/h), 1.001), deepat/(clear/h))").cite(aci("9.9.1.1")));

    // Flexure (22.2, 21.2.2, 9.3.3.1).
    let b1 = if r.c_in > 0.0 { r.a_in / r.c_in } else { 0.85 };
    set_or(&mut p, "flexure", "b1", "β1", "Stress block factor", o.beta1, b1, "", Compute::formula("b1", "β1", "flexure", "b1", &["fc"], "if(fc <= 4000, 0.85, if(fc >= 8000, 0.65, 0.85 - 0.05*(fc - 4000)/1000))").cite(aci("Table 22.2.2.4.3")));
    p.worked("flexure", "a", "a", "Depth of the stress block", r.a_in, "in");
    p.compute(Compute::formula("a", "Depth of the stress block", "flexure", "a", &["As", "fy", "fc", "bw"], "As*fy/(0.85*fc*bw)").cite(aci("22.2.2.4.1")));
    p.worked("flexure", "c", "c", "Neutral axis depth", r.c_in, "in");
    p.compute(Compute::formula("c", "Neutral axis depth", "flexure", "c", &["a", "b1"], "a/b1"));
    p.worked("flexure", "et", "εt", "Net tensile strain", r.et, "");
    p.compute(Compute::formula("et", "Net tensile strain", "flexure", "et", &["d", "c"], "0.003*(d - c)/c"));
    p.worked("flexure", "ety", "εty", "Yield strain", i.fy / ses_concrete::ES, "");
    p.compute(Compute::formula("ety", "Yield strain", "flexure", "ety", &["fy"], "fy/29000000").cite(aci("20.2.2.2")));
    set_or(&mut p, "flexure", "phi", "φ", "Strength reduction factor", o.phi_m, r.phi_flexure, "", Compute::formula("phi", "φ from the strain", "flexure", "phi", &["et", "ety"], "if(et >= ety + 0.003, 0.9, if(et <= ety, 0.65, 0.65 + 0.25*(et - ety)/0.003))").cite(aci("Table 21.2.2")));
    p.worked("flexure", "Mn", "Mn", "Nominal moment strength", r.mn_kip_ft, "kip·ft");
    p.compute(Compute::formula("Mn", "Nominal moment strength", "flexure", "Mn", &["As", "fy", "d", "a"], "As*fy*(d - a/2)/12000").cite(aci("22.2")));
    p.worked("flexure", "phiMn", "φMn", "Design moment strength", r.phi_mn_kip_ft, "kip·ft");
    p.compute(Compute::formula("phiMn", "Design moment strength", "flexure", "phiMn", &["phi", "Mn"], "phi*Mn"));
    p.result("flexure", "flexure_ratio", "Mu/φMn", "Flexure", r.flexure_ratio, "");
    p.compute(Compute::formula("flexure_ratio", "Flexure check", "flexure", "flexure_ratio", &["Muk", "phiMn"], "Muk/phiMn"));
    p.input("flexure", "etmin", "εt,min", "Least net tensile strain of a beam", o.et_min.unwrap_or(own::ET_MIN), "");
    p.result("flexure", "strain_ratio", "εt,min/εt", "Net tensile strain against the least", r.strain_ratio, "");
    p.compute(Compute::formula("strain_ratio", "Beam strain limit", "flexure", "strain_ratio", &["etmin", "et"], "etmin/et").cite(aci("9.3.3.1")));

    // Minimum steel (9.6.1.2).
    set_or(&mut p, "steel", "Asmin", "As,min", "Minimum flexural steel", o.as_min, r.as_min_in2, "in²", Compute::formula("Asmin", "Minimum flexural steel", "steel", "Asmin", &["fc", "bw", "d", "fy"], "max(3*sqrt(fc)*bw*d/fy, 200*bw*d/fy)").cite(aci("9.6.1.2")));
    p.result("steel", "steel_ratio", "As,min/As", "Minimum steel", r.steel_ratio, "");
    p.compute(Compute::formula("steel_ratio", "Minimum steel check", "steel", "steel_ratio", &["Asmin", "As"], "Asmin/As"));

    // One-way shear (22.5, 9.6.3, 9.7.6.2.2).
    p.input("shear", "lambda", "λ", "Lightweight factor", o.lambda.unwrap_or(1.0), "");
    p.input("shear", "phiv", "φv", "Strength reduction factor for shear", o.phi_v.unwrap_or(0.75), "");
    p.input("shear", "Av", "Av", "Stirrup legs × leg area (0: none)", if st { i.stirrup_legs * i.stirrup.area() } else { 0.0 }, "in²");
    p.input("shear", "s", "s", "Stirrup spacing (0: none)", if st { i.stirrup_spacing_in } else { 0.0 }, "in");
    set_or(&mut p, "shear", "fyt", "fyt", "Stirrup yield", o.fyt, fyt, "psi", Compute::formula("fyt", "Stirrup yield", "shear", "fyt", &["fy"], "fy"));
    let root = i.fc.sqrt();
    let ls = o.lambda_s.unwrap_or_else(|| ses_concrete::shear::lambda_s(d));
    let rho_w = (as_ / (i.b_in * d)).max(0.0);
    let avs_has = if st { i.stirrup_legs * i.stirrup.area() / i.stirrup_spacing_in } else { 0.0 };
    let avs_min = (0.75 * root * i.b_in / fyt).max(50.0 * i.b_in / fyt);
    let vs = r.vs_kip * 1000.0;
    let vc = r.vc_kip * 1000.0;
    let phi_vc = o.phi_v.unwrap_or(0.75) * vc;
    let smax = if vs > 4.0 * root * i.b_in * d { (d / 4.0).min(12.0) } else { (d / 2.0).min(24.0) };
    for (id, sym, label, x, unit) in [
        ("rhow", "ρw", "Tension steel ratio", rho_w, ""),
        ("avs", "Av/s", "Stirrup area per inch", avs_has, "in²/in"),
        ("Avs", "Av,min/s", "Minimum stirrup area per inch", avs_min, "in²/in"),
        ("Vc", "Vc", "Concrete shear strength", vc, "lb"),
        ("Vs", "Vs", "Stirrup shear strength", vs, "lb"),
        ("Vsl", "8√f′c bw d", "Most Vs may be", 8.0 * root * i.b_in * d, "lb"),
        ("phiVc", "φVc", "Design concrete shear strength", phi_vc, "lb"),
        ("phiVn", "φVn", "Design shear strength", r.phi_vn_kip * 1000.0, "lb"),
        ("smax", "smax", "Largest stirrup spacing", smax, "in"),
        ("thr", "φVc or ½φVc", "Vu above which Av,min is required", if i.h_in <= 10.0 { phi_vc } else { 0.5 * phi_vc }, "lb"),
    ] {
        p.worked("shear", id, sym, label, x, unit);
    }
    set_or(&mut p, "shear", "lambda_s", "λs", "Size effect factor", o.lambda_s, ls, "", Compute::formula("lambda_s", "Size effect factor", "shear", "lambda_s", &["d"], "min(sqrt(2/(1 + d/10)), 1)").cite(aci("22.5.5.1.3")));
    p.compute(Compute::formula("rhow", "Tension steel ratio", "shear", "rhow", &["As", "bw", "d"], "max(As/(bw*d), 0)"));
    p.compute(Compute::formula("avs", "Stirrup area per inch", "shear", "avs", &["Av", "s"], "if(s > 0, Av/s, 0)"));
    p.compute(Compute::formula("Avs", "Minimum stirrup area per inch", "shear", "Avs", &["fc", "bw", "fyt"], "max(0.75*sqrt(fc)*bw/fyt, 50*bw/fyt)").implements(aci("Table 9.6.3.3")));
    p.compute(
        Compute::formula("Vc", "Concrete shear strength", "shear", "Vc", &["avs", "Avs", "lambda", "fc", "bw", "d", "lambda_s", "rhow"], "min(max(if(avs + 0.000000001 >= Avs, 2*lambda*sqrt(fc)*bw*d, 8*lambda_s*lambda*rhow^(1/3)*sqrt(fc)*bw*d), 0), 5*lambda*sqrt(fc)*bw*d)")
            .cite(aci("Table 22.5.5.1"))
            .cite(aci("22.5.5.1.1")),
    );
    p.compute(Compute::formula("Vs", "Stirrup shear strength", "shear", "Vs", &["Av", "fyt", "d", "s"], "if(s > 0, Av*fyt*d/s, 0)").cite(aci("22.5.8.5.3")));
    p.compute(Compute::formula("Vsl", "Vs cap", "shear", "Vsl", &["fc", "bw", "d"], "8*sqrt(fc)*bw*d").cite(aci("22.5.1.2")));
    p.compute(Compute::formula("phiVc", "Design concrete shear", "shear", "phiVc", &["phiv", "Vc"], "phiv*Vc"));
    p.compute(Compute::formula("phiVn", "Design shear strength", "shear", "phiVn", &["phiv", "Vc", "Vs"], "phiv*(Vc + Vs)").cite(aci("Table 21.2.1")));
    p.compute(Compute::formula("smax", "Largest stirrup spacing", "shear", "smax", &["Vs", "fc", "bw", "d"], "if(Vs > 4*sqrt(fc)*bw*d, min(d/4, 12), min(d/2, 24))").implements(aci("9.7.6.2.2")));
    p.compute(Compute::formula("thr", "Where Av,min starts", "shear", "thr", &["h", "phiVc"], "if(h <= 10, phiVc, 0.5*phiVc)").cite(aci("Table 9.6.3.1")));
    p.result("shear", "shear_ratio", "Vu/φVn", "Shear: strength, spacing, Vs cap and Av,min", r.shear_ratio, "");
    p.compute(
        Compute::formula("shear_ratio", "Shear check", "shear", "shear_ratio", &["Vu", "phiVn", "s", "smax", "Vs", "Vsl", "thr", "avs", "Avs"], "max(max(Vu, 0)/phiVn, if(s > smax + 0.000001, s/smax, 0), if(Vs > Vsl*(1 + 0.000000001), Vs/Vsl, 0), if(Vu > thr + 0.000001, if(avs + 0.000000001 >= Avs, 0, if(avs > 0, Avs/avs, 1/0)), 0))"),
    );

    // Deflection (19.2, 24.2).
    let basis = StiffnessBasis::of(i);
    let full = immediate_deflection_with(i.b_in, i.h_in, d, as_, i.fc, r.span_in, ws, &basis);
    let sus = immediate_deflection_with(i.b_in, i.h_in, d, as_, i.fc, r.span_in, wsus, &basis);
    p.input("deflection", "wc", "wc", "Unit weight of concrete", basis.wc, "pcf");
    p.input("deflection", "xi", "ξ", "Time-dependent factor", o.xi.unwrap_or(own::XI), "");
    p.input("deflection", "rhop", "ρ′", "Compression steel ratio at midspan", o.rho_prime.unwrap_or(0.0), "");
    p.input("deflection", "over", "L/Δ", "The limit is the span over this", o.deflection.unwrap_or(own::DEFLECTION), "");
    for (id, sym, label, x, unit) in [
        ("Ig", "Ig", "Gross moment of inertia", full.ig, "in⁴"),
        ("yt", "yt", "Centroid to tension face", i.h_in / 2.0, "in"),
        ("Mcr", "Mcr", "Cracking moment", full.mcr, "lb·in"),
        ("n", "n", "Modular ratio", full.n, ""),
        ("rho", "ρ", "Steel ratio", full.rho, ""),
        ("kd", "c", "Cracked neutral axis depth", full.c, "in"),
        ("Icr", "Icr", "Cracked moment of inertia", full.icr, "in⁴"),
        ("Ma", "Ma", "Service moment", full.ma, "lb·in"),
        ("Ie", "Ie", "Effective moment of inertia, service", full.ie, "in⁴"),
        ("dFull", "ΔD+L", "Immediate deflection, service", full.immediate_in, "in"),
        ("Mas", "MD", "Sustained moment", sus.ma, "lb·in"),
        ("Ies", "Ie,D", "Effective moment of inertia, sustained", sus.ie, "in⁴"),
        ("dSus", "ΔD", "Immediate deflection, sustained", sus.immediate_in, "in"),
        ("defl", "Δ", "Total deflection", r.deflection_in, "in"),
        ("lim", "limit", "Deflection limit", r.deflection_limit_in, "in"),
    ] {
        p.worked("deflection", id, sym, label, x, unit);
    }
    set_or(&mut p, "deflection", "Ec", "Ec", "Modulus of concrete", o.ec, full.ec, "psi", Compute::formula("Ec", "Modulus of concrete", "deflection", "Ec", &["wc", "fc"], "wc^1.5*33*sqrt(fc)").implements(aci("Eq. 19.2.2.1a")));
    set_or(&mut p, "deflection", "fr", "fr", "Modulus of rupture", o.fr, full.fr, "psi", Compute::formula("fr", "Modulus of rupture", "deflection", "fr", &["lambda", "fc"], "7.5*lambda*sqrt(fc)").implements(aci("Eq. 19.2.3.1")));
    p.compute(Compute::formula("Ig", "Gross moment of inertia", "deflection", "Ig", &["bw", "h"], "bw*h^3/12"));
    p.compute(Compute::formula("yt", "Centroid to tension face", "deflection", "yt", &["h"], "h/2"));
    p.compute(Compute::formula("Mcr", "Cracking moment", "deflection", "Mcr", &["fr", "Ig", "yt"], "fr*Ig/yt").implements(aci("Eq. 24.2.3.5a")));
    p.compute(Compute::formula("n", "Modular ratio", "deflection", "n", &["Ec"], "29000000/Ec"));
    p.compute(Compute::formula("rho", "Steel ratio", "deflection", "rho", &["As", "bw", "d"], "As/(bw*d)"));
    p.compute(Compute::formula("kd", "Cracked neutral axis", "deflection", "kd", &["n", "rho", "d"], "n*rho*d*(sqrt(1 + 2/(n*rho)) - 1)"));
    p.compute(Compute::formula("Icr", "Cracked moment of inertia", "deflection", "Icr", &["bw", "kd", "n", "As", "d"], "bw*kd^3/3 + n*As*(d - kd)^2"));
    p.compute(Compute::formula("Ma", "Service moment", "deflection", "Ma", &["ws", "span"], "ws*span^2/96"));
    p.compute(Compute::formula("Ie", "Effective moment of inertia", "deflection", "Ie", &["Ma", "Mcr", "Ig", "Icr"], "if(Ma <= 2/3*Mcr, Ig, Icr/(1 - (2/3*Mcr/Ma)^2*(1 - Icr/Ig)))").implements(aci("Table 24.2.3.5")));
    p.compute(Compute::formula("dFull", "Immediate deflection, service", "deflection", "dFull", &["ws", "span", "Ec", "Ie"], "5*(ws/12)*span^4/(384*Ec*Ie)"));
    p.compute(Compute::formula("Mas", "Sustained moment", "deflection", "Mas", &["wsus", "span"], "wsus*span^2/96"));
    p.compute(Compute::formula("Ies", "Effective moment of inertia, sustained", "deflection", "Ies", &["Mas", "Mcr", "Ig", "Icr"], "if(Mas <= 2/3*Mcr, Ig, Icr/(1 - (2/3*Mcr/Mas)^2*(1 - Icr/Ig)))").cite(aci("Table 24.2.3.5")));
    p.compute(Compute::formula("dSus", "Immediate deflection, sustained", "deflection", "dSus", &["wsus", "span", "Ec", "Ies"], "5*(wsus/12)*span^4/(384*Ec*Ies)"));
    p.compute(Compute::formula("defl", "Total deflection", "deflection", "defl", &["dFull", "xi", "rhop", "dSus"], "dFull + xi/(1 + 50*rhop)*dSus").cite(aci("24.2.4.1.3")));
    p.compute(Compute::formula("lim", "Deflection limit", "deflection", "lim", &["span", "over"], "span/over").cite(aci("Table 24.2.2")));
    p.result("deflection", "deflection_ratio", "Δ/limit", "Deflection", r.deflection_ratio, "");
    p.compute(Compute::formula("deflection_ratio", "Deflection check", "deflection", "deflection_ratio", &["defl", "lim"], "defl/lim"));

    let worst = [r.flexure_ratio, r.shear_ratio, r.steel_ratio, r.strain_ratio, r.deflection_ratio, r.deep_ratio].into_iter().fold(0.0, f64::max);
    p.result("result", "ratio", "ratio", "Governing ratio", worst, "");
    p.compute(Compute::formula("governs", "Governing ratio", "result", "ratio", &["flexure_ratio", "shear_ratio", "steel_ratio", "strain_ratio", "deflection_ratio", "deep_ratio"], "max(flexure_ratio, shear_ratio, steel_ratio, strain_ratio, deflection_ratio, deep_ratio)"));
    p
}

/// The Rust inside the concrete beam page's sealed node.
pub fn kernels(i: &ConcreteBeamInput) -> Kernels {
    let mut k = Kernels::new();
    let i = i.clone();
    k.add("demand", move |r| {
        let mut t = i.clone();
        t.span_ft = r.get("L")?;
        t.b_in = r.get("bw")?;
        t.h_in = r.get("h")?;
        Ok(demands(&t, r.get("d")?)?.to_vec())
    });
    k
}
