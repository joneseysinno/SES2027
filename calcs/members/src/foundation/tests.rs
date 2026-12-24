use super::*;
use serde_json::json;
use ses_calc::loads::{CaseAmount, TypedLoad};
use ses_concrete::footing::WallPoint;
use ses_concrete::footing::own::OwnValues;

fn load(cases: &[(&str, f64)], unit: &str) -> TypedLoad {
    let mut t = TypedLoad::entered("Load");
    t.cases = cases.iter().map(|(c, v)| CaseAmount::new(*c, *v, unit)).collect();
    t
}

/// A post that tips and lifts, a big footing with bars that count, a wall
/// with a post beside an opening, and one with a hold-down.
fn samples() -> Vec<FootingInput> {
    let blank = FootingInput::default();
    let tipped = FootingInput {
        width_ft: 3.0,
        length_ft: 3.0,
        shears: vec![load(&[("wind", 400.0)], "lb")],
        axial: vec![load(&[("wind", -1500.0)], "lb")],
        ..blank.clone()
    };
    let big = FootingInput {
        width_ft: 6.0,
        length_ft: 5.0,
        thickness_in: 16.0,
        bars_b: 7.0,
        bars_l: 8.0,
        bar: ses_concrete::Bar::N5,
        support: Support::BasePlate,
        plate_b_in: 12.0,
        plate_l_in: 12.0,
        offset_in: 3.0,
        axial: vec![load(&[("dead", 30_000.0), ("live", 20_000.0)], "lb")],
        ..blank.clone()
    };
    let wall = |p: f64| FootingInput {
        kind: FootingKind::Continuous,
        width_ft: 1.5,
        bars_l: 2.0,
        support_b_in: 6.0,
        near_ft: 2.0,
        lines: vec![load(&[("dead", 360.0), ("snow", 600.0)], "plf")],
        areas: vec![],
        axial: vec![load(&[("dead", 1000.0), ("wind", p)], "lb")],
        ..blank.clone()
    };
    let jamb = |p: f64| FootingInput { open_ft: 16.0, near_ft: 6.0, ..wall(p) };
    let point = |label: &str, dead: f64, open_ft: f64| WallPoint { label: label.into(), dead, near_ft: 5.0, far_ft: 9.0, open_ft, ..Default::default() };
    let along = FootingInput { points: vec![point("window", 900.0, 3.0), point("door", 4000.0, 9.0)], ..wall(500.0) };
    let pier = FootingInput { pier_ft: 1.5, near_ft: 3.0, far_ft: 3.0, ..wall(3000.0) };
    vec![blank.clone(), tipped, big, wall(3000.0), wall(-3000.0), jamb(3000.0), jamb(-3000.0), along, pier]
}

#[test]
fn every_schema_path_exists_and_every_sketch_is_drawn() {
    let s = schema();
    let blank = FoundationCalc.blank();
    assert!(s.validate(&blank).is_empty(), "{:?}", s.validate(&blank));
    let pictures: Vec<_> = samples().iter().flat_map(views).collect();
    for g in &s.groups {
        if let Some(id) = &g.view {
            assert!(pictures.iter().any(|v| v.id == *id), "{id}");
        }
    }
    for spec in &s.inputs {
        assert!(s.groups.iter().any(|g| g.id == spec.group), "{}", spec.group);
        assert!(blank.pointer(&spec.path).is_some() || spec.path.starts_with("/own/"), "missing {}", spec.path);
        if let Some(id) = &spec.sketch {
            assert!(pictures.iter().any(|v| v.sketch.items.iter().any(|x| x.id() == Some(id.as_str()))), "sketch {id} is not drawn");
        }
        for d in &spec.drives {
            assert!(GOVERNING.contains(&d.as_str()), "{d}");
        }
    }
    let out = FoundationCalc.evaluate(Inputs::new(&blank, &Default::default())).unwrap();
    let labels: Vec<_> = out.governing.iter().map(|g| g.label.clone()).collect();
    assert_eq!(labels, GOVERNING);
    for v in &pictures {
        assert!(v.sketch.bounds().is_some(), "{} is empty", v.id);
    }
}

/// Every value the check works with has a box, and typing in it moves only
/// the checks the box names.
#[test]
fn a_box_names_every_check_it_moves() {
    let s = schema();
    for (name, ..) in OwnValues::FIELDS {
        assert!(s.input(&format!("/own/{name}")).is_some(), "{name} has no box");
    }
    let mut wrong = std::collections::BTreeSet::new();
    for i in samples() {
        let base = governing(&check_footing(&i).unwrap());
        for a in assumed(&i) {
            let spec = s.input(&format!("/own/{}", a.name)).expect("a box");
            for f in [0.5, 0.9, 1.5] {
                let mut typed = serde_json::to_value(&i).unwrap();
                typed["own"] = json!({ a.name: a.value * f });
                let t: FootingInput = serde_json::from_value(typed).unwrap();
                let Ok(r) = check_footing(&t) else { continue };
                for (g, b) in governing(&r).iter().zip(&base) {
                    if (g.ratio - b.ratio).abs() > 1e-9 && !spec.drives.contains(&g.label) {
                        wrong.insert(format!("{} moves {}", a.name, g.label));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Every step has a picture, and every free body closes.
#[test]
fn every_free_body_closes_and_gives_the_moment_of_its_step() {
    for i in samples() {
        let r = check_footing(&i).unwrap();
        let w = work::work_of(&i.worked(&r), &r);
        assert!(w.bare_steps().is_empty(), "no picture: {:?}", w.bare_steps());
        assert!(w.incomplete_steps().is_empty(), "{:?}", w.incomplete_steps());
        assert!(w.open_bodies().is_empty(), "{:?}", w.open_bodies());
        let most = |id: &str| {
            w.figures.iter().filter_map(|f| f.body.as_ref()).find(|b| b.id == id).map(|b| b.stations("m", 400).iter().map(|x| x.m.abs()).fold(0.0, f64::max))
        };
        let mu = r.strength.iter().map(|x| x.mu_b).fold(0.0, f64::max);
        if let Some(m) = most("fbd-across") {
            assert!((m - mu).abs() < 1e-3 * mu, "across: {m} against {mu}");
        }
        if let (Some(m), Some(g)) = (most("fbd-grade"), &r.grade) {
            let mu = if g.mu_p > 0.0 { g.mu_bottom } else { g.mu_top.max(g.mu_bottom) };
            // The row with the most shear need not be the one with the most moment.
            assert!((m - mu).abs() < 0.02 * mu, "grade beam: {m} against {mu}");
        }
    }
}

/// A sheet from before 3.0.0 opens as the footing it was.
#[test]
fn an_old_sheet_opens() {
    let old = json!({ "length_ft": 5.0, "width_ft": 4.0, "thickness_in": 12.0, "allowable_pressure_psf": 2500.0,
        "loads": { "loads": [{ "case": "dead", "axial": 20000.0, "shear": 0.0, "moment": 0.0 }] }, "asce7": "asce-7-16" });
    let new = FoundationCalc.migrate(MethodVersion::legacy(2), old).unwrap();
    let i: FootingInput = serde_json::from_value(new).unwrap();
    assert_eq!((i.kind, i.length_ft, i.width_ft, i.thickness_in, i.allowable_pressure_psf), (FootingKind::Spot, 5.0, 4.0, 12.0, 2500.0));
    assert!(i.areas.is_empty() && i.asce7 == "asce-7-16");
    // The old sheet's pressure: 20,000 lb and the footing, no soil.
    let r = check_footing(&i).unwrap();
    assert!((r.item("Bearing").unwrap().demand - (20_000.0 + 3000.0) / 20.0).abs() < 1e-6);
}

#[test]
fn choosing_a_wall_makes_it_a_wall_footing() {
    let mut v = FoundationCalc.blank();
    FoundationCalc.edit(&mut v, "/kind", json!("continuous"));
    let i: FootingInput = serde_json::from_value(v.clone()).unwrap();
    assert_eq!((i.kind, i.width_ft, i.bars_l), (FootingKind::Continuous, 1.5, 2.0));
    assert!(FoundationCalc.choice(&v).get("length_ft").is_none());
}
