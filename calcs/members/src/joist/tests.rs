use super::*;
use ses_wood::beam::BearsOn;

fn run(v: &Value) -> Outcome {
    FloorJoistCalc.evaluate(Inputs::new(v, &Default::default())).unwrap()
}

fn value(i: &FloorJoistInput) -> Value {
    serde_json::to_value(i).unwrap()
}

fn cases() -> Vec<FloorJoistInput> {
    let sawn = FloorJoistInput::default();
    let tji = FloorJoistInput { kind: JoistKind::IJoist, ..Default::default() };
    let mut hung = tji.clone();
    hung.beam.supports[1].on = BearsOn::Hanger;
    hung.beam.supports[1].length_in = 2.0;
    hung.beam.self_weight = true;
    let mut two = sawn.clone();
    two.beam.supports.push(two.beam.supports[1].clone());
    two.beam.supports[2].x_ft = 24.0;
    vec![sawn, tji, hung, two]
}

#[test]
fn a_sheet_before_2_0_keeps_its_span_loads_and_joist() {
    let old = json!({
        "demand": {"span_ft": 13.0, "spacing_in": 16.0, "dead_psf": 12.0, "live_psf": 40.0, "live_limit": 360.0, "total_limit": 240.0},
        "section": ses_wood::joist::JoistSection::Sawn {
            nominal: ses_wood::section::Nominal::N2x10, species: ses_wood::lumber::Species::DougFirLarch, grade: ses_wood::lumber::Grade::No2, plies: 1 }
    });
    let new = FloorJoistCalc.migrate(MethodVersion::new(1, 0, 0), old).unwrap();
    let r: FloorJoistResult = serde_json::from_value(run(&new).result).unwrap();
    assert!((r.beam.geometry.span_ft - 13.0).abs() < 1e-9);
    assert_eq!(new["kept"], true);
    // The moment the old sheet printed: wL²/8 at 69.33 plf.
    assert!((r.beam.combos.iter().map(|c| c.m).fold(0.0, f64::max) - 69.3333 * 169.0 / 8.0).abs() < 0.5);
}

#[test]
fn an_old_i_joist_sheet_reads_too() {
    let old = json!({
        "demand": {"span_ft": 17.0, "spacing_in": 16.0, "dead_psf": 12.0, "live_psf": 40.0, "live_limit": 480.0, "total_limit": 240.0},
        "section": ses_wood::joist::JoistSection::ijoist("tji210-1178")
    });
    let new = FloorJoistCalc.migrate(MethodVersion::new(1, 0, 0), old).unwrap();
    assert_eq!(new["kind"], "i_joist");
    let r: FloorJoistResult = serde_json::from_value(run(&new).result).unwrap();
    assert!((r.beam.geometry.span_ft - 17.0).abs() < 1e-9);
    assert_eq!(new["live_limit"], 480.0);
}

#[test]
fn every_step_has_a_picture_and_every_picture_shows() {
    for i in cases() {
        let v = value(&i);
        let out = run(&v);
        let w = FloorJoistCalc.work(&v, &out);
        assert!(w.steps.len() > 15);
        assert!(w.bare_steps().is_empty(), "{:?}", w.bare_steps());
        assert!(w.incomplete_steps().is_empty(), "{:?}", w.incomplete_steps());
        assert!(w.orphan_figures().is_empty());
        assert!(w.key.len() <= 14, "{}: {:?}", w.key.len(), w.key);
        for f in &w.figures {
            assert!(f.view.sketch.bounds().is_some(), "{} is empty", f.view.title);
        }
    }
}

#[test]
fn a_click_on_a_picture_opens_a_box_on_this_sheet() {
    let s = schema();
    let known = |p: &str| {
        // The list of loads is a card of its own, not an input row.
        p.starts_with("/loads/0/") ||
        s.inputs.iter().any(|i| p == i.path || p.starts_with(&format!("{}/", i.path)))
    };
    for mut i in cases() {
        if i.kind == JoistKind::Sawn {
            i.beam.loads.push(ses_calc::loads::TypedLoad { label: "Wall".into(), x_ft: Some(4.0), cases: vec![ses_calc::loads::CaseAmount::new("dead", 100.0, "lb")], ..Default::default() });
        }
        for view in FloorJoistCalc.views(&value(&i)) {
            let mut found = Vec::new();
            inputs_of(&serde_json::to_value(&view).unwrap(), &mut found);
            for p in found {
                assert!(known(&p), "{} on {} is not on the sheet", p, view.id);
            }
        }
    }
}

fn inputs_of(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| inputs_of(x, out)),
        Value::Object(o) => {
            if let Some(p) = o.get("input").and_then(Value::as_str) {
                out.push(p.into());
            }
            o.values().for_each(|x| inputs_of(x, out));
        }
        _ => {}
    }
}

#[test]
fn own_values_go_with_the_i_joist_they_were_typed_for() {
    let mut v = value(&FloorJoistInput { kind: JoistKind::IJoist, ..Default::default() });
    FloorJoistCalc.edit(&mut v, "/ij/moment_ft_lb", json!(3000.0));
    assert_eq!(v["ij"]["product"], v["ijoist"]);
    let r: FloorJoistResult = serde_json::from_value(run(&v).result).unwrap();
    assert_eq!(r.ijoist.unwrap().moment_ft_lb, 3000.0);
    FloorJoistCalc.edit(&mut v, "/ijoist", json!("tji230-1178"));
    let r: FloorJoistResult = serde_json::from_value(run(&v).result).unwrap();
    assert_ne!(r.ijoist.unwrap().moment_ft_lb, 3000.0);
}

#[test]
fn choosing_lsl_opens_on_one_joist_ply() {
    let mut v = value(&FloorJoistInput::default());
    FloorJoistCalc.edit(&mut v, "/kind", json!("scl"));
    let r: FloorJoistResult = serde_json::from_value(run(&v).result).unwrap();
    assert!((r.beam.section.b - 1.75).abs() < 1e-9, "{}", r.section);
    assert!(r.section.contains("LSL"), "{}", r.section);
    assert_eq!(v["kept"], true);
}
