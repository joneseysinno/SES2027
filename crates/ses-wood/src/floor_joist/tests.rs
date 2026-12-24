use super::*;

fn sawn(nominal: Nominal, spacing: f64, dead: f64) -> FloorJoistInput {
    let mut i = FloorJoistInput { dead_psf: dead, ..Default::default() };
    i.beam.nominal = nominal;
    i.beam.spacing_in = Some(spacing);
    i
}

fn tji(key: &str) -> FloorJoistInput {
    FloorJoistInput { kind: JoistKind::IJoist, ijoist: key.into(), ..Default::default() }
}

/// 2021 IRC Table R502.3.1(2) (40 psf live, L/360), DF-L No.2, 10 and 20 psf
/// dead, as printed in the 2021 Seattle Residential Code. The table takes the
/// clear span as the design span and only checks bending and live
/// deflection, so the comparison solves those two.
#[test]
fn spans_match_the_irc_table() {
    let ft = |f: f64, i: f64| f + i / 12.0;
    let table = [
        (12.0, 10.0, [ft(10., 9.), ft(14., 2.), ft(18., 0.), ft(20., 11.)]),
        (12.0, 20.0, [ft(10., 8.), ft(13., 6.), ft(16., 5.), ft(19., 1.)]),
        (16.0, 10.0, [ft(9., 9.), ft(12., 9.), ft(15., 7.), ft(18., 1.)]),
        (16.0, 20.0, [ft(9., 3.), ft(11., 8.), ft(14., 3.), ft(16., 6.)]),
        (19.2, 10.0, [ft(9., 2.), ft(11., 8.), ft(14., 3.), ft(16., 6.)]),
        (19.2, 20.0, [ft(8., 5.), ft(10., 8.), ft(13., 0.), ft(15., 1.)]),
        (24.0, 10.0, [ft(8., 3.), ft(10., 5.), ft(12., 9.), ft(14., 9.)]),
        (24.0, 20.0, [ft(7., 6.), ft(9., 6.), ft(11., 8.), ft(13., 6.)]),
    ];
    for (s, dead, spans) in table {
        for (nominal, want) in [Nominal::N2x6, Nominal::N2x8, Nominal::N2x10, Nominal::N2x12].into_iter().zip(spans) {
            let r = check_core(&sawn(nominal, s, dead)).unwrap();
            let l = r.beam.geometry.span_ft;
            let of = |name: &str, p: f64| l * r.items.iter().find(|x| x.name == name).unwrap().ratio.powf(-1.0 / p);
            let got = of("Bending", 2.0).min(of("Live deflection", 3.0));
            assert!((got - want).abs() <= 1.01 / 12.0, "{nominal:?} at {s} in, D {dead}: {got:.3} ft against {want:.3} ft");
        }
    }
}

#[test]
fn a_joist_takes_the_repetitive_factor_and_a_wide_spacing_does_not() {
    assert_eq!(check_core(&sawn(Nominal::N2x10, 16.0, 12.0)).unwrap().beam.factors.cr, 1.15);
    assert_eq!(check_core(&sawn(Nominal::N2x10, 32.0, 12.0)).unwrap().beam.factors.cr, 1.0);
}

/// By hand: 2x10 DF-L No.2 at 16 in, 13 ft clear on 3.5 in plates.
/// L = 13 + 3.5/12 = 13.292 ft; w = 52 × 16/12 = 69.33 plf.
#[test]
fn the_default_joist_by_hand() {
    let r = check_floor_joist(&FloorJoistInput::default()).unwrap();
    let l: f64 = 13.0 + 3.5 / 12.0;
    let w = 52.0 * 16.0 / 12.0;
    let get = |n: &str| r.items.iter().find(|x| x.name == n).unwrap();
    let s = 1.5 * 9.25 * 9.25 / 6.0;
    let inertia = 1.5 * 9.25f64.powi(3) / 12.0;
    assert!((get("Bending").ratio - (w * l * l / 8.0 * 12.0 / s) / (900.0 * 1.1 * 1.15)).abs() < 1e-6);
    let v = w * (13.0 / 2.0 - 9.25 / 12.0);
    assert!((get("Shear").ratio - 1.5 * v / (1.5 * 9.25) / 180.0).abs() < 1e-3, "{:?}", get("Shear"));
    let d = 5.0 * (40.0 * 16.0 / 144.0) * (l * 12.0).powi(4) / (384.0 * 1.6e6 * inertia);
    assert!((get("Live deflection").demand - d).abs() < 1e-3);
    assert!((get(LEAST_BEARING).ratio - 1.5 / 3.5).abs() < 1e-9);
    // Each plate carries half the floor: 52 psf × 13.58 ft of joist / 2.
    let a = &r.line_loads[0];
    assert!((a.live_plf - 40.0 * r.beam.geometry.beam_length_ft / 2.0).abs() < 1e-6 || (a.live_plf - 40.0 * l / 2.0).abs() < 1e-6, "{a:?}");
}

#[test]
fn the_longest_span_is_where_the_joist_stops_passing() {
    for i in [sawn(Nominal::N2x10, 16.0, 12.0), tji("tji210-1178"), FloorJoistInput { kind: JoistKind::Scl, ..Default::default() }] {
        let (l, _) = longest_span(&i).unwrap();
        for (d, ok) in [(-0.02, true), (0.02, false)] {
            let mut t = i.clone();
            t.beam.supports[1].x_ft = l + d;
            assert_eq!(check_core(&t).unwrap().passes, ok, "{} at {}", t.ijoist, l + d);
        }
    }
}

/// The maker's own deflection formula against the engine's.
#[test]
fn an_i_joist_deflects_as_the_maker_says() {
    let i = tji("tji210-1178");
    let r = check_floor_joist(&i).unwrap();
    let l = r.beam.geometry.span_ft;
    let w = 40.0 * 16.0 / 12.0;
    let want = 22.5 * w * l.powi(4) / 315e6 + 12.0 * w * l * l / (4.5 * 11.875 * 1e5);
    assert!((r.beam.deflection.live_in - want).abs() / want < 2e-3, "{} against {want}", r.beam.deflection.live_in);
    let c = r.ijoist.unwrap().combos.into_iter().find(|c| c.name == "D + L").unwrap();
    assert!((c.m - 52.0 * 16.0 / 12.0 * l * l / 8.0).abs() < 1.0);
    assert_eq!((c.m_allow, c.v_allow, c.r_allow), (3795.0, 1655.0, 1460.0));
}

#[test]
fn an_i_joist_is_refused_what_the_maker_does_not_cover() {
    let mut wet = tji("tji210-1178");
    wet.beam.wet = true;
    assert!(check_floor_joist(&wet).unwrap_err().contains("dry service"));
    let mut wall = tji("tji210-1178");
    wall.beam.loads.push(TypedLoad::entered("Wall"));
    assert!(check_floor_joist(&wall).is_err());
    let mut short = tji("tji210-1178");
    short.beam.supports[0].length_in = 1.5;
    assert!(!check_floor_joist(&short).unwrap().passes);
}

#[test]
fn a_wall_across_the_joists_and_a_second_span_are_checked() {
    let mut i = FloorJoistInput::default();
    let base = check_floor_joist(&i).unwrap();
    let mut wall = TypedLoad::entered("Wall");
    wall.x_ft = Some(6.5);
    wall.cases = vec![CaseAmount::new("dead", 85.0, "lb")];
    i.beam.loads.push(wall);
    let r = check_floor_joist(&i).unwrap();
    assert!(r.ratio > base.ratio && r.spans.is_empty() && r.frequency_hz.is_none());
    let mut two = FloorJoistInput::default();
    two.beam.supports.push(Support { x_ft: 26.0, on: BearsOn::Plate, length_in: 3.5, ..Support::default() });
    let r = check_floor_joist(&two).unwrap();
    assert_eq!(r.line_loads.len(), 3);
    assert!(r.line_loads[1].live_plf > 2.0 * r.line_loads[0].live_plf);
}

#[test]
fn the_sizing_table_gives_each_family_lightest_first() {
    let rows = joist_options(&FloorJoistInput::default(), &JoistTry::defaults());
    let s = suggested(&rows).unwrap();
    assert_eq!(s.input.beam.nominal, Nominal::N2x10);
    assert!(rows.iter().any(|r| r.label.contains("TJI")) && rows.iter().any(|r| r.label.contains("LSL")));
    for r in rows.iter().filter(|r| r.passes) {
        assert!(r.longest_ft.unwrap() >= 13.0 - 1e-6, "{}", r.label);
    }
    let mut low = FloorJoistInput::default();
    low.beam.max_depth_in = 9.5;
    assert!(joist_options(&low, &JoistTry::defaults()).iter().all(|r| r.input.kind != JoistKind::Sawn || r.input.beam.nominal != Nominal::N2x12));
}
