//! Golden cases for every shipped method. Recorded in `goldens/`; see
//! `ses_calc::golden` for the rules. Record or re-record with
//! `SES_GOLDEN_UPDATE=1 cargo test -p ses-calcs`.

use std::path::PathBuf;

use serde_json::{Value, json};
use ses_calc::golden::{Case, check};
use ses_criteria::{DesignCriteria, SeismicSnapshot};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("goldens")
}

fn to<T: serde::Serialize>(v: T) -> Value {
    serde_json::to_value(v).unwrap()
}

/// A project in Seismic Design Category D.
fn sdc_d() -> Value {
    let mut c = DesignCriteria::default();
    c.seismic = Some(SeismicSnapshot {
        ss: 1.5,
        s1: 0.6,
        sds: 1.0,
        sd1: 0.6,
        sms: 1.5,
        sm1: 0.9,
        sdc: "D".into(),
        pgam: 0.6,
        tl: 8.0,
        ts: 0.6,
        t0: 0.12,
        request_url: String::new(),
        response_date: String::new(),
    });
    to(c)
}

fn cases(id: &str, blank: Value) -> Vec<Case> {
    let criteria = to(DesignCriteria::default());
    let mut out = vec![Case::new("blank", blank).bind("criteria", criteria.clone())];
    match id {
        "retaining_wall" => {
            out.push(
                Case::new("propped", to(calc_retaining_wall::Inputs::default()))
                    .bind("criteria", criteria.clone()),
            );
            out.push(
                Case::new("cantilever_sdc_d", to(calc_retaining_wall::Inputs::cantilever_example()))
                    .bind("criteria", sdc_d()),
            );
        }
        "wood_shearwall" => out.push(Case::new(
            "simple",
            to(calc_wood_lateral::WoodShearwallInput::simple_example()),
        )),
        "wood_diaphragm" => out.push(Case::new(
            "simple",
            to(calc_wood_lateral::WoodDiaphragmInput::simple_example()),
        )),
        "building_geometry" => {
            let mut c = DesignCriteria::default();
            let flat = |id: &str, x: f64, len: f64, eave: f64| ses_criteria::Block {
                x,
                length: len,
                width: 30.0,
                eave_ft: eave,
                roof: ses_criteria::RoofForm::Flat,
                ..ses_criteria::Block::new(id, id)
            };
            c.building.blocks = vec![flat("b1", 0.0, 40.0, 20.0), flat("b2", 40.0, 60.0, 10.0)];
            out.push(Case::new("two_story_beside_one", to(c)));
        }
        _ => {}
    }
    out
}

#[test]
fn every_method_matches_its_goldens() {
    let reg = crate::registry();
    let mut failures = String::new();
    for m in reg.iter() {
        if let Err(e) = check(m.as_ref(), &dir(), cases(m.id(), m.blank())) {
            failures.push_str(&e);
        }
    }
    assert!(failures.is_empty(), "\n{failures}");
}

#[test]
fn every_method_has_a_name_and_a_runnable_blank() {
    for m in crate::registry().iter() {
        assert!(!m.name().is_empty() && !m.description().is_empty(), "{}", m.id());
        let out = m.run(&m.blank(), &[]);
        assert!(out.is_ok(), "{}: {:?}", m.id(), out.err());
    }
    let _ = json!(null);
}
