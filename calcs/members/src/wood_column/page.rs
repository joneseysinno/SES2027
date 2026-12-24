//! The wood column page as a bigraph (ADR 0100; plan stage F, wood family).
//!
//! Same pattern as the wood beam. Each value is a number the Rust worked
//! out. Each one-formula node carries its formula and is computed again on
//! every golden case, and NDS Eq. 3.7-1 is also checked against the code
//! library's own encoding. Sealed nodes hold the same `ses_wood::column`
//! Rust that `check_column` runs (kernels), so the page runs as a graph.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::{Kernels, Reads};
use ses_calc::page::{CodeRef, Compute, Page};
use ses_wood::beam::products;
use ses_wood::column::{
    ColumnFactors, ColumnKind, ColumnSection, WoodColumnInput, WoodColumnResult, base_pick, by_case, combos_of,
    section_and_factors, uplift_of, worst_axial, worst_bearing, worst_bending, worst_pull,
};
use ses_wood::joist::NDS;

use super::ID;

fn nds(loc: &str) -> CodeRef {
    CodeRef::new(NDS, loc)
}

/// The weak-axis unbraced length the Rust uses, ft (0: sheathed).
fn weak_ft(i: &WoodColumnInput) -> f64 {
    if i.sheathed {
        0.0
    } else if i.weak_unbraced_ft > 0.0 {
        i.weak_unbraced_ft.min(i.height_ft)
    } else {
        i.height_ft
    }
}

/// Emin about the weak axis: the maker's Emin,y for glulam and SCL.
fn e_min_weak(i: &WoodColumnInput, f: &ColumnFactors) -> f64 {
    if let Some(e) = f.e_min_weak {
        return e;
    }
    let p = match i.kind {
        ColumnKind::Glulam => products::glulam(&i.glulam),
        ColumnKind::Scl => products::scl(&i.scl),
        _ => None,
    };
    p.map(|p| p.e_min_y).unwrap_or(f.e_min)
}

/// The page of a stored run; `None` when the input or result does not read.
pub fn page(input: &Value, outcome: &Outcome) -> Option<Page> {
    let i: WoodColumnInput = serde_json::from_value(input.clone()).ok()?;
    let r: WoodColumnResult = serde_json::from_value(outcome.result.clone()).ok()?;
    Some(page_of(&i, &r))
}

/// NDS Eq. 3.7-1 as an expression, held between 0 and 1.
fn cp_expr(fce: &str, fcs: &str) -> String {
    let a = format!("(1 + {fce}/{fcs})/(2*c)");
    format!("max(0, min(1, {a} - sqrt(max(0, ({a})^2 - ({fce}/{fcs})/c))))")
}

pub fn page_of(i: &WoodColumnInput, r: &WoodColumnResult) -> Page {
    let sec = &r.section;
    let f = &r.factors;
    let mut p = Page::new(ID);
    p.pod("length", "Length and bracing")
        .pod("section", "Section")
        .pod("loads", "Loads")
        .pod("material", "Material")
        .pod("stability", "Column stability")
        .pod("compression", "Compression")
        .pod("combined", "Compression and bending")
        .pod("bearing", "Bearing")
        .pod("uplift", "Uplift")
        .pod("base", "Post base")
        .pod("result", "Result");

    // Length and bracing (NDS 3.7.1, Appendix G).
    let lw = weak_ft(i);
    p.input("length", "H", "H", "Column height", i.height_ft, "ft");
    p.input("length", "lw", "ℓw", "Weak axis unbraced length (0: sheathed)", lw, "ft");
    p.worked("length", "Ke", "Ke", "Buckling length coefficient", f.ke, "");
    p.compute(
        Compute::sealed("ke", "Buckling length coefficient Ke", "length", &["Ke"], &[], "Reads Ke for the end conditions from Appendix G, Table G1, or takes the value typed.")
            .uses("the end conditions")
            .cite(nds("Table G1")),
    );
    p.worked("length", "le", "ℓe", "Effective length, strong axis", f.le_strong_in, "in");
    p.compute(Compute::formula("le", "Effective length, strong axis", "length", "le", &["Ke", "H"], "Ke*H*12").cite(nds("3.7.1")));
    p.worked("length", "lew", "ℓe,w", "Effective length, weak axis", f.le_weak_in, "in");
    p.compute(Compute::formula("lew", "Effective length, weak axis", "length", "lew", &["Ke", "lw"], "Ke*lw*12").cite(nds("3.7.1")));

    // Section.
    p.input("section", "b", "b", &format!("Narrow side of {}", sec.label), sec.b, "in");
    p.input("section", "d", "d", &format!("Wide side of {}", sec.label), sec.d, "in");
    p.worked("section", "A", "A", "Area", sec.area, "in²");
    p.worked("section", "S", "S", "Section modulus, strong axis", sec.s, "in³");
    p.compute(Compute::formula("area", "Area", "section", "A", &["b", "d"], "b*d"));
    p.compute(Compute::formula("modulus", "Section modulus", "section", "S", &["b", "d"], "b*d^2/6"));
    let two_way = r.combos.iter().any(|c| c.m_weak > 0.0);
    if two_way {
        p.worked("section", "S2", "S2", "Section modulus, weak axis (plies one by one)", sec.s_weak, "in³");
        let n = if i.kind == ColumnKind::BuiltUp { i.plies.round().clamp(1.0, 5.0) } else { 1.0 };
        p.compute(Compute::formula("modulus2", "Section modulus, weak axis", "section", "S2", &["b", "d"], &format!("d*b^2/6/{n}")));
    }

    // Loads by case at the base.
    let ids = ["PD", "PL", "PS", "PLr", "PW", "PE"];
    let names = ["D", "L", "S", "Lr", "W", "E"];
    for (k, id) in ids.iter().enumerate() {
        p.worked("loads", id, &format!("P{}", names[k]), &format!("Axial load, {}", names[k]), r.by_case[k], "lb");
    }
    p.compute(
        Compute::sealed("by_case", "Axial load by case", "loads", &ids, &["b", "d", "H"], "Adds the force flowing down from the members above, the tributary areas and the loads typed in, by case, and the column's own weight on dead.")
            .uses("the force flow, tributary areas and typed loads"),
    );

    // Material.
    p.worked("material", "Fc", "Fc", "Reference compression parallel to grain", f.fc, "psi");
    p.worked("material", "Fb", "Fb", "Reference bending value", f.fb, "psi");
    p.worked("material", "Emin", "Emin", "Reference modulus for stability, strong axis", f.e_min, "psi");
    p.worked("material", "Eminw", "Emin,w", "Reference modulus for stability, weak axis", e_min_weak(i, f), "psi");
    let mut reference = Compute::sealed("reference", "Reference design values", "material", &["Fc", "Fb", "Emin", "Eminw"], &[], &format!("Looks up {}.", f.source))
        .uses("species, grade and size, or the product");
    if i.kind == ColumnKind::Sawn || i.kind == ColumnKind::BuiltUp {
        reference = reference.key("species", i.species.key()).key("grade", i.grade.key());
    }
    p.compute(reference);
    for (id, sym, label, v) in [
        ("CMc", "CM", "Wet service factor, Fc", f.cm_fc),
        ("CMb", "CM", "Wet service factor, Fb", f.cm_fb),
        ("CMe", "CM", "Wet service factor, Emin", f.cm_e),
        ("Ct", "Ct", "Temperature factor", f.ct),
        ("CFc", "CF", "Size factor, Fc", f.cf_fc),
        ("CFb", "CF", "Size factor (or the maker's depth factor), Fb", f.cf_fb),
        ("Cic", "Ci", "Incising factor, Fc", f.ci_fc),
        ("Cie", "Ci", "Incising factor, Emin", f.ci_e),
        ("c", "c", "Column type constant (0.8 sawn, 0.9 glulam and SCL)", f.c),
        ("Kfb", "Kf", "Built-up column factor (1 for a solid column)", built_up_kf(i)),
    ] {
        p.worked("material", id, sym, label, v, "");
    }
    // Factors only the engineer brings: on the page when they are set.
    let set = set_factors(f);
    for (id, sym, label, v) in &set {
        p.worked("material", id, sym, label, *v, "");
    }
    let has = |id: &str| set.iter().any(|s| s.0 == id);
    let ct_e = if has("CtE") { "CtE" } else { "Ct" };
    let mut factor_ids = vec!["CMc", "CMb", "CMe", "Ct", "CFc", "CFb", "Cic", "Cie", "c", "Kfb"];
    factor_ids.extend(set.iter().map(|s| s.0));
    // `base` with the set factors that multiply it.
    let times = |base: &[&'static str], more: &[&'static str]| -> Vec<&'static str> { base.iter().chain(more.iter().filter(|m| has(m))).copied().collect() };
    p.compute(
        Compute::sealed("factors", "Adjustment factors", "material", &factor_ids, &["b", "d"], "Reads each factor for the service condition and the size from the tables that apply (Table 4A or 4D, 4.3.8, 15.3.2), and c for the kind of column.")
            .uses("wet or dry, incised, how plies are fastened")
            .cite(nds("4.3"))
            .cite(nds("15.3.2")),
    );
    p.worked("material", "Eminp", "Emin′", "Adjusted Emin, strong axis", f.e_min_adj, "psi");
    p.compute(Compute::formula("eminp", "Adjusted Emin", "material", "Eminp", &["Emin", "CMe", ct_e, "Cie"], &format!("Emin*CMe*{ct_e}*Cie")));
    let eminw_adj = e_min_weak(i, f) * f.cm_e * f.ct_for_e() * f.ci_e;
    p.worked("material", "Eminwp", "Emin,w′", "Adjusted Emin, weak axis", eminw_adj, "psi");
    p.compute(Compute::formula("eminwp", "Adjusted Emin, weak axis", "material", "Eminwp", &["Eminw", "CMe", ct_e, "Cie"], &format!("Eminw*CMe*{ct_e}*Cie")));

    // Column stability (3.7.1).
    let fce_weak = if f.slender_weak > 0.0 { 0.822 * eminw_adj / (f.slender_weak * f.slender_weak) } else { f64::INFINITY };
    p.worked("stability", "FcE", "FcE,s", "Critical buckling value, strong axis", f.fce_strong, "psi");
    p.compute(Compute::formula("fces", "Critical buckling value, strong axis", "stability", "FcE", &["Eminp", "le", "d"], "0.822*Eminp/(le/d)^2").cite(nds("3.7.1")));
    let braced = f.fce_weak.is_none();
    if !braced {
        p.worked("stability", "FcEw", "FcE,w", "Critical buckling value, weak axis", fce_weak, "psi");
        p.compute(Compute::formula("fcew", "Critical buckling value, weak axis", "stability", "FcEw", &["Eminwp", "lew", "b"], "0.822*Eminwp/(lew/b)^2").cite(nds("3.7.1")));
    }
    if let Some(fbe) = f.fbe {
        p.worked("stability", "FbE", "FbE", "Critical buckling value for bending", fbe, "psi");
        p.compute(
            Compute::formula("fbe", "Critical buckling value for bending", "stability", "FbE", &["Eminwp", "lew", "Ke", "b", "d"], "1.2*Eminwp/(if(lew/Ke/d < 7, 2.06*lew/Ke, if(lew/Ke/d <= 14.3, 1.63*lew/Ke + 3*d, 1.84*lew/Ke))*d/b^2)")
                .cite(nds("3.3.3")),
        );
    }
    p.worked("stability", "slender", "ℓe/d", "Largest slenderness", f.slender_strong.max(f.slender_weak), "");
    p.compute(Compute::formula("slender", "Largest slenderness", "stability", "slender", &["le", "d", "lew", "b"], "max(le/d, lew/b)").cite(nds("3.7.1.4")));
    p.result("stability", "slender_ratio", "(ℓe/d)/50", "Slenderness against the limit of 50", f.slender_strong.max(f.slender_weak) / 50.0, "");
    p.compute(Compute::formula("slender_ratio", "Slenderness limit", "stability", "slender_ratio", &["slender"], "slender/50").cite(nds("3.7.1.4")));

    // The combinations: which governs compression alone and with bending.
    let axial = worst_axial(&r.combos);
    let bend = worst_bending(&r.combos);
    let bear_c = worst_bearing(&r.combos, f);
    let mut makes = vec!["Pmax", "CDmax", "Pdown", "U"];
    if let Some(c) = axial {
        p.worked("compression", "P", "P", "Axial load", c.p, "lb").note(format!("{} governs compression", c.name));
        p.worked("compression", "CD", "CD", "Load duration factor", c.cd, "").note(c.name.clone());
        makes.extend(["P", "CD"]);
    }
    if let Some(c) = bend {
        p.worked("combined", "Pb", "P", "Axial load with bending", c.p, "lb").note(format!("{} governs compression and bending", c.name));
        p.worked("combined", "Mb", "M", "Strong axis moment from wind", (c.fb - c.fe) * sec.s, "in·lb");
        p.worked("combined", "Me", "P·e", "Strong axis moment from the load off centre", c.fe * sec.s, "in·lb");
        p.worked("combined", "CDb", "CD", "Load duration factor", c.cd, "").note(c.name.clone());
        makes.extend(["Pb", "Mb", "Me", "CDb"]);
        if two_way {
            p.worked("combined", "Me2", "P·e2", "Weak axis moment from the load off centre", c.m_weak, "in·lb");
            makes.push("Me2");
        }
    }
    if let Some(c) = bear_c {
        p.worked("bearing", "Pmax", "P", "Axial load that bears hardest", c.p, "lb").note(c.name.clone());
        p.worked("bearing", "CDmax", "CD", "Load duration factor with it", c.cd, "");
    } else {
        p.worked("bearing", "Pmax", "P", "Axial load that bears hardest", 0.0, "lb");
        p.worked("bearing", "CDmax", "CD", "Load duration factor with it", 0.9, "");
    }
    p.worked("bearing", "Pdown", "Pmax", "Largest axial load", r.combos.iter().map(|c| c.p).fold(0.0, f64::max), "lb");
    let pull = r.items.iter().find(|x| x.name == "Uplift tension");
    if let Some(u) = pull {
        p.worked("uplift", "Tu", "T", "Net tension that uses the post most", u.demand * sec.area, "lb").note(u.combo.clone());
        p.worked("uplift", "fbu", "fb/Fb′", "Bending from wind in the same combination", u.ratio - u.demand / u.capacity, "");
        makes.extend(["Tu", "fbu"]);
    }
    p.worked("uplift", "U", "U", "Net uplift", r.uplift_lb, "lb");
    let asce = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    let mut combo_reads = times(&["PD", "PL", "PS", "PLr", "PW", "PE", "A", "S", "Fc", "CMc", "Ct", "CFc", "Cic", "c", "Kfb", "FcE", "Fb", "CMb", "CFb"], &["Coc", "Cob", "CL", "CPo"]);
    for id in ["FcEw", "FbE", "S2"] {
        if p.get(id).is_some() {
            combo_reads.push(id);
        }
    }
    p.compute(
        Compute::sealed("combos", "ASD load combinations", "loads", &makes, &combo_reads, "Runs every ASD combination of the adopted ASCE 7, each with the load duration of its shortest load and its moment (eccentricity and wind on the face). The largest fc/Fc′ governs compression, the worst with moment governs the interaction, the largest load for its duration governs end grain bearing (the heaviest on a plate); 0.6D against wind or seismic gives the uplift.")
            .uses("the adopted ASCE 7 edition")
            .uses("the eccentricity and the wind on the face")
            .cite(CodeRef::new(asce, "2.4.1"))
            .cite(nds("Table 2.3.2")),
    );

    // Compression (3.7.1, Eq. 3.7-1).
    if let Some(c) = axial {
        p.worked("compression", "Fcs", "Fc*", "Fc with every factor but CP", c.fc_star, "psi");
        p.compute(Compute::formula("fcs", "Fc* (all factors but CP)", "compression", "Fcs", &times(&["Fc", "CD", "CMc", "Ct", "CFc", "Cic"], &["Coc"]), &times(&["Fc", "CD", "CMc", "Ct", "CFc", "Cic"], &["Coc"]).join("*")));
        let (cps, cpw) = f.cp_axes(c.fc_star);
        let library = |fce: &str| format!("(1 + {fce}/Fcs)/(2*c) - sqrt(((1 + {fce}/Fcs)/(2*c))^2 - ({fce}/Fcs)/c)");
        p.worked("compression", "CP", "CP,s", "Column stability factor, strong axis (Eq. 3.7-1)", cps, "");
        let set = |id: &str, title: &str, out: &str| Compute::formula(id, title, "compression", out, &["CPo"], "CPo").cite(nds("3.7.1"));
        p.compute(if has("CPo") {
            set("cps", "Column stability factor, set by the engineer", "CP")
        } else {
            Compute::formula("cps", "Column stability factor, strong axis", "compression", "CP", &["FcE", "Fcs", "c"], &library("FcE")).implements(nds("Eq. 3.7-1"))
        });
        p.worked("compression", "CPk", "CP", "Column stability factor used, the lower of the two axes", c.cp, "");
        if let Some(w) = cpw {
            p.worked("compression", "CPw", "CP,w", "Column stability factor, weak axis (Eq. 3.7-1)", if f.kf_weak > 0.0 { w / f.kf_weak } else { w }, "");
            p.compute(if has("CPo") {
                set("cpw", "Column stability factor, set by the engineer", "CPw")
            } else {
                Compute::formula("cpw", "Column stability factor, weak axis", "compression", "CPw", &["FcEw", "Fcs", "c"], &library("FcEw")).cite(nds("Eq. 3.7-1"))
            });
            p.compute(Compute::formula("cpk", "The lower axis, Kf across the plies", "compression", "CPk", &["CP", "CPw", "Kfb"], "min(CP, Kfb*CPw)").cite(nds("15.3.2")));
        } else {
            p.compute(Compute::formula("cpk", "Weak axis braced: the strong axis", "compression", "CPk", &["CP"], "CP"));
        }
        p.worked("compression", "Fcp", "Fc′", "Adjusted compression value", c.fc_adj, "psi");
        p.compute(Compute::formula("fcp", "Adjusted compression value Fc′", "compression", "Fcp", &["Fcs", "CPk"], "Fcs*CPk"));
        p.worked("compression", "fc", "fc", "Compression stress", c.fc, "psi");
        p.compute(Compute::formula("fc", "Compression stress", "compression", "fc", &["P", "A"], "max(P, 0)/A"));
        p.result("compression", "axial_ratio", "fc/Fc′", "Compression ratio", c.axial_ratio(), "");
        p.compute(Compute::formula("axial_ratio", "Compression check", "compression", "axial_ratio", &["fc", "Fcp"], "fc/Fcp"));
    }
    // Compression and bending (3.9.2, Eq. 3.9-3).
    if let Some(c) = bend {
        p.worked("combined", "Fcsb", "Fc*", "Fc with every factor but CP", c.fc_star, "psi");
        p.compute(Compute::formula("fcsb", "Fc* (all factors but CP)", "combined", "Fcsb", &times(&["Fc", "CDb", "CMc", "Ct", "CFc", "Cic"], &["Coc"]), &times(&["Fc", "CDb", "CMc", "Ct", "CFc", "Cic"], &["Coc"]).join("*")));
        p.worked("combined", "Fcpb", "Fc′", "Adjusted compression value", c.fc_adj, "psi");
        let (reads, expr) = match (has("CPo"), braced) {
            (true, true) => (vec!["Fcsb", "CPo"], "Fcsb*CPo".to_string()),
            (true, false) => (vec!["Fcsb", "CPo", "Kfb"], "Fcsb*CPo*min(1, Kfb)".to_string()),
            (false, true) => (vec!["Fcsb", "FcE", "c"], format!("Fcsb*{}", cp_expr("FcE", "Fcsb"))),
            (false, false) => (vec!["Fcsb", "FcE", "FcEw", "c", "Kfb"], format!("Fcsb*min({}, Kfb*{})", cp_expr("FcE", "Fcsb"), cp_expr("FcEw", "Fcsb"))),
        };
        p.compute(Compute::formula("fcpb", "Adjusted compression value Fc′", "combined", "Fcpb", &reads, &expr).cite(nds("Eq. 3.7-1")));
        p.worked("combined", "fcb", "fc", "Compression stress", c.fc, "psi");
        p.compute(Compute::formula("fcb", "Compression stress", "combined", "fcb", &["Pb", "A"], "max(Pb, 0)/A"));
        p.worked("combined", "fb", "a1", "Bending stress, the load off centre grown by 0.234 fc/FcE", c.fb_grown(f), "psi");
        p.compute(Compute::formula("fb", "Bending stress, strong axis", "combined", "fb", &["Mb", "Me", "S", "fcb", "FcE"], "Mb/S + Me/S*(1 + 0.234*fcb/FcE)").cite(nds("15.4.1")));
        p.worked("combined", "Fbp", "Fb′", "Adjusted bending value", c.fb_adj, "psi");
        p.compute(Compute::formula("fbp", "Adjusted bending value Fb′", "combined", "Fbp", &times(&["Fb", "CDb", "CMb", "Ct", "CFb", "Cic"], &["Cob", "CL"]), &times(&["Fb", "CDb", "CMb", "Ct", "CFb", "Cic"], &["Cob", "CL"]).join("*")).cite(nds("4.4.1")));
        p.result("combined", "bend_ratio", "Eq. 3.9-3", "Compression and bending interaction", c.ratio, "");
        if two_way {
            // fc/FcE2 and (a1/FbE)², zero where that axis is held.
            let weak = if braced { "0" } else { "fcb/FcEw" };
            let roll = if f.fbe.is_some() { "(fb/FbE)^2" } else { "0" };
            p.worked("combined", "Fbp2", "Fb2′", "Adjusted bending value, weak axis", c.fb_weak_adj, "psi");
            p.worked("material", "Fb2", "Fb2", "Reference bending value, weak axis", f.fb_weak, "psi");
            p.compute(Compute::sealed("reference2", "Bending value, weak axis", "material", &["Fb2"], &[], "Fb of the grade with no flat use increase, or the engineer's own.").uses("species, grade and size, or the product"));
            let k = times(&["Fb2", "CDb", "CMb", "Ct", "CFb", "Cic"], &["Cob"]);
            p.compute(Compute::formula("fbp2", "Adjusted bending value, weak axis", "combined", "Fbp2", &k, &k.join("*")));
            let mut reads = vec!["fcb", "Fcpb", "fb", "Fbp", "FcE", "Me2", "S2", "Fbp2"];
            if !braced {
                reads.push("FcEw");
            }
            if f.fbe.is_some() {
                reads.push("FbE");
            }
            p.compute(
                Compute::formula("interaction", "Compression and bending about both axes", "combined", "bend_ratio", &reads,
                    &format!("if(fcb >= FcE, 1/0, if({weak} + {roll} >= 1, 1/0, (fcb/Fcpb)^2 + fb/(Fbp*(1 - fcb/FcE)) + Me2/S2*(1 + 0.234*({weak} + {roll}))/(Fbp2*(1 - {weak} - {roll}))))"))
                    .cite(nds("15.4.1"))
                    .cite(nds("Eq. 3.9-3")),
            );
        } else {
            p.compute(
                Compute::formula("interaction", "Compression and bending interaction", "combined", "bend_ratio", &["fcb", "Fcpb", "fb", "Fbp", "FcE"], "if(fcb >= FcE, 1/0, (fcb/Fcpb)^2 + fb/(Fbp*(1 - fcb/FcE)))")
                    .cite(nds("Eq. 3.9-3")),
            );
        }
    }
    // Bearing at the base (3.10).
    p.worked("bearing", "Fcpl", "Fc⊥", "Base plate bearing value (0: concrete, end grain governs)", f.fc_perp_base, "psi");
    p.compute(Compute::sealed("base", "What the column bears on", "bearing", &["Fcpl"], &[], "Fc⊥ of a No.2 plate of the species chosen (wet service applied), or none on concrete.").uses("the base"));
    let bear = r.items.iter().find(|x| x.name == "Bearing");
    if let Some(b) = bear {
        p.worked("bearing", "fbear", "fc", "Bearing stress at the base", b.demand, "psi");
        p.compute(Compute::formula("fbear", "Bearing stress", "bearing", "fbear", &["Pmax", "A"], "max(Pmax, 0)/A"));
        p.worked("bearing", "bear_cap", "Fc⊥ or Fc*", "Allowed bearing stress", b.capacity, "psi");
        p.compute(Compute::formula("bear_cap", "Allowed bearing stress", "bearing", "bear_cap", &times(&["Fcpl", "Fc", "CDmax", "CMc", "Ct", "CFc", "Cic"], &["Coc"]), &format!("if(Fcpl > 0, Fcpl, {})", times(&["Fc", "CDmax", "CMc", "Ct", "CFc", "Cic"], &["Coc"]).join("*"))).cite(nds("3.10.1")));
        p.result("bearing", "bear_ratio", "fc/Fc⊥", "Bearing ratio", b.ratio, "");
        p.compute(Compute::formula("bear_ratio", "Bearing check", "bearing", "bear_ratio", &["fbear", "bear_cap"], "fbear/bear_cap"));
    }
    // Uplift (only when there is any).
    if let Some(u) = pull {
        p.worked("uplift", "Ftp", "Ft′", "Adjusted tension value (CD = 1.6)", u.capacity, "psi");
        p.compute(Compute::sealed("ft_adj", "Adjusted tension value", "uplift", &["Ftp"], &[], "Ft of the section with CD = 1.6 (ten minutes), wet service and incising.").uses("species, grade and size, or the product"));
        p.result("uplift", "uplift_ratio", "ft/Ft′", "Uplift tension ratio", u.ratio, "");
        p.compute(Compute::formula("uplift_ratio", "Uplift check", "uplift", "uplift_ratio", &["Tu", "A", "Ftp", "fbu"], "Tu/A/Ftp + fbu").cite(nds("3.9.1")));
    }
    if let Some(b) = &r.post_base {
        p.worked("base", "Pa", "P_allow", &format!("{} load down", b.model), b.down_allow, "lb");
        p.worked("base", "Ta", "T_allow", &format!("{} uplift", b.model), b.up_allow, "lb");
        p.compute(Compute::sealed("post_base", "Post base", "base", &["Pa", "Ta"], &["Pdown", "U"], "The model picked, or the least one made for this post that holds the loads.").uses("the maker's table"));
        p.result("base", "base_ratio", "P/P_allow", "Post base ratio", b.ratio, "");
        p.compute(Compute::formula("base_ratio", "Post base check", "base", "base_ratio", &["Pdown", "Pa", "U", "Ta"], "max(max(Pdown, 0)/Pa, U/Ta)"));
    }
    // The answer.
    p.result("result", "ratio", "ratio", "Governing ratio", r.ratio, "");
    let reads: Vec<&str> = ["slender_ratio", "axial_ratio", "bend_ratio", "bear_ratio", "uplift_ratio", "base_ratio"]
        .into_iter()
        .filter(|id| p.get(id).is_some())
        .collect();
    let expr = format!("max({})", reads.join(", "));
    p.compute(Compute::formula("governs", "Governing ratio", "result", "ratio", &reads, &expr));
    p
}

/// The factors that are on the page only when the engineer set them (or,
/// for Ct on Emin, when it differs): id, symbol, label, value.
fn set_factors(f: &ColumnFactors) -> Vec<(&'static str, &'static str, &'static str, f64)> {
    [
        ("CtE", "Ct", "Temperature factor, Emin", f.ct_e),
        ("Coc", "C", "Other factor on Fc", f.other_fc),
        ("Cob", "C", "Other factor on Fb", f.other_fb),
        ("CL", "CL", "Beam stability factor", f.cl),
        ("CPo", "CP", "Column stability factor, set by the engineer", f.cp),
    ]
    .into_iter()
    .filter_map(|(id, sym, label, v)| v.map(|v| (id, sym, label, v)))
    .collect()
}

/// Kf across the plies of a built-up column (1 otherwise).
fn built_up_kf(i: &WoodColumnInput) -> f64 {
    section_and_factors(i).map_or(1.0, |(_, f, _)| f.kf_weak)
}

/// The section `i` names, resized to `b` by `d`.
fn sized(i: &WoodColumnInput, b: f64, d: f64) -> Result<ColumnSection, String> {
    let (mut s, _, _) = section_and_factors(i)?;
    let per_in2 = if s.area > 0.0 { s.weight_plf / s.area } else { 0.0 };
    s.s_weak *= d * b * b / (s.d * s.b * s.b).max(1e-9);
    s.b = b;
    s.d = d;
    s.area = b * d;
    s.s = b * d * d / 6.0;
    s.weight_plf = s.area * per_in2;
    Ok(s)
}

/// The Rust inside the column page's sealed nodes.
pub fn kernels(i: &WoodColumnInput, r: &WoodColumnResult) -> Kernels {
    let mut k = Kernels::new();
    let i = std::sync::Arc::new(i.clone());
    let base_fc = r.factors.fc_perp_base;
    let ftp = r.items.iter().find(|x| x.name == "Uplift tension").map(|x| x.capacity);
    let has_axial = !r.combos.is_empty();
    let has_bend = r.combos.iter().any(|c| c.bends());
    let two_way = r.combos.iter().any(|c| c.m_weak > 0.0);
    {
        let i = i.clone();
        k.add("ke", move |_| Ok(vec![section_and_factors(&i)?.1.ke]));
    }
    {
        let i = i.clone();
        k.add("by_case", move |r| {
            let mut t = (*i).clone();
            t.height_ft = r.get("H")?;
            let s = sized(&t, r.get("b")?, r.get("d")?)?;
            Ok(by_case(&t, &s).to_vec())
        });
    }
    {
        let i = i.clone();
        k.add("reference", move |_| {
            let (_, f, _) = section_and_factors(&i)?;
            Ok(vec![f.fc, f.fb, f.e_min, e_min_weak(&i, &f)])
        });
    }
    {
        let i = i.clone();
        k.add("factors", move |_| {
            let (_, f, _) = section_and_factors(&i)?;
            let mut out = vec![f.cm_fc, f.cm_fb, f.cm_e, f.ct, f.cf_fc, f.cf_fb, f.ci_fc, f.ci_e, f.c, built_up_kf(&i)];
            out.extend(set_factors(&f).iter().map(|s| s.3));
            Ok(out)
        });
    }
    {
        let i = i.clone();
        k.add("combos", move |r: &Reads| {
            let (mut s, mut f, _) = section_and_factors(&i)?;
            s.area = r.get("A")?;
            s.s = r.get("S")?;
            f.fc = r.get("Fc")?;
            f.cm_fc = r.get("CMc")?;
            f.cf_fc = r.get("CFc")?;
            f.ci_fc = r.get("Cic")?;
            f.c = r.get("c")?;
            f.kf_weak = r.get("Kfb")?;
            f.fce_strong = r.get("FcE")?;
            f.fce_weak = r.maybe("FcEw");
            f.fbe = r.maybe("FbE");
            if let Some(x) = r.maybe("S2") {
                s.s_weak = x;
            }
            f.fb = r.get("Fb")?;
            f.cm_fb = r.get("CMb")?;
            f.cf_fb = r.get("CFb")?;
            f.ct = r.get("Ct")?;
            f.other_fc = r.maybe("Coc");
            f.other_fb = r.maybe("Cob");
            f.cl = r.maybe("CL");
            f.cp = r.maybe("CPo");
            let cases = [r.get("PD")?, r.get("PL")?, r.get("PS")?, r.get("PLr")?, r.get("PW")?, r.get("PE")?];
            let run = combos_of(&i, &s, &f, &cases)?;
            let combos = &run.combos;
            let hard = worst_bearing(combos, &f);
            let heavy = combos.iter().map(|c| c.p).fold(0.0, f64::max);
            let mut out = vec![hard.map_or(0.0, |c| c.p), hard.map_or(0.9, |c| c.cd), heavy, uplift_of(&run.pulls)];
            if has_axial {
                let c = worst_axial(combos).ok_or("no combination")?;
                out.extend([c.p, c.cd]);
            }
            if has_bend {
                let c = worst_bending(combos).ok_or("no combination with moment")?;
                out.extend([c.p, (c.fb - c.fe) * s.s, c.fe * s.s, c.cd]);
                if two_way {
                    out.push(c.m_weak);
                }
            }
            if let Some(ftp) = ftp {
                let u = worst_pull(&run.pulls, s.area, ftp).ok_or("no net uplift")?;
                out.extend([u.t, u.fb / u.fb_adj]);
            }
            Ok(out)
        });
    }
    k.add("base", move |_| Ok(vec![base_fc]));
    {
        let i = i.clone();
        k.add("reference2", move |_| Ok(vec![section_and_factors(&i)?.1.fb_weak]));
    }
    {
        let i = i.clone();
        k.add("post_base", move |r| {
            let b = base_pick(&i, r.get("Pdown")?, r.get("U")?).ok_or("no post base for this post")?;
            Ok(vec![b.down_allow, b.up_allow])
        });
    }
    if let Some(ftp) = ftp {
        k.add("ft_adj", move |_| Ok(vec![ftp]));
    }
    k
}
