//! The stud wall page as a bigraph (ADR 0100; plan stage F, wood family).
//!
//! The load on one stud, slenderness, buckling, compression, Eq. 3.9-3,
//! shear, bearing and wind deflection are formula nodes. The Rust stays
//! inside sealed nodes with plain names: the load lists, reference values
//! and factors, the ASD combinations, the studs beside each opening, and the
//! tallest height.

use std::sync::Arc;

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::{Kernels, Reads};
use ses_calc::page::{CodeRef, Compute, Page};
use ses_wood::joist::NDS;
use ses_wood::stud::{PieceLoads, StudCheck, StudCombo, StudFactors, StudInput, check_openings, check_stud, combos_at, rows, section_and_factors, stance, top_loads};

use super::ID;

fn nds(loc: &str) -> CodeRef {
    CodeRef::new(NDS, loc)
}

/// The page of a stored run; `None` when the input or result does not read.
pub fn page(input: &Value, outcome: &Outcome) -> Option<Page> {
    let i: StudInput = serde_json::from_value(input.clone()).ok()?;
    let r: StudCheck = serde_json::from_value(outcome.result.clone()).ok()?;
    page_of(&i, &r)
}

fn worst<'a>(combos: &'a [StudCombo], pick: impl Fn(&StudCombo) -> bool) -> Option<&'a StudCombo> {
    combos.iter().filter(|c| pick(c)).max_by(|a, b| a.ratio.total_cmp(&b.ratio))
}

fn most_shear(combos: &[StudCombo]) -> Option<&StudCombo> {
    combos.iter().filter(|c| c.fv > 0.0).max_by(|a, b| (a.fv / a.fv_adj).total_cmp(&(b.fv / b.fv_adj)))
}

/// Every factor on the page: id, symbol, name, value.
fn factor_list(f: &StudFactors) -> Vec<(&'static str, &'static str, &'static str, f64)> {
    let mut out = vec![
        ("CMc", "CM", "Wet service factor, Fc", f.cm_fc),
        ("CMb", "CM", "Wet service factor, Fb", f.cm_fb),
        ("CMv", "CM", "Wet service factor, Fv", f.cm_fv),
        ("CMe", "CM", "Wet service factor, E and Emin", f.cm_e),
        ("CMp", "CM", "Wet service factor, Fc⊥", f.cm_perp),
        ("Ct", "Ct", "Temperature factor", f.ct),
        ("CtE", "Ct", "Temperature factor, E and Emin", f.ct_e),
        ("Ci", "Ci", "Incising factor, Fc, Fb and Fv", f.ci),
        ("CiE", "Ci", "Incising factor, E and Emin", f.ci_e),
        ("CFc", "CF", "Size factor, Fc", f.cf_fc),
        ("CFb", "CF", "Size factor, Fb", f.cf_fb),
        ("Cr", "Cr", "Repetitive member factor", f.cr),
        ("Cb", "Cb", "Bearing area factor, plate", f.cb),
        ("c", "c", "Column type constant", f.c),
        ("Ke", "Ke", "Buckling length coefficient", f.ke),
        ("Coc", "C", "Any other factor on Fc", f.other_fc),
        ("Cob", "C", "Any other factor on Fb", f.other_fb),
        ("kW", "kW", "Part of the wind that deflection takes", f.defl_share),
    ];
    out.extend(f.cp.map(|x| ("CPo", "CP", "Column stability factor, set by the engineer", x)));
    out.extend(f.cl.map(|x| ("CLo", "CL", "Beam stability factor, set by the engineer", x)));
    out
}

/// The weak-axis length between supports, ft (0: sheathed).
fn weak_ft(i: &StudInput) -> f64 {
    if i.sheathed {
        0.0
    } else if i.weak_unbraced_ft > 0.0 {
        i.weak_unbraced_ft.min(i.height_ft)
    } else {
        i.height_ft
    }
}

const REFERENCE: [&str; 6] = ["Fc", "Fb", "Fv", "E", "Emin", "Fcperp"];

pub fn page_of(i: &StudInput, r: &StudCheck) -> Option<Page> {
    let (s, f, st) = (&r.section, &r.factors, &r.stance);
    let item = |n: &str| r.items.iter().find(|x| x.name == n);
    let asce = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    let mut p = Page::new(ID);
    p.pod("loads", "Loads")
        .pod("section", "Section")
        .pod("material", "Material")
        .pod("stability", "Column stability")
        .pod("compression", "Compression")
        .pod("combined", "Compression and bending")
        .pod("shear", "Shear")
        .pod("bearing", "Bearing on the plate")
        .pod("deflection", "Wind deflection")
        .pod("openings", "Kings and trimmers")
        .pod("result", "Result");

    // Loads.
    p.input("loads", "H", "h", "Stud height", i.height_ft, "ft");
    p.input("loads", "s", "s", "Stud spacing", i.spacing_in, "in");
    p.input("loads", "ww", "ww", "Weight of the wall", i.wall_psf, "psf");
    p.input("loads", "pw", "pw", "Wind on the face (C&C, strength level)", i.wind_psf, "psf");
    p.input("loads", "SDS", "SDS", "Design spectral acceleration (0: not checked)", i.sds, "");
    p.input("loads", "Ie", "Ie", "Seismic importance factor", i.ie, "");
    let line = ["wD", "wL", "wS", "wLr"];
    for (k, name) in ["Dead load", "Floor live load", "Snow", "Roof live load"].iter().enumerate() {
        p.worked("loads", line[k], line[k], &format!("{name} on the top plate"), r.top_plf[k], "plf");
    }
    p.compute(
        Compute::sealed("top", "Load on the top plate", "loads", &line, &[], "Adds each area load times its width, and each line load, by case.")
            .uses("the floors, roofs and line loads"),
    );
    p.worked("loads", "trib", "t", "Width of wall on one stud", i.spacing_in / 12.0, "ft");
    p.compute(Compute::formula("trib", "Width of wall on one stud", "loads", "trib", &["s"], "s/12"));
    for (k, (id, sym)) in [("PD", "PD"), ("PL", "PL"), ("PS", "PS"), ("PLr", "PLr")].into_iter().enumerate() {
        p.worked("loads", id, sym, &format!("Axial load on one stud, {}", ses_wood::stud::CASES[k]), r.loads.axial[k], "lb");
        if k == 0 {
            p.compute(Compute::formula(id, "Dead load on one stud", "loads", id, &["wD", "ww", "H", "trib"], "wD*trib + ww*H*trib").cite(CodeRef::new(asce.clone(), "3.1")));
        } else {
            p.compute(Compute::formula(id, "Load on one stud", "loads", id, &[line[k], "trib"], &format!("{}*trib", line[k])));
        }
    }
    p.worked("loads", "wW", "wW", "Wind along one stud", r.loads.wind_plf, "plf");
    p.compute(Compute::formula("wW", "Wind along one stud", "loads", "wW", &["pw", "trib"], "pw*trib"));
    p.worked("loads", "wE", "wE", "Earthquake along one stud", r.loads.seismic_plf, "plf");
    p.compute(
        Compute::formula("wE", "Earthquake along one stud", "loads", "wE", &["SDS", "Ie", "ww", "trib"], "if(SDS > 0, max(0.4*SDS*Ie, 0.1)*ww*trib, 0)")
            .cite(CodeRef::new(asce.clone(), "12.11.1")),
    );

    // Section.
    p.input("section", "b", "b", &format!("Narrow side of {}", i.nominal.label()), s.b, "in");
    p.input("section", "d", "d", &format!("Wide side of {}", i.nominal.label()), s.d, "in");
    p.input("section", "lw", "ℓw", "Weak axis unbraced length (0: sheathed)", weak_ft(i), "ft");
    p.worked("section", "A", "A", "Area", s.area, "in²");
    p.compute(Compute::formula("area", "Area", "section", "A", &["b", "d"], "b*d"));
    p.worked("section", "S", "S", "Section modulus", s.s, "in³");
    p.compute(Compute::formula("modulus", "Section modulus", "section", "S", &["b", "d"], "b*d^2/6"));
    p.worked("section", "I", "I", "Moment of inertia", s.i, "in⁴");
    p.compute(Compute::formula("inertia", "Moment of inertia", "section", "I", &["b", "d"], "b*d^3/12"));

    // Material.
    for (id, sym, label, x) in [
        ("Fc", "Fc", "Reference compression parallel to grain", f.fc),
        ("Fb", "Fb", "Reference bending value", f.fb),
        ("Fv", "Fv", "Reference shear value", f.fv),
        ("E", "E", "Modulus of elasticity", f.e),
        ("Emin", "Emin", "Modulus for stability", f.e_min),
        ("Fcperp", "Fc⊥", "Compression perpendicular to grain (plate)", f.fc_perp),
    ] {
        p.worked("material", id, sym, label, x, "psi");
    }
    p.compute(
        Compute::sealed("reference", "Reference design values", "material", &REFERENCE, &[], &format!("Looks up {}, and Fc⊥ for the plate's species. A value the engineer set replaces its own.", f.source))
            .uses("species, grading and grade, and the plate")
            .key("species", i.species.key())
            .key("grade", i.grade.key())
            .cite(nds("Table 4A")),
    );
    let factors = factor_list(f);
    for (id, sym, label, x) in &factors {
        p.worked("material", id, sym, label, *x, "");
    }
    let ids: Vec<&str> = factors.iter().map(|x| x.0).collect();
    p.compute(
        Compute::sealed("factors", "Adjustment factors", "material", &ids, &[], "Reads each factor for the size, the service condition and the spacing. Cr is 1.15 for sheathed studs at 24 in or less, c is 0.8 for sawn lumber. A factor the engineer set replaces its own.")
            .uses("the size, spacing, sheathing, moisture, incising and temperature")
            .cite(nds("4.3"))
            .cite(nds("4.3.9")),
    );

    // Column stability (3.7.1).
    p.worked("stability", "le", "ℓe", "Effective length, strong axis", f.ke * i.height_ft * 12.0, "in");
    p.compute(Compute::formula("le", "Effective length", "stability", "le", &["Ke", "H"], "Ke*H*12").cite(nds("3.7.1")));
    p.worked("stability", "le_d", "ℓe/d", "Slenderness, the larger of the two ways", st.slender(), "");
    p.compute(Compute::formula("le_d", "Slenderness", "stability", "le_d", &["le", "d", "Ke", "lw", "b"], "max(le/d, Ke*lw*12/b)"));
    p.result("stability", "slender_ratio", "(ℓe/d)/50", "Slenderness against the limit of 50", item("Slenderness ℓe/d")?.ratio, "");
    p.compute(Compute::formula("slender_ratio", "Slenderness limit", "stability", "slender_ratio", &["le_d"], "le_d/50").cite(nds("3.7.1.4")));
    p.worked("stability", "Eminp", "Emin′", "Adjusted Emin", f.e_min_adj(), "psi");
    p.compute(Compute::formula("eminp", "Adjusted Emin", "stability", "Eminp", &["Emin", "CMe", "CtE", "CiE"], "Emin*CMe*CtE*CiE"));
    p.worked("stability", "FcE", "FcE", "Critical buckling value", st.fce, "psi");
    p.compute(Compute::formula("fce", "Critical buckling value", "stability", "FcE", &["Eminp", "le_d"], "0.822*Eminp/le_d^2").cite(nds("3.7.1")));
    p.worked("stability", "FcE1", "FcE1", "Critical buckling value, strong axis", st.fce1, "psi");
    p.compute(Compute::formula("fce1", "Critical buckling value, strong axis", "stability", "FcE1", &["Eminp", "le", "d"], "0.822*Eminp/(le/d)^2").cite(nds("3.9.2")));
    p.worked("stability", "RB", "RB", "Bending slenderness (0: edge held by sheathing)", st.rb, "");
    p.compute(
        Compute::sealed("rb", "Bending slenderness", "stability", &["RB"], &["H", "lw", "b", "d"], "Reads the effective length for the blocking from Table 3.3.3 (any loading), then RB = √(ℓe·d/b²).")
            .cite(nds("3.3.3")),
    );

    // The combinations.
    let axial = worst(&r.combos, |c| c.m_in_lb == 0.0);
    let bend = worst(&r.combos, |c| c.m_in_lb > 0.0);
    let shear = most_shear(&r.combos);
    let mut makes = vec!["Pmax"];
    p.worked("bearing", "Pmax", "Pmax", "Largest axial load on one stud", r.combos.iter().map(|c| c.p_lb).fold(0.0, f64::max), "lb");
    if let Some(c) = axial {
        p.worked("compression", "P", "P", "Axial load on one stud", c.p_lb, "lb").note(format!("{} governs compression", c.name));
        p.worked("compression", "CD", "CD", "Load duration factor", c.cd, "").note(c.name.clone());
        makes.extend(["P", "CD"]);
    }
    if let Some(c) = bend {
        p.worked("combined", "Pb", "P", "Axial load with side load", c.p_lb, "lb").note(format!("{} governs compression and bending", c.name));
        p.worked("combined", "wb", "w", "Side load along the stud", c.w_plf, "plf");
        p.worked("combined", "CDb", "CD", "Load duration factor", c.cd, "").note(c.name.clone());
        makes.extend(["Pb", "wb", "CDb"]);
    }
    if let Some(c) = shear {
        p.worked("shear", "wv", "w", "Side load along the stud", c.w_plf, "plf").note(format!("{} governs shear", c.name));
        p.worked("shear", "CDv", "CD", "Load duration factor", c.cd, "").note(c.name.clone());
        makes.extend(["wv", "CDv"]);
    }
    let mut reads = vec!["H", "SDS", "PD", "PL", "PS", "PLr", "wW", "wE", "A", "S", "Fc", "Fb", "Fv", "Eminp", "FcE", "FcE1", "RB"];
    reads.extend(COMBO_FACTORS.iter().filter(|x| ids.contains(x)));
    p.compute(
        Compute::sealed("combos", "ASD load combinations", "loads", &makes, &reads, "Runs every ASD combination of the adopted ASCE 7 that carries a load this wall has, each with the load duration of its shortest load. The worst without side load governs compression, the worst with it governs the interaction, and the heaviest governs bearing. 0.2·SDS·D rides with earthquake.")
            .uses("the adopted ASCE 7 edition")
            .cite(CodeRef::new(asce, "2.4.1"))
            .cite(nds("Table 2.3.2")),
    );

    // Compression (3.6, 3.7.1).
    const FC_STAR: &str = "CMc*Ct*CFc*Ci*Coc";
    if let Some(c) = axial {
        p.worked("compression", "Fcs", "Fc*", "Fc with every factor but CP", c.fc_star, "psi");
        p.compute(Compute::formula("fcs", "Fc* (all factors but CP)", "compression", "Fcs", &["Fc", "CD", "CMc", "Ct", "CFc", "Ci", "Coc"], &format!("Fc*CD*{FC_STAR}")));
        p.worked("compression", "CP", "CP", "Column stability factor", c.cp, "");
        p.compute(if f.cp.is_some() {
            Compute::formula("cp", "Column stability factor CP, set by the engineer", "compression", "CP", &["CPo"], "CPo")
        } else {
            Compute::formula("cp", "Column stability factor CP", "compression", "CP", &["FcE", "Fcs", "c"], "(1 + FcE/Fcs)/(2*c) - sqrt(((1 + FcE/Fcs)/(2*c))^2 - (FcE/Fcs)/c)")
                .implements(nds("Eq. 3.7-1"))
        });
        p.worked("compression", "Fcp", "Fc′", "Adjusted compression value", c.fc_adj, "psi");
        p.compute(Compute::formula("fcp", "Adjusted compression value Fc′", "compression", "Fcp", &["Fcs", "CP"], "Fcs*CP"));
        p.worked("compression", "fc", "fc", "Compression stress", c.fc, "psi");
        p.compute(Compute::formula("fc", "Compression stress", "compression", "fc", &["P", "A"], "P/A"));
        p.result("compression", "axial_ratio", "fc/Fc′", "Compression ratio", c.ratio, "");
        p.compute(Compute::formula("axial_ratio", "Compression check", "compression", "axial_ratio", &["fc", "Fcp"], "fc/Fcp"));
    }

    // Compression and bending (3.9.2, Eq. 3.9-3).
    if let Some(c) = bend {
        p.worked("combined", "Mb", "M", "Moment at midheight", c.m_in_lb, "in·lb");
        p.compute(Compute::formula("mb", "Moment at midheight", "combined", "Mb", &["wb", "H"], "wb*H^2/8*12"));
        p.worked("combined", "Fcsb", "Fc*", "Fc with every factor but CP", c.fc_star, "psi");
        p.compute(Compute::formula("fcsb", "Fc* (all factors but CP)", "combined", "Fcsb", &["Fc", "CDb", "CMc", "Ct", "CFc", "Ci", "Coc"], &format!("Fc*CDb*{FC_STAR}")));
        p.worked("combined", "CPb", "CP", "Column stability factor", c.cp, "");
        p.compute(if f.cp.is_some() {
            Compute::formula("cpb", "Column stability factor CP, set by the engineer", "combined", "CPb", &["CPo"], "CPo")
        } else {
            Compute::formula("cpb", "Column stability factor CP", "combined", "CPb", &["FcE", "Fcsb", "c"], "(1 + FcE/Fcsb)/(2*c) - sqrt(((1 + FcE/Fcsb)/(2*c))^2 - (FcE/Fcsb)/c)")
                .implements(nds("Eq. 3.7-1"))
        });
        p.worked("combined", "Fcpb", "Fc′", "Adjusted compression value", c.fc_adj, "psi");
        p.compute(Compute::formula("fcpb", "Adjusted compression value Fc′", "combined", "Fcpb", &["Fcsb", "CPb"], "Fcsb*CPb"));
        p.worked("combined", "fcb", "fc", "Compression stress", c.fc, "psi");
        p.compute(Compute::formula("fcb", "Compression stress", "combined", "fcb", &["Pb", "A"], "max(Pb, 0)/A"));
        p.worked("combined", "fb", "fb", "Bending stress", c.fb, "psi");
        p.compute(Compute::formula("fb", "Bending stress", "combined", "fb", &["Mb", "S"], "Mb/S"));
        p.worked("combined", "Fbs", "Fb*", "Fb with every factor but CL", c.fb_adj / c.cl, "psi");
        p.compute(Compute::formula("fbs", "Fb* (all factors but CL)", "combined", "Fbs", &["Fb", "CDb", "CMb", "Ct", "CFb", "Ci", "Cob", "Cr"], "Fb*CDb*CMb*Ct*CFb*Ci*Cob*Cr").cite(nds("4.3")));
        p.worked("combined", "CL", "CL", "Beam stability factor", c.cl, "");
        p.compute(if f.cl.is_some() {
            Compute::formula("cl", "Beam stability factor CL, set by the engineer", "combined", "CL", &["CLo"], "CLo")
        } else {
            const FBE: &str = "(1.2*Eminp/RB^2/Fbs)";
            Compute::formula("cl", "Beam stability factor CL", "combined", "CL", &["RB", "Eminp", "Fbs"], &format!("if(RB > 0, (1 + {FBE})/1.9 - sqrt(((1 + {FBE})/1.9)^2 - {FBE}/0.95), 1)"))
                .cite(nds("3.3.3"))
        });
        p.worked("combined", "Fbp", "Fb′", "Adjusted bending value", c.fb_adj, "psi");
        p.compute(Compute::formula("fbp", "Adjusted bending value Fb′", "combined", "Fbp", &["Fbs", "CL"], "Fbs*CL"));
        p.result("combined", "bend_ratio", "Eq. 3.9-3", "Compression and bending interaction", c.ratio, "");
        p.compute(
            Compute::formula("interaction", "Compression and bending interaction", "combined", "bend_ratio", &["fcb", "Fcpb", "fb", "Fbp", "FcE1"], "if(fcb >= FcE1, 1/0, (fcb/Fcpb)^2 + fb/(Fbp*(1 - fcb/FcE1)))")
                .cite(nds("Eq. 3.9-3")),
        );
    }

    // Shear (3.4.2).
    if let Some(c) = shear {
        p.worked("shear", "fv", "fv", "Shear stress at the plate", c.fv, "psi");
        p.compute(Compute::formula("fv", "Shear stress", "shear", "fv", &["wv", "H", "A"], "1.5*(wv*H/2)/A").cite(nds("Eq. 3.4-2")));
        p.worked("shear", "Fvp", "Fv′", "Adjusted shear value", c.fv_adj, "psi");
        p.compute(Compute::formula("fvp", "Adjusted shear value Fv′", "shear", "Fvp", &["Fv", "CDv", "CMv", "Ct", "Ci"], "Fv*CDv*CMv*Ct*Ci").cite(nds("4.3")));
        p.result("shear", "shear_ratio", "fv/Fv′", "Shear ratio", c.fv / c.fv_adj, "");
        p.compute(Compute::formula("shear_ratio", "Shear check", "shear", "shear_ratio", &["fv", "Fvp"], "fv/Fvp"));
    }

    // Bearing on the plate (3.10.2).
    let bear = item("Bearing on the plate")?;
    p.worked("bearing", "fbear", "fc⊥", "Bearing stress on the plate", bear.demand, "psi");
    p.compute(Compute::formula("fbear", "Bearing stress", "bearing", "fbear", &["Pmax", "A"], "Pmax/A"));
    p.worked("bearing", "Fcperpp", "Fc⊥′", "Adjusted bearing value of the plate", f.fc_perp_adj(), "psi");
    p.compute(Compute::formula("fcperpp", "Adjusted bearing value", "bearing", "Fcperpp", &["Fcperp", "CMp", "Ct", "Cb"], "Fcperp*CMp*Ct*Cb").cite(nds("4.3")));
    p.result("bearing", "bear_ratio", "fc⊥/Fc⊥′", "Bearing ratio", bear.ratio, "");
    p.compute(Compute::formula("bear_ratio", "Bearing check", "bearing", "bear_ratio", &["fbear", "Fcperpp"], "fbear/Fcperpp").cite(nds("3.10.2")));

    // Wind deflection (IBC Table 1604.3, note f: 0.42 W).
    let dw = item("Wind deflection")?;
    p.input("deflection", "nlim", "n", "Wind deflection limit, h/n", i.defl_limit, "");
    p.worked("deflection", "wdef", "w", "Wind for deflection", f.defl_share * r.loads.wind_plf / 12.0, "lb/in");
    p.compute(Compute::formula("wdef", "Wind for deflection", "deflection", "wdef", &["kW", "wW"], "kW*wW/12").cite(CodeRef::new("ibc-2024", "Table 1604.3")));
    p.worked("deflection", "Ep", "E′", "Adjusted modulus of elasticity", f.e_adj(), "psi");
    p.compute(Compute::formula("ep", "Adjusted modulus of elasticity", "deflection", "Ep", &["E", "CMe", "CtE", "CiE"], "E*CMe*CtE*CiE"));
    p.worked("deflection", "dW", "Δ", "Wind deflection", dw.demand, "in");
    p.compute(Compute::formula("dW", "Wind deflection", "deflection", "dW", &["wdef", "H", "Ep", "I"], "5*wdef*(H*12)^4/(384*Ep*I)").cite(nds("3.5")));
    p.worked("deflection", "limW", "h/n", "Deflection limit", dw.capacity, "in");
    p.compute(Compute::formula("limW", "Deflection limit", "deflection", "limW", &["H", "nlim"], "H*12/nlim"));
    p.result("deflection", "defl_ratio", "Δ/(h/n)", "Wind deflection ratio", dw.ratio, "");
    p.compute(Compute::formula("defl_ratio", "Wind deflection check", "deflection", "defl_ratio", &["dW", "limW"], "dW/limW"));

    // Kings and trimmers, each side of every opening.
    let mut of_openings = Vec::new();
    for (k, o) in r.openings.iter().enumerate() {
        let n = k + 1;
        let made = [format!("kings{n}"), format!("king_ratio{n}"), format!("trimmers{n}"), format!("trimmer_ratio{n}")];
        p.worked("openings", &made[0], "n", &format!("Kings each side of {}", o.label), o.kings as f64, "");
        p.result("openings", &made[1], "king ratio", &format!("King studs, {}: {}", o.label, o.king_governs), o.king_ratio, "");
        p.worked("openings", &made[2], "n", &format!("Trimmers each side of {}", o.label), o.trimmers as f64, "");
        p.result("openings", &made[3], "trimmer ratio", &format!("Trimmer studs, {}: {}", o.label, o.trimmer_governs), o.trimmer_ratio, "");
        p.compute(
            Compute::sealed(&format!("opening{n}"), &format!("Studs beside {}", o.label), "openings", &made.each_ref().map(String::as_str), &[], "Gives the kings half the opening's wind and the trimmers the header's end reaction, runs the checks of the typical stud on each, and takes the number typed or the fewest that pass. The detailed results show every step.")
                .uses("every load, the stud and its factors, and the opening's row")
                .cite(nds("3.9.2"))
                .cite(nds("3.10.2")),
        );
        of_openings.extend([made[1].clone(), made[3].clone()]);
    }

    p.result("result", "ratio", "ratio", "Governing ratio", r.ratio, "");
    let reads: Vec<&str> = ["slender_ratio", "axial_ratio", "bend_ratio", "shear_ratio", "bear_ratio", "defl_ratio"]
        .into_iter()
        .chain(of_openings.iter().map(String::as_str))
        .filter(|id| p.get(id).is_some())
        .collect();
    let expr = format!("max({})", reads.join(", "));
    p.compute(Compute::formula("governs", "Governing ratio", "result", "ratio", &reads, &expr));
    p.worked("result", "Hmax", "hmax", "Tallest stud of this size, spacing and load that passes", r.max_height_ft, "ft");
    p.compute(
        Compute::sealed("tallest", "Tallest passing height", "result", &["Hmax"], &[], "Halves the height until every check of the typical stud just passes, to the nearest 1/8 in. Openings do not count.")
            .uses("every input but the height and the openings"),
    );
    Some(p)
}

/// The factors the combinations read; the last two only where they are set.
const COMBO_FACTORS: [&str; 13] = ["CMc", "CMb", "CMv", "Ct", "Ci", "CFc", "CFb", "Cr", "c", "Coc", "Cob", "CPo", "CLo"];

/// The Rust inside the stud page's sealed nodes.
pub fn kernels(i: &StudInput, r: &StudCheck) -> Kernels {
    let mut k = Kernels::new();
    let i = Arc::new(i.clone());
    let has_axial = r.combos.iter().any(|c| c.m_in_lb == 0.0);
    let has_bend = r.combos.iter().any(|c| c.m_in_lb > 0.0);
    let has_shear = most_shear(&r.combos).is_some();
    {
        let i = i.clone();
        k.add("top", move |_| Ok(top_loads(&i).to_vec()));
    }
    {
        let i = i.clone();
        k.add("reference", move |_| {
            let (_, f) = section_and_factors(&i)?;
            Ok(vec![f.fc, f.fb, f.fv, f.e, f.e_min, f.fc_perp])
        });
    }
    {
        let i = i.clone();
        k.add("factors", move |_| Ok(factor_list(&section_and_factors(&i)?.1).iter().map(|x| x.3).collect()));
    }
    {
        let i = i.clone();
        k.add("rb", move |r| {
            let (mut s, f) = section_and_factors(&i)?;
            (s.b, s.d) = (r.get("b")?, r.get("d")?);
            let lw = r.get("lw")?;
            let t = StudInput { weak_unbraced_ft: lw, ..(*i).clone() };
            Ok(vec![stance(&t, &s, &f, r.get("H")?, lw <= 0.0).rb])
        });
    }
    {
        let i = i.clone();
        k.add("combos", move |r: &Reads| {
            let (mut s, mut f) = section_and_factors(&i)?;
            (s.area, s.s) = (r.get("A")?, r.get("S")?);
            (f.fc, f.fb, f.fv) = (r.get("Fc")?, r.get("Fb")?, r.get("Fv")?);
            (f.cm_fc, f.cm_fb, f.cm_fv) = (r.get("CMc")?, r.get("CMb")?, r.get("CMv")?);
            (f.ct, f.ci) = (r.get("Ct")?, r.get("Ci")?);
            (f.cf_fc, f.cf_fb, f.cr, f.c) = (r.get("CFc")?, r.get("CFb")?, r.get("Cr")?, r.get("c")?);
            (f.other_fc, f.other_fb) = (r.get("Coc")?, r.get("Cob")?);
            (f.cp, f.cl) = (r.maybe("CPo"), r.maybe("CLo"));
            // Emin′ comes made up, so its factors are 1 here.
            (f.e_min, f.cm_e, f.ct_e, f.ci_e) = (r.get("Eminp")?, 1.0, 1.0, 1.0);
            let h = r.get("H")?;
            let mut st = stance(&i, &s, &f, h, i.sheathed);
            (st.fce, st.fce1, st.rb) = (r.get("FcE")?, r.get("FcE1")?, r.get("RB")?);
            let l = PieceLoads {
                axial: [r.get("PD")?, r.get("PL")?, r.get("PS")?, r.get("PLr")?],
                wind_plf: r.get("wW")?,
                seismic_plf: r.get("wE")?,
            };
            let t = StudInput { sds: r.get("SDS")?, ..(*i).clone() };
            let combos = combos_at(&rows(&t)?, &s, &f, &st, &l, f.cr);
            let mut out = vec![combos.iter().map(|c| c.p_lb).fold(0.0, f64::max)];
            if has_axial {
                let c = worst(&combos, |c| c.m_in_lb == 0.0).ok_or("no combination without side load")?;
                out.extend([c.p_lb, c.cd]);
            }
            if has_bend {
                let c = worst(&combos, |c| c.m_in_lb > 0.0).ok_or("no combination with side load")?;
                out.extend([c.p_lb, c.w_plf, c.cd]);
            }
            if has_shear {
                let c = most_shear(&combos).ok_or("no combination with side load")?;
                out.extend([c.w_plf, c.cd]);
            }
            Ok(out)
        });
    }
    for n in 0..r.openings.len() {
        let i = i.clone();
        k.add(&format!("opening{}", n + 1), move |_| {
            let all = check_openings(&i)?;
            let o = all.get(n).ok_or("no such opening")?;
            Ok(vec![o.kings as f64, o.king_ratio, o.trimmers as f64, o.trimmer_ratio])
        });
    }
    k.add("tallest", move |_| Ok(vec![check_stud(&i)?.max_height_ft]));
    k
}
