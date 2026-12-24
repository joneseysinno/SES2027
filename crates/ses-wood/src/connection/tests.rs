use super::fasteners::{fastener, fe_wood, group_action, reduction, yield_modes, Yield};
use super::*;

fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} against {b}");
}

fn nail(name: &str, side: f64) -> ConnectionInput {
    ConnectionInput { nail: name.into(), side_t_in: side, main_t_in: 12.0, ..Default::default() }
}

fn only(cases: &[(&str, f64)]) -> Vec<TypedLoad> {
    vec![typed("t", cases)]
}

/// The published worked example of a 10d common nail through 3/4 in
/// Douglas fir: every mode.
#[test]
fn a_10d_nail_matches_the_published_example_mode_by_mode() {
    let f = fastener(&nail("10d common", 0.75)).unwrap();
    for (name, z) in [("Is", 235.0), ("II", 219.0), ("IIIm", 230.0), ("IIIs", 105.0), ("IV", 118.0)] {
        near(f.modes.iter().find(|m| m.0 == name).unwrap().1, z, 1.5);
    }
    assert_eq!(f.governs, "IIIs");
}

/// Tabulated single shear values, 1 1/2 in side member, DF-L (NDS Tables
/// 12N and 12A, as commonly quoted; not checked against the printed book).
#[test]
fn common_joints_match_the_tabulated_values() {
    for (name, z) in [("8d common", 97.0), ("10d common", 118.0), ("16d common", 141.0), ("16d box", 103.0)] {
        near(fastener(&nail(name, 1.5)).unwrap().z, z, 1.0);
    }
    for (name, par) in [("1/2", 610.0), ("5/8", 880.0), ("3/4", 1200.0)] {
        let i = ConnectionInput { fastener: Fastener::Bolt, bolt: name.into(), side_angle: 0.0, ..Default::default() };
        near(fastener(&i).unwrap().z, par, 6.0);
    }
}

/// Caltrans' worked example 12: 5/8 in bolts at 50 degrees to the grain.
#[test]
fn a_bolt_at_an_angle_matches_the_caltrans_example() {
    let (kt, rd) = reduction(0.625, 0.625, 50.0);
    near(kt, 1.139, 0.001);
    near(rd[0], 4.56, 0.005);
    near(rd[1], 4.10, 0.005);
    near(rd[2], 3.64, 0.005);
    near(fe_wood(0.5, 0.625, 50.0), 3551.0, 6.0);
    let (_, modes) = yield_modes(&Yield { d: 0.625, ls: 1.5, lm: 12.0, fes: 5600.0, fem: 3551.0, fyb: 45_000.0, rd, double: false });
    for ((_, z), want) in modes.iter().zip([5846.0, 1152.0, 2344.0, 2649.0, 695.0, 865.0]) {
        near(*z, want, 0.006 * want);
    }
}

#[test]
fn group_action_matches_the_tabulated_rows() {
    // Table 11.3.6A, As = 5 in², D = 1 in, s = 4 in, E = 1,400,000 psi.
    for (am, want) in [(10.0, [0.98, 0.92, 0.84, 0.75]), (5.0, [1.00, 0.97, 0.91, 0.85])] {
        for (k, w) in want.iter().enumerate() {
            let (cg, ..) = group_action(k as f64 + 2.0, 4.0, 180_000.0, 1.4e6 * am, 1.4e6 * 5.0);
            near(cg, *w, 0.006);
        }
    }
}

#[test]
fn withdrawal_values_match_the_tabulated_ones() {
    // DF-L: 10d common 36, #10 screw 135, 1/2 in lag 378 lb/in.
    let w = |i: ConnectionInput| fastener(&i).unwrap().w;
    near(w(nail("10d common", 1.5)), 36.0, 0.5);
    near(w(ConnectionInput { fastener: Fastener::WoodScrew, ..nail("", 1.5) }), 135.0, 0.5);
    near(w(ConnectionInput { fastener: Fastener::Lag, lag: "1/2".into(), length_in: 6.0, end_in: 4.0, ..nail("", 1.5) }), 378.0, 1.0);
}

#[test]
fn every_combination_gets_its_own_duration() {
    let r = check(&ConnectionInput { forces: only(&[("dead", 100.0), ("snow", 300.0)]), ..Default::default() }).unwrap();
    let f = r.fastener.as_ref().unwrap();
    let x = r.items.iter().find(|x| x.name == "Lateral load").unwrap();
    assert_eq!(x.combo, "D + 0.7S");
    near(x.demand, 310.0, 1e-9);
    near(x.capacity, 3.0 * 1.15 * f.z_all, 1e-6);
    let old = check(&ConnectionInput { forces: only(&[("dead", 100.0), ("snow", 300.0)]), asce7: "asce-7-16".into(), ..Default::default() }).unwrap();
    near(old.items[0].demand, 400.0, 1e-9);
}

#[test]
fn uplift_is_net_of_six_tenths_of_dead() {
    let i = ConnectionInput { kind: Kind::Hanger, forces: only(&[("dead", 400.0), ("live", 300.0)]), pull: only(&[("wind", 1000.0)]), ..Default::default() };
    let r = check(&i).unwrap();
    let up = r.items.iter().find(|x| x.name == "Uplift").unwrap();
    assert_eq!(up.combo, "0.6D + 0.6W");
    near(up.demand, 360.0, 1e-9);
    assert!(r.hardware.unwrap().picked);
}

#[test]
fn a_strap_dead_load_does_not_hold_down_what_pulls_both_ways() {
    let r = check(&ConnectionInput { kind: Kind::Strap, forces: only(&[("seismic", -3900.0)]), ..Default::default() }).unwrap();
    near(r.items[0].demand, 0.7 * 3900.0, 1e-9);
    assert!(r.passes);
}

#[test]
fn both_loads_at_once_use_the_right_interaction() {
    let base = ConnectionInput { forces: only(&[("dead", 100.0)]), pull: only(&[("dead", 30.0)]), ..Default::default() };
    let r = check(&base).unwrap();
    let f = r.fastener.unwrap();
    let both = r.items.iter().find(|x| x.name.starts_with("Lateral and")).unwrap();
    near(both.ratio, 30.0 / (3.0 * 0.9 * f.w_all) + 100.0 / (3.0 * 0.9 * f.z_all), 1e-9);
    // At 45 degrees Hankinson's form gives the mean of the two ratios.
    let lag = FastenerCalc { n: 1.0, z_all: 100.0, w_all: 200.0, lag: true, ..Default::default() };
    near(lag.together(50.0, 50.0, 1.0), 50.0 * 2f64.sqrt() * (0.5 / 100.0 + 0.5 / 200.0), 1e-9);
}

#[test]
fn what_cannot_be_checked_is_refused_and_not_passed() {
    let pulled = only(&[("wind", 100.0)]);
    let bolt = ConnectionInput { fastener: Fastener::Bolt, pull: pulled.clone(), ..Default::default() };
    assert!(check(&bolt).unwrap_err().contains("tension"));
    let end = ConnectionInput { end_grain: true, pull: pulled, ..Default::default() };
    assert!(check(&end).unwrap_err().contains("end grain"));
    let cap = ConnectionInput { kind: Kind::PostBase, lateral_w_lb: 100.0, ..Default::default() };
    assert!(!check(&cap).unwrap().passes);
    assert!(check(&ConnectionInput { nail: "11d".into(), ..Default::default() }).is_err());
    // Too close to the end: over, however light the load.
    let tight = ConnectionInput { fastener: Fastener::Bolt, end_in: 1.0, forces: only(&[("dead", 1.0)]), ..Default::default() };
    assert!(!check(&tight).unwrap().passes);
}

#[test]
fn another_makers_connector_runs_on_its_typed_loads() {
    let mut i = ConnectionInput { kind: Kind::Hanger, model: "MiTek JUS28".into(), ..Default::default() };
    assert!(check(&i).unwrap_err().contains("not a hanger in the table"));
    i.own.hw_down = Some(900.0);
    i.claim("hw_down");
    let r = check(&i).unwrap();
    assert_eq!(r.label, "MiTek JUS28");
    near(r.items[0].capacity, 900.0, 1e-9);
}

#[test]
fn the_sizing_list_marks_the_fewest_that_hold() {
    let i = ConnectionInput::default();
    let all = size_options(&i);
    assert_eq!(all.len(), Fastener::ALL.iter().map(|f| fasteners::sizes(*f).len()).sum::<usize>());
    for o in all.iter().filter(|o| o.passes && o.input.per_row > 1.0) {
        let fewer = ConnectionInput { per_row: o.input.per_row - 1.0, ..o.input.clone() };
        assert!(!check(&fewer).unwrap().passes, "{}", o.label);
    }
    let hangers = size_options(&ConnectionInput { kind: Kind::Hanger, ..i });
    assert!(hangers.len() > 3 && hangers[0].passes);
    assert_eq!(hangers[0].label, check(&ConnectionInput { kind: Kind::Hanger, ..Default::default() }).unwrap().label);
}

/// Half of any strength value or factor uses the joint up more.
#[test]
fn each_own_value_reaches_the_answer() {
    let base = ConnectionInput {
        fastener: Fastener::Lag,
        pull: only(&[("dead", 60.0), ("live", 60.0), ("snow", 60.0), ("roof_live", 60.0), ("wind", 60.0)]),
        forces: only(&[("dead", 90.0)]),
        ..Default::default()
    };
    let sum = |r: &ConnectionResult| r.combos.iter().map(|c| 1.0 / (c.capacity[0] * c.capacity[1])).sum::<f64>();
    let was = check(&base).unwrap();
    for a in own::assumed(&base) {
        let mut i = base.clone();
        *i.own.slot(a.name).unwrap() = Some(a.value / 2.0);
        i.claim(a.name);
        let now = check(&i).unwrap();
        let moved = match a.name {
            // Not the mode that governs here, or a head only nails have.
            "fem" | "fes" | "fyb" | "wh" => now.fastener.as_ref().unwrap().modes != was.fastener.as_ref().unwrap().modes,
            _ => sum(&now) > sum(&was) * 1.0001,
        };
        assert!(moved, "{}", a.name);
        assert!(now.notes.iter().any(|n| n.starts_with("Set by the engineer")), "{}", a.name);
    }
}

/// The maker prints post base and cap loads for dense wood alone, and the
/// lower of its catalog and ESR-1622 is used.
#[test]
fn post_hardware_is_for_dense_wood_at_the_lower_load() {
    for kind in [Kind::PostBase, Kind::PostCap] {
        let i = ConnectionInput { kind, member_b_in: 3.5, ..Default::default() };
        assert!(check(&i).is_ok());
        let e = check(&ConnectionInput { species: Species::HemFir, ..i }).unwrap_err();
        assert!(e.contains("Douglas Fir-Larch and Southern Pine only"), "{e}");
    }
    let big = ConnectionInput { kind: Kind::PostBase, model: "ABU88Z".into(), post_b_in: 7.5, post_d_in: 7.5, ..Default::default() };
    assert_eq!(check(&big).unwrap().hardware.unwrap().at("ten_minutes")[1], 2570.0);
}
