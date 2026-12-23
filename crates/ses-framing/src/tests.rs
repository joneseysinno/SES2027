use crate::*;

fn floor(len: f64, wid: f64) -> Outline {
    Outline { x: 0.0, y: 0.0, length: len, width: wid }
}

#[test]
fn a_plain_floor_frames_its_joists_at_the_spacing() {
    let f = frame(&FloorSystem::new("floor-2x10-16"), floor(14.0, 20.0));
    // 20 ft across at 16 in: joists at 1.33 .. 18.67 ft, rims at the edges.
    assert_eq!(f.count(MemberKind::Joist), 14);
    assert_eq!(f.count(MemberKind::Rim), 4);
    assert_eq!(f.checks.len(), 1);
    let c = f.checks[0].result.as_ref().unwrap();
    assert!(c.passes, "{:?}", c.items);
    assert!((f.dead_psf - 12.4).abs() < 1e-9);
    assert!((f.depth_in - (9.25 + 0.75)).abs() < 1e-9);
    // Every joist bears at both ends.
    let bearing = f.details.iter().find(|d| d.connection == Connection::JoistBearing).unwrap();
    assert_eq!(bearing.places, 28);
    // 1 1/2 in on a DF plate: 625 × 1.5 × 1.5 = 1,406 lb.
    assert!((bearing.capacity_lb.unwrap() - 1406.25).abs() < 1e-6);
    assert!(bearing.ratio.unwrap() < 1.0);
}

#[test]
fn changing_the_spacing_reframes_and_rechecks() {
    let mut spec = FloorSystem::new("floor-2x10-16");
    let a = frame(&spec, floor(16.0, 20.0));
    spec.spacing_in = Some(24.0);
    let b = frame(&spec, floor(16.0, 20.0));
    assert!(b.count(MemberKind::Joist) < a.count(MemberKind::Joist));
    assert!(b.checks[0].ratio().unwrap() > a.checks[0].ratio().unwrap());
    // 2x10 at 24 in over 16 ft fails, and says so.
    assert!(b.findings.iter().any(|f| f.level == Level::Problem && f.text.contains("fails")), "{:?}", b.findings);
}

#[test]
fn an_opening_gets_trimmers_headers_and_tails() {
    let mut spec = FloorSystem::new("floor-2x10-16");
    spec.openings.push(Opening { name: "Stair".into(), x0: 4.0, y0: 6.0, x1: 14.0, y1: 9.5 });
    let f = frame(&spec, floor(14.0, 20.0));
    // The opening runs to the east wall: one header, at x = 4.
    assert_eq!(f.count(MemberKind::Header), 1);
    assert_eq!(f.count(MemberKind::Trimmer), 2);
    assert!(f.count(MemberKind::Tail) >= 2);
    let h = f.members.iter().find(|m| m.kind == MemberKind::Header).unwrap();
    assert_eq!((h.a[0], h.a[1], h.b[1]), (4.0, 6.0, 9.5));
    assert!(f.details.iter().any(|d| d.connection == Connection::HeaderToTrimmer && d.places == 2));
    // Tails hang off the header on hangers: on the load path, no capacity yet.
    assert!(f.findings.iter().any(|x| x.level == Level::Warn && x.text.contains("Joist to flush beam")), "{:?}", f.findings);
    // No joist runs through the hole.
    assert!(!f.members.iter().any(|m| matches!(m.kind, MemberKind::Joist | MemberKind::Tail) && m.a[1] > 6.0 && m.a[1] < 9.5 && m.a[0] < 13.9 && m.b[0] > 4.1));
}

#[test]
fn a_wall_above_doubles_the_joist_under_it() {
    let mut spec = FloorSystem::new("floor-2x10-16");
    spec.walls_above.push(WallAbove { name: "Hall".into(), a: [0.0, 8.05], b: [14.0, 8.05] });
    spec.walls_above.push(WallAbove { name: "Closet".into(), a: [5.0, 0.0], b: [5.0, 6.0] });
    let f = frame(&spec, floor(14.0, 20.0));
    let d: Vec<_> = f.members.iter().filter(|m| m.kind == MemberKind::Doubled).collect();
    assert_eq!(d.len(), 1);
    // The joist at 8.0 ft (6 × 16 in) is within 3 in of the wall: doubled in place.
    assert!((d[0].a[1] - 8.0).abs() < 1e-9);
    assert_eq!(d[0].plies, 2);
    assert_eq!(f.count(MemberKind::Joist), 13);
    assert!(f.findings.iter().any(|x| x.text.contains("Closet") && x.text.contains("crosses")));
}

#[test]
fn details_swap_without_touching_the_template() {
    let mut spec = FloorSystem::new("floor-tji-1178-16");
    let a = frame(&spec, floor(14.0, 20.0));
    let b0 = a.details.iter().find(|d| d.connection == Connection::JoistBearing).unwrap().clone();
    spec.swap_detail("joist_bearing", "bearing-ijoist-3.5");
    let b = frame(&spec, floor(14.0, 20.0));
    let b1 = b.details.iter().find(|d| d.connection == Connection::JoistBearing).unwrap();
    assert_eq!(b1.detail, "bearing-ijoist-3.5");
    assert!((b1.capacity_lb.unwrap() / b0.capacity_lb.unwrap() - 2.0).abs() < 1e-9);
    // A detail for the wrong connection is a problem, not a silent swap.
    spec.swap_detail("joist_bearing", "a35-each-block");
    let c = frame(&spec, floor(14.0, 20.0));
    assert!(c.findings.iter().any(|x| x.level == Level::Problem && x.text.contains("is for")));
}

#[test]
fn edge_blocking_follows_the_rule_and_lands_in_the_schedule() {
    let f = frame(&FloorSystem::new("floor-tji-1178-16"), floor(17.0, 20.0));
    // Two bays at each parallel edge, every 4 ft along 17 ft: rows at 4, 8, 12, 16.
    assert_eq!(f.count(MemberKind::Blocking), 4 * 4);
    let rows = fasteners(&f);
    let a35 = rows.iter().find(|r| r.fastener.contains("A35")).unwrap();
    assert_eq!(a35.quantity, 16);
    let lum = lumber(&f);
    assert!(lum.iter().any(|r| r.kind == MemberKind::Joist && r.stock_ft == 18), "{lum:?}");
}

#[test]
fn spans_along_y_turn_the_whole_frame() {
    let mut spec = FloorSystem::new("floor-2x10-16");
    spec.span = Axis::Y;
    let f = frame(&spec, Outline { x: 10.0, y: 5.0, length: 20.0, width: 14.0 });
    let j = f.members.iter().find(|m| m.kind == MemberKind::Joist).unwrap();
    assert_eq!(j.a[0], j.b[0], "joists run north-south");
    assert_eq!((j.a[1], j.b[1]), (5.0, 19.0));
    assert_eq!(f.count(MemberKind::Joist), 14);
}

#[test]
fn the_framing_plan_draws_joists_dashed() {
    let f = frame(&FloorSystem::new("floor-2x10-16"), floor(14.0, 20.0));
    let v = framing_plan(&f, &OFFICE);
    use ses_calc::sketch::{Item, Stroke};
    let dashed = v.sketch.items.iter().filter(|i| matches!(i, Item::Line { stroke: Stroke::Hidden, .. })).count();
    assert_eq!(dashed, 14);
    assert!(v.sketch.items.iter().any(|i| matches!(i, Item::Label { text, .. } if text.contains("2x10 DF-L No.2 @ 16\" o.c."))));
}

#[test]
fn records_round_trip() {
    let mut spec = FloorSystem::new("floor-tji-1178-16");
    spec.mark = "F1".into();
    spec.span = Axis::Y;
    spec.joist = Some(ses_wood::joist::JoistSection::sawn(ses_wood::section::Nominal::N2x12).with_plies(1));
    spec.spacing_in = Some(19.2);
    spec.swap_detail("joist_bearing", "bearing-ijoist-3.5");
    spec.supports.push(Support { at_ft: 17.1, kind: SupportKind::FlushBeam, mark: "B2-1".into() });
    spec.openings.push(Opening { name: "Stair".into(), x0: 1.0, y0: 2.0, x1: 3.0, y1: 4.0 });
    spec.walls_above.push(WallAbove { name: "Hall".into(), a: [0.0, 1.0], b: [5.0, 1.0] });
    spec.evidence.push(Evidence { what: "joists".into(), sheet: "S-1".into(), note: "11 7/8\" TJI @ 16\" o.c.".into() });
    let rec = rec::SystemRec::from(&spec);
    let back: FloorSystem = rec.into();
    assert_eq!(back, spec);
}

#[test]
fn every_template_cite_is_in_the_code_library() {
    let cat = ses_codes::catalog();
    for t in library() {
        for c in &t.cites {
            let (key, loc) = c.strip_prefix("code:").unwrap().split_once('/').unwrap();
            let ed = cat.editions.iter().find(|e| e.key == key).unwrap_or_else(|| panic!("{c}"));
            assert!(ed.provision(loc).is_some(), "{c}");
        }
        for (conn, d) in &t.details {
            assert_eq!(detail(d).map(|x| x.connection), Some(*conn), "{} {d}", t.key);
        }
    }
}

#[test]
fn derived_members_name_a_catalog_thing() {
    use ses_building::{Rank, Thing};
    assert_eq!(MemberKind::Header.thing(), Thing::Header);
    assert_eq!(MemberKind::Header.thing().rank(), Rank::Element);
    assert_eq!(MemberKind::Doubled.thing(), Thing::Joist);
    assert_eq!(MemberKind::Tail.thing(), Thing::Joist);
    assert_eq!(MemberKind::Beam.thing(), Thing::Beam);
    assert_eq!(MemberKind::Beam.thing().rank(), Rank::Element);
    assert_eq!(MemberKind::Trimmer.thing(), Thing::Trimmer);
    for kind in [
        MemberKind::Joist,
        MemberKind::Doubled,
        MemberKind::Trimmer,
        MemberKind::Header,
        MemberKind::Tail,
        MemberKind::Rim,
        MemberKind::Blocking,
        MemberKind::Beam,
    ] {
        let _ = kind.thing();
    }
    assert_eq!(LayerKind::Sheathing.thing(), Some(Thing::Sheathing));
    assert_eq!(LayerKind::Other.thing(), None);
}
