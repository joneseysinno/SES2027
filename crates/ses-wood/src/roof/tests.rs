use super::*;

fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} is not {b}");
}

#[test]
fn a_truss_reaction_is_half_the_roof_and_its_overhang() {
    // By hand: 15/cos(26.57°) = 16.77 psf on plan. Half of 26 ft at 2 ft
    // spacing is 26 ft²: D = 436 lb, S = 780 lb, Lr = 520 lb. Attic 10 psf on
    // 24 ft: 240 lb.
    let r = check(&RoofInput::default()).unwrap();
    let set = |c: &str| r.sets.iter().find(|s| s.case == c).unwrap();
    close(set("D").low, 15.0 / (12.0 / 180f64.sqrt()) * 26.0, 1e-6);
    close(set("S").low, 780.0, 1e-9);
    close(set("Lr").high, 520.0, 1e-9);
    close(set("L").low, 240.0, 1e-9);
    // 0.6D + 0.6W: 0.6 × 436.0 − 0.6 × 30 × 26 = −206.4 lb.
    close(r.uplift[0], 0.6 * 780.0 - 0.6 * set("D").low, 1e-6);
    assert_eq!(r.tie.model, "H3");
}

#[test]
fn the_lee_side_takes_more_of_unbalanced_snow() {
    let i = RoofInput { overhang_ft: 0.0, overhang_right_ft: 0.0, surcharge_psf: Some(20.0), surcharge_ft: Some(6.0), ..RoofInput::default() };
    let r = check(&i).unwrap();
    let s = r.sets.iter().find(|s| s.name == "unbalanced, right side lee").unwrap();
    // Per foot of width: 9 psf on 0-12, 30 on 12-24, 20 on 12-18.
    let high = (9.0 * 12.0 * 6.0 + 30.0 * 12.0 * 18.0 + 20.0 * 6.0 * 15.0) / 24.0;
    close(s.high, 2.0 * high, 1e-9);
    close(s.low, 2.0 * (108.0 + 360.0 + 120.0 - high), 1e-9);
    let steep = check(&RoofInput { slope_in12: 10.0, ..i }).unwrap();
    assert!(!steep.sets.iter().any(|s| s.name.starts_with("unbalanced")));
}

#[test]
fn a_drift_is_a_triangle_at_the_step() {
    let i = RoofInput { overhang_ft: 0.0, overhang_right_ft: 0.0, step_at: StepAt::High, drift_psf: 60.0, drift_ft: 12.0, ..RoofInput::default() };
    let r = check(&i).unwrap();
    let s = r.sets.iter().find(|s| s.name.starts_with("drift")).unwrap();
    // Triangle: 60 × 12 / 2 = 360 lb/ft, 4 ft from the right end.
    close(s.high, 720.0 + 2.0 * 360.0 * 20.0 / 24.0, 1e-9);
    // A drift wider than the roof is cut off at the far end, not squeezed.
    let r = check(&RoofInput { drift_ft: 48.0, ..i }).unwrap();
    let t = r.sets.iter().find(|s| s.name.starts_with("drift")).unwrap().strips.last().unwrap().clone();
    close(t.w0, 60.0, 1e-9);
    close(t.w1, 120.0, 1e-9);
}

#[test]
fn a_girder_holds_half_of_what_it_carries() {
    let i = RoofInput { kind: RoofKind::Girder, span_ft: 12.0, carried_ft: 30.0, overhang_ft: 0.0, plies: 2.0, unbalanced: false, ..RoofInput::default() };
    let r = check(&i).unwrap();
    // 30 psf × (15 + 1) ft × 6 ft.
    close(r.sets.iter().find(|s| s.case == "S").unwrap().low, 30.0 * 16.0 * 6.0, 1e-9);
    assert_eq!(r.trib_ft, 16.0);
    assert!(r.tie.model.starts_with("LGT2"));
}

#[test]
fn a_flat_rafter_matches_the_simple_span_formulas() {
    let i = RoofInput {
        kind: RoofKind::Rafter,
        kept: true,
        span_ft: 14.0,
        overhang_ft: 0.0,
        slope_in12: 0.0,
        spacing_in: 16.0,
        cut_in: 0.0,
        ..RoofInput::default()
    };
    let r = check(&i).unwrap();
    let k = r.rafter.unwrap();
    // D + 0.7S = 15 + 21 = 36 psf → 48 plf; M = 48 × 14² / 8 = 1,176 lb-ft.
    close(k.m, 1176.0, 0.05);
    close(k.v_low, 336.0, 1e-3);
    // Δ = 5wL⁴/384EI with w = 48/12, L = 168 in, E = 1.6e6, I = 98.93.
    close(k.total_in, 5.0 * 4.0 * 168f64.powi(4) / (384.0 * 1.6e6 * k.i), 1e-4);
}

#[test]
fn a_sloped_rafter_bends_by_wind_on_its_true_length() {
    let i = RoofInput { kind: RoofKind::Rafter, kept: true, span_ft: 12.0, overhang_ft: 0.0, slope_in12: 9.0, dead_psf: 0.0, wind_up_psf: 40.0, ..RoofInput::default() };
    let r = check(&i).unwrap();
    let k = r.rafter.as_ref().unwrap();
    // cos = 0.8: length 15 ft, 0.6 × 40 × 2 = 48 plf square to it.
    close(k.m_up, 48.0 * 225.0 / 8.0, 0.05);
    // The vertical part at each end is the pressure on the plan.
    close(r.uplift[0], 48.0 * 6.0, 1e-6);
}

#[test]
fn the_tail_bends_over_the_wall() {
    let i = RoofInput { kind: RoofKind::Rafter, kept: true, overhang_ft: 2.0, slope_in12: 4.0, span_ft: 12.0, unbalanced: false, ice_psf: 60.0, ..RoofInput::default() };
    let r = check(&i).unwrap();
    let k = r.rafter.as_ref().unwrap();
    let d = 15.0 / r.cos;
    close(k.m_tail, (d + 0.7 * 60.0) * 2.0 * 2.0, 1e-6);
}

#[test]
fn it_sizes_the_rafter_the_ridge_and_the_ledger() {
    let i = resolved(&RoofInput { kind: RoofKind::Rafter, span_ft: 12.0, slope_in12: 4.0, ridge_span_ft: 14.0, surcharge_psf: Some(0.0), ..RoofInput::default() });
    let r = check(&i).unwrap();
    assert!(r.passes, "{:?}", r.items);
    let ridge = r.ridge.unwrap();
    // Both sides' top reactions: 30 psf × 2 × (half of 12 ft, less the tail).
    close(ridge.w[2], 2.0 * 30.0 * (13.0 * 5.5) / 12.0, 1e-6);
    close(ridge.m, ridge.w_total * ridge.span_ft.powi(2) / 8.0, 0.5);

    let j = resolved(&RoofInput { kind: RoofKind::Jack, span_ft: 7.0, slope_in12: 4.0, ..RoofInput::default() });
    let r = check(&j).unwrap();
    assert!(r.passes, "{} {:?}", j.nominal.label(), r.items);
    let l = r.ledger.unwrap();
    assert!(l.d >= l.need && l.per_stud >= 2.0);
}

#[test]
fn a_typed_tie_is_checked_as_typed() {
    let i = RoofInput { wind_up_psf: 60.0, tie: "H3".into(), lateral_along_lb: 100.0, ..RoofInput::default() };
    let r = check(&i).unwrap();
    let u = r.item("Uplift tie").unwrap();
    close(u.ratio, r.uplift[0] / 400.0 + 100.0 / 210.0, 1e-9);
    assert!(check(&RoofInput { tie: "H1".into(), ..i }).is_err());
}

#[test]
fn a_member_beside_a_step_takes_the_mean_drift_over_its_strip() {
    let i = RoofInput { overhang_ft: 0.0, overhang_right_ft: 0.0, step_at: StepAt::Beside, beside_ft: 2.0, drift_psf: 60.0, drift_ft: 12.0, sliding_psf: 20.0, sliding_ft: 15.0, ..RoofInput::default() };
    // 1 to 3 ft from the wall: 60 × (1 − 2/12) = 50 psf over the whole span.
    close(beside(&i).0, 50.0, 1e-9);
    close(beside(&i).1, 20.0, 1e-9);
    let r = check(&i).unwrap();
    let s = r.sets.iter().find(|s| s.name.starts_with("drift")).unwrap();
    close(s.low, (30.0 + 50.0) * 2.0 * 12.0, 1e-9);
    close(s.high, s.low, 1e-9);
    // Half of the strip past the end of the drift: 60 / 24 over half of it.
    close(beside(&RoofInput { beside_ft: 12.0, ..i.clone() }).0, 60.0 * 0.5 / 12.0 * 0.5, 1e-9);
    close(beside(&RoofInput { beside_ft: 20.0, ..i }).0, 0.0, 1e-9);
}

#[test]
fn a_roof_corner_sizes_the_tie_and_is_not_passed_on() {
    let i = RoofInput { span_ft: 37.6, wind_up_psf: -29.4, wind_up_overhang_psf: Some(74.5), ..RoofInput::default() };
    let field = check(&i).unwrap();
    assert_eq!(field.tie.model, "H3");
    let r = check(&RoofInput { wind_corner_psf: Some(-33.6), wind_corner_overhang_psf: Some(85.1), ..i }).unwrap();
    // 0.6 × 2 × (33.6 × 18.8 + 85.1) − 0.6 × 2 × 15 / cosθ × 19.8.
    let dead = 15.0 * 180f64.sqrt() / 12.0;
    close(r.uplift[0], 1.2 * (33.6 * 18.8 + 85.1) - 1.2 * dead * 19.8, 1e-9);
    assert!(r.tie.up > 400.0 && r.ratio <= 1.0);
    assert_eq!(r.links, field.links);
}

#[test]
fn a_gable_without_its_leeward_surcharge_does_not_pass() {
    let gable = RoofInput { span_ft: 24.0, slope_in12: 6.0, ..RoofInput::default() };
    let missing = |i: RoofInput| i.missing().unwrap_or_default();
    assert!(missing(gable.clone()).starts_with("The leeward snow surcharge is missing"));
    assert!(!check(&gable).unwrap().passes);
    assert!(missing(RoofInput { surcharge_psf: Some(20.0), ..gable.clone() }).starts_with("The width of"));
    for ok in [
        RoofInput { surcharge_psf: Some(20.0), surcharge_ft: Some(6.0), ..gable.clone() },
        RoofInput { surcharge_psf: Some(0.0), ..gable.clone() },
        // The narrow roof case, no snow, and too steep for the case.
        RoofInput { lee_psf: Some(40.0), ..gable.clone() },
        RoofInput { snow_psf: 0.0, ..gable.clone() },
        RoofInput { slope_in12: 10.0, ..gable },
    ] {
        assert_eq!(ok.missing(), None);
    }
}
