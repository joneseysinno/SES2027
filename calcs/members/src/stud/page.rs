//! The wall stud page as a bigraph (ADR 0100; plan stage F, wood family).
//!
//! Section, slenderness, buckling, compression, the Eq. 3.9-3 interaction,
//! bearing and wind deflection are formula nodes. The Rust stays inside
//! sealed nodes with plain names: reference values (keyed by species and
//! grade), size factors, the ASD combinations and the tallest height.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::{Kernels, Reads};
use ses_calc::page::{CodeRef, Compute, Page};
use ses_wood::joist::NDS;
use ses_wood::lumber::values;
use ses_wood::section::SawnSection;
use ses_wood::stud::{StudCheck, StudCombo, StudInput, StudNumbers, check_stud, combo_rows, combos_at, size_factors};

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

pub fn page_of(i: &StudInput, r: &StudCheck) -> Option<Page> {
    let s = SawnSection::from_nominal(i.nominal);
    let v = values(i.species, i.grade);
    let (cf_fc, cf_fb, cr) = size_factors(i.nominal, i.spacing_in <= 24.0).ok()?;
    let mut p = Page::new(ID);
    p.pod("loads", "Loads")
        .pod("section", "Section")
        .pod("material", "Material")
        .pod("stability", "Column stability")
        .pod("compression", "Compression")
        .pod("combined", "Compression and wind bending")
        .pod("bearing", "Bearing on the plate")
        .pod("deflection", "Wind deflection")
        .pod("result", "Result");

    // Loads.
    p.input("loads", "H", "H", "Stud height", i.height_ft, "ft");
    p.input("loads", "s", "s", "Stud spacing", i.spacing_in, "in");
    p.input("loads", "wD", "wD", "Dead load on the wall", i.dead_plf, "plf");
    p.input("loads", "wL", "wL", "Floor live load on the wall", i.live_plf, "plf");
    p.input("loads", "wLr", "wLr", "Roof live load on the wall", i.roof_live_plf, "plf");
    p.input("loads", "wS", "wS", "Snow load on the wall", i.snow_plf, "plf");
    p.input("loads", "qW", "qW", "Wind on the face (C&C, strength level)", i.wind_psf, "psf");
    p.worked("loads", "trib", "t", "Tributary width", i.spacing_in / 12.0, "ft");
    p.compute(Compute::formula("trib", "Tributary width", "loads", "trib", &["s"], "s/12"));

    // Section.
    p.input("section", "b", "b", &format!("Narrow side of {}", i.nominal.label()), s.b, "in");
    p.input("section", "d", "d", &format!("Wide side of {}", i.nominal.label()), s.d, "in");
    p.input("section", "sh", "sh", "Sheathing braces the weak axis (1 yes, 0 no)", if i.sheathed { 1.0 } else { 0.0 }, "");
    p.worked("section", "A", "A", "Area", s.area, "in²");
    p.compute(Compute::formula("area", "Area", "section", "A", &["b", "d"], "b*d"));
    p.worked("section", "S", "S", "Section modulus", s.s, "in³");
    p.compute(Compute::formula("modulus", "Section modulus", "section", "S", &["b", "d"], "b*d^2/6"));
    p.worked("section", "I", "I", "Moment of inertia", s.i, "in⁴");
    p.compute(Compute::formula("inertia", "Moment of inertia", "section", "I", &["b", "d"], "b*d^3/12"));

    // Material.
    for (id, sym, label, x, unit) in [
        ("Fc", "Fc", "Reference compression parallel to grain", v.fc, "psi"),
        ("Fb", "Fb", "Reference bending value", v.fb, "psi"),
        ("E", "E", "Modulus of elasticity", v.e, "psi"),
        ("Emin", "Emin", "Modulus for stability", v.e_min, "psi"),
        ("Fcperp", "Fc⊥", "Compression perpendicular to grain (plate)", v.fc_perp, "psi"),
        ("CM", "CM", "Wet service factor", v.cm, ""),
        ("Ct", "Ct", "Temperature factor", v.ct, ""),
    ] {
        p.worked("material", id, sym, label, x, unit);
    }
    p.compute(
        Compute::sealed("reference", "Reference design values", "material", &["Fc", "Fb", "E", "Emin", "Fcperp", "CM", "Ct"], &[], "Looks up the species and grade (Supplement Table 4A), dry service at normal temperature; the plates are the same species.")
            .uses("species and grade")
            .key("species", i.species.key())
            .key("grade", i.grade.key())
            .cite(nds("Table 4A")),
    );
    p.worked("material", "CFc", "CF", "Size factor, Fc", cf_fc, "");
    p.worked("material", "CFb", "CF", "Size factor, Fb", cf_fb, "");
    p.worked("material", "Cr", "Cr", "Repetitive member factor", cr, "");
    p.worked("material", "c", "c", "Column type constant (sawn lumber)", 0.8, "");
    p.compute(
        Compute::sealed("factors", "Size and repetitive member factors", "material", &["CFc", "CFb", "Cr", "c"], &["s"], "Reads CF for the width from Table 4A and Cr from 4.3.9 (three or more studs at 24 in or less), and c = 0.8 for sawn lumber (3.7.1).")
            .uses("the nominal size")
            .cite(nds("Table 4A"))
            .cite(nds("4.3.9")),
    );

    // Column stability (3.7.1).
    p.worked("stability", "le", "ℓe", "Effective length (Ke = 1, pinned ends)", i.height_ft * 12.0, "in");
    p.compute(Compute::formula("le", "Effective length", "stability", "le", &["H"], "H*12").cite(nds("3.7.1")));
    p.worked("stability", "dk", "d", "Side that buckles", if i.sheathed { s.d } else { s.b }, "in");
    p.compute(Compute::formula("dk", "Side that buckles", "stability", "dk", &["sh", "d", "b"], "if(sh > 0, d, b)"));
    p.worked("stability", "le_d", "ℓe/d", "Slenderness", r.le_d, "");
    p.compute(Compute::formula("le_d", "Slenderness", "stability", "le_d", &["le", "dk"], "le/dk"));
    p.result("stability", "slender_ratio", "(ℓe/d)/50", "Slenderness against the limit of 50", r.items[0].ratio, "");
    p.compute(Compute::formula("slender_ratio", "Slenderness limit", "stability", "slender_ratio", &["le_d"], "le_d/50").cite(nds("3.7.1.4")));
    let eminp = v.e_min * v.cm * v.ct;
    p.worked("stability", "Eminp", "Emin′", "Adjusted Emin", eminp, "psi");
    p.compute(Compute::formula("eminp", "Adjusted Emin", "stability", "Eminp", &["Emin", "CM", "Ct"], "Emin*CM*Ct"));
    p.worked("stability", "FcE", "FcE", "Critical buckling value", r.fce, "psi");
    p.compute(Compute::formula("fce", "Critical buckling value", "stability", "FcE", &["Eminp", "le_d"], "0.822*Eminp/le_d^2").cite(nds("3.7.1")));
    let le_ds = i.height_ft * 12.0 / s.d;
    p.worked("stability", "FcE1", "FcE1", "Critical buckling value, strong axis (wind bending)", 0.822 * eminp / (le_ds * le_ds), "psi");
    p.compute(Compute::formula("fce1", "Critical buckling value, strong axis", "stability", "FcE1", &["Eminp", "le", "d"], "0.822*Eminp/(le/d)^2").cite(nds("3.9.2")));

    // The combinations.
    let axial = worst(&r.combos, |c| c.m_in_lb == 0.0);
    let bend = worst(&r.combos, |c| c.m_in_lb > 0.0);
    let p_max = r.combos.iter().map(|c| c.p_lb).fold(0.0, f64::max);
    let mut makes = vec!["Pmax"];
    p.worked("bearing", "Pmax", "Pmax", "Largest axial load on one stud", p_max, "lb");
    if let Some(c) = axial {
        p.worked("compression", "P", "P", "Axial load on one stud", c.p_lb, "lb").note(format!("{} governs compression", c.name));
        p.worked("compression", "CD", "CD", "Load duration factor", c.cd, "").note(c.name.clone());
        makes.extend(["P", "CD"]);
    }
    if let Some(c) = bend {
        p.worked("combined", "Pb", "P", "Axial load with wind", c.p_lb, "lb").note(format!("{} governs compression and wind", c.name));
        p.worked("combined", "Mb", "M", "Wind moment", c.m_in_lb, "in·lb");
        p.worked("combined", "CDb", "CD", "Load duration factor", c.cd, "").note(c.name.clone());
        makes.extend(["Pb", "Mb", "CDb"]);
    }
    let asce = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    p.compute(
        Compute::sealed("combos", "ASD load combinations", "loads", &makes, &["H", "trib", "wD", "wL", "wLr", "wS", "qW", "A", "S", "Fc", "Fb", "CM", "Ct", "CFc", "CFb", "Cr", "FcE", "FcE1"], "Runs every ASD combination of the adopted ASCE 7 that carries a load this wall has (0.6W on the face for wind), each with the load duration of its shortest load. The worst without wind governs compression, the worst with wind governs the interaction, the heaviest governs bearing.")
            .uses("the adopted ASCE 7 edition")
            .cite(CodeRef::new(asce, "2.4.1"))
            .cite(nds("Table 2.3.2")),
    );

    // Compression (3.6, 3.7.1).
    if let Some(c) = axial {
        let fcs = v.fc * c.cd * v.cm * v.ct * cf_fc;
        p.worked("compression", "Fcs", "Fc*", "Fc with every factor but CP", fcs, "psi");
        p.compute(Compute::formula("fcs", "Fc* (all factors but CP)", "compression", "Fcs", &["Fc", "CD", "CM", "Ct", "CFc"], "Fc*CD*CM*Ct*CFc"));
        p.worked("compression", "CP", "CP", "Column stability factor (Eq. 3.7-1)", c.cp, "");
        p.compute(
            Compute::formula("cp", "Column stability factor CP", "compression", "CP", &["FcE", "Fcs", "c"], "(1 + FcE/Fcs)/(2*c) - sqrt(((1 + FcE/Fcs)/(2*c))^2 - (FcE/Fcs)/c)")
                .implements(nds("Eq. 3.7-1")),
        );
        p.worked("compression", "Fcp", "Fc′", "Adjusted compression value", c.fc_adj, "psi");
        p.compute(Compute::formula("fcp", "Adjusted compression value Fc′", "compression", "Fcp", &["Fcs", "CP"], "Fcs*CP"));
        p.worked("compression", "fc", "fc", "Compression stress", c.fc, "psi");
        p.compute(Compute::formula("fc", "Compression stress", "compression", "fc", &["P", "A"], "P/A"));
        p.result("compression", "axial_ratio", "fc/Fc′", "Compression ratio", c.ratio, "");
        p.compute(Compute::formula("axial_ratio", "Compression check", "compression", "axial_ratio", &["fc", "Fcp"], "fc/Fcp"));
    }
    // Compression and wind bending (3.9.2, Eq. 3.9-3).
    if let Some(c) = bend {
        let fcs = v.fc * c.cd * v.cm * v.ct * cf_fc;
        p.worked("combined", "Fcsb", "Fc*", "Fc with every factor but CP", fcs, "psi");
        p.compute(Compute::formula("fcsb", "Fc* (all factors but CP)", "combined", "Fcsb", &["Fc", "CDb", "CM", "Ct", "CFc"], "Fc*CDb*CM*Ct*CFc"));
        p.worked("combined", "Fcpb", "Fc′", "Adjusted compression value", c.fc_adj, "psi");
        p.compute(
            Compute::formula("fcpb", "Adjusted compression value Fc′", "combined", "Fcpb", &["Fcsb", "FcE", "c"], "Fcsb*max(0, min(1, (1 + FcE/Fcsb)/(2*c) - sqrt(max(0, ((1 + FcE/Fcsb)/(2*c))^2 - (FcE/Fcsb)/c))))")
                .cite(nds("Eq. 3.7-1")),
        );
        p.worked("combined", "fcb", "fc", "Compression stress", c.fc, "psi");
        p.compute(Compute::formula("fcb", "Compression stress", "combined", "fcb", &["Pb", "A"], "Pb/A"));
        p.worked("combined", "fb", "fb", "Bending stress", c.fb, "psi");
        p.compute(Compute::formula("fb", "Bending stress", "combined", "fb", &["Mb", "S"], "Mb/S"));
        p.worked("combined", "Fbp", "Fb′", "Adjusted bending value", c.fb_adj, "psi");
        p.compute(Compute::formula("fbp", "Adjusted bending value Fb′", "combined", "Fbp", &["Fb", "CDb", "CM", "Ct", "CFb", "Cr"], "Fb*CDb*CM*Ct*CFb*Cr").cite(nds("4.3")));
        p.result("combined", "bend_ratio", "Eq. 3.9-3", "Compression and wind bending interaction", c.ratio, "");
        p.compute(
            Compute::formula("interaction", "Compression and bending interaction", "combined", "bend_ratio", &["fcb", "Fcpb", "fb", "Fbp", "FcE1"], "if(fcb >= FcE1, 1/0, (fcb/Fcpb)^2 + fb/(Fbp*(1 - fcb/FcE1)))")
                .cite(nds("Eq. 3.9-3")),
        );
    }
    // Bearing on the plate (3.10).
    let bear = r.items.iter().find(|x| x.name == "Bearing on the plate")?;
    p.worked("bearing", "fbear", "fc⊥", "Bearing stress on the plate", bear.demand, "psi");
    p.compute(Compute::formula("fbear", "Bearing stress", "bearing", "fbear", &["Pmax", "A"], "Pmax/A"));
    p.result("bearing", "bear_ratio", "fc⊥/Fc⊥", "Bearing ratio", bear.ratio, "");
    p.compute(Compute::formula("bear_ratio", "Bearing check", "bearing", "bear_ratio", &["fbear", "Fcperp"], "fbear/Fcperp").cite(nds("3.10")));

    // Wind deflection (IBC Table 1604.3, note f: 0.42 W).
    if let Some(dw) = r.items.iter().find(|x| x.name.starts_with("Wind deflection")) {
        p.input("deflection", "nlim", "n", "Wind deflection limit, L/n", i.defl_limit, "");
        p.worked("deflection", "wdef", "w", "Wind for deflection, 0.42 W", 0.42 * i.wind_psf * i.spacing_in / 12.0 / 12.0, "lb/in");
        p.compute(Compute::formula("wdef", "Wind for deflection", "deflection", "wdef", &["qW", "trib"], "0.42*qW*trib/12").cite(CodeRef::new("IBC 2024", "Table 1604.3")));
        p.worked("deflection", "dW", "Δ", "Wind deflection", dw.demand, "in");
        p.compute(Compute::formula("dW", "Wind deflection", "deflection", "dW", &["wdef", "le", "E", "I"], "5*wdef*le^4/(384*E*I)").cite(nds("3.5")));
        p.worked("deflection", "limW", "L/n", "Deflection limit", dw.capacity, "in");
        p.compute(Compute::formula("limW", "Deflection limit", "deflection", "limW", &["le", "nlim"], "le/nlim"));
        p.result("deflection", "defl_ratio", "Δ/(L/n)", "Wind deflection ratio", dw.ratio, "");
        p.compute(Compute::formula("defl_ratio", "Wind deflection check", "deflection", "defl_ratio", &["dW", "limW"], "dW/limW"));
    }

    p.result("result", "ratio", "ratio", "Governing ratio", r.ratio, "");
    let reads: Vec<&str> = ["slender_ratio", "axial_ratio", "bend_ratio", "bear_ratio", "defl_ratio"]
        .into_iter()
        .filter(|id| p.get(id).is_some())
        .collect();
    let expr = format!("max({})", reads.join(", "));
    p.compute(Compute::formula("governs", "Governing ratio", "result", "ratio", &reads, &expr));
    p.worked("result", "Hmax", "Hmax", "Tallest stud of this size, spacing and load that passes", r.max_height_ft, "ft");
    p.compute(
        Compute::sealed("tallest", "Tallest passing height", "result", &["Hmax"], &[], "Halves the height until the whole check just passes, to the nearest 1/8 in.")
            .uses("every input but the height"),
    );
    Some(p)
}

/// The Rust inside the stud page's sealed nodes.
pub fn kernels(i: &StudInput, r: &StudCheck) -> Kernels {
    let mut k = Kernels::new();
    let i = std::sync::Arc::new(i.clone());
    let has_axial = r.combos.iter().any(|c| c.m_in_lb == 0.0);
    let has_bend = r.combos.iter().any(|c| c.m_in_lb > 0.0);
    {
        let i = i.clone();
        k.add("reference", move |_| {
            let v = values(i.species, i.grade);
            Ok(vec![v.fc, v.fb, v.e, v.e_min, v.fc_perp, v.cm, v.ct])
        });
    }
    {
        let i = i.clone();
        k.add("factors", move |r| {
            let (a, b, c) = size_factors(i.nominal, r.get("s")? <= 24.0)?;
            Ok(vec![a, b, c, 0.8])
        });
    }
    {
        let i = i.clone();
        k.add("combos", move |r: &Reads| {
            let n = StudNumbers {
                height_ft: r.get("H")?,
                trib_ft: r.get("trib")?,
                lines: [r.get("wD")?, r.get("wL")?, r.get("wLr")?, r.get("wS")?],
                wind_psf: r.get("qW")?,
                area: r.get("A")?,
                s: r.get("S")?,
                fc: r.get("Fc")?,
                fb: r.get("Fb")?,
                cm: r.get("CM")?,
                ct: r.get("Ct")?,
                cf_fc: r.get("CFc")?,
                cf_fb: r.get("CFb")?,
                cr: r.get("Cr")?,
                fce: r.get("FcE")?,
                fce1: r.get("FcE1")?,
            };
            let combos = combos_at(&combo_rows(&i)?, &n);
            let mut out = vec![combos.iter().map(|c| c.p_lb).fold(0.0, f64::max)];
            if has_axial {
                let c = worst(&combos, |c| c.m_in_lb == 0.0).ok_or("no combination without wind")?;
                out.extend([c.p_lb, c.cd]);
            }
            if has_bend {
                let c = worst(&combos, |c| c.m_in_lb > 0.0).ok_or("no combination with wind")?;
                out.extend([c.p_lb, c.m_in_lb, c.cd]);
            }
            Ok(out)
        });
    }
    k.add("tallest", move |_| Ok(vec![check_stud(&i)?.max_height_ft]));
    k
}
