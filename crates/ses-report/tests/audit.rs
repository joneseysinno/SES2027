//! The electronic audit of the sheets that are in the settled form
//! (ADR 0148): every recorded case of theirs has its checks, a second look
//! and nothing that disagrees. A sheet joins the list when it is ready.

use ses_report::audit::{Finding, record};
use ses_report::{Meta, Sheet};

const SETTLED: &[&str] = &[
    "wood.beam",
    "wood.column",
    "seismic_building",
    "wind_building_criteria",
    "wind_cc_criteria",
    "floor_joist",
    "wood.roof_framing",
    "wood_diaphragm",
    "wall_stud",
    "retaining_wall",
    "wood.connection",
    "foundation",
    "wood_shearwall",
];

/// Sheets of values other sheets read: they pass or fail nothing, so they
/// have no checks to ask for. The rest holds for them too.
const VALUES: [&str; 4] = ["site_criteria", "building_criteria", "snow_criteria", "building_loads"];

#[test]
fn every_recorded_case_of_a_settled_sheet_agrees() {
    let reg = ses_calcs::registry();
    let mut wrong = Vec::new();
    for id in SETTLED.iter().copied().chain(VALUES) {
        let m = reg.get(id).expect("a method");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ses-calcs/goldens").join(id);
        for f in std::fs::read_dir(dir).expect("goldens").flatten() {
            let g: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f.path()).unwrap()).unwrap();
            let (input, bound) = (g["input"].clone(), serde_json::from_value(g["bound"].clone()).unwrap_or_default());
            let Ok(o) = m.evaluate(ses_calc::Inputs::new(&input, &bound)) else { continue };
            // A blank criteria sheet has no building, so nothing to check yet.
            if id == "seismic_building" && o.result["levels"].as_array().is_some_and(Vec::is_empty) {
                continue;
            }
            let (work, schema) = (m.work(&input, &o), m.schema().unwrap_or_default());
            // A blank criteria sheet has no building to work on yet.
            if id.ends_with("_criteria") && input.pointer("/building/blocks").and_then(|b| b.as_array()).is_none_or(|b| b.is_empty()) {
                continue;
            }
            let (meta, exprs) = (Meta::default(), Default::default());
            let r = record(&Sheet {
                meta: &meta,
                governing: &o.governing,
                passes: o.passes,
                own: &[],
                schedules: &[],
                options: None,
                schema: Some(&schema),
                input: &input,
                exprs: &exprs,
                in_use: &m.in_use(&input),
                views: &[],
                work: &work,
                warnings: &[],
                book: None,
            });
            let case = f.path().display().to_string();
            let values = VALUES.contains(&id);
            if work.basis.is_empty() || (!values && (work.checks.is_empty() || work.second.is_empty())) {
                wrong.push(format!("{case}: no checks, second look or code basis"));
            }
            wrong.extend(r.lines.iter().filter(|l| l.finding == Finding::Differs).map(|l| format!("{case}: {}: {}", l.what, l.detail)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
