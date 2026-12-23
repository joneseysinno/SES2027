//! The concrete column page as a bigraph (ADR 0100; plan stage F, concrete
//! family).
//!
//! Section, slenderness, EI, Pc and the moment magnifier of the governing
//! combination, shear with axial load, steel ratio, bar spacing and ties or
//! spiral are formula nodes; Ec, EIeff and Pc are checked against the
//! ACI 318-19 library. Sealed nodes hold the Rust: the bar layout, the dead
//! load at the base, the combinations (each run as `check_column` runs it)
//! and the P–M diagram, which is a curve, not one formula.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::Kernels;
use ses_calc::page::{CodeRef, Compute, Page};
use ses_concrete::column::own::{Basis, lightweight};
use ses_concrete::column::{
    ColumnCombo, ConcreteColumnInput, ConcreteColumnResult, Shape, Transverse, check_column, interaction, pm_ratio, section,
};

use super::ID;

fn aci(loc: &str) -> CodeRef {
    CodeRef::new("ACI 318-19", loc)
}

/// The page of a stored run; `None` when the input or result does not read.
pub fn page(input: &Value, outcome: &Outcome) -> Option<Page> {
    let i: ConcreteColumnInput = serde_json::from_value(input.clone()).ok()?;
    let r: ConcreteColumnResult = serde_json::from_value(outcome.result.clone()).ok()?;
    page_of(&i, &r)
}

fn last_max<'a>(c: &'a [ColumnCombo], key: impl Fn(&ColumnCombo) -> f64) -> Option<&'a ColumnCombo> {
    c.iter().max_by(|a, b| key(a).total_cmp(&key(b)))
}

/// The shear combination `check_column` picks: the largest Vu/φVn.
fn shear_combo(i: &ConcreteColumnInput, r: &ConcreteColumnResult) -> Option<ColumnCombo> {
    let s = &r.section;
    let basis = Basis::of(i);
    let (bw, dv) = Basis::shear(i, s);
    let vs = if i.tie_spacing_in > 0.0 { basis.legs * i.tie.area() * basis.fyt.min(60_000.0) * dv / i.tie_spacing_in } else { 0.0 };
    let phi_vn = |c: &ColumnCombo| {
        let nu = (c.pu * 1000.0 / (6.0 * s.ag)).min(0.05 * i.fc);
        basis.phi_v * (((2.0 * basis.lambda * i.fc.sqrt() + nu) * bw * dv).max(0.0) + vs) / 1000.0
    };
    last_max(&r.combos, |c| c.vu / phi_vn(c)).cloned()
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

pub fn page_of(i: &ConcreteColumnInput, r: &ConcreteColumnResult) -> Option<Page> {
    let s = &r.section;
    let round = i.shape == Shape::Round;
    let (basis, o) = (Basis::of(i), &i.own);
    let gs = last_max(&r.combos, |c| c.ratio)?;
    let gw = last_max(&r.combos, |c| c.ratio_weak)?;
    let gv = shear_combo(i, r)?;
    let mut p = Page::new(ID);
    p.pod("section", "Section")
        .pod("loads", "Loads")
        .pod("slender", "Slenderness")
        .pod("magnify", "Moment magnification")
        .pod("strength", "Axial and bending")
        .pod("shear", "Shear")
        .pod("detail", "Steel, bars and ties")
        .pod("result", "Result");

    // Section.
    p.input("section", "round", "round", "Round section (1) or rectangular (0)", if round { 1.0 } else { 0.0 }, "");
    p.input("section", "b", "b", if round { "Diameter" } else { "Width" }, s.b, "in");
    p.input("section", "h", "h", if round { "Diameter" } else { "Depth (bending axis)" }, s.h, "in");
    p.input("section", "cv", "cover", "Clear cover to the ties", i.cover_in, "in");
    p.input("section", "db", "db", "Bar diameter", i.bar.dia(), "in");
    p.input("section", "Ab", "Ab", "Area of one bar", i.bar.area(), "in²");
    p.input("section", "dt", "dt", "Tie or spiral diameter", i.tie.dia(), "in");
    p.input("section", "fc", "f′c", "Concrete strength", i.fc, "psi");
    p.input("section", "fy", "fy", "Steel yield", i.fy, "psi");
    p.input("section", "fyt", "fyt", "Yield of the ties or spiral", basis.fyt, "psi");
    p.worked("section", "Ag", "Ag", "Gross area", s.ag, "in²");
    p.compute(Compute::formula("Ag", "Gross area", "section", "Ag", &["round", "b", "h"], "if(round > 0, pi*h^2/4, b*h)"));
    p.worked("section", "Ig", "Ig", "Gross moment of inertia, bending axis", s.ig, "in⁴");
    p.compute(Compute::formula("Ig", "Gross moment of inertia", "section", "Ig", &["round", "b", "h"], "if(round > 0, pi*h^4/64, b*h^3/12)"));
    p.worked("section", "Igw", "Ig,w", "Gross moment of inertia, other axis", if round { s.ig } else { s.h * s.b.powi(3) / 12.0 }, "in⁴");
    p.compute(Compute::formula("Igw", "Gross moment of inertia, other axis", "section", "Igw", &["round", "Ig", "b", "h"], "if(round > 0, Ig, h*b^3/12)"));
    p.worked("section", "tb", "to bar", "Face to bar centre", s.to_bar, "in");
    p.compute(Compute::formula("tb", "Face to bar centre", "section", "tb", &["cv", "dt", "db"], "cv + dt + db/2"));
    let clear = {
        let mut m = f64::INFINITY;
        for (a, x) in s.bars.iter().enumerate() {
            for y in s.bars.iter().skip(a + 1) {
                m = m.min(((x.x - y.x).powi(2) + (x.y - y.y).powi(2)).sqrt());
            }
        }
        m - i.bar.dia()
    };
    p.worked("section", "nbars", "n", "Bars", s.bars.len() as f64, "");
    p.worked("section", "clr", "clear", "Least clear space between bars", clear, "in");
    p.compute(Compute::sealed("layout", "Bar layout", "section", &["nbars", "clr"], &["b", "h", "tb", "db"], "Places the bars evenly on each face (or round the circle) inside the cover and finds the closest two.").uses("bars per face"));
    p.worked("section", "Ast", "Ast", "Steel area", s.ast, "in²");
    p.compute(Compute::formula("Ast", "Steel area", "section", "Ast", &["nbars", "Ab"], "nbars*Ab"));
    p.worked("section", "rho", "ρg", "Steel ratio", s.rho, "");
    p.compute(Compute::formula("rho", "Steel ratio", "section", "rho", &["Ast", "Ag"], "Ast/Ag"));

    // Loads.
    p.input("loads", "H", "ℓu", "Unbraced height", i.height_ft, "ft");
    p.worked("loads", "PD", "PD", "Dead load at the base", r.axial[0], "lb");
    p.compute(Compute::sealed("dead", "Dead load at the base", "loads", &["PD"], &["Ag", "H"], "Adds the dead load from tributary areas, axial loads and the force flow, and the column's own weight.").uses("the loads typed or linked"));
    for (id, sym, label, x, unit) in [
        ("Pu", "Pu", "Factored axial load, governing combination", gs.pu, "kips"),
        ("M1", "M1", "Smaller end moment", gs.m1, "kip·ft"),
        ("M2", "M2", "Larger end moment", gs.m2, "kip·ft"),
        ("weak_ratio", "ratio", "Weak axis (minimum moment only, magnified when slender)", if r.weak.is_some() { gw.ratio_weak } else { 0.0 }, ""),
        ("Puv", "Pu", "Factored axial load, governing shear combination", gv.pu, "kips"),
        ("Vu", "Vu", "Factored shear, governing shear combination", gv.vu, "kips"),
    ] {
        p.worked("loads", id, sym, label, x, unit).note(match id {
            "Pu" | "M1" | "M2" => gs.name.clone(),
            "weak_ratio" => gw.name.clone(),
            _ => gv.name.clone(),
        });
    }
    let asce = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    p.compute(
        Compute::sealed("combos", "Strength load combinations", "loads", &["Pu", "M1", "M2", "weak_ratio", "Puv", "Vu"], &["H", "k", "b", "h", "fc", "fy"], "Runs every strength combination of the adopted ASCE 7 that carries a load this column has (wind and seismic both ways), magnifies each, and keeps the one with the largest axial and bending ratio, the largest weak-axis ratio and the largest shear ratio.")
            .uses("the loads by case and the adopted ASCE 7 edition")
            .uses("single or double curvature")
            .cite(CodeRef::new(asce, "2.3.1")),
    );

    // Slenderness (6.2.5).
    p.input("slender", "k", "k", "Effective length factor", i.k, "");
    p.input("slender", "kw", "k,w", "Effective length factor, other axis", basis.k_weak, "");
    p.input("slender", "rh", "r/h", "Radius of gyration over the depth (0.3 rectangle, 0.25 round)", basis.r_h, "");
    p.input("slender", "klumax", "limit", "Most slender column of the method", basis.klu_max, "");
    p.input("slender", "sw", "sway", "Sway frame (1) or nonsway (0)", if i.sway { 1.0 } else { 0.0 }, "");
    p.input("slender", "dcv", "double", "Double curvature (1) or single (0)", if i.double_curvature { 1.0 } else { 0.0 }, "");
    p.worked("slender", "lu", "ℓu", "Unbraced length", i.height_ft * 12.0, "in");
    p.compute(Compute::formula("lu", "Unbraced length", "slender", "lu", &["H"], "H*12"));
    set_or(&mut p, "slender", "luw", "ℓu,w", "Unbraced length, other axis", o.lu_weak_ft, basis.lu_weak, "in", Compute::formula("luw", "Unbraced length, other axis", "slender", "luw", &["lu"], "lu"));
    p.worked("slender", "r", "r", "Radius of gyration, bending axis", r.r_strong, "in");
    p.compute(Compute::formula("r", "Radius of gyration", "slender", "r", &["rh", "h"], "rh*h").cite(aci("6.2.5.2")));
    p.worked("slender", "rw", "r", "Radius of gyration, other axis", r.r_weak, "in");
    p.compute(Compute::formula("rw", "Radius of gyration, other axis", "slender", "rw", &["rh", "b"], "rh*b").cite(aci("6.2.5.2")));
    p.worked("slender", "klu_r", "kℓu/r", "Slenderness, bending axis", gs.klu_r, "");
    p.compute(Compute::formula("klu_r", "Slenderness", "slender", "klu_r", &["k", "lu", "r"], "k*lu/r"));
    let rm = if gs.m2 < 1e-9 { -1.0 } else if i.double_curvature { gs.m1 / gs.m2 } else { -gs.m1 / gs.m2 };
    p.worked("slender", "rm", "M1/M2", "End moment ratio (negative in single curvature)", rm, "");
    p.compute(Compute::formula("rm", "End moment ratio", "slender", "rm", &["M1", "M2", "dcv"], "if(M2 < 0.000000001, -1, if(dcv > 0, M1/M2, -M1/M2))"));
    set_or(&mut p, "slender", "limit", "limit", "Slenderness that may be neglected", o.limit, gs.limit, "", Compute::formula("limit", "Slenderness limit", "slender", "limit", &["sw", "rm"], "if(sw > 0, 22, min(34 + 12*rm, 40))").cite(aci("6.2.5.1")));
    let klu_max = (i.k * i.height_ft * 12.0 / r.r_strong).max(basis.k_weak * basis.lu_weak / r.r_weak);
    p.worked("slender", "kr", "kℓu/r", "Largest slenderness of either axis", klu_max, "");
    p.compute(Compute::formula("kr", "Largest slenderness", "slender", "kr", &["k", "lu", "r", "kw", "luw", "rw"], "max(k*lu/r, kw*luw/rw)"));
    let slender_item = r.items.iter().find(|x| x.name.starts_with("Slenderness"))?;
    p.result("slender", "slender_ratio", "(kℓu/r)/limit", "Slenderness against the most this method covers", slender_item.ratio, "");
    p.compute(Compute::formula("slender_ratio", "Slenderness limit of the method", "slender", "slender_ratio", &["kr", "klumax"], "kr/klumax").cite(aci("6.2.6")));

    // Moment magnification (6.6.4).
    let ec = r.ec;
    let pu_lb = gs.pu * 1000.0;
    let beta = o.beta_dns.unwrap_or(if i.sway || pu_lb <= 0.0 { 0.0 } else { (1.2 * r.axial[0] / pu_lb).clamp(0.0, 1.0) });
    let ei = basis.ei * ec * s.ig / (1.0 + beta);
    p.input("magnify", "Kei", "EI/EcIg", "Effective stiffness over Ec Ig", basis.ei, "");
    p.input("magnify", "phiK", "φK", "Stiffness reduction factor", basis.phi_k, "");
    let how = if let Some(w) = lightweight(o) {
        p.input("magnify", "wc", "wc", "Unit weight of the concrete, set by the engineer", w, "pcf");
        Compute::formula("Ec", "Modulus of concrete", "magnify", "Ec", &["wc", "fc"], "33*wc^1.5*sqrt(fc)").cite(aci("Eq. 19.2.2.1a"))
    } else {
        Compute::formula("Ec", "Modulus of concrete", "magnify", "Ec", &["fc"], "57000*sqrt(fc)").implements(aci("Eq. 19.2.2.1b"))
    };
    set_or(&mut p, "magnify", "Ec", "Ec", "Modulus of concrete", o.ec, ec, "psi", how);
    set_or(&mut p, "magnify", "beta_dns", "βdns", "Sustained axial load ratio", o.beta_dns, beta, "", Compute::formula("beta_dns", "Sustained load ratio βdns", "magnify", "beta_dns", &["sw", "Pu", "PD"], "if(sw > 0, 0, if(Pu > 0, min(max(1.2*PD/(Pu*1000), 0), 1), 0))").cite(aci("6.6.4.4.4")));
    p.worked("magnify", "EIeff", "(EI)eff", "Effective stiffness", ei, "lb·in²");
    let how = Compute::formula("EIeff", "Effective stiffness", "magnify", "EIeff", &["Kei", "Ec", "Ig", "beta_dns"], "Kei*Ec*Ig/(1 + beta_dns)");
    // Another factor than 0.4 is the engineer's equation, not the clause's.
    p.compute(if o.ei.is_some() { how.cite(aci("6.6.4.4.4")) } else { how.implements(aci("6.6.4.4.4")) });
    p.worked("magnify", "Pc", "Pc", "Critical buckling load", gs.pc * 1000.0, "lb");
    p.compute(Compute::formula("Pc", "Critical buckling load", "magnify", "Pc", &["EIeff", "k", "lu"], "pi^2*EIeff/(k*lu)^2").implements(aci("6.6.4.4.2")));
    set_or(&mut p, "magnify", "emin", "e,min", "Eccentricity of the minimum moment", o.e_min_in, Basis::e_min(i, s).0, "in", Compute::formula("emin", "Least eccentricity", "magnify", "emin", &["h"], "0.6 + 0.03*h").cite(aci("6.6.4.5.4")));
    p.worked("magnify", "M2min", "M2,min", "Minimum moment", gs.m2_min, "kip·ft");
    p.compute(Compute::formula("M2min", "Minimum moment", "magnify", "M2min", &["Pu", "emin"], "max(Pu, 0)*emin/12").cite(aci("6.6.4.5.4")));
    p.input("magnify", "tl", "transverse", "Transverse load between the ends (1) or not (0)", if i.transverse_load { 1.0 } else { 0.0 }, "");
    p.worked("magnify", "sl", "slender", "Slenderness must be considered (1) or not (0)", if gs.slender { 1.0 } else { 0.0 }, "");
    p.compute(Compute::formula("sl", "Is it slender", "magnify", "sl", &["klu_r", "limit"], "if(klu_r > limit, 1, 0)"));
    // A typed Cm has no part in a short or a sway column.
    let own_cm = o.cm.filter(|_| gs.slender && !i.sway);
    set_or(&mut p, "magnify", "Cm", "Cm", "Equivalent moment factor", own_cm, gs.cm, "", Compute::formula("Cm", "Equivalent moment factor", "magnify", "Cm", &["sl", "sw", "M2", "M2min", "tl", "rm"], "if(sl > 0, if(sw > 0, 1, if(M2 < M2min, 1, if(tl > 0, 1, 0.6 - 0.4*rm))), 1)").cite(aci("6.6.4.5.3")));
    p.worked("magnify", "delta", "δ", "Moment magnifier", gs.delta, "");
    p.compute(Compute::formula("delta", "Moment magnifier", "magnify", "delta", &["sl", "Pu", "Pc", "Cm", "phiK"], "if(sl > 0, if(Pu*1000 >= phiK*Pc, 1/0, max(Cm/(1 - Pu*1000/(phiK*Pc)), 1)), 1)").cite(aci("6.6.4.5.2")).cite(aci("6.6.4.6.2")));
    p.worked("magnify", "Mc", "Mc", "Magnified moment", gs.mc, "kip·ft");
    p.compute(Compute::formula("Mc", "Magnified moment", "magnify", "Mc", &["sl", "delta", "M2", "M2min"], "if(sl > 0, delta*max(M2, M2min), M2)"));

    // Axial and bending.
    let pm = pm_ratio(&r.strong, gs.pu, gs.mc);
    p.worked("strength", "pm", "Pu,Mc / φPn,φMn", "Where Pu and Mc sit inside the design P–M curve", pm, "");
    p.compute(
        Compute::sealed("pm", "P–M interaction", "strength", &["pm"], &["Pu", "Mc", "b", "h", "fc", "fy", "tb"], "Builds the design P–M curve by strain compatibility (stress block, bars elastic-plastic, φ from the strain, φPn capped at 0.80 or 0.85 Po) and finds how far along the ray to (Mc, Pu) the curve lies.")
            .uses("the bar layout, ties or spiral, β1, φ and the axial cap")
            .cite(aci("22.4"))
            .cite(aci("Table 21.2.2")),
    );
    p.result("strength", "pm_ratio", "ratio", "Axial and bending, bending axis", gs.ratio, "").note(gs.name.clone());
    p.compute(Compute::formula("pm_ratio", "Axial and bending check", "strength", "pm_ratio", &["klu_r", "pm", "klumax"], "if(klu_r > klumax, 1/0, pm)"));

    // Shear (22.5).
    let (bw, dv) = Basis::shear(i, s);
    let av = basis.legs * i.tie.area();
    let vs = if i.tie_spacing_in > 0.0 { av * basis.fyt.min(60_000.0) * dv / i.tie_spacing_in } else { 0.0 };
    let nu = (gv.pu * 1000.0 / (6.0 * s.ag)).min(0.05 * i.fc);
    let vc = ((2.0 * basis.lambda * i.fc.sqrt() + nu) * bw * dv).max(0.0);
    p.input("shear", "legs", "legs", "Tie legs in shear", basis.legs, "");
    p.input("shear", "lam", "λ", "Lightweight concrete factor", basis.lambda, "");
    p.input("shear", "phiv", "φv", "Strength reduction factor, shear", basis.phi_v, "");
    set_or(&mut p, "shear", "dv", "d", "Shear depth", o.d_h, dv, "in", Compute::formula("dv", "Shear depth", "shear", "dv", &["round", "h", "tb"], "if(round > 0, 0.8*h, h - tb)").cite(aci("22.5")));
    p.input("shear", "s", "s", "Tie spacing or spiral pitch", i.tie_spacing_in, "in");
    p.input("shear", "At", "At", "Area of the tie bar", i.tie.area(), "in²");
    for (id, sym, label, x, unit, reads, expr) in [
        ("bw", "bw", "Shear width", bw, "in", &["round", "b", "h"][..], "if(round > 0, h, b)"),
        ("Av", "Av", "Tie area in shear", av, "in²", &["legs", "At"][..], "legs*At"),
        ("Vs", "Vs", "Tie shear strength", vs, "lb", &["s", "Av", "fyt", "dv"][..], "if(s > 0, Av*min(fyt, 60000)*dv/s, 0)"),
        ("nu", "Nu/6Ag", "Axial term", nu, "psi", &["Puv", "Ag", "fc"][..], "min(Puv*1000/(6*Ag), 0.05*fc)"),
        ("Vc", "Vc", "Concrete shear strength with axial load", vc, "lb", &["fc", "lam", "nu", "bw", "dv"][..], "max((2*lam*sqrt(fc) + nu)*bw*dv, 0)"),
        ("phiVn", "φVn", "Design shear strength", basis.phi_v * (vc + vs) / 1000.0, "kips", &["phiv", "Vc", "Vs"][..], "phiv*(Vc + Vs)/1000"),
    ] {
        p.worked("shear", id, sym, label, x, unit);
        p.compute(Compute::formula(id, label, "shear", id, reads, expr).cite(aci("22.5")));
    }
    let shear_item = r.items.iter().find(|x| x.name == "Shear")?;
    p.result("shear", "shear_ratio", "Vu/φVn", "Shear", shear_item.ratio, "").note(gv.name.clone());
    p.compute(Compute::formula("shear_ratio", "Shear check", "shear", "shear_ratio", &["Vu", "phiVn"], "if(phiVn > 0, Vu/phiVn, if(Vu > 0, 1/0, 0))"));

    // Steel, bars and ties (10.6.1.1, 10.7, 25.7).
    let steel = r.items.iter().find(|x| x.name == "Steel ratio")?;
    p.input("detail", "rhomin", "ρ,min", "Least steel ratio", basis.rho_min, "");
    p.input("detail", "rhomax", "ρ,max", "Most steel ratio", basis.rho_max, "");
    p.result("detail", "steel_ratio", "ρg in the limits", "Steel ratio", steel.ratio, "");
    p.compute(Compute::formula("steel_ratio", "Steel ratio check", "detail", "steel_ratio", &["rho", "rhomin", "rhomax"], "max(rhomin/rho, rho/rhomax)").cite(aci("10.6.1.1")));
    let spiral = i.transverse == Transverse::Spiral;
    p.input("detail", "minb", "n,min", "Fewest bars (4 tied, 6 spiral)", basis.bars_min, "");
    let bars = r.items.iter().find(|x| x.name == "Bars")?;
    set_or(&mut p, "detail", "need", "clear,min", "Least clear space between bars", o.clear_in, bars.capacity, "in", Compute::formula("need", "Least clear space", "detail", "need", &["db"], "max(1.5*db, 1.5)").cite(aci("25.2.3")));
    p.result("detail", "bar_ratio", "bars", "Bar count and clear space", bars.ratio, "");
    p.compute(Compute::formula("bar_ratio", "Bar count and spacing check", "detail", "bar_ratio", &["minb", "nbars", "clr", "need"], "max(minb/nbars, if(clr > 0, need/clr, 1/0))").cite(aci("10.7.3.1")));
    let ties = r.items.iter().find(|x| x.name == "Ties or spiral")?;
    if spiral {
        let dc = s.h - 2.0 * i.cover_in;
        p.worked("detail", "dc", "Dc", "Core diameter", dc, "in");
        p.compute(Compute::formula("dc", "Core diameter", "detail", "dc", &["h", "cv"], "h - 2*cv"));
        p.worked("detail", "rhos", "ρs", "Spiral ratio", ties.demand, "");
        p.compute(Compute::formula("rhos", "Spiral ratio", "detail", "rhos", &["At", "dc", "s"], "4*At/(dc*max(s, 0.000000001))"));
        p.worked("detail", "rhosmin", "ρs,min", "Least spiral ratio", ties.capacity, "");
        p.compute(Compute::formula("rhosmin", "Least spiral ratio", "detail", "rhosmin", &["Ag", "dc", "fc", "fyt"], "0.45*(Ag/(pi*dc^2/4) - 1)*fc/min(fyt, 100000)").cite(aci("25.7.3.3")));
        p.input("detail", "pmin", "pitch,min", "Least clear pitch", basis.pitch_min, "in");
        p.input("detail", "pmax", "pitch,max", "Most clear pitch", basis.pitch_max, "in");
        p.result("detail", "tie_ratio", "ρs,min/ρs", "Spiral amount and clear pitch", ties.ratio, "");
        p.compute(Compute::formula("tie_ratio", "Spiral check", "detail", "tie_ratio", &["rhosmin", "rhos", "s", "dt", "pmin", "pmax"], "max(rhosmin/rhos, if(s - dt >= pmin, if(s - dt <= pmax, 0, 1/0), 1/0))").cite(aci("25.7.3.1")));
    } else {
        p.input("detail", "nbar", "#", "Bar number", i.bar.number() as f64, "");
        p.input("detail", "ntie", "#", "Tie number", i.tie.number() as f64, "");
        set_or(&mut p, "detail", "smax", "smax", "Largest tie spacing", o.s_max_in, ties.capacity, "in", Compute::formula("smax", "Largest tie spacing", "detail", "smax", &["db", "dt", "b", "h"], "min(16*db, 48*dt, min(b, h))").cite(aci("25.7.2.1")));
        p.result("detail", "tie_ratio", "s/smax", "Tie spacing and size", ties.ratio, "");
        p.compute(Compute::formula("tie_ratio", "Tie check", "detail", "tie_ratio", &["s", "smax", "ntie", "nbar"], "max(s/smax, if(ntie >= if(nbar >= 11, 4, 3), 0, 1/0))").cite(aci("25.7.2.2")));
    }

    p.result("result", "ratio", "ratio", "Governing ratio", r.ratio, "");
    p.compute(Compute::formula("governs", "Governing ratio", "result", "ratio", &["pm_ratio", "weak_ratio", "slender_ratio", "shear_ratio", "steel_ratio", "bar_ratio", "tie_ratio"], "max(pm_ratio, weak_ratio, slender_ratio, shear_ratio, steel_ratio, bar_ratio, tie_ratio)"));
    Some(p)
}

/// `i` with the page's numbers in it.
fn with(i: &ConcreteColumnInput, r: &ses_calc::evaluate::Reads) -> Result<ConcreteColumnInput, String> {
    let mut t = i.clone();
    t.fc = r.get("fc")?;
    t.fy = r.get("fy")?;
    if t.shape == Shape::Round {
        t.dia_in = r.get("h")?;
    } else {
        t.b_in = r.get("b")?;
        t.h_in = r.get("h")?;
    }
    Ok(t)
}

/// The Rust inside the concrete column page's sealed nodes.
pub fn kernels(i: &ConcreteColumnInput) -> Kernels {
    let mut k = Kernels::new();
    let i = std::sync::Arc::new(i.clone());
    {
        let i = i.clone();
        k.add("layout", move |r| {
            let mut t = (*i).clone();
            if t.shape == Shape::Round {
                t.dia_in = r.get("h")?;
            } else {
                t.b_in = r.get("b")?;
                t.h_in = r.get("h")?;
            }
            let _ = (r.get("tb")?, r.get("db")?);
            let s = section(&t)?;
            let mut m = f64::INFINITY;
            for (a, x) in s.bars.iter().enumerate() {
                for y in s.bars.iter().skip(a + 1) {
                    m = m.min(((x.x - y.x).powi(2) + (x.y - y.y).powi(2)).sqrt());
                }
            }
            Ok(vec![s.bars.len() as f64, m - t.bar.dia()])
        });
    }
    {
        let i = i.clone();
        k.add("dead", move |r| {
            let mut t = (*i).clone();
            t.height_ft = r.get("H")?;
            let _ = r.get("Ag")?;
            Ok(vec![check_column(&t)?.axial[0]])
        });
    }
    {
        let i = i.clone();
        k.add("combos", move |r| {
            let mut t = with(&i, r)?;
            t.height_ft = r.get("H")?;
            t.k = r.get("k")?;
            let c = check_column(&t)?;
            let gs = last_max(&c.combos, |x| x.ratio).ok_or("no combination")?;
            let gw = last_max(&c.combos, |x| x.ratio_weak).ok_or("no combination")?;
            let gv = shear_combo(&t, &c).ok_or("no combination")?;
            Ok(vec![gs.pu, gs.m1, gs.m2, if c.weak.is_some() { gw.ratio_weak } else { 0.0 }, gv.pu, gv.vu])
        });
    }
    k.add("pm", move |r| {
        let t = with(&i, r)?;
        let _ = r.get("tb")?;
        let s = section(&t)?;
        Ok(vec![pm_ratio(&interaction(&t, &s, true), r.get("Pu")?, r.get("Mc")?)])
    });
    k
}
