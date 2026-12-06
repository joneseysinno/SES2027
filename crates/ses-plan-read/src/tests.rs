//! A plan sheet made here as a real PDF (layers, lines, text), then read
//! back: two rooms in a 2x6 shell, a 2x4 partition with a door, a stair.

use lopdf::{Document, Object, Stream, dictionary};

use crate::{OpeningKind, plans, read_page};

/// 1/4" = 1'-0": 18 pt per ft. The plan's south-west corner sits at 100,
/// 150 pt.
const K: f64 = 18.0;
const O: [f64; 2] = [100.0, 150.0];

fn pt(x: f64, y: f64) -> String {
    format!("{:.3} {:.3}", O[0] + x * K, O[1] + y * K)
}

fn line(c: &mut String, a: [f64; 2], b: [f64; 2]) {
    c.push_str(&format!("{} m {} l S\n", pt(a[0], a[1]), pt(b[0], b[1])));
}

fn sheet() -> Vec<u8> {
    let t6 = 5.5 / 12.0;
    let t4 = 3.5 / 12.0;
    let mut c = String::from("q 0.5 w\n/OC /oc1 BDC\n");
    // Shell 30 x 20, outer faces and inner faces; a window gap in the
    // south wall from x = 4 to 7.
    for (a, b) in [([0.0, 0.0], [4.0, 0.0]), ([7.0, 0.0], [30.0, 0.0]), ([30.0, 0.0], [30.0, 20.0]), ([30.0, 20.0], [0.0, 20.0]), ([0.0, 20.0], [0.0, 0.0])] {
        line(&mut c, a, b);
    }
    for (a, b) in [([t6, t6], [4.0, t6]), ([7.0, t6], [30.0 - t6, t6]), ([30.0 - t6, t6], [30.0 - t6, 20.0 - t6]), ([30.0 - t6, 20.0 - t6], [t6, 20.0 - t6]), ([t6, 20.0 - t6], [t6, t6])] {
        line(&mut c, a, b);
    }
    // Partition at x = 18 (2x4), door from y = 3 to 6.
    for (y0, y1) in [(t6, 3.0), (6.0, 20.0 - t6)] {
        line(&mut c, [18.0, y0], [18.0, y1]);
        line(&mut c, [18.0 + t4, y0], [18.0 + t4, y1]);
    }
    c.push_str("EMC\n/OC /oc2 BDC\n");
    line(&mut c, [18.0, 3.0], [21.0, 6.0]);
    line(&mut c, [18.0 + t4, 3.0], [18.0 + t4, 6.0]);
    c.push_str("EMC\n/OC /oc3 BDC\n");
    line(&mut c, [4.0, t6 / 2.0], [7.0, t6 / 2.0]);
    c.push_str("EMC\n/OC /oc4 BDC\n");
    // Stair: 12 treads, 3 ft wide, 10 in apart, from y = 8.
    for i in 0..12 {
        let y = 8.0 + i as f64 * 10.0 / 12.0;
        line(&mut c, [10.0, y], [13.0, y]);
    }
    c.push_str("EMC\nQ\n");
    c.push_str("BT /F1 18 Tf 300 100 Td (MAIN FLOOR PLAN) Tj ET\n");
    c.push_str("BT /F1 13 Tf 300 80 Td (SCALE: 1/4\" = 1'-0\") Tj ET\n");

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
    let oc = |doc: &mut Document, name: &str| doc.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal(name) });
    let (o1, o2, o3, o4) = (oc(&mut doc, "A-WALL"), oc(&mut doc, "A-DOOR"), oc(&mut doc, "A-GLAZ"), oc(&mut doc, "A-FLOR-STAR"));
    let content = doc.add_object(Stream::new(dictionary! {}, c.into_bytes()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 1224.into(), 792.into()],
        "Contents" => content,
        "Resources" => dictionary! {
            "Font" => dictionary! { "F1" => font },
            "Properties" => dictionary! { "oc1" => o1, "oc2" => o2, "oc3" => o3, "oc4" => o4 },
        },
    });
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }));
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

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
