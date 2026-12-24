//! Hand checks. The numbers in these tests were worked outside SES, from
//! the code equations, with the arithmetic beside each.

use super::own::{OwnValues, assumed};
use super::*;
use ses_calc::loads::CaseAmount;

fn near(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs().max(1e-9), "{a} against {b}");
}

fn load(cases: &[(&str, f64)], unit: &str) -> TypedLoad {
    let mut t = TypedLoad::entered("Load");
    t.cases = cases.iter().map(|(c, v)| CaseAmount::new(c, *v, unit)).collect();
    t
}

fn ratio(r: &FootingResult, name: &str) -> f64 {
    r.item(name).unwrap_or_else(|| panic!("no {name}")).ratio
}

/// Bailey S24, the back patio post with the widest spacing: 13.2 × 8.0 ft
/// of roof. D 15 psf; snow 0.7 × 64 × 1.2 = 53.76 psf at strength level.
fn s24() -> FootingInput {
    let mut roof = load(&[("dead", 15.0), ("snow", 53.76)], "psf");
    roof.width_ft = 8.0;
    roof.height_ft = Some(13.2);
    FootingInput { areas: vec![roof], stem_ft: 26.0 / 12.0, ..Default::default() }
}

/// Bailey F18 under the great room's front wall: 16.25 ft of roof and
/// 120 plf of wall.
fn f18() -> FootingInput {
    let mut roof = load(&[("dead", 15.0), ("snow", 53.76)], "psf");
    roof.width_ft = 16.25;
    FootingInput {
        kind: FootingKind::Continuous,
        width_ft: 1.5,
        bars_l: 2.0,
        support_b_in: 6.0,
        areas: vec![roof],
        lines: vec![load(&[("dead", 120.0)], "plf")],
        stem_ft: 26.0 / 12.0,
        ..Default::default()
    }
}

#[test]
fn bailey_s24_by_hand() {
    let r = check_footing(&s24()).unwrap();
    // 4 ft² × 0.8333 × 150; 0.4444 ft² × 2.1667 × 150; 3.5556 ft² × 1.6667 × 110.
    near(r.loads.footing_lb, 500.0, 1e-9);
    near(r.loads.stem_lb, 144.444, 1e-5);
    near(r.loads.soil_lb, 651.852, 1e-5);
    // 1,584 + 1,296.3 + 0.7 × 5,677.1 = 6,854.2 lb on 4 ft².
    let b = r.item("Bearing").unwrap();
    near(b.demand, 1713.559, 1e-6);
    assert_eq!(b.combo, "D + 0.7S");
    assert!(!r.passes);
    // Net 1,937.8 psf on 8 in of cantilever 24 in wide.
    let m = r.item("Bending").unwrap();
    near(m.demand, 861.243, 1e-6);
    // 0.6 × 5√3000 × 24 × 8² / 6 / 12: the #4 need 13.1 in and have 5.
    near(m.capacity, 3505.424, 1e-6);
    assert!(!r.across.reinforced);
    near(r.across.ld_in, 13.1453, 1e-5);
    near(r.across.room_in, 5.0, 1e-9);
    let v = r.item("Two-way shear").unwrap();
    near(v.demand, 8.41058, 1e-5);
    near(v.capacity, 87.6356, 1e-5);
    // The cut at t − 2 in is at the footing's edge.
    assert_eq!(ratio(&r, "One-way shear"), 0.0);
    near(r.item("Bearing on concrete").unwrap().demand, 7751.19, 1e-5);
}

/// The same post by the plans' own code: 30.8 psf of ASCE 7-16 snow.
#[test]
fn bailey_s24_under_ibc_2021() {
    let mut i = s24();
    i.areas[0].set_amount("snow", 30.8, "psf");
    i.asce7 = "asce-7-16".into();
    let r = check_footing(&i).unwrap();
    near(r.item("Bearing").unwrap().demand, 1533.194, 1e-6);
    near(r.item("Bending").unwrap().demand, 808.678, 1e-6);
    // A net allowable leaves out the 30 in of soil dug out: 275 psf.
    i.net = true;
    near(check_footing(&i).unwrap().item("Bearing").unwrap().demand, 1533.194 - 275.0, 1e-6);
}

#[test]
fn bailey_f18_by_hand() {
    let r = check_footing(&f18()).unwrap();
    near(r.item("Bearing").unwrap().demand, 1005.736, 1e-6);
    near(r.item("Bending").unwrap().demand, 125.425, 1e-5);
    near(r.item("Bending").unwrap().capacity, 1752.712, 1e-6);
    // 0.002 × 18 × 10 = 0.36 in² against two #4.
    let s = r.item("Thickness and steel").unwrap();
    near(s.ratio, 0.9, 1e-9);
    assert!(r.passes, "{:?}", r.items);
}

/// A column footing big enough for its bars to count: 8 ft square, 20 in
/// thick, 16 in column, D 120 and L 80 kips, (9) #7 each way.
#[test]
fn a_reinforced_footing_by_hand() {
    let i = FootingInput {
        width_ft: 8.0,
        length_ft: 8.0,
        thickness_in: 20.0,
        bar: Bar::N7,
        bars_b: 9.0,
        bars_l: 9.0,
        support_b_in: 16.0,
        support_l_in: 16.0,
        stem_ft: 0.0,
        depth_in: 20.0,
        frost_in: 0.0,
        allowable_pressure_psf: 4000.0,
        areas: vec![],
        axial: vec![load(&[("dead", 120_000.0), ("live", 80_000.0)], "lb")],
        ..Default::default()
    };
    let r = check_footing(&i).unwrap();
    near(r.item("Bearing").unwrap().demand, 3375.0, 1e-9);
    assert!(r.across.reinforced && r.along.as_ref().unwrap().reinforced, "{:?}", r.across);
    // 4,250 psf × 8 ft × 3.333² / 2.
    near(r.strength_row("Bending").unwrap().mu_b, 188_888.9, 1e-6);
    // One layer of bars rests on the other: d 16.5625 and 15.6875 in. The
    // concrete's shear is 0.75 × 8ρ^(1/3)√3000 b d.
    for (dir, name) in [(&r.across, "Bending"), (r.along.as_ref().unwrap(), "One-way shear")] {
        let (d, mn, vn, vu) = if dir.d_in > 16.0 { (16.5625, 386_387.9, 78_543.07, 66_406.25) } else { (15.6875, 365_125.4, 75_751.83, 68_885.42) };
        near(dir.d_in, d, 1e-9);
        near(dir.phi_mn, mn, 1e-6);
        near(dir.phi_vn, vn, 1e-6);
        let row = r.strength_row(name).unwrap();
        near(if std::ptr::eq(dir, &r.across) { row.vu_b } else { row.vu_l }, vu, 1e-6);
    }
    // 3/40 × 60,000 / √3000 / 2.5 × 0.875.
    near(r.across.ld_in, 28.7554, 1e-5);
    // Average d 16.125: bo 128.5 in, 4,250 × (64 − 32.125²/144) lb.
    let v = r.item("Two-way shear").unwrap();
    near(v.demand, 116.5704, 1e-5);
    near(v.capacity, 164.3168, 1e-5);
}

/// Outside the middle third the soil pushes over 3(B/2 − e) only.
#[test]
fn pressure_follows_statics() {
    let (l, r, q, x) = pressure(1000.0, 100.0, 2.0, 1.0).unwrap();
    // e = 0.1: 500 (1 ± 0.3).
    near(r, 650.0, 1e-12);
    near(l, 350.0, 1e-12);
    assert_eq!((q, x), (r, 2.0));
    let (l, r, _, x) = pressure(1000.0, 500.0, 2.0, 1.0).unwrap();
    // e = 0.5 > 0.333: 3 × 0.5 = 1.5 ft in contact, 2 × 1000 / 1.5.
    near(x, 1.5, 1e-12);
    near(r, 1333.333, 1e-6);
    assert!(l < 0.0);
    // All the pressure past the far edge of contact is the whole load, and
    // its moment about the centre is M.
    let (v, _) = beyond(r, l, 2.0, 2.0, 0.0);
    near(v, 1000.0, 1e-9);
    let (v1, m1) = beyond(r, l, 2.0, 1.0, 0.0);
    let (v2, m2) = beyond(l, r, 2.0, 1.0, 0.0);
    near(v1 + v2, 1000.0, 1e-9);
    near(m1 - m2, 500.0, 1e-9);
    assert!(pressure(1000.0, 1000.0, 2.0, 1.0).is_none());
    assert!(pressure(-1.0, 0.0, 2.0, 1.0).is_none());
}

/// A post that pulls up and pushes sideways: 1,800 lb up, 200 lb across at
/// the top of a 2 ft pedestal.
#[test]
fn uplift_overturning_and_sliding() {
    let mut i = FootingInput { areas: vec![], width_ft: 3.0, length_ft: 3.0, both_ways: false, ..Default::default() };
    i.axial = vec![load(&[("dead", 1000.0), ("wind", -1800.0)], "lb")];
    i.shears = vec![load(&[("wind", 200.0)], "lb")];
    let r = check_footing(&i).unwrap();
    // Footing 1,125; pedestal 133.33; soil (9 − 0.4444) × 1.6667 × 110 = 1,568.5.
    let dead = 1000.0 + 1125.0 + 133.333 + 1568.519;
    let up = r.item("Uplift").unwrap();
    near(up.demand, 0.6 * 1800.0, 1e-9);
    near(up.capacity, 0.6 * dead, 1e-6);
    // M = 0.6 × 200 × (2 + 10/12) = 340, and the uplift at 1.5 ft.
    let o = r.item("Overturning").unwrap();
    near(o.demand, 340.0 + 1080.0 * 1.5, 1e-9);
    near(o.capacity, 0.6 * dead * 1.5, 1e-6);
    // 0.25 N + 100 × (2.5² − 1.6667²)/2 × 3.
    let s = r.item("Sliding").unwrap();
    near(s.demand, 120.0, 1e-9);
    near(s.capacity, 0.25 * (0.6 * dead - 1080.0) + 520.833, 1e-6);
    assert!(ratio(&r, "Bending, top") > 0.0);
    // Pulled out of the ground: uplift fails and nothing is infinite.
    i.axial[0].set_amount("wind", -9000.0, "lb");
    let r = check_footing(&i).unwrap();
    assert!(!r.passes && ratio(&r, "Uplift") > 1.0);
    assert!(r.items.iter().all(|x| x.ratio.is_finite()));
}

/// The most a hold-down may lift, against a wall solved in small slices:
/// the wall turns about its far end.
#[test]
fn a_hold_down_lifts_what_statics_says() {
    let (w, a, b) = (400.0, 3.0, 12.0);
    let t = w * (a + b) * (a + b) / (2.0 * b);
    // Weight moment about the far end over the lever.
    let n = 10_000;
    let dx = (a + b) / n as f64;
    let m: f64 = (0..n).map(|k| w * dx * (a + b - (k as f64 + 0.5) * dx)).sum();
    near(t, m / b, 1e-6);
    // At that load: 3 ft hangs from it, and the rest spans to the end.
    let (bottom, top, v) = lifted(t, w, a, b);
    near(top, w * a * a / 2.0, 1e-9);
    let rest = w * (a + b) - t;
    near(bottom, rest * rest / (2.0 * w), 1e-6);
    near(v, t - w * a, 1e-9);
    // Well inside the wall: T/2 on each side.
    let (bottom, top, v) = lifted(1600.0, w, 10.0, 10.0);
    assert_eq!((bottom, top, v), (0.0, 800.0, 800.0));
}

#[test]
fn a_point_load_on_a_wall_footing() {
    let mut i = f18();
    i.axial = vec![load(&[("dead", 2000.0), ("snow", 4000.0)], "lb")];
    let r = check_footing(&i).unwrap();
    let g = r.grade.clone().unwrap();
    // 2,000 + 0.7 × 4,000 on 1,500 × 1.5 − 1,508.6.
    near(g.down, 4800.0, 1e-9);
    near(g.spare_plf, 2250.0 - 1508.603, 1e-5);
    near(g.spread_ft, 4800.0 / 741.397, 1e-5);
    near(ratio(&r, "Point load on the soil"), 4800.0 / 741.397 / 20.0, 1e-5);
    assert!(g.phi_mn_bottom > g.mu_bottom && g.mu_bottom > 0.0);
    // A hold-down holds on dead load only, both ways.
    i.axial = vec![load(&[("wind", 5000.0)], "lb")];
    let r = check_footing(&i).unwrap();
    let g = r.grade.clone().unwrap();
    near(g.up, 3000.0, 1e-9);
    near(g.weight_plf, 0.6 * (243.75 + 120.0 + 533.333), 1e-5);
    near(g.up_hold, g.weight_plf * 20.0, 1e-9);
}

#[test]
fn a_support_off_centre_loads_one_edge() {
    let centred = check_footing(&s24()).unwrap();
    let r = check_footing(&FootingInput { offset_in: 3.0, ..s24() }).unwrap();
    assert!(ratio(&r, "Bearing") > 1.2 * ratio(&centred, "Bearing"));
    assert!(ratio(&r, "Overturning") > 0.0);
    assert!(check_footing(&FootingInput { offset_in: 9.0, ..s24() }).is_err(), "hangs over the edge");
}

#[test]
fn the_sizing_table_answers_what_it_says() {
    for i in [s24(), f18()] {
        let rows = size_options(&i, 5);
        assert!(rows.iter().filter(|o| o.passes).count() >= 3);
        for o in &rows {
            let r = check_footing(&i.with_pick(&o.pick)).unwrap();
            assert_eq!((r.passes, r.ratio, &r.label), (o.passes, o.ratio, &o.label));
        }
        let best = optimize(&i).unwrap();
        assert!(rows.iter().filter(|o| o.passes).all(|o| o.volume_cf >= best.volume_cf));
    }
    assert_eq!(optimize(&s24()).unwrap().pick.width_ft, 2.5);
}

/// Every kind of footing the own values are tried on.
fn samples() -> Vec<FootingInput> {
    let mut tipped = s24();
    tipped.width_ft = 3.0;
    tipped.length_ft = 3.0;
    tipped.shears = vec![load(&[("wind", 400.0)], "lb")];
    tipped.axial = vec![load(&[("wind", -1500.0)], "lb")];
    let big = FootingInput { width_ft: 6.0, length_ft: 6.0, thickness_in: 16.0, bar: Bar::N5, bars_b: 7.0, bars_l: 7.0, axial: vec![load(&[("dead", 30_000.0), ("live", 20_000.0)], "lb")], support_l_in: 20.0, ..s24() };
    let mut wall = f18();
    wall.axial = vec![load(&[("dead", 1000.0), ("wind", 6000.0)], "lb")];
    vec![s24(), tipped, big, wall]
}

#[test]
fn typing_the_calculators_own_value_changes_nothing() {
    for i in samples() {
        let base = check_footing(&i).unwrap();
        for a in assumed(&i) {
            let mut t = i.clone();
            *t.own.slot(a.name).unwrap() = Some(a.value);
            let r = check_footing(&t).unwrap();
            for (x, y) in r.items.iter().zip(&base.items) {
                assert!((x.ratio - y.ratio).abs() < 1e-9, "{} {}: {} against {}", a.name, x.name, x.ratio, y.ratio);
            }
        }
    }
}

#[test]
fn every_value_reaches_a_check() {
    let mut still = OwnValues::FIELDS.iter().map(|f| f.0).collect::<Vec<_>>();
    for i in samples() {
        let base = check_footing(&i).unwrap();
        for a in assumed(&i) {
            for f in [0.2, 0.6, 2.0, 20.0] {
                let mut t = i.clone();
                *t.own.slot(a.name).unwrap() = Some(a.value * f);
                let Ok(r) = check_footing(&t) else { continue };
                if r.items.iter().zip(&base.items).any(|(x, y)| (x.ratio - y.ratio).abs() > 1e-9) {
                    still.retain(|n| *n != a.name);
                }
            }
        }
    }
    assert!(still.is_empty(), "these move nothing: {still:?}");
}

#[test]
fn a_bad_value_is_refused() {
    let mut i = s24();
    i.own.phi_p = Some(0.0);
    assert!(check_footing(&i).is_err());
    assert!(check_footing(&FootingInput { width_ft: 0.0, ..s24() }).is_err());
    assert!(check_footing(&FootingInput { thickness_in: f64::NAN, ..s24() }).is_err());
}

#[test]
fn a_blank_sds_is_missing_only_with_a_seismic_load() {
    let load = |case: &str| {
        let mut t = ses_calc::loads::TypedLoad::entered("post");
        t.cases = vec![ses_calc::loads::CaseAmount::new("dead", 2000.0, "lb"), ses_calc::loads::CaseAmount::new(case, 300.0, "lb")];
        t
    };
    let with = |case, sds| check_footing(&FootingInput { axial: vec![load(case)], areas: vec![], sds, ..FootingInput::default() }).unwrap();
    assert!(with("snow", None).missing.is_none());
    let blank = with("seismic", None);
    assert!(!blank.passes && blank.ratio <= 1.0 && blank.notes[0].starts_with("SDS is missing"));
    assert!(with("seismic", Some(0.0)).passes && with("seismic", Some(0.5)).passes);
}

#[test]
fn a_footing_nothing_stands_on_does_not_pass() {
    let bare = check_footing(&FootingInput { areas: vec![], ..FootingInput::default() }).unwrap();
    assert!(!bare.passes && bare.ratio <= 1.0, "every ratio is fine: it only carries itself");
    assert!(bare.notes[0].starts_with("The load from above is missing"), "{:?}", bare.notes);
    let mut t = ses_calc::loads::TypedLoad::entered("post");
    t.cases = vec![ses_calc::loads::CaseAmount::new("dead", 500.0, "lb")];
    let r = check_footing(&FootingInput { areas: vec![], axial: vec![t], ..FootingInput::default() }).unwrap();
    assert!(r.passes && r.missing.is_none());
}

/// The wall load over an opening went to its header's ends (ADR 0179): it is
/// not on the soil under the opening as well.
#[test]
fn beside_an_opening_the_soil_carries_no_wall_load() {
    let mut i = f18();
    i.axial = vec![load(&[("dead", 2000.0), ("snow", 4000.0)], "lb")];
    let both = check_footing(&i).unwrap();
    i.open_ft = 12.0;
    let r = check_footing(&i).unwrap();
    let g = r.grade.clone().unwrap();
    let b = g.beside.clone().unwrap();
    // The footing, the stem and the soil on it; not the wall.
    let own = 533.333;
    near(g.spare_plf, both.grade.as_ref().unwrap().spare_plf, 1e-9);
    near(b.open_spare_plf, 2250.0 - own, 1e-3);
    // Statics: the soil holds the load up, and turns it neither way.
    near(g.spare_plf * b.wall_ft + b.open_spare_plf * b.open_ft, 4800.0, 1e-6);
    near(g.spare_plf * b.wall_ft.powi(2), b.open_spare_plf * b.open_ft.powi(2), 1e-6);
    assert!(b.wall_ft + b.open_ft < both.grade.unwrap().spread_ft, "less load on the soil, less of it needed");
    near(ratio(&r, "Point load on the soil"), (b.wall_ft / 10.0).max(b.open_ft / 6.0), 1e-9);
    // Either side cantilevers from the load with the same moment.
    let [(la, qa), (lb, qb)] = g.sides(1000.0);
    near(qa * la + qb * lb, 1000.0, 1e-9);
    near(qa * la * la, qb * lb * lb, 1e-6);
    // With no wall load the two sides are the same, as with wall both ways.
    i.areas = vec![];
    i.lines = vec![];
    let bare = check_footing(&i).unwrap().grade.unwrap();
    let whole = check_footing(&FootingInput { open_ft: 0.0, ..i.clone() }).unwrap().grade.unwrap();
    near(bare.spread_ft, whole.spread_ft, 1e-9);
    near(bare.mu_bottom, whole.mu_bottom, 1e-6);
    // A pull at the jamb is held by what runs past the opening only.
    i.axial = vec![load(&[("wind", 5000.0)], "lb")];
    near(check_footing(&i).unwrap().grade.unwrap().weight_plf, 0.6 * own, 1e-3);
}

#[test]
fn each_point_load_along_a_wall_is_checked_where_it_stands() {
    let mut i = f18();
    let at = |label: &str, dead: f64, near_ft: f64, open_ft: f64| WallPoint { label: label.into(), dead, near_ft, far_ft: 10.0, open_ft, ..Default::default() };
    i.points = vec![at("window", 1500.0, 4.0, 3.0), at("garage door", 6000.0, 8.0, 18.0), at("", 0.0, 0.0, 0.0)];
    let r = check_footing(&i).unwrap();
    assert_eq!((r.points.len(), r.place), (2, Some(1)));
    // The same as that one load typed by itself.
    let one = FootingInput { points: vec![], axial: vec![load(&[("dead", 6000.0)], "lb")], near_ft: 8.0, far_ft: 10.0, open_ft: 18.0, ..i.clone() };
    let alone = check_footing(&one).unwrap();
    assert_eq!((r.ratio, &r.items), (alone.ratio, &alone.items));
    let worked = check_footing(&i.worked(&r)).unwrap();
    assert_eq!(worked.grade, r.grade);
    assert!(r.steps.iter().any(|s| s.title == "Point loads along the wall" && s.subst.contains("window")));
    // One typed as well stands with them, and governs when it is worse.
    i.axial = vec![load(&[("dead", 20_000.0)], "lb")];
    let r = check_footing(&i).unwrap();
    assert_eq!((r.points.len(), r.place), (3, None));
}

/// A pier between two openings, by statics: the soil over s holds the point
/// load and the wall on the pier, and no wall past it.
#[test]
fn a_narrow_pier_spreads_under_both_openings() {
    let mut i = f18();
    i.axial = vec![load(&[("dead", 1000.0), ("snow", 3000.0)], "lb")];
    (i.near_ft, i.far_ft) = (3.0, 3.0);
    let wide = check_footing(&FootingInput { pier_ft: 500.0, ..i.clone() }).unwrap().grade.unwrap();
    let plain = check_footing(&i).unwrap().grade.unwrap();
    near(wide.spread_ft, plain.spread_ft, 1e-9);
    near(wide.mu_bottom, plain.mu_bottom, 1e-6);
    i.pier_ft = 2.0;
    let g = check_footing(&i).unwrap().grade.unwrap();
    let k = g.pier.unwrap();
    near(g.spare_plf * g.spread_ft, g.down + k.wall_plf * 2.0, 1e-6);
    assert!(g.spread_ft < plain.spread_ft);
    // The wall at its own place, not the worst foot, when it is given.
    let light = check_footing(&FootingInput { wall_here: Some([0.0; 6]), ..i.clone() }).unwrap();
    near(light.grade.as_ref().unwrap().spread_ft, 3100.0 / g.spare_plf, 1e-9);
    assert_eq!(light.item("Bearing"), check_footing(&i).unwrap().item("Bearing"));
}
