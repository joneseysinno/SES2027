//! A plan sheet made as a real PDF (layers, lines, text; see
//! [`crate::sample`]), then read back: two rooms in a 2x6 shell, a 2x4
//! partition with a door, a stair. The same sheet printed and scanned reads
//! back to the same walls.

use crate::sample::cad_plan_pdf as sheet;
use crate::{OpeningKind, plans, read_page};

#[test]
fn a_pdf_plan_reads_back_as_walls_and_a_stair() {
    let s = read_page(&sheet(), 1).unwrap();
    assert_eq!(s.layers(), vec!["", "A-DOOR", "A-FLOR-STAR", "A-GLAZ", "A-WALL"]);
    let v = plans(&s, &Default::default());
    assert_eq!(v.len(), 1);
    let v = &v[0];
    assert_eq!(v.title, "MAIN FLOOR PLAN");
    assert!((v.ft_per_pt - 1.0 / 18.0).abs() < 1e-12);
    assert!((v.outline.width() - 30.0).abs() < 0.01 && (v.outline.height() - 20.0).abs() < 0.01, "{:?}", v.outline);
    assert_eq!(v.exterior().count(), 4, "{:#?}", v.walls);
    for w in v.exterior() {
        assert_eq!(w.stud(), "2x6");
    }
    let south = v.exterior().find(|w| w.is_x() && w.a[1] < 1.0).unwrap();
    assert_eq!(south.openings.len(), 1);
    assert_eq!(south.openings[0].kind, OpeningKind::Window);
    assert!((south.openings[0].width_ft - 3.0).abs() < 0.01);
    let inner: Vec<_> = v.interior().collect();
    assert_eq!(inner.len(), 1);
    assert_eq!(inner[0].stud(), "2x4");
    assert_eq!(inner[0].openings[0].kind, OpeningKind::Door);
    assert!((inner[0].a[0] - (18.0 + 1.75 / 12.0)).abs() < 0.01);
    assert_eq!(v.stairs.len(), 1);
    let st = &v.stairs[0];
    assert!((st.x0 - 10.0).abs() < 0.01 && (st.x1 - 13.0).abs() < 0.01 && (st.y0 - 8.0).abs() < 0.01, "{st:?}");
}

/// The same sheet printed, scanned a little crooked at 150 dpi, and read
/// back from its pixels: the shell, the partition and the openings come
/// back within an inch or so.
#[test]
fn a_scanned_plan_reads_back_as_walls_with_openings() {
    let pdf = crate::sample::scanned_plan_pdf(150.0, 0.7);
    let (sheet, scan) = crate::read_page_any(&pdf, 1).unwrap();
    let scan = scan.expect("a scan");
    assert!((scan.skew_deg + 0.7).abs() < 0.06, "{scan:?}");
    assert!((scan.dpi[0] - 150.0).abs() < 1.0);
    let v = plans(&sheet, &crate::Layers::scanned());
    assert_eq!(v.len(), 1, "{v:#?}");
    let v = &v[0];
    assert!((v.outline.width() - 30.0).abs() < 0.15 && (v.outline.height() - 20.0).abs() < 0.15, "{:?}", v.outline);
    assert_eq!(v.exterior().count(), 4, "{:#?}", v.walls);
    for w in v.exterior() {
        assert!((w.thickness_in - 5.5).abs() <= 1.0, "{w:?}");
    }
    let south = v.exterior().find(|w| w.is_x() && w.a[1] < 1.0).unwrap();
    assert_eq!(south.openings.len(), 1, "{south:?}");
    assert!((south.openings[0].width_ft - 3.0).abs() < 0.15, "{south:?}");
    let inner: Vec<_> = v.interior().collect();
    assert_eq!(inner.len(), 1, "{:#?}", v.walls);
    assert!((inner[0].thickness_in - 3.5).abs() <= 1.0);
    assert_eq!(inner[0].openings.len(), 1, "{:?}", inner[0]);
    assert_eq!(inner[0].openings[0].kind, OpeningKind::Gap);
    // The takeoff proposes the floor, the walls and the openings.
    let t = crate::takeoff::sheet_takeoff(&sheet, Some(&scan));
    assert_eq!(t.len(), 1);
    let kinds: Vec<&str> = t[0].finds.iter().map(|f| f.kind.as_str()).collect();
    assert_eq!(kinds.iter().filter(|k| **k == "wall").count(), 5, "{kinds:?}");
    assert_eq!(kinds.iter().filter(|k| **k == "floor").count(), 1);
    assert!(kinds.iter().filter(|k| k.starts_with("void") || k.starts_with("filler")).count() >= 2, "{kinds:?}");
}

#[test]
fn the_cad_takeoff_names_doors_windows_and_the_stair() {
    let t = crate::read_takeoff(&sheet()).unwrap();
    assert_eq!(t.len(), 1);
    let v = &t[0];
    assert_eq!(v.title, "MAIN FLOOR PLAN");
    let kind = |k: &str| v.finds.iter().filter(|f| f.kind == k).count();
    assert_eq!(kind("floor"), 1);
    assert_eq!(kind("wall"), 5);
    assert_eq!(kind("filler/window"), 1);
    assert_eq!(kind("filler/door"), 1);
    assert_eq!(kind("void/opening"), 1, "the stair");
    let door = v.finds.iter().find(|f| f.kind == "filler/door").unwrap();
    assert!(door.host.as_deref().is_some_and(|h| h.starts_with('W')));
}
