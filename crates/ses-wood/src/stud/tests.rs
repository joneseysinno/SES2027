use ses_calc::loads::{CaseAmount, TypedLoad};

use super::own::assumed;
use super::*;

fn line(d: f64, l: f64, s: f64, lr: f64) -> TypedLoad {
    let mut t = TypedLoad::entered("Wall above");
    t.cases = [("dead", d), ("live", l), ("snow", s), ("roof_live", lr)].map(|(id, v)| CaseAmount::new(id, v, "plf")).to_vec();
    t
}

/// D 300, S 450 plf on a 9 ft wall with no weight of its own.
fn plain() -> StudInput {
    StudInput { areas: vec![], lines: vec![line(300.0, 0.0, 450.0, 0.0)], wall_psf: 0.0, ..Default::default() }
}

fn axial_only() -> StudInput {
    StudInput { wind_psf: 0.0, ..plain() }
}

fn item<'a>(r: &'a StudCheck, name: &str) -> &'a StudItem {
    r.items.iter().find(|i| i.name == name).unwrap()
}

#[test]
fn stability_matches_the_code_library_goldens() {
    // NDS eq. 3.7-1 goldens: FcE = 1001.5 for le 120, d 5.5; CP = 0.5405.
    let c = check_stud(&StudInput { height_ft: 10.0, ..axial_only() }).unwrap();
    assert!((c.stance.fce - 1001.5).abs() < 0.1, "{}", c.stance.fce);
    assert!((column_stability(1001.5, 1500.0, 0.8) - 0.5405).abs() < 0.002);
}

#[test]
fn snow_takes_its_two_month_duration_and_its_edition() {
    // ASCE 7-22 (strength-level snow): D + 0.7S = 300 + 315 = 615 plf.
    let now = check_stud(&axial_only()).unwrap();
    let s22 = now.combos.iter().find(|c| c.name == "D + 0.7S").unwrap();
    assert!((s22.p_lb - 615.0 * 16.0 / 12.0).abs() < 1e-9);
    assert_eq!(s22.cd, 1.15);
    // ASCE 7-16 wrote D + S: 750 plf × 16/12 = 1,000 lb on one 2x6.
    let c = check_stud(&StudInput { asce7: "asce-7-16".into(), ..axial_only() }).unwrap();
    let snow = c.combos.iter().find(|c| c.name == "D + S").unwrap();
    assert!((snow.p_lb - 1000.0).abs() < 1e-9);
    // Fc* = 1350 × 1.15 × CF 1.1.
    let fc_star = 1350.0 * 1.15 * 1.1;
    assert!((snow.fc_adj - fc_star * column_stability(c.stance.fce, fc_star, 0.8)).abs() < 1e-9);
    assert!(c.passes);
}

#[test]
fn wind_adds_bending_by_eq_3_9_3() {
    let c = check_stud(&plain()).unwrap();
    let w = c.combos.iter().find(|c| c.name == "D + 0.6W").unwrap();
    assert_eq!(w.cd, 1.6);
    // 0.6 × 25 psf × 16/12 = 20 plf; M = 20 × 81 / 8 × 12 = 2,430 in·lb.
    assert!((w.m_in_lb - 2430.0).abs() < 1e-9);
    // Fb′ = 900 × 1.6 × CF 1.3 × Cr 1.15.
    assert!((w.fb_adj - 900.0 * 1.6 * 1.3 * 1.15).abs() < 1e-9);
    // V = 20 × 9 / 2 = 90 lb; fv = 1.5 × 90 / 8.25.
    assert!((w.fv - 1.5 * 90.0 / 8.25).abs() < 1e-9);
    let fce = 0.822 * 580_000.0 / (108.0_f64 / 5.5).powi(2);
    let want = (w.fc / w.fc_adj).powi(2) + w.fb / (w.fb_adj * (1.0 - w.fc / fce));
    assert!((w.ratio - want).abs() < 1e-12);
    // 0.42 × 33.33 plf on 9 ft of 2x6.
    let d = 5.0 * (0.42 * 25.0 * 16.0 / 12.0 / 12.0) * 108f64.powi(4) / (384.0 * 1.6e6 * 20.796875);
    assert!((item(&c, "Wind deflection").demand - d).abs() < 1e-9);
}

#[test]
fn the_walls_own_weight_and_earthquake_are_in() {
    let i = StudInput { wall_psf: 50.0, sds: Some(0.667), wind_psf: 0.0, ..plain() };
    let c = check_stud(&i).unwrap();
    // 50 psf × 9 ft × 1.333 ft = 600 lb with the 400 lb from above.
    assert!((c.loads.axial[0] - 1000.0).abs() < 1e-9);
    // 0.4 × 0.667 × 50 psf.
    assert!((c.seismic_psf - 13.34).abs() < 1e-9);
    // Row 8: (1 + 0.7 × 0.2 SDS) D + 0.7E.
    let e = c.combos.iter().find(|c| c.name == "D + 0.7E").unwrap();
    assert!((e.p_lb - 1000.0 * (1.0 + 0.14 * 0.667)).abs() < 1e-6, "{}", e.p_lb);
    assert!((e.w_plf - 0.7 * 13.34 * 16.0 / 12.0).abs() < 1e-9);
    // A small SDS still takes a tenth of the weight.
    assert!((seismic_psf(&StudInput { sds: Some(0.1), ..i }) - 5.0).abs() < 1e-9);
}

#[test]
fn the_tallest_passing_height_is_where_it_stops_passing() {
    let i = plain();
    let c = check_stud(&i).unwrap();
    assert!(c.passes && c.max_height_ft > i.height_ft, "{c:?}");
    assert!(check_stud(&StudInput { height_ft: c.max_height_ft, ..i.clone() }).unwrap().passes);
    assert!(!check_stud(&StudInput { height_ft: c.max_height_ft + 0.25, ..i }).unwrap().passes);
}

#[test]
fn without_sheathing_the_weak_axis_governs() {
    let open = check_stud(&StudInput { sheathed: false, ..plain() }).unwrap();
    assert!((open.stance.slender() - 108.0 / 1.5).abs() < 1e-9);
    // 72 > 50: NDS 3.7.1.4 refuses it.
    assert!(!open.passes);
    assert!(check_stud(&plain()).unwrap().passes);
    // Blocked at third points it stands, with CL under 1 and no Cr.
    let blocked = check_stud(&StudInput { sheathed: false, weak_unbraced_ft: 3.0, ..plain() }).unwrap();
    assert!((blocked.stance.slender() - 24.0).abs() < 1e-9);
    assert_eq!(blocked.factors.cr, 1.0);
    let w = blocked.combos.iter().find(|c| c.name == "D + 0.6W").unwrap();
    // ℓu/d = 6.55: ℓe = 2.06 × 36; RB = √(74.16 × 5.5 / 2.25) = 13.46.
    assert!((blocked.stance.rb - 13.464).abs() < 0.001 && w.cl < 1.0 && w.cl > 0.9, "{} {}", blocked.stance.rb, w.cl);
}

/// The wall is shared out once: header, kings and studs carry all of it.
#[test]
fn an_opening_hands_the_whole_wall_on() {
    let o = Opening { width_ft: 6.0, head_ft: 7.0, kings: 2.0, trimmers: 1.0, ..Default::default() };
    let i = StudInput { wall_psf: 10.0, openings: vec![o], ..plain() };
    let r = check_stud(&i).unwrap();
    let c = &r.openings[0];
    // Header 6 ft + 2 trimmers of 1.5 in; kings 2 × 1.5 in + half of 16 in.
    assert!((c.header_ft - 6.25).abs() < 1e-9);
    assert!((c.king_top_ft - (3.0 + 8.0) / 12.0).abs() < 1e-9);
    assert!((c.king_wind_ft - (3.125 + c.king_top_ft)).abs() < 1e-9);
    // Header end: (300 + 10 × 2 ft) × 3.125 ft, and 450 × 3.125 ft of snow.
    assert!((c.reaction[0] - 1000.0).abs() < 1e-9 && (c.reaction[2] - 1406.25).abs() < 1e-9);
    // Kings: half of the pack's wind each.
    assert!((c.king_loads.wind_plf - 25.0 * c.king_wind_ft / 2.0).abs() < 1e-9);
    assert_eq!(c.king_cr, 1.0);
    // Trimmer: D + 0.7S on one stud.
    assert!((c.trimmer.p_lb - (1000.0 + 0.7 * 1406.25)).abs() < 1e-9);
}

#[test]
fn auto_takes_the_fewest_studs_that_pass() {
    let wide = |kings, trimmers| StudInput {
        height_ft: 13.0,
        openings: vec![Opening { label: "Garage door".into(), width_ft: 18.0, head_ft: 9.0, kings, trimmers, ..Default::default() }],
        ..Default::default()
    };
    let auto = check_stud(&wide(0.0, 0.0)).unwrap();
    let o = &auto.openings[0];
    assert!(o.kings_auto && o.king_ratio <= 1.0 && o.trimmer_ratio <= 1.0, "{o:?}");
    assert!(o.kings > 1 && o.trimmers > 1);
    let short = check_stud(&wide(o.kings as f64 - 1.0, o.trimmers as f64 - 1.0)).unwrap();
    assert!(short.openings[0].king_ratio > 1.0 && short.openings[0].trimmer_ratio > 1.0);
    assert!(!short.passes);
    assert!(check_stud(&StudInput { height_ft: 8.0, ..wide(0.0, 0.0) }).is_err(), "a header above the wall");
}

/// The uniform load the kings take gives the moment that the real path
/// does: the band above the header spans to the plate and the header.
#[test]
fn a_uniform_king_load_matches_the_headers_side_reaction() {
    let (h, a, w) = (13.0_f64, 9.0_f64, 300.0_f64);
    // Real: w over the lower a, and w (h − a)/2 at the header.
    let p = w * (h - a) / 2.0;
    let bottom = (w * a * (h - a / 2.0) + p * (h - a)) / h;
    let uniform = w * h / 2.0;
    assert!((bottom - uniform).abs() < 1e-9);
}

/// Typing the calculator's own value changes nothing, for every box.
#[test]
fn the_calculators_own_value_typed_in_changes_nothing() {
    let wet = StudInput { wet: true, incised: true, plate: Plate::Spf, temperature: Temperature::To125, ..Default::default() };
    for base in [StudInput::default(), wet, StudInput { sheathed: false, weak_unbraced_ft: 3.0, ..Default::default() }] {
        let was = check_stud(&base).unwrap();
        for a in assumed(&base).iter().filter(|a| !matches!(a.name, "cp" | "cl")) {
            let mut i = base.clone();
            *i.own.slot(a.name).expect("a field") = Some(a.value);
            i.claim(a.name);
            for (x, y) in check_stud(&i).unwrap().items.iter().zip(&was.items) {
                assert!((x.ratio - y.ratio).abs() < 1e-9, "{}: {} {} against {}", a.name, x.name, x.ratio, y.ratio);
            }
        }
    }
}

#[test]
fn a_value_stays_with_the_stud_it_was_typed_for() {
    let mut i = plain();
    i.own.fc = Some(9000.0);
    i.claim("fc");
    assert_eq!(check_stud(&i).unwrap().factors.fc, 9000.0);
    let other = check_stud(&StudInput { species: Species::HemFir, ..i }).unwrap();
    assert!(other.factors.fc < 9000.0 && other.notes.iter().any(|n| n.contains("is not used")));
}

#[test]
fn the_sizing_table_offers_the_least_wood_first() {
    let best = optimize(&plain()).unwrap();
    assert!(best.passes && best.pick.nominal == Nominal::N2x6);
    assert_eq!(best.pick.spacing_in, 24.0);
    assert_eq!(size_options(&plain()).len(), 12);
}

#[test]
fn a_blank_sds_is_missing_and_a_typed_zero_is_not() {
    let with = |sds, wall_psf| check_stud(&StudInput { sds, wall_psf, ..plain() }).unwrap();
    let blank = with(None, 12.0);
    assert!(blank.ratio <= 1.0 && !blank.passes);
    assert!(blank.notes[0].starts_with("SDS is missing") && ses_calc::own::says_missing(&blank.notes[0]));
    for ok in [with(Some(0.0), 12.0), with(Some(0.5), 12.0), with(None, 0.0)] {
        assert!(ok.passes && ok.missing.is_none(), "{:?}", ok.missing);
    }
}
