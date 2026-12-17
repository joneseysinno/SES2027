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
use ses_calc::page::{CodeRef, Compute, Page};
use ses_wood::beam::{Cite, MemberKind, SpanRule, WoodBeamInput, WoodBeamResult};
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
        &["L"],
        "Each entered load times its width, by case, plus the beam's own weight on dead. Partial and point loads are carried to the stations, not to these totals.",
    ));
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
    p.compute(
        Compute::sealed(
            "combos",
            "ASD load combinations",
            "loads",
            &["M", "CD", "V", "CDv"],
            &["wD", "wL", "wS", "wLr", "L", "d"],
            "Runs every ASD gravity combination of the adopted ASCE 7 as beam stations, each with the load duration of its shortest load. The combination with the largest bending ratio gives M and CD; the one with the largest shear ratio gives V and its CD.",
        )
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
    let has_cv = !matches!(i.member, MemberKind::Sawn | MemberKind::Timber);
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
    );
    let mut adjust = Compute::sealed(
        "factors",
        "Adjustment factors",
        "material",
        &["CMb", "CMv", "CMc", "CMe", "Ct", "CF", "Cib", "Cie", "Cr"],
        &[],
        "Reads each factor for the service condition (wet or dry, temperature, incised, repetitive) and the size from the tables that apply.",
    );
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
    let braced = f.le_in <= 0.0;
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
            p.compute(
                Compute::sealed(
                    "cl_braced",
                    "Beam stability factor CL",
                    "bending",
                    &["CL"],
                    &[],
                    "The compression edge is braced along its length, so CL = 1.0.",
                )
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

    // Bearing at the governing end (NDS 3.10).
    let be = &r.bearing;
    p.worked(
        "bearing",
        "R",
        "R",
        &format!("Largest reaction at end {}", be.end),
        be.reaction,
        "lb",
    )
    .note(be.combo.clone());
    p.compute(Compute::sealed(
        "reaction",
        "Largest reaction at the governing end",
        "bearing",
        &["R"],
        &["wD", "wL", "wS", "wLr", "L"],
        "The largest reaction of any ASD combination at the end whose bearing ratio is largest.",
    ));
    p.worked(
        "bearing",
        "Fcpp",
        "Fc⊥′",
        &format!("Allowed bearing stress, beam or {}", be.on),
        be.fc_perp,
        "psi",
    );
    p.compute(
        Compute::sealed(
            "fc_perp",
            "Allowed bearing stress",
            "bearing",
            &["Fcpp"],
            &["Fcp", "CMc", "Ct"],
            "The smaller of the beam's Fc⊥·CM·Ct and what it bears on (jack studs, plate or the maker's value). CD does not apply.",
        )
        .cite(nds("3.10")),
    );
    p.worked(
        "bearing",
        "lreq",
        "ℓb,req",
        "Bearing length required",
        be.required_in,
        "in",
    );
    p.compute(
        Compute::formula(
            "lreq",
            "Bearing length required",
            "bearing",
            "lreq",
            &["R", "Fcpp", "b"],
            "R/(Fcpp*b)",
        )
        .cite(nds("3.10")),
    );
    let lprov = if be.end == "B" { "lbB" } else { "lbA" };
    p.result(
        "bearing",
        "bear_ratio",
        "ℓreq/ℓb",
        "Bearing ratio",
        be.ratio(),
        "",
    );
    p.compute(Compute::formula(
        "bear_ratio",
        "Bearing check",
        "bearing",
        "bear_ratio",
        &["lreq", lprov],
        &format!("lreq/{lprov}"),
    ));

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
        &["EI", "wD", "wL", "wS", "wLr", "L"],
        "Superposes each load case's deflected shape along the span (plus shear deflection for SCL with a published G), and takes the peak.",
    ));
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
    let reads: Vec<&str> = [
        "bend_ratio",
        "shear_ratio",
        "bear_ratio",
        "live_ratio",
        "total_ratio",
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
