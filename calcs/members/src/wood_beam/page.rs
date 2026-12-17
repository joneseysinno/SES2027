//! The wood beam page as a bigraph (ADR 0100, stage A).
//!
//! Built from a stored run, so it changes no number: each value here is a
//! number the method's Rust already worked out, and each compute node says
//! what it was worked out from. Nodes that are one formula carry it, and a
//! test computes every one of them again (and the NDS equations again from
//! the code library) on every golden case. Nodes whose inside is more than
//! a formula are sealed and say what they do.
//!
//! Value ids follow the code library's NDS symbols where it has one
//! (`le`, `RB`, `Eminp`, `FbE`, `Fbs`, `CL`, `fv`, `V`, `b`, `d`), so the
//! library's formulas read the page by name.

use serde_json::Value;
use ses_calc::Outcome;
use ses_calc::evaluate::{Kernels, Reads};
use ses_calc::page::{CodeRef, Compute, Page};
use ses_wood::beam::{
    BearsOn, Cite, Factors, MemberKind, Section, SpanRule, WoodBeamInput, WoodBeamResult, combo_checks,
    deflection_of, end_reactions, support_fc,
};
use ses_wood::beam::products::Product;
use ses_wood::joist::NDS;

use super::ID;

fn nds(loc: &str) -> CodeRef {
    CodeRef::new(NDS, loc)
}

/// A method citation (`nds-2024`, `Table 4A`) as a library reference.
fn cite(c: &Cite) -> CodeRef {
    let edition = ses_codes::catalog()
        .edition_by_key(&c.code)
        .map(|e| e.id.clone())
        .unwrap_or_else(|| c.code.clone());
    CodeRef::new(edition, c.loc.clone())
}

/// The page of a stored run; `None` when the input or result does not read.
pub fn page(input: &Value, outcome: &Outcome) -> Option<Page> {
    let i: WoodBeamInput = serde_json::from_value(input.clone()).ok()?;
    let r: WoodBeamResult = serde_json::from_value(outcome.result.clone()).ok()?;
    Some(page_of(&i, &r))
}

pub fn page_of(i: &WoodBeamInput, r: &WoodBeamResult) -> Page {
    let g = &r.geometry;
    let sec = &r.section;
    let f = &r.factors;
    let mut p = Page::new(ID);
    p.pod("span", "Span and bearing")
        .pod("section", "Section")
        .pod("loads", "Loads")
        .pod("material", "Material")
        .pod("bending", "Bending")
        .pod("shear", "Shear")
        .pod("bearing", "Bearing")
        .pod("deflection", "Deflection")
        .pod("result", "Result");

    // Span and bearing (NDS 3.2.1).
    p.input(
        "span",
        "opening",
        "opening",
        "Clear opening",
        g.opening_ft,
        "ft",
    );
    p.input(
        "span",
        "lbA",
        "ℓb,A",
        "Bearing provided at A",
        g.bearing_in[0],
        "in",
    );
    p.input(
        "span",
        "lbB",
        "ℓb,B",
        "Bearing provided at B",
        g.bearing_in[1],
        "in",
    );
    p.worked(
        "span",
        "aA",
        "aA",
        "End of span to the reaction at A",
        g.face_in[0],
        "in",
    );
    p.worked(
        "span",
        "aB",
        "aB",
        "End of span to the reaction at B",
        g.face_in[1],
        "in",
    );
    let rule = match i.span_rule {
        SpanRule::CenterOfBearing => "at the centre of the bearing",
        SpanRule::HalfRequired => "at half the bearing required (NDS 3.2.1)",
    };
    p.compute(
        Compute::sealed(
            "reactions_at",
            "Where each reaction acts",
            "span",
            &["aA", "aB"],
            &["lbA", "lbB"],
            &format!("Each reaction acts {rule}; a hanger end adds no length."),
        )
        .uses("the span rule and what each end bears on")
        .cite(nds("3.2.1")),
    );
    p.worked("span", "L", "L", "Design span", g.span_ft, "ft");
    p.compute(
        Compute::formula(
            "span",
            "Design span",
            "span",
            "L",
            &["opening", "aA", "aB"],
            "opening + (aA + aB)/12",
        )
        .cite(nds("3.2.1")),
    );

    // Section.
    p.input(
        "section",
        "b",
        "b",
        &format!("Width of {}", sec.label),
        sec.b,
        "in",
    );
    p.input(
        "section",
        "d",
        "d",
        &format!("Depth of {}", sec.label),
        sec.d,
        "in",
    );
    p.worked("section", "A", "A", "Area", sec.area, "in²");
    p.worked("section", "S", "S", "Section modulus", sec.s, "in³");
    p.worked("section", "I", "I", "Moment of inertia", sec.i, "in⁴");
    p.compute(Compute::formula(
        "area",
        "Area",
        "section",
        "A",
        &["b", "d"],
        "b*d",
    ));
    p.compute(Compute::formula(
        "modulus",
        "Section modulus",
        "section",
        "S",
        &["b", "d"],
        "b*d^2/6",
    ));
    p.compute(Compute::formula(
        "inertia",
        "Moment of inertia",
        "section",
        "I",
        &["b", "d"],
        "b*d^3/12",
    ));

    // Loads and the governing combinations.
    let cases = [("wD", "D"), ("wL", "L"), ("wS", "S"), ("wLr", "Lr")];
    for (k, (id, case)) in cases.iter().enumerate() {
        p.worked(
            "loads",
            id,
            &format!("w{case}"),
            &format!("Full-span line load, {case}"),
            r.uniform[k],
            "plf",
        );
    }
    p.compute(Compute::sealed(
        "line_loads",
        "Line loads by case",
        "loads",
        &["wD", "wL", "wS", "wLr"],
        &["L", "b", "d"],
        "Each entered load times its width, by case, plus the beam's own weight on dead. Partial and point loads are carried to the stations, not to these totals.",
    )
    .uses("the entered loads")
    .uses("the material's density"));
    let combo = |name: &str| r.combos.iter().find(|c| c.name == name);
    let worst = |key: fn(&ses_wood::beam::ComboCheck) -> f64| {
        r.combos.iter().max_by(|a, b| key(a).total_cmp(&key(b)))
    };
    let cb = combo(&r.governing_combo).or_else(|| worst(|c| c.bending_ratio));
    let cv = worst(|c| c.shear_ratio);
    if let Some(cb) = cb {
        p.worked("loads", "M", "M", "Largest moment", cb.m, "ft·lb")
            .note(format!("{} governs bending", cb.name));
        p.worked("loads", "CD", "CD", "Load duration factor", cb.cd, "")
            .note(cb.name.clone());
    }
    if let Some(cv) = cv {
        p.worked(
            "loads",
            "V",
            "V",
            "Design shear, loads within d of a support left out",
            cv.v_design,
            "lb",
        )
        .note(format!("{} governs shear", cv.name));
        p.worked(
            "loads",
            "CDv",
            "CD",
            "Load duration factor for shear",
            cv.cd,
            "",
        )
        .note(cv.name.clone());
    }
    let asce = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    let has_cv = !matches!(i.member, MemberKind::Sawn | MemberKind::Timber);
    let braced = f.le_in <= 0.0;
    let mut combo_reads = vec![
        "L", "b", "d", "aA", "aB", "Fb", "CMb", "Ct", "CF", "Cib", "Cr", "Fv", "CMv",
    ];
    if has_cv {
        combo_reads.push("CV");
    }
    if !braced {
        combo_reads.extend(["le", "FbE"]);
    }
    p.compute(
        Compute::sealed(
            "combos",
            "ASD load combinations",
            "loads",
            &["M", "CD", "V", "CDv"],
            &combo_reads,
            "Runs every ASD gravity combination of the adopted ASCE 7 as beam stations, each with the load duration of its shortest load. The combination with the largest bending ratio gives M and CD; the one with the largest shear ratio gives V and its CD.",
        )
        .uses("the entered loads")
        .uses("the adopted ASCE 7 edition")
        .uses("the member kind (CV for glulam and SCL)")
        .cite(CodeRef::new(asce, "2.4.1"))
        .cite(nds("Table 2.3.2"))
        .cite(nds("3.4.3")),
    );

    // Material: reference values and adjustment factors.
    p.worked(
        "material",
        "Fb",
        "Fb",
        "Reference bending value",
        f.fb,
        "psi",
    );
    p.worked("material", "Fv", "Fv", "Reference shear value", f.fv, "psi");
    p.worked(
        "material",
        "Fcp",
        "Fc⊥",
        "Reference compression perpendicular to grain",
        f.fc_perp,
        "psi",
    );
    p.worked(
        "material",
        "E",
        "E",
        "Reference modulus of elasticity",
        f.e,
        "psi",
    );
    p.worked(
        "material",
        "Emin",
        "Emin",
        "Reference modulus for stability",
        f.e_min,
        "psi",
    );
    let factors: [(&str, &str, &str, f64); 9] = [
        ("CMb", "CM", "Wet service factor, bending", f.cm_fb),
        ("CMv", "CM", "Wet service factor, shear", f.cm_fv),
        (
            "CMc",
            "CM",
            "Wet service factor, compression perpendicular",
            f.cm_fc_perp,
        ),
        ("CMe", "CM", "Wet service factor, E", f.cm_e),
        ("Ct", "Ct", "Temperature factor", f.ct),
        ("CF", "CF", "Size factor", f.cf),
        ("Cib", "Ci", "Incising factor, bending and shear", f.ci_fb),
        ("Cie", "Ci", "Incising factor, E", f.ci_e),
        ("Cr", "Cr", "Repetitive member factor", f.cr),
    ];
    for (id, sym, label, v) in factors {
        p.worked("material", id, sym, label, v, "");
    }
    let wet = if i.wet { "wet" } else { "dry" };
    let inc = if i.incised { "incised" } else { "not incised" };
    let rep = if i.repetitive {
        "repetitive"
    } else {
        "single member"
    };
    if let Some(v) = p.values.iter_mut().find(|v| v.id == "CMb") {
        v.note = format!("{wet}, {inc}, {rep}");
    }
    p.worked("material", "Kcr", "Kcr", "Creep factor", f.kcr, "");
    if has_cv {
        p.worked("material", "CV", "CV", "Volume or depth factor", f.cv, "");
    }
    // Where the table values and factors came from.
    let table_cites: Vec<CodeRef> = f.cites.iter().map(cite).collect();
    let mut lookup = Compute::sealed(
        "reference",
        "Reference design values",
        "material",
        &["Fb", "Fv", "Fcp", "E", "Emin"],
        &[],
        "Looks up the species, grade and size (or the product) in the NDS supplement tables or the maker's report.",
    )
    .uses("species, grade and size, or the product");
    // Sawn lumber and timbers look up by species and grade: link the keys,
    // so the node editor opens the material higraph (ADR 0106).
    if matches!(i.member, MemberKind::Sawn | MemberKind::Timber) {
        lookup = lookup.key("species", i.species.key()).key("grade", i.grade.key());
    }
    let mut adjust = Compute::sealed(
        "factors",
        "Adjustment factors",
        "material",
        &["CMb", "CMv", "CMc", "CMe", "Ct", "CF", "Cib", "Cie", "Cr", "Kcr"],
        &["L", "b", "d"],
        "Reads each factor for the service condition (wet or dry, temperature, incised, repetitive) and the size from the tables that apply.",
    )
    .uses("wet or dry, incised, repetitive")
    .uses("species, grade and size, or the product");
    if has_cv {
        adjust.makes.push("CV".into());
    }
    for c in &table_cites {
        lookup = lookup.cite(c.clone());
        adjust = adjust.cite(c.clone());
    }
    p.compute(lookup);
    p.compute(adjust);
    p.worked(
        "material",
        "Eminp",
        "Emin′",
        "Adjusted modulus for stability",
        f.e_min_adj,
        "psi",
    );
    p.compute(Compute::formula(
        "eminp",
        "Adjusted Emin",
        "material",
        "Eminp",
        &["Emin", "CMe", "Ct", "Cie"],
        "Emin*CMe*Ct*Cie",
    ));

    // Bending: beam stability, then Fb′ against fb.
    if let Some(cb) = cb {
        p.worked(
            "bending",
            "Fbs",
            "Fb*",
            "Fb with every factor but CL",
            cb.fb_star,
            "psi",
        );
        p.compute(Compute::formula(
            "fb_star",
            "Fb* (all factors but CL)",
            "bending",
            "Fbs",
            &["Fb", "CD", "CMb", "Ct", "CF", "Cib", "Cr"],
            "Fb*CD*CMb*Ct*CF*Cib*Cr",
        ));
        p.worked("bending", "CL", "CL", "Beam stability factor", cb.cl, "");
        if braced {
            // Braced along its length: CL = 1.0, a formula with no reads.
            p.compute(
                Compute::formula("cl_braced", "Beam stability factor CL (braced)", "bending", "CL", &[], "1")
                    .cite(nds("3.3.3")),
            );
        } else {
            p.input(
                "bending",
                "lu",
                "ℓu",
                "Unbraced length of the compression edge",
                i.unbraced_ft,
                "ft",
            );
            p.worked("bending", "le", "ℓe", "Effective length", f.le_in, "in");
            p.compute(
                Compute::formula(
                    "le",
                    "Effective length",
                    "bending",
                    "le",
                    &["lu", "d"],
                    "if(lu*12/d < 7, 2.06*lu*12, if(lu*12/d <= 14.3, 1.63*lu*12 + 3*d, 1.84*lu*12))",
                )
                .cite(nds("Table 3.3.3")),
            );
            p.worked("bending", "RB", "RB", "Slenderness ratio", f.rb, "");
            p.compute(
                Compute::formula(
                    "rb",
                    "Slenderness ratio RB",
                    "bending",
                    "RB",
                    &["le", "d", "b"],
                    "sqrt(le*d/b^2)",
                )
                .implements(nds("Eq. 3.3-5")),
            );
            p.worked(
                "bending",
                "FbE",
                "FbE",
                "Critical buckling value for bending",
                f.fbe,
                "psi",
            );
            p.compute(
                Compute::formula(
                    "fbe",
                    "Critical buckling value FbE",
                    "bending",
                    "FbE",
                    &["Eminp", "RB"],
                    "1.20*Eminp/RB^2",
                )
                .implements(nds("Eq. 3.3-6")),
            );
            p.compute(
                Compute::formula(
                    "cl",
                    "Beam stability factor CL",
                    "bending",
                    "CL",
                    &["FbE", "Fbs"],
                    "(1 + FbE/Fbs)/1.9 - sqrt(((1 + FbE/Fbs)/1.9)^2 - (FbE/Fbs)/0.95)",
                )
                .implements(nds("Eq. 3.3-6")),
            );
        }
        p.worked(
            "bending",
            "Fbp",
            "Fb′",
            "Adjusted bending value",
            cb.fb_adj,
            "psi",
        );
        if has_cv {
            p.compute(
                Compute::formula(
                    "fb_adj",
                    "Adjusted bending value Fb′",
                    "bending",
                    "Fbp",
                    &["Fbs", "CL", "CV"],
                    "Fbs*min(CL, CV)",
                )
                .cite(nds("5.3.6")),
            );
        } else {
            p.compute(
                Compute::formula(
                    "fb_adj",
                    "Adjusted bending value Fb′",
                    "bending",
                    "Fbp",
                    &["Fbs", "CL"],
                    "Fbs*CL",
                )
                .cite(nds("4.3.1")),
            );
        }
        p.worked("bending", "fb", "fb", "Bending stress", cb.fb_actual, "psi");
        p.compute(Compute::formula(
            "fb",
            "Bending stress",
            "bending",
            "fb",
            &["M", "S"],
            "M*12/S",
        ));
        p.result(
            "bending",
            "bend_ratio",
            "fb/Fb′",
            "Bending ratio",
            cb.bending_ratio,
            "",
        );
        p.compute(Compute::formula(
            "bend_ratio",
            "Bending check",
            "bending",
            "bend_ratio",
            &["fb", "Fbp"],
            "fb/Fbp",
        ));
    }

    // Shear.
    if let Some(cv) = cv {
        p.worked(
            "shear",
            "Fvp",
            "Fv′",
            "Adjusted shear value",
            cv.fv_adj,
            "psi",
        );
        p.compute(
            Compute::formula(
                "fv_adj",
                "Adjusted shear value Fv′",
                "shear",
                "Fvp",
                &["Fv", "CDv", "CMv", "Ct", "Cib"],
                "Fv*CDv*CMv*Ct*Cib",
            )
            .cite(nds("4.3.1")),
        );
        p.worked("shear", "fv", "fv", "Shear stress", cv.fv_actual, "psi");
        p.compute(
            Compute::formula(
                "fv",
                "Shear stress fv",
                "shear",
                "fv",
                &["V", "b", "d"],
                "3*V/(2*b*d)",
            )
            .implements(nds("Eq. 3.4-2")),
        );
        p.result(
            "shear",
            "shear_ratio",
            "fv/Fv′",
            "Shear ratio",
            cv.shear_ratio,
            "",
        );
        p.compute(Compute::formula(
            "shear_ratio",
            "Shear check",
            "shear",
            "shear_ratio",
            &["fv", "Fvp"],
            "fv/Fvp",
        ));
    }

    // Bearing at each end (NDS 3.10); the larger ratio governs.
    let mut ratios = Vec::new();
    for (e, be) in r.bearings.iter().enumerate().take(2) {
        let x = ["A", "B"][e];
        let (rid, fid, lid, qid, lb) = (
            format!("Rx{x}"),
            format!("Fcpp{x}"),
            format!("lreq{x}"),
            format!("bear{x}"),
            format!("lb{x}"),
        );
        p.worked("bearing", &rid, &format!("R,{x}"), &format!("Largest reaction at {x}"), be.reaction, "lb")
            .note(be.combo.clone());
        p.worked(
            "bearing",
            &fid,
            "Fc⊥′",
            &format!("Allowed bearing stress at {x}, beam or {}", be.on),
            be.fc_perp,
            "psi",
        );
        p.worked("bearing", &lid, "ℓb,req", &format!("Bearing length required at {x}"), be.required_in, "in");
        p.worked("bearing", &qid, "ℓreq/ℓb", &format!("Bearing ratio at {x}"), be.ratio(), "");
        p.compute(
            Compute::sealed(
                &format!("fc_perp{x}"),
                &format!("Allowed bearing stress at {x}"),
                "bearing",
                &[&fid],
                &["Fcp", "CMc", "Ct"],
                "The smaller of the beam's Fc⊥·CM·Ct and what the end bears on (jack studs or a plate, wet service and Ct applied). CD does not apply.",
            )
            .uses(&format!("what end {x} bears on"))
            .cite(nds("3.10")),
        );
        p.compute(
            Compute::formula(&format!("lreq{x}"), &format!("Bearing length required at {x}"), "bearing", &lid, &[&rid, &fid, "b"], &format!("{rid}/({fid}*b)"))
                .cite(nds("3.10")),
        );
        p.compute(Compute::formula(&format!("bear{x}"), &format!("Bearing check at {x}"), "bearing", &qid, &[&lid, &lb], &format!("{lid}/{lb}")));
        ratios.push(qid);
    }
    p.compute(
        Compute::sealed(
            "reactions",
            "Largest reaction at each end",
            "bearing",
            &["RxA", "RxB"],
            &["L", "b", "d"],
            "Each end's reaction under every ASD combination, by statics on the beam's loads; the largest at each end.",
        )
        .uses("the entered loads")
        .uses("the adopted ASCE 7 edition"),
    );
    p.result("bearing", "bear_ratio", "ℓreq/ℓb", "Bearing ratio", r.bearing.ratio(), "")
        .note(format!("end {} governs", r.bearing.end));
    let reads: Vec<&str> = ratios.iter().map(String::as_str).collect();
    p.compute(Compute::formula("bear_ratio", "Bearing check", "bearing", "bear_ratio", &reads, &format!("max({})", reads.join(", "))));
    // Deflection (NDS 3.5).
    let d = &r.deflection;
    p.worked("deflection", "EI", "EI", "Stiffness", d.ei, "lb·in²");
    p.compute(
        Compute::formula(
            "ei",
            "Stiffness EI",
            "deflection",
            "EI",
            &["E", "CMe", "Ct", "Cie", "I"],
            "E*CMe*Ct*Cie*I",
        )
        .cite(nds("3.5")),
    );
    p.worked(
        "deflection",
        "dL",
        "ΔL",
        "Transient deflection",
        d.live_in,
        "in",
    )
    .note(d.live_combo.clone());
    p.worked(
        "deflection",
        "dT",
        "ΔT",
        "Total deflection",
        d.total_in,
        "in",
    );
    p.compute(Compute::sealed(
        "shape",
        "Deflected shape",
        "deflection",
        &["dL", "dT"],
        &["EI", "L", "b", "d", "Kcr"],
        "Superposes each load case's deflected shape along the span (plus shear deflection for SCL with a published G), and takes the peak. The total uses the dead load factor of the chosen basis (1, 0.5 or Kcr).",
    )
    .uses("the entered loads")
    .uses("the adopted ASCE 7 edition")
    .uses("the total deflection basis"));
    p.input(
        "deflection",
        "nL",
        "n",
        "Transient limit L/n",
        i.live_limit,
        "",
    );
    p.input(
        "deflection",
        "nT",
        "n",
        "Total limit L/n",
        i.total_limit,
        "",
    );
    p.worked(
        "deflection",
        "dLa",
        "ΔL,allow",
        "Transient limit",
        d.live_limit_in,
        "in",
    );
    p.worked(
        "deflection",
        "dTa",
        "ΔT,allow",
        "Total limit",
        d.total_limit_in,
        "in",
    );
    p.compute(Compute::formula(
        "live_limit",
        "Transient deflection limit",
        "deflection",
        "dLa",
        &["L", "nL"],
        "L*12/nL",
    ));
    p.compute(Compute::formula(
        "total_limit",
        "Total deflection limit",
        "deflection",
        "dTa",
        &["L", "nT"],
        "L*12/nT",
    ));
    p.result(
        "deflection",
        "live_ratio",
        "ΔL/allow",
        "Transient deflection ratio",
        if d.live_limit_in > 0.0 {
            d.live_in / d.live_limit_in
        } else {
            0.0
        },
        "",
    );
    p.compute(Compute::formula(
        "live_ratio",
        "Transient deflection check",
        "deflection",
        "live_ratio",
        &["dL", "dLa"],
        "dL/dLa",
    ));
    p.result(
        "deflection",
        "total_ratio",
        "ΔT/allow",
        "Total deflection ratio",
        if d.total_limit_in > 0.0 {
            d.total_in / d.total_limit_in
        } else {
            0.0
        },
        "",
    );
    p.compute(Compute::formula(
        "total_ratio",
        "Total deflection check",
        "deflection",
        "total_ratio",
        &["dT", "dTa"],
        "dT/dTa",
    ));

    // The answer.
    p.result("result", "ratio", "ratio", "Governing ratio", r.ratio, "");
    if !braced {
        p.result("bending", "stab_ratio", "RB/50", "Slenderness over the limit of 50", if f.rb > 50.0 { f.rb / 50.0 } else { 0.0 }, "");
        p.compute(
            Compute::formula("stab_ratio", "Slenderness limit RB ≤ 50", "bending", "stab_ratio", &["RB"], "if(RB > 50, RB/50, 0)")
                .cite(nds("3.3.3.7")),
        );
    }
    let reads: Vec<&str> = [
        "bend_ratio",
        "shear_ratio",
        "bear_ratio",
        "live_ratio",
        "total_ratio",
        "stab_ratio",
    ]
    .into_iter()
    .filter(|id| p.get(id).is_some())
    .collect();
    let expr = format!("max({})", reads.join(", "));
    p.compute(Compute::formula(
        "governs",
        "Governing ratio",
        "result",
        "ratio",
        &reads,
        &expr,
    ));
    p
}

/// The section `i` names, resized to `b` by `d` (the page's own numbers):
/// what a kernel works with, so a what-if on `b` or `d` reaches it.
fn sized(i: &WoodBeamInput, b: f64, d: f64) -> Result<(Section, Option<&'static Product>), String> {
    let (mut s, p) = ses_wood::beam::section_of(i)?;
    let density_plf_per_in2 = if s.area > 0.0 { s.weight_plf / s.area } else { 0.0 };
    s.b = b;
    s.d = d;
    s.area = b * d;
    s.s = b * d * d / 6.0;
    s.i = b * d.powi(3) / 12.0;
    s.weight_plf = s.area * density_plf_per_in2;
    Ok((s, p))
}

/// Factors from the page's numbers (what `combo_checks` reads of them).
fn factors_from(r: &Reads) -> Result<Factors, String> {
    Ok(Factors {
        fb: r.get("Fb")?,
        fv: r.get("Fv")?,
        fc_perp: 0.0,
        e: 0.0,
        e_min: 0.0,
        cm_fb: r.get("CMb")?,
        cm_fv: r.get("CMv")?,
        cm_fc_perp: 1.0,
        cm_e: 1.0,
        ct: r.get("Ct")?,
        ci_fb: r.get("Cib")?,
        ci_e: 1.0,
        cf: r.get("CF")?,
        cv: r.maybe("CV").unwrap_or(1.0),
        cr: r.get("Cr")?,
        le_in: r.maybe("le").unwrap_or(0.0),
        rb: 0.0,
        e_min_adj: 0.0,
        fbe: r.maybe("FbE").unwrap_or(0.0),
        kcr: 0.0,
        cites: Vec::new(),
    })
}

/// The Rust inside the wood beam page's sealed nodes (ADR 0105). Each is
/// the same `ses_wood::beam` function `check_beam` runs, fed the page's
/// numbers through the node's edges; what is not a number on the page
/// (the load list, species, the span rule) comes from the input and is
/// named on the node (`uses`).
pub fn kernels(i: &WoodBeamInput, r: &WoodBeamResult) -> Kernels {
    let mut k = Kernels::new();
    let i = std::sync::Arc::new(i.clone());
    let settled = r.geometry.face_in;
    {
        let i = i.clone();
        k.add("reactions_at", move |r| {
            let ends = i.ends();
            let mut out = Vec::new();
            for (e, lb) in [r.get("lbA")?, r.get("lbB")?].into_iter().enumerate() {
                out.push(if ends[e].on == BearsOn::Hanger {
                    0.0
                } else {
                    match i.span_rule {
                        SpanRule::CenterOfBearing => lb / 2.0,
                        // Half the bearing *required*, which the method
                        // settles by running the check again: the settled
                        // value, as the method left it.
                        SpanRule::HalfRequired => settled[e],
                    }
                });
            }
            Ok(out)
        });
    }
    {
        let i = i.clone();
        k.add("line_loads", move |r| {
            let (sec, _) = sized(&i, r.get("b")?, r.get("d")?)?;
            let (_, uniform) = ses_wood::beam::case_loads(&i, &sec, r.get("L")?)?;
            Ok(uniform.to_vec())
        });
    }
    {
        let i = i.clone();
        k.add("combos", move |r| {
            let (sec, _) = sized(&i, r.get("b")?, r.get("d")?)?;
            let f = factors_from(r)?;
            let (combos, gov) = combo_checks(&i, &sec, &f, [r.get("aA")?, r.get("aB")?], r.get("L")?)?;
            let cb = &combos[gov];
            let cv = combos
                .iter()
                .max_by(|a, b| a.shear_ratio.total_cmp(&b.shear_ratio))
                .expect("not empty");
            Ok(vec![cb.m, cb.cd, cv.v_design, cv.cd])
        });
    }
    {
        let i = i.clone();
        k.add("reference", move |_| {
            let (sec, p) = ses_wood::beam::section_of(&i)?;
            let f = ses_wood::beam::factors(&i, &sec, p, 1.0)?;
            Ok(vec![f.fb, f.fv, f.fc_perp, f.e, f.e_min])
        });
    }
    {
        let i = i.clone();
        let has_cv = !matches!(i.member, MemberKind::Sawn | MemberKind::Timber);
        k.add("factors", move |r| {
            let (sec, p) = sized(&i, r.get("b")?, r.get("d")?)?;
            let f = ses_wood::beam::factors(&i, &sec, p, r.get("L")?)?;
            let mut out = vec![f.cm_fb, f.cm_fv, f.cm_fc_perp, f.cm_e, f.ct, f.cf, f.ci_fb, f.ci_e, f.cr, f.kcr];
            if has_cv {
                out.push(f.cv);
            }
            Ok(out)
        });
    }
    for (e, x) in ["A", "B"].into_iter().enumerate() {
        let i = i.clone();
        k.add(&format!("fc_perp{x}"), move |r| {
            let ct = r.get("Ct")?;
            let beam = r.get("Fcp")? * r.get("CMc")? * ct;
            let support = support_fc(&i, e, ct)?.unwrap_or(beam);
            Ok(vec![beam.min(support)])
        });
    }
    {
        let i = i.clone();
        k.add("reactions", move |r| {
            let (sec, _) = sized(&i, r.get("b")?, r.get("d")?)?;
            let [a, b] = end_reactions(&i, &sec, r.get("L")?)?;
            Ok(vec![a.0, b.0])
        });
    }
    {
        let i = i.clone();
        k.add("shape", move |r| {
            let (sec, p) = sized(&i, r.get("b")?, r.get("d")?)?;
            let (d, _, _) = deflection_of(&i, &sec, p, r.get("Kcr")?, r.get("EI")?, r.get("L")?)?;
            Ok(vec![d.live_in, d.total_in])
        });
    }
    k
}
