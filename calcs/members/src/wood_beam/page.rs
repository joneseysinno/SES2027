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
use ses_calc::loads::CaseAmount;
use ses_calc::page::{CodeRef, Compute, Page};
use ses_wood::beam::{
    BearsOn, Cite, ComboCheck, Factors, Geometry, Hogging, MemberKind, PositionsTo, Section, SpanRule,
    WoodBeamInput, WoodBeamResult, combo_checks, deflection_of, end_reactions, factor_lengths, letter, support_fc,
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

/// The page's name for span `k` of a beam on `supports` supports: `L` when
/// there is one, else `L1`, `L2`, ...
fn span_id(supports: usize, k: usize) -> String {
    if supports <= 2 { "L".into() } else { format!("L{}", k + 1) }
}

/// The lengths of beam on the page: every span, then the overhangs there
/// are. What a sealed node reads to know where the beam is held.
pub(crate) fn length_ids(g: &Geometry) -> Vec<String> {
    let n = g.line.supports.len();
    let mut out: Vec<String> = (0..n.saturating_sub(1)).map(|k| span_id(n, k)).collect();
    let segs = g.line.segments();
    if segs.first().is_some_and(|s| s.overhang) {
        out.push("OL".into());
    }
    if segs.last().is_some_and(|s| s.overhang) {
        out.push("OR".into());
    }
    out
}

/// The combination whose bending governs one way (0 sagging, 1 over a
/// support): the first with the largest ratio, as the check picks it.
fn worst_bend(combos: &[ComboCheck], way: usize) -> Option<&ComboCheck> {
    let ratio = |c: &ComboCheck| c.bends.get(way).map_or(f64::NEG_INFINITY, |b| b.ratio);
    combos.iter().filter(|c| c.bends.len() > way).reduce(|a, b| if ratio(b) > ratio(a) { b } else { a })
}

/// Names the library equation a formula is. The bottom edge uses the same
/// equations on values with their own names, which the library cannot read
/// by name, so there it is a citation; the top edge's is the checked one.
trait Equation {
    fn equation(self, named: bool, code: CodeRef) -> Self;
}

impl Equation for Compute {
    fn equation(self, named: bool, code: CodeRef) -> Self {
        if named { self.implements(code) } else { self.cite(code) }
    }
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
    if r.wind.is_some() {
        p.pod("wind", "Wind");
    }

    // Span and bearing (NDS 3.2.1).
    let n = g.line.supports.len();
    let tags: Vec<String> = (0..n).map(letter).collect();
    let continuous = g.is_continuous();
    let near = i.positions_to == PositionsTo::NearFace;
    let lengths = length_ids(g);
    let lengths: Vec<&str> = lengths.iter().map(String::as_str).collect();
    // The length of beam that total and partial loads are spread over, and
    // everything else that hangs on where it is held.
    let with = |more: &[&'static str]| -> Vec<&str> { lengths.iter().copied().chain(more.iter().copied()).collect() };
    if n == 2 && near {
        p.input("span", "opening", "opening", "Clear opening", g.opening_ft, "ft");
    } else {
        let to = if near { "near face" } else { "centre" };
        for (t, (_, sup)) in tags.iter().zip(i.in_order()) {
            p.input("span", &format!("x{t}"), &format!("x{t}"), &format!("Position of support {t} ({to})"), sup.x_ft, "ft");
        }
    }
    let ids = |pre: &str| -> Vec<String> { tags.iter().map(|t| format!("{pre}{t}")).collect() };
    let (lb_ids, face_ids) = (ids("lb"), ids("a"));
    let lb_refs: Vec<&str> = lb_ids.iter().map(String::as_str).collect();
    let face_refs: Vec<&str> = face_ids.iter().map(String::as_str).collect();
    for (e, t) in tags.iter().enumerate() {
        p.input("span", &lb_ids[e], &format!("ℓb,{t}"), &format!("Bearing provided at {t}"), g.bearing_in[e], "in");
    }
    for (e, t) in tags.iter().enumerate() {
        let what = if n == 2 { "End of span to the reaction at" } else { "Face of the support to the reaction at" };
        p.worked("span", &face_ids[e], &format!("a{t}"), &format!("{what} {t}"), g.face_in[e], "in");
    }
    let rule = match i.span_rule {
        SpanRule::HalfRequired if near => "at half the bearing required (NDS 3.2.1)",
        _ => "at the centre of the bearing",
    };
    let inner = if n > 2 && rule.starts_with("at half") { "; at a support the beam runs over, at its centre" } else { "" };
    p.compute(
        Compute::sealed("reactions_at", "Where each reaction acts", "span", &face_refs, &lb_refs, &format!("Each reaction acts {rule}{inner}; a hanger end adds no length."))
            .uses("the span rule and what each end bears on")
            .cite(nds("3.2.1")),
    );
    let spans = g.line.supports.windows(2).map(|w| w[1] - w[0]);
    for (k, l) in spans.enumerate() {
        let (a, b) = (&tags[k], &tags[k + 1]);
        let id = span_id(n, k);
        let label = if n == 2 { "Design span".to_string() } else { format!("Design span {a}–{b}") };
        p.worked("span", &id, if n == 2 { "L" } else { &id }, &label, l, "ft");
        let (reads, expr): (Vec<String>, String) = if n == 2 && near {
            (vec!["opening".into(), "aA".into(), "aB".into()], "opening + (aA + aB)/12".into())
        } else if !near {
            (vec![format!("x{a}"), format!("x{b}")], format!("x{b} - x{a}"))
        } else if k == 0 {
            (vec![format!("x{a}"), format!("x{b}"), format!("a{a}"), format!("a{b}")], format!("x{b} - x{a} + (a{a} + a{b})/12"))
        } else {
            // Positions run to near faces: past a support, its own width
            // comes off the clear length.
            (vec![format!("x{a}"), format!("x{b}"), format!("lb{a}"), format!("a{a}"), format!("a{b}")], format!("x{b} - x{a} - lb{a}/12 + (a{a} + a{b})/12"))
        };
        let reads: Vec<&str> = reads.iter().map(String::as_str).collect();
        p.compute(Compute::formula(&if n == 2 { "span".to_string() } else { format!("span{}", k + 1) }, &label, "span", &id, &reads, &expr).cite(nds("3.2.1")));
    }
    for (id, side, l) in [("OL", "left", i.overhang_left_ft), ("OR", "right", i.overhang_right_ft)] {
        if lengths.contains(&id) {
            p.input("span", id, &format!("OH{side}"), &format!("Overhang past the {} support", if id == "OL" { "first" } else { "last" }), l, "ft");
        }
    }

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
            &format!("{} line load, {case}", if continuous { "Whole-beam" } else { "Full-span" }),
            r.uniform[k],
            "plf",
        );
    }
    p.compute(Compute::sealed(
        "line_loads",
        "Line loads by case",
        "loads",
        &["wD", "wL", "wS", "wLr"],
        &with(&["b", "d"]),
        "Each entered load times its width, by case, plus the beam's own weight on dead. Partial, tapered and point loads are carried to the stations, not to these totals.",
    )
    .uses("the entered loads")
    .uses("the material's density"));
    let worst = |key: fn(&ses_wood::beam::ComboCheck) -> f64| {
        r.combos.iter().max_by(|a, b| key(a).total_cmp(&key(b)))
    };
    // One way of bending on a simple span; two when the beam runs over a
    // support, each under its own combination.
    let bends: Vec<(&ComboCheck, &ses_wood::beam::Bend, bool)> = (0..if continuous { 2 } else { 1 })
        .filter_map(|w| worst_bend(&r.combos, w).map(|c| (c, &c.bends[w], w == 1)))
        .collect();
    let hog = |id: &str, hogging: bool| if hogging { format!("{id}n") } else { id.to_string() };
    let cv = worst(|c| c.shear_ratio);
    for (cb, b, hogging) in &bends {
        let label = match (continuous, hogging) {
            (false, _) => "Largest moment",
            (true, false) => "Largest moment in a span (bottom edge in tension)",
            (true, true) => "Largest moment over a support or overhang (top edge in tension)",
        };
        p.worked("loads", &hog("M", *hogging), if *hogging { "M−" } else { "M" }, label, b.m, "ft·lb")
            .note(format!("{} governs bending{}", cb.name, if *hogging { " there" } else { "" }));
        p.worked("loads", &hog("CD", *hogging), "CD", "Load duration factor", cb.cd, "").note(cb.name.clone());
    }
    if let Some(cv) = cv {
        p.worked(
            "loads",
            "V",
            "V",
            if i.shear_at_d { "Design shear, loads within d of a support face reduced" } else { "Design shear at the support" },
            cv.v_design,
            "lb",
        )
        .note(format!("{} governs shear", cv.name));
        p.worked(
            "loads",
            "CDv",
            "CD,v",
            "Load duration factor for shear",
            cv.cd,
            "",
        )
        .note(cv.name.clone());
    }
    let asce = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    let has_cv = !matches!(i.member, MemberKind::Sawn | MemberKind::Timber);
    // The table or section that says which factors apply to this material.
    let adjusts = match i.member {
        MemberKind::Sawn | MemberKind::Timber => "Table 4.3.1",
        MemberKind::Glulam => "5.3",
        MemberKind::Scl => "8.3",
    };
    let braced = f.le_in <= 0.0;
    let own = i.own_now();
    let own_fb = has_top_fb(i, continuous);
    // Factors only the engineer brings: on the page when they are set.
    let set: Vec<(&str, &str, &str, f64)> = [
        ("CtE", "Ct,E", "Temperature factor, E", f.ct_e),
        ("Cb", "Cb", "Bearing area factor", f.cb),
        ("Cob", "Cother,b", "Other factor on Fb", f.other_fb),
        ("Cov", "Cother,v", "Other factor on Fv", f.other_fv),
    ]
    .into_iter()
    .filter_map(|(id, sym, label, v)| v.map(|v| (id, sym, label, v)))
    .collect();
    let has = |id: &str| set.iter().any(|s| s.0 == id);
    let ct_e = if has("CtE") { "CtE" } else { "Ct" };
    let mut combo_reads = with(&["b", "d"]);
    combo_reads.extend(face_refs.iter().copied());
    combo_reads.extend(["Fb", "CMb", "Ct", "CF", "Cib", "Cr", "Fv", "CMv"]);
    if own_fb {
        combo_reads.push("Fbn");
    }
    if has_cv {
        combo_reads.push("CV");
    }
    if !braced {
        combo_reads.extend(["le", "FbE"]);
    }
    let bottom = f.hogging.filter(|_| continuous);
    if bottom.is_some_and(|h| h.le_in > 0.0) {
        combo_reads.extend(["len", "FbEn"]);
    }
    combo_reads.extend(["Cob", "Cov"].into_iter().filter(|id| has(id)));
    if f.cl_set.is_some() {
        combo_reads.push("CL");
    }
    if bottom.is_some_and(|h| h.cl_set.is_some()) {
        combo_reads.push("CLn");
    }
    let combo_makes: &[&str] = if continuous { &["M", "CD", "Mn", "CDn", "V", "CDv"] } else { &["M", "CD", "V", "CDv"] };
    p.compute(
        Compute::sealed(
            "combos",
            "ASD load combinations",
            "loads",
            combo_makes,
            &combo_reads,
            &format!(
                "Runs every ASD gravity combination of the adopted ASCE 7 as beam stations, each with the load duration of its shortest load. The combination with the largest bending ratio gives M and CD; the one with the largest shear ratio gives V and its CD.{}",
                if continuous {
                    " The moments over the supports come from the three-moment equation. Dead load is on the whole beam; live and roof live load are put on the spans that make each result largest (ASCE 7 4.3.3), and snow follows the partial loading cases of ASCE 7 7.5. Moments in the spans and over the supports are kept apart, because the edge in compression changes."
                } else {
                    ""
                }
            ),
        )
        .uses("the entered loads")
        .uses("the adopted ASCE 7 edition")
        .uses("the member kind (CV for glulam and SCL)")
        .cite(CodeRef::new(asce.clone(), "2.4.1"))
        .cite(nds("Table 2.3.2"))
        .cite(nds("3.4.3")),
    );
    if continuous && let Some(c) = p.computes.last_mut() {
        c.cites.extend([CodeRef::new(asce.clone(), "4.3.3"), CodeRef::new(asce, "7.5")]);
    }

    // Material: reference values and adjustment factors.
    p.worked(
        "material",
        "Fb",
        "Fb",
        "Reference bending value",
        f.fb,
        "psi",
    );
    if let Some(h) = bottom.filter(|_| own_fb) {
        p.worked("material", "Fbn", "Fb−", "Reference bending value, top edge in tension", h.fb, "psi");
    }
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
        ("CMv", "CM,v", "Wet service factor, shear", f.cm_fv),
        (
            "CMc",
            "CM,c",
            "Wet service factor, compression perpendicular",
            f.cm_fc_perp,
        ),
        ("CMe", "CM,E", "Wet service factor, E", f.cm_e),
        ("Ct", "Ct", "Temperature factor", f.ct),
        ("CF", "CF", "Size factor", f.cf),
        ("Cib", "Ci", "Incising factor, bending and shear", f.ci_fb),
        ("Cie", "Ci,E", "Incising factor, E", f.ci_e),
        ("Cr", "Cr", "Repetitive member factor", f.cr),
    ];
    for (id, sym, label, v) in factors {
        p.worked("material", id, sym, label, v, "");
    }
    for (id, sym, label, v) in &set {
        p.worked("material", id, sym, label, *v, "");
    }
    let wet = if i.wet { "wet" } else { "dry" };
    let inc = if i.incised { "incised" } else { "not incised" };
    let rep = if i.repetitive || i.shares_load() {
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
        if own_fb { &["Fb", "Fv", "Fcp", "E", "Emin", "Fbn"] } else { &["Fb", "Fv", "Fcp", "E", "Emin"] },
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
        &with(&["b", "d"]),
        "Reads each factor for the service condition (wet or dry, temperature, incised, repetitive) and the size from the tables that apply.",
    )
    .uses("wet or dry, incised, repetitive")
    .uses("species, grade and size, or the product");
    if has_cv {
        adjust.makes.push("CV".into());
    }
    adjust.makes.extend(set.iter().map(|s| s.0.to_string()));
    if i.own != Default::default() {
        lookup = lookup.uses("the engineer's own values");
        adjust = adjust.uses("the engineer's own values");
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
        &["Emin", "CMe", ct_e, "Cie"],
        &format!("Emin*CMe*{ct_e}*Cie"),
    ));

    // Bending: beam stability, then Fb′ against fb.
    // Over a support the bottom edge is in compression, with its own
    // unbraced length: the same formulas again on values ending in n.
    for (_, bend, hogging) in &bends {
        let hogging = *hogging;
        let id = |x: &str| hog(x, hogging);
        let edge = if !continuous { "" } else if hogging { ", bottom edge" } else { ", top edge" };
        let (_, le_in, rb, fbe) = f.bent(hogging);
        let braced = le_in <= 0.0;
        let fb_id = if hogging && own_fb { "Fbn" } else { "Fb" };
        p.worked(
            "bending",
            &id("Fbs"),
            "Fb*",
            &format!("Fb with every factor but CL{edge}"),
            bend.fb_star,
            "psi",
        );
        let other = if has("Cob") { &["Cob"][..] } else { &[] };
        let star_cd = id("CD");
        let star_reads: Vec<&str> = [fb_id, &star_cd, "CMb", "Ct", "CF", "Cib", "Cr"].into_iter().chain(other.iter().copied()).collect();
        p.compute(Compute::formula(
            &id("fb_star"),
            &format!("Fb* (all factors but CL){edge}"),
            "bending",
            &id("Fbs"),
            &star_reads,
            &star_reads.join("*"),
        ));
        let cl_set = if hogging { f.hogging.and_then(|h| h.cl_set) } else { f.cl_set }.is_some();
        let le_set = if hogging { own.le_bottom_ft } else { own.le_ft }.is_some();
        if cl_set {
            p.input("bending", &id("CL"), "CL", &format!("Beam stability factor{edge}, set by the engineer"), bend.cl, "");
        } else {
            p.worked("bending", &id("CL"), "CL", &format!("Beam stability factor{edge}"), bend.cl, "");
        }
        if braced && cl_set {
            // Nothing to work out.
        } else if braced {
            // Braced along its length: CL = 1.0, a formula with no reads.
            p.compute(
                Compute::formula(&id("cl_braced"), &format!("Beam stability factor CL (braced){edge}"), "bending", &id("CL"), &[], "1")
                    .cite(nds("3.3.3")),
            );
        } else {
            if le_set {
                p.input("bending", &id("le"), "ℓe", &format!("Effective length{edge}, set by the engineer"), le_in, "in");
            } else if hogging && i.bottom_unbraced_ft.is_none() {
                // Nothing said to hold it: the longest length of beam.
                p.worked("bending", "lun", "ℓu", "Unbraced length of the bottom edge", bottom.map_or(0.0, |h| h.lu_ft), "ft");
                p.compute(Compute::formula("lun", "Unbraced length of the bottom edge", "bending", "lun", &lengths, &format!("max({})", lengths.join(", "))));
            } else {
                let (what, lu) = if hogging { ("bottom", i.bottom_unbraced_ft.unwrap_or(0.0)) } else { ("compression", i.unbraced_ft) };
                p.input("bending", &id("lu"), "ℓu", &format!("Unbraced length of the {what} edge"), lu, "ft");
            }
            if !le_set {
                p.worked("bending", &id("le"), "ℓe", &format!("Effective length{edge}"), le_in, "in");
                p.compute(
                Compute::formula(
                    &id("le"),
                    &format!("Effective length{edge}"),
                    "bending",
                    &id("le"),
                    &[&id("lu"), "d"],
                    &"if(lu*12/d < 7, 2.06*lu*12, if(lu*12/d <= 14.3, 1.63*lu*12 + 3*d, 1.84*lu*12))".replace("lu", &id("lu")),
                )
                .cite(nds("Table 3.3.3")),
                );
            }
            p.worked("bending", &id("RB"), "RB", &format!("Slenderness ratio{edge}"), rb, "");
            p.compute(
                Compute::formula(
                    &id("rb"),
                    &format!("Slenderness ratio RB{edge}"),
                    "bending",
                    &id("RB"),
                    &[&id("le"), "d", "b"],
                    &format!("sqrt({}*d/b^2)", id("le")),
                )
                .equation(!hogging, nds("Eq. 3.3-5")),
            );
            p.worked(
                "bending",
                &id("FbE"),
                "FbE",
                &format!("Critical buckling value for bending{edge}"),
                fbe,
                "psi",
            );
            p.compute(
                Compute::formula(
                    &id("fbe"),
                    &format!("Critical buckling value FbE{edge}"),
                    "bending",
                    &id("FbE"),
                    &["Eminp", &id("RB")],
                    &format!("1.20*Eminp/{}^2", id("RB")),
                )
                .equation(!hogging, nds("Eq. 3.3-6")),
            );
            if !cl_set {
                p.compute(
                Compute::formula(
                    &id("cl"),
                    &format!("Beam stability factor CL{edge}"),
                    "bending",
                    &id("CL"),
                    &[&id("FbE"), &id("Fbs")],
                    &"(1 + FbE/Fbs)/1.9 - sqrt(((1 + FbE/Fbs)/1.9)^2 - (FbE/Fbs)/0.95)".replace("FbE", &id("FbE")).replace("Fbs", &id("Fbs")),
                )
                .equation(!hogging, nds("Eq. 3.3-6")),
                );
            }
        }
        p.worked(
            "bending",
            &id("Fbp"),
            "Fb′",
            &format!("Adjusted bending value{edge}"),
            bend.fb_adj,
            "psi",
        );
        if has_cv {
            p.compute(
                Compute::formula(
                    &id("fb_adj"),
                    &format!("Adjusted bending value Fb′{edge}"),
                    "bending",
                    &id("Fbp"),
                    &[&id("Fbs"), &id("CL"), "CV"],
                    &format!("{}*min({}, CV)", id("Fbs"), id("CL")),
                )
                .cite(nds("5.3.6")),
            );
        } else {
            p.compute(
                Compute::formula(
                    &id("fb_adj"),
                    &format!("Adjusted bending value Fb′{edge}"),
                    "bending",
                    &id("Fbp"),
                    &[&id("Fbs"), &id("CL")],
                    &format!("{}*{}", id("Fbs"), id("CL")),
                )
                .cite(nds(adjusts)),
            );
        }
        p.worked("bending", &id("fb"), "fb", &format!("Bending stress{edge}"), bend.fb_actual, "psi");
        p.compute(Compute::formula(
            &id("fb"),
            &format!("Bending stress{edge}"),
            "bending",
            &id("fb"),
            &[&id("M"), "S"],
            &format!("{}*12/S", id("M")),
        ));
        p.result(
            "bending",
            &id("bend_ratio"),
            "fb/Fb′",
            &format!("Bending ratio{edge}"),
            bend.ratio,
            "",
        );
        p.compute(Compute::formula(
            &id("bend_ratio"),
            &format!("Bending check{edge}"),
            "bending",
            &id("bend_ratio"),
            &[&id("fb"), &id("Fbp")],
            &format!("{}/{}", id("fb"), id("Fbp")),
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
                if has("Cov") { &["Fv", "CDv", "CMv", "Ct", "Cib", "Cov"] } else { &["Fv", "CDv", "CMv", "Ct", "Cib"] },
                if has("Cov") { "Fv*CDv*CMv*Ct*Cib*Cov" } else { "Fv*CDv*CMv*Ct*Cib" },
            )
            .cite(nds(adjusts)),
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
    for (e, be) in r.bearings.iter().enumerate() {
        let x = &tags[e];
        let (rid, fid, lid, qid, lb) = (
            format!("Rx{x}"),
            format!("Fcpp{x}"),
            format!("lreq{x}"),
            format!("bear{x}"),
            format!("lb{x}"),
        );
        p.worked("bearing", &rid, &format!("R{x}"), &format!("Largest reaction at {x}"), be.reaction, "lb")
            .note(be.combo.clone());
        p.worked(
            "bearing",
            &fid,
            &format!("Fc⊥′,{x}"),
            &format!("Allowed bearing stress at {x}, beam or {}", be.on),
            be.fc_perp,
            "psi",
        );
        p.worked("bearing", &lid, &format!("ℓreq,{x}"), &format!("Bearing length required at {x}"), be.required_in, "in");
        p.worked("bearing", &qid, &format!("ratio,{x}"), &format!("Bearing ratio at {x}"), be.ratio(), "");
        p.compute(
            Compute::sealed(
                &format!("fc_perp{x}"),
                &format!("Allowed bearing stress at {x}"),
                "bearing",
                &[&fid],
                if has("Cb") { &["Fcp", "CMc", "Ct", "Cb"] } else { &["Fcp", "CMc", "Ct"] },
                "The smaller of the beam's Fc⊥·CM·Ct and what the end bears on (jack studs or a plate, wet service and Ct applied). CD does not apply.",
            )
            .uses(&format!("what end {x} bears on"))
            .cite(nds("3.10")),
        );
        p.compute(
            Compute::formula(
                &format!("lreq{x}"),
                &format!("Bearing length required at {x}"),
                "bearing",
                &lid,
                &[&rid, &fid, "b"],
                // A support that only ever holds the beam down bears nothing.
                &if continuous { format!("max({rid}/({fid}*b), 0)") } else { format!("{rid}/({fid}*b)") },
            )
                .cite(nds("3.10")),
        );
        p.compute(Compute::formula(&format!("bear{x}"), &format!("Bearing check at {x}"), "bearing", &qid, &[&lid, &lb], &format!("{lid}/{lb}")));
        ratios.push(qid);
    }
    p.compute(
        Compute::sealed(
            "reactions",
            if continuous { "Largest reaction at each support" } else { "Largest reaction at each end" },
            "bearing",
            &ids("Rx").iter().map(String::as_str).collect::<Vec<_>>(),
            &with(&["b", "d"]),
            if continuous {
                "Each support's reaction under every ASD combination, with the live, roof live and snow load placed for it; the largest at each support."
            } else {
                "Each end's reaction under every ASD combination, by statics on the beam's loads; the largest at each end."
            },
        )
        .uses("the entered loads")
        .uses("the adopted ASCE 7 edition"),
    );
    p.result("bearing", "bear_ratio", "ℓreq/ℓb", "Bearing ratio", r.bearing.ratio(), "")
        .note(format!("{} {} governs", if continuous { "support" } else { "end" }, r.bearing.end));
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
            &["E", "CMe", ct_e, "Cie", "I"],
            &format!("E*CMe*{ct_e}*Cie*I"),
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
    // The length each limit is taken over: the span, or the governing one.
    let (len_l, len_t) = if continuous { ("LnL", "LnT") } else { ("L", "L") };
    if continuous {
        for (id, at, what) in [("LnL", d.live_at, "transient"), ("LnT", d.total_at, "total")] {
            if let Some(s) = d.spans.get(at) {
                p.worked("deflection", id, "L", &format!("Length for the {what} limit"), s.limit_ft, "ft").note(s.name.clone());
            }
        }
    }
    let shape_reads: Vec<&str> = std::iter::once("EI").chain(with(&["b", "d", "Kcr"])).collect();
    p.compute(Compute::sealed(
        "shape",
        "Deflected shape",
        "deflection",
        if continuous { &["dL", "dT", "LnL", "LnT"] } else { &["dL", "dT"] },
        &shape_reads,
        if continuous {
            "Superposes each load case's deflected shape along the beam (plus shear deflection for SCL with a published G), with the live, roof live and snow load placed for the worst of each span and overhang. The span with the largest deflection for its own limit gives Δ and the length L of the limit; an overhang counts as twice its length (IBC Table 1604.3)."
        } else {
            "Superposes each load case's deflected shape along the span (plus shear deflection for SCL with a published G), and takes the peak. The total uses the dead load factor of the chosen basis (1, 0.5 or Kcr)."
        },
    )
    .uses("the entered loads")
    .uses("the adopted ASCE 7 edition")
    .uses("the total deflection basis"));
    p.input(
        "deflection",
        "nL",
        "nL",
        "Transient limit L/n",
        i.live_limit,
        "",
    );
    p.input(
        "deflection",
        "nT",
        "nT",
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
        &[len_l, "nL"],
        &format!("{len_l}*12/nL"),
    ));
    p.compute(Compute::formula(
        "total_limit",
        "Total deflection limit",
        "deflection",
        "dTa",
        &[len_t, "nT"],
        &format!("{len_t}*12/nT"),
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

    // Wind (ASCE 7 2.4.1), on a beam that has any.
    if let Some(w) = &r.wind {
        p.worked("wind", "wind_bend", "fb/Fb′,W", "Bending ratio with wind", w.bending().bending_ratio, "").note(w.bending().name.clone());
        p.worked("wind", "wind_shear", "fv/Fv′,W", "Shear ratio with wind", w.shear().shear_ratio, "").note(w.shear().name.clone());
        p.worked("wind", "wind_bear", "ℓreq/ℓb,W", "Bearing ratio with wind", w.bearing.ratio(), "").note(w.bearing.combo.clone());
        p.compute(
            Compute::sealed(
                "wind",
                "Wind combinations",
                "wind",
                &["wind_bend", "wind_shear", "wind_bear"],
                &combo_reads,
                "Runs every ASD combination that has wind in it, up or down, with every load on the whole beam. Upward bending puts the bottom edge in compression, so it has its own unbraced length and CL.",
            )
            .uses("the entered loads")
            .uses("the unbraced length of the bottom edge")
            .cite(CodeRef::new(ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone()), "2.4.1"))
            .cite(nds("Table 2.3.2"))
            .cite(nds("3.3.3")),
        );
    }

    // The answer.
    p.result("result", "ratio", "ratio", "Governing ratio", r.ratio, "");
    if !braced {
        p.result("bending", "stab_ratio", "RB/50", "Slenderness over the limit of 50", if f.rb > 50.0 { f.rb / 50.0 } else { 0.0 }, "");
        p.compute(
            Compute::formula("stab_ratio", "Slenderness limit RB ≤ 50", "bending", "stab_ratio", &["RB"], "if(RB > 50, RB/50, 0)")
                .cite(nds("3.3.3.7")),
        );
    }
    if let Some(h) = bottom.filter(|h| h.le_in > 0.0) {
        p.result("bending", "stab_ration", "RB/50", "Slenderness of the bottom edge over the limit of 50", if h.rb > 50.0 { h.rb / 50.0 } else { 0.0 }, "");
        p.compute(
            Compute::formula("stab_ration", "Slenderness limit RB ≤ 50, bottom edge", "bending", "stab_ration", &["RBn"], "if(RBn > 50, RBn/50, 0)")
                .cite(nds("3.3.3.7")),
        );
    }
    let reads: Vec<&str> = [
        "bend_ratio",
        "bend_ration",
        "shear_ratio",
        "bear_ratio",
        "live_ratio",
        "total_ratio",
        "stab_ratio",
        "stab_ration",
        "wind_bend",
        "wind_shear",
        "wind_bear",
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
pub(crate) fn sized(i: &WoodBeamInput, b: f64, d: f64) -> Result<(Section, Option<&'static Product>), String> {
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

/// Whether Fb with the top edge in tension has its own value on the page: a
/// continuous glulam (its top tension zone may be weaker), or one the
/// engineer set.
fn has_top_fb(i: &WoodBeamInput, continuous: bool) -> bool {
    continuous && (i.member == MemberKind::Glulam || i.own_now().fb_neg.is_some())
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
        // Read only when the beam has more than one length; a simple span
        // never looks at it.
        hogging: Some(Hogging {
            fb: r.maybe("Fbn").unwrap_or(r.get("Fb")?),
            lu_ft: 0.0,
            le_in: r.maybe("len").unwrap_or(0.0),
            rb: 0.0,
            fbe: r.maybe("FbEn").unwrap_or(0.0),
            cl_set: r.maybe("CLn"),
        }),
        ct_e: None,
        // On the node only when the engineer set them.
        cl_set: r.maybe("CL"),
        cb: None,
        other_fb: r.maybe("Cob"),
        other_fv: r.maybe("Cov"),
        cites: Vec::new(),
    })
}

/// The beam's geometry from the page's numbers: the settled layout with the
/// spans, overhangs and faces the node reads.
pub(crate) fn geometry_from(settled: &Geometry, r: &Reads) -> Result<Geometry, String> {
    let mut g = settled.clone();
    let n = g.line.supports.len();
    let mut x = g.line.supports.first().copied().unwrap_or(0.0);
    g.line.start = x - r.maybe("OL").unwrap_or(0.0);
    for k in 1..n {
        x += r.get(&span_id(n, k - 1))?;
        g.line.supports[k] = x;
    }
    g.line.end = x + r.maybe("OR").unwrap_or(0.0);
    for (e, face) in g.face_in.iter_mut().enumerate() {
        *face = r.maybe(&format!("a{}", letter(e))).unwrap_or(*face);
    }
    g.span_ft = g.line.supports.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
    Ok(g)
}

/// The loads a node works with. A sheet that runs on this engine may put
/// the line loads of its first load row on the page (the floor joist's
/// `wDj` and `wLj`, plf); then they are the page's, so a what-if on them
/// reaches the node.
fn loaded(i: &WoodBeamInput, r: &Reads) -> WoodBeamInput {
    let mut i = i.clone();
    if let (Some(d), Some(l), Some(row)) = (r.maybe("wDj"), r.maybe("wLj"), i.loads.first_mut()) {
        row.cases = vec![CaseAmount::new("dead", d, "plf"), CaseAmount::new("live", l, "plf")];
    }
    i
}

/// The Rust inside the wood beam page's sealed nodes (ADR 0105). Each is
/// the same `ses_wood::beam` function `check_beam` runs, fed the page's
/// numbers through the node's edges; what is not a number on the page
/// (the load list, species, the span rule) comes from the input and is
/// named on the node (`uses`).
pub fn kernels(i: &WoodBeamInput, r: &WoodBeamResult) -> Kernels {
    let mut k = Kernels::new();
    let i = std::sync::Arc::new(i.clone());
    let g = std::sync::Arc::new(r.geometry.clone());
    {
        let (i, g) = (i.clone(), g.clone());
        k.add("reactions_at", move |r| {
            let rows = i.in_order();
            let half_required = i.span_rule == SpanRule::HalfRequired && i.positions_to == PositionsTo::NearFace;
            let mut out = Vec::new();
            for (e, (_, sup)) in rows.iter().enumerate() {
                let lb = r.get(&format!("lb{}", letter(e)))?;
                out.push(if sup.on == BearsOn::Hanger {
                    0.0
                } else if half_required && (e == 0 || e + 1 == rows.len()) {
                    // Half the bearing *required*, which the method settles
                    // by running the check again: the settled value, as the
                    // method left it.
                    g.face_in[e]
                } else {
                    lb / 2.0
                });
            }
            Ok(out)
        });
    }
    {
        let (i, g) = (i.clone(), g.clone());
        k.add("line_loads", move |r| {
            let i = loaded(&i, r);
            let (sec, _) = sized(&i, r.get("b")?, r.get("d")?)?;
            let (_, uniform) = ses_wood::beam::case_loads(&i, &sec, &geometry_from(&g, r)?.line)?;
            Ok(uniform.to_vec())
        });
    }
    {
        let (i, g) = (i.clone(), g.clone());
        k.add("combos", move |r| {
            let i = loaded(&i, r);
            let (sec, _) = sized(&i, r.get("b")?, r.get("d")?)?;
            let f = factors_from(r)?;
            let g = geometry_from(&g, r)?;
            let (combos, _) = combo_checks(&i, &sec, &f, &g)?;
            let cv = combos
                .iter()
                .max_by(|a, b| a.shear_ratio.total_cmp(&b.shear_ratio))
                .expect("not empty");
            let mut out = Vec::new();
            for way in 0..if g.is_continuous() { 2 } else { 1 } {
                let c = worst_bend(&combos, way).ok_or("no moment")?;
                out.extend([c.bends[way].m, c.cd]);
            }
            out.extend([cv.v_design, cv.cd]);
            Ok(out)
        });
    }
    {
        let i = i.clone();
        let own_fb = has_top_fb(&i, g.is_continuous());
        k.add("reference", move |_| {
            let (sec, p) = ses_wood::beam::section_of(&i)?;
            let f = ses_wood::beam::factors(&i, &sec, p, 1.0, if own_fb { 1.0 } else { 0.0 })?;
            let mut out = vec![f.fb, f.fv, f.fc_perp, f.e, f.e_min];
            out.extend(f.hogging.filter(|_| own_fb).map(|h| h.fb));
            Ok(out)
        });
    }
    {
        let i = i.clone();
        let has_cv = !matches!(i.member, MemberKind::Sawn | MemberKind::Timber);
        let g = g.clone();
        k.add("factors", move |r| {
            let (sec, p) = sized(&i, r.get("b")?, r.get("d")?)?;
            let f = ses_wood::beam::factors(&i, &sec, p, factor_lengths(&geometry_from(&g, r)?.line).0, 0.0)?;
            let mut out = vec![f.cm_fb, f.cm_fv, f.cm_fc_perp, f.cm_e, f.ct, f.cf, f.ci_fb, f.ci_e, f.cr, f.kcr];
            if has_cv {
                out.push(f.cv);
            }
            out.extend([f.ct_e, f.cb, f.other_fb, f.other_fv].into_iter().flatten());
            Ok(out)
        });
    }
    for e in 0..g.names.len() {
        let x = letter(e);
        let i = i.clone();
        k.add(&format!("fc_perp{x}"), move |r| {
            let ct = r.get("Ct")?;
            let beam = r.get("Fcp")? * r.get("CMc")? * ct * r.maybe("Cb").unwrap_or(1.0);
            let support = support_fc(&i, e, ct)?.unwrap_or(beam);
            Ok(vec![beam.min(support)])
        });
    }
    {
        let (i, g) = (i.clone(), g.clone());
        k.add("reactions", move |r| {
            let i = loaded(&i, r);
            let (sec, _) = sized(&i, r.get("b")?, r.get("d")?)?;
            Ok(end_reactions(&i, &sec, &geometry_from(&g, r)?)?.into_iter().map(|(r, _)| r).collect())
        });
    }
    if r.wind.is_some() {
        let (i, g, bearings) = (i.clone(), g.clone(), r.bearings.clone());
        k.add("wind", move |r| {
            let (sec, p) = sized(&i, r.get("b")?, r.get("d")?)?;
            let g = geometry_from(&g, r)?;
            let mut f = factors_from(r)?;
            if !g.is_continuous() {
                // The page has no bottom edge on a simple span: the check
                // finds it.
                f.hogging = None;
            }
            let w = ses_wood::beam::wind::wind_check(&i, &sec, p, &f, &g, &bearings)?.ok_or("no wind")?;
            Ok(vec![w.bending().bending_ratio, w.shear().shear_ratio, w.bearing.ratio()])
        });
    }
    {
        let (i, g) = (i.clone(), g.clone());
        k.add("shape", move |r| {
            let i = loaded(&i, r);
            let (sec, p) = sized(&i, r.get("b")?, r.get("d")?)?;
            let (d, _, _) = deflection_of(&i, &sec, p, r.get("Kcr")?, r.get("EI")?, &geometry_from(&g, r)?)?;
            let mut out = vec![d.live_in, d.total_in];
            if d.spans.len() > 1 {
                out.extend([d.spans[d.live_at].limit_ft, d.spans[d.total_at].limit_ft]);
            }
            Ok(out)
        });
    }
    k
}
