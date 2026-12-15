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

/// The same sheet printed through a print driver: every line on one layer,
/// only the pen weights left (walls 0.5 pt, the rest 0.25 pt, plus a light
/// pair of lines 6 in apart that is not a wall). The walls are read from
/// their weight, the gaps become openings, and the view says how.
#[test]
fn a_flattened_plan_with_no_layers_is_read_by_line_weight() {
    let mut s = read_page(&sheet(), 1).unwrap();
    for st in &mut s.strokes {
        if st.layer != "A-WALL" {
            st.width = 0.25;
        }
        st.layer = "0".into();
    }
    // A light pair (a dimension string's extension lines) beside the plan.
    for y in [-60.0, -51.0] {
        s.strokes.push(crate::Stroke { layer: "0".into(), width: 0.25, pieces: vec![vec![[0.0, y], [540.0, y]]], filled: false, stroked: true });
    }
    assert!(crate::plans(&s, &crate::Layers::for_sheet(&s)).iter().all(|v| v.exterior().count() != 4), "the flat sheet alone should not read cleanly");
    let t = crate::takeoff::sheet_takeoff(&s, None);
    assert_eq!(t.len(), 1, "{t:#?}");
    let v = &t[0];
    assert_eq!(v.title, "MAIN FLOOR PLAN");
    assert!((v.size[0] - 30.0).abs() < 0.1 && (v.size[1] - 20.0).abs() < 0.1, "{:?}", v.size);
    assert!(v.notes.iter().any(|n| n.contains("no drawing layers") && n.contains("0.50 pt")), "{:?}", v.notes);
    let walls = v.finds.iter().filter(|f| f.kind == "wall").count();
    assert_eq!(walls, 5, "{:#?}", v.finds.iter().map(|f| (&f.key, &f.kind)).collect::<Vec<_>>());
    assert!(v.finds.iter().filter(|f| f.host.is_some()).count() >= 2, "the window and door gaps are openings");
}

/// A PDF with nothing on it that reads as a plan says why, page by page.
#[test]
fn a_set_with_no_plans_says_why() {
    let e = crate::read_set(&crate::sample::blank_pdf()).unwrap_err();
    assert!(e.starts_with("No plan views were found in this PDF (1 page)."), "{e}");
    assert!(e.contains("almost nothing drawn"), "{e}");
}

/// Several PDFs read as one set: pages numbered on through the files, each
/// view naming its file, and a file that is not a PDF named in the error.
#[test]
fn several_pdfs_read_as_one_set() {
    let blank = crate::sample::blank_pdf();
    let cad = sheet();
    let set = crate::read_sets(&[("cover.pdf", &blank), ("plans.pdf", &cad)]).unwrap();
    assert_eq!(set.views.len(), 1);
    assert_eq!(set.views[0].file, "plans.pdf");
    assert_eq!(set.views[0].page, 2);
    let e = crate::read_sets(&[("plans.pdf", &cad), ("notes.txt", b"hello")]).unwrap_err();
    assert!(e.starts_with("notes.txt: Not a PDF"), "{e}");
}

/// The flattened sample as real PDF bytes, through the whole set reader.
#[test]
fn a_flattened_pdf_reads_as_a_set() {
    let set = crate::read_set(&crate::sample::flat_plan_pdf()).unwrap();
    assert_eq!(set.views.len(), 1);
    assert_eq!(set.views[0].title, "MAIN FLOOR PLAN");
    assert_eq!(set.views[0].finds.iter().filter(|f| f.kind == "wall").count(), 5);
}

/// Wall finds say which layer and pen weight they were read from, so an
/// office's layer names can be learnt (ADR 0059).
#[test]
fn wall_finds_name_their_layer_and_line_weight() {
    let t = crate::read_set(&sheet()).unwrap();
    let w = t.views[0].finds.iter().find(|f| f.kind == "wall").unwrap();
    let prop = |k: &str| w.props.iter().find(|p| p.0 == k).map(|p| p.1.clone());
    assert_eq!(prop("layer").as_deref(), Some("A-WALL"));
    assert_eq!(prop("line_weight_pt").as_deref(), Some("0.50"));
    let flat = crate::read_set(&crate::sample::flat_plan_pdf()).unwrap();
    let w = flat.views[0].finds.iter().find(|f| f.kind == "wall").unwrap();
    assert!(w.props.contains(&("layer".into(), "(none)".into())));
    assert!(w.props.contains(&("line_weight_pt".into(), "0.50".into())));
}

/// AutoCAD LT writes a page's drawing as several streams listed in an array
/// the page points to (`/Contents 2 0 R`, `2 0 obj [3 0 R 4 0 R]`); the
/// page reads the same as with one stream.
#[test]
fn a_page_drawn_in_several_streams_reads_whole() {
    use lopdf::{Document, Object, Stream, dictionary};
    let one = read_page(&sheet(), 1).unwrap();
    let mut doc = Document::load_mem(&sheet()).unwrap();
    let page = *doc.get_pages().get(&1).unwrap();
    let content = doc.get_page_content(page).unwrap();
    let cut = content.iter().position(|b| *b == b'\n').unwrap() + 1;
    let (a, b) = content.split_at(cut);
    let sa = doc.add_object(Stream::new(dictionary! {}, a.to_vec()));
    let sb = doc.add_object(Stream::new(dictionary! {}, b.to_vec()));
    let list = doc.add_object(Object::Array(vec![sa.into(), sb.into()]));
    doc.get_object_mut(page).unwrap().as_dict_mut().unwrap().set("Contents", list);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    let two = read_page(&bytes, 1).unwrap();
    assert_eq!(two.strokes.len(), one.strokes.len());
    assert_eq!(two.texts.len(), one.texts.len());
}
