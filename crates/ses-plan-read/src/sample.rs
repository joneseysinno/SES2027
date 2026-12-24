//! A small plan sheet made in code, as a CAD export and as a scan of the
//! same sheet, for tests and demos: two rooms in a 30 x 20 ft 2x6 shell, a
//! 2x4 partition with a door, a window, a stair, at 1/4" = 1'-0".

use lopdf::{Document, Object, Stream, dictionary};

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

/// The sample plan as a CAD export: layers A-WALL, A-DOOR, A-GLAZ,
/// A-FLOR-STAR, a title and a scale.
pub fn cad_plan_pdf() -> Vec<u8> {
    save(vec![plan(false, false)])
}

/// The sample plan and, on a second sheet, the engineer's roof framing over
/// it: layers BEAM and JOIST, header B2-1 over the window, beam B2-2 under
/// the joists, joists at 24".
pub fn framed_set_pdf() -> Vec<u8> {
    save(vec![plan(false, false), plan(false, true)])
}

/// The same sheet printed through a print driver: no layers, only pen
/// weights (walls 0.5 pt, doors, glazing and treads 0.25 pt).
pub fn flat_plan_pdf() -> Vec<u8> {
    save(vec![plan(true, false)])
}

fn plan(flat: bool, framing: bool) -> String {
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
    if framing {
        c.push_str("EMC\n/OC /oc5 BDC\n");
        line(&mut c, [4.0, t6 / 2.0], [7.0, t6 / 2.0]);
        line(&mut c, [3.0, 10.0], [17.0, 10.0]);
        c.push_str("EMC\n/OC /oc6 BDC\n");
        for i in 0..14 {
            let x = 2.0 + 2.0 * i as f64;
            line(&mut c, [x, -1.0], [x, 21.0]);
        }
    }
    c.push_str("EMC\nQ\n");
    if framing {
        for (x, y, t) in [(4.5, -1.5, "B2-1"), (8.5, 10.6, "B2-2")] {
            c.push_str(&format!("BT /F1 7 Tf {} Td ({t}) Tj ET\n", pt(x, y)));
        }
        c.push_str("BT /F1 18 Tf 300 60 Td (ROOF FRAMING PLAN) Tj ET\n");
        c.push_str("BT /F1 13 Tf 300 40 Td (SCALE: 1/4\" = 1'-0\") Tj ET\n");
        return c;
    }
    if flat {
        c = c.replace("EMC\n/OC /oc2 BDC\n", "0.25 w\n");
        for k in ["/OC /oc1 BDC\n", "EMC\n/OC /oc3 BDC\n", "EMC\n/OC /oc4 BDC\n", "EMC\n"] {
            c = c.replace(k, "");
        }
    }
    c.push_str("BT /F1 18 Tf 300 100 Td (MAIN FLOOR PLAN) Tj ET\n");
    c.push_str("BT /F1 13 Tf 300 80 Td (SCALE: 1/4\" = 1'-0\") Tj ET\n");
    // General notes off to the right (ADR 0082).
    for (x, y, t) in [(760.0, 700.0, "WOOD FRAMING"), (775.0, 685.0, "1."), (795.0, 685.0, "EXTERIOR WALLS SHALL BE 2x6 STUDS @ 16\" O.C."), (795.0, 674.0, "WITH 7/16\" OSB SHEATHING."), (775.0, 663.0, "2."), (795.0, 663.0, "INTERIOR WALLS SHALL BE 2x4 STUDS @ 16\" O.C.")] {
        c.push_str(&format!("BT /F1 9 Tf {x} {y} Td ({t}) Tj ET\n"));
    }
    c
}

fn save(pages: Vec<String>) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
    let oc = |doc: &mut Document, name: &str| doc.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal(name) });
    let (o1, o2, o3, o4) = (oc(&mut doc, "A-WALL"), oc(&mut doc, "A-DOOR"), oc(&mut doc, "A-GLAZ"), oc(&mut doc, "A-FLOR-STAR"));
    let (o5, o6) = (oc(&mut doc, "BEAM"), oc(&mut doc, "JOIST"));
    let mut kids: Vec<Object> = Vec::new();
    for c in pages {
        let content = doc.add_object(Stream::new(dictionary! {}, c.into_bytes()));
        let page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 1224.into(), 792.into()],
        "Contents" => content,
        "Resources" => dictionary! {
            "Font" => dictionary! { "F1" => font },
            "Properties" => dictionary! { "oc1" => o1, "oc2" => o2, "oc3" => o3, "oc4" => o4, "oc5" => o5, "oc6" => o6 },
        },
    });
        kids.push(page.into());
    }
    let count = kids.len() as i64;
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }));
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

/// The sample plan as a picture file (a JPEG), square to the sheet.
pub fn plan_picture(dpi: f64) -> Vec<u8> {
    drawn_jpeg(&crate::read_page(&cad_plan_pdf(), 1).expect("the sample reads"), dpi, 0.0).0
}

/// A 40 x 24 ft house sketched by hand, 30 px to the foot, 90 px in from the
/// picture's left and top: a wavering pen, corners missed or run past, a
/// wall across at 16 ft and one down at 22 ft with a 3 ft door, a door's
/// swing and some lettering. `once`: each wall is one line, or else two.
pub fn sketch_picture(once: bool) -> Vec<u8> {
    let (w, h) = (1380usize, 900usize);
    let mut px = vec![236u8; w * h];
    let mut dot = |x: f64, y: f64| {
        for dy in -2i32..=1 {
            for dx in -2i32..=1 {
                let (x, y) = (x as i32 + dx, y as i32 + dy);
                if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                    px[y as usize * w + x as usize] = 50;
                }
            }
        }
    };
    let mut n = 0.0;
    // The pen wanders an inch or two either way, and leans.
    let mut pen = |a: [f64; 2], b: [f64; 2]| {
        n += 1.0;
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let out = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
        let miss = 0.25 * (n * 2.3f64).sin();
        let steps = (len * 60.0) as usize;
        for i in 0..=steps {
            let s = -miss + (len + 2.0 * miss) * i as f64 / steps as f64;
            let off = 0.10 * (s * 0.7 + n).sin() + 0.04 * (s * 2.9 + 2.0 * n).sin() + 0.004 * s * (n * 1.7).cos();
            let p = [a[0] + (b[0] - a[0]) * s / len + out[0] * off, a[1] + (b[1] - a[1]) * s / len + out[1] * off];
            dot(90.0 + p[0] * 30.0, 90.0 + p[1] * 30.0);
        }
    };
    let t = 0.75;
    let walls = [([0.0, 0.0], [40.0, 0.0]), ([40.0, 0.0], [40.0, 24.0]), ([40.0, 24.0], [0.0, 24.0]), ([0.0, 24.0], [0.0, 0.0]), ([0.0, 16.0], [22.0, 16.0]), ([22.0, 0.0], [22.0, 6.0]), ([22.0, 9.0], [22.0, 24.0])];
    for (a, b) in walls {
        pen(a, b);
        if !once {
            // The other face, inside.
            let i = |p: [f64; 2]| if a[1] == b[1] { [p[0].clamp(t, 40.0 - t), p[1] + if a[1] < 20.0 { t } else { -t }] } else { [p[0] + if a[0] < 30.0 { t } else { -t }, p[1].clamp(t, 24.0 - t)] };
            pen(i(a), i(b));
        }
    }
    // The door's leaf and swing, and "KIT" by hand.
    pen([22.0, 6.0], [24.6, 7.4]);
    for i in 0..12 {
        let at = |i: usize| { let r = (28.0 + 5.0 * i as f64).to_radians(); [22.0 + 3.0 * r.cos(), 6.0 + 3.0 * r.sin()] };
        pen(at(i), at(i + 1));
    }
    for (a, b) in [([6.0, 6.0], [6.0, 7.2]), ([6.0, 6.6], [6.7, 6.0]), ([6.0, 6.6], [6.7, 7.2]), ([7.2, 6.0], [7.2, 7.2]), ([7.7, 6.0], [8.6, 6.0]), ([8.1, 6.0], [8.1, 7.2])] {
        pen(a, b);
    }
    let mut jpeg = Vec::new();
    let img = image::GrayImage::from_raw(w as u32, h as u32, px).expect("sized above");
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85).encode_image(&img).expect("a JPEG");
    jpeg
}

/// A sheet's lines as a JPEG, and its size in pixels.
fn drawn_jpeg(sheet: &crate::Sheet, dpi: f64, skew_deg: f64) -> (Vec<u8>, usize, usize) {
    let (w, h) = ((sheet.width / 72.0 * dpi) as usize, (sheet.height / 72.0 * dpi) as usize);
    let mut px = vec![247u8; w * h];
    let (s, c) = (skew_deg.to_radians().sin(), skew_deg.to_radians().cos());
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    let k = dpi / 72.0;
    // A 0.5 pt pen at this resolution, at least 2 pixels.
    let pen = (0.5 * k).max(2.0);
    for (a, b, _) in sheet.segments(|_| true) {
        let (ax, ay) = (a[0] * k, (sheet.height - a[1]) * k);
        let (bx, by) = (b[0] * k, (sheet.height - b[1]) * k);
        let n = ((bx - ax).abs().max((by - ay).abs()) * 2.0) as usize + 1;
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let (x, y) = (ax + (bx - ax) * t, ay + (by - ay) * t);
            // Turn about the page's centre (y runs down in the picture).
            let (dx, dy) = (x - cx, y - cy);
            let (x, y) = (cx + dx * c + dy * s, cy - dx * s + dy * c);
            let r = pen / 2.0;
            for yy in (y - r).floor() as i64..=(y + r).ceil() as i64 - 1 {
                for xx in (x - r).floor() as i64..=(x + r).ceil() as i64 - 1 {
                    if xx >= 0 && yy >= 0 && (xx as usize) < w && (yy as usize) < h {
                        px[yy as usize * w + xx as usize] = 20;
                    }
                }
            }
        }
    }
    let mut jpeg = Vec::new();
    let img = image::GrayImage::from_raw(w as u32, h as u32, px).expect("sized above");
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80).encode_image(&img).expect("a JPEG");
    (jpeg, w, h)
}

/// The same sheet printed and scanned: its lines drawn into a grey picture
/// at `dpi`, turned `skew_deg` (counter-clockwise), saved as a JPEG page.
/// The scan has no text layer, so no title or scale.
pub fn scanned_plan_pdf(dpi: f64, skew_deg: f64) -> Vec<u8> {
    let sheet = crate::read_page(&cad_plan_pdf(), 1).expect("the sample reads");
    let (jpeg, w, h) = drawn_jpeg(&sheet, dpi, skew_deg);
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let im = doc.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8, "Filter" => "DCTDecode" },
        jpeg,
    ));
    let content = format!("q {} 0 0 {} 0 0 cm /Im0 Do Q\n", sheet.width, sheet.height);
    let content = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), (sheet.width as i64).into(), (sheet.height as i64).into()],
        "Contents" => content,
        "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => im } },
    });
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }));
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).expect("saved");
    out
}

/// A page with next to nothing on it (a cover sheet's one rule).
pub fn blank_pdf() -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let content = doc.add_object(Stream::new(dictionary! {}, b"100 100 m 300 100 l S\n".to_vec()));
    let page = doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id, "MediaBox" => vec![0.into(), 0.into(), 1224.into(), 792.into()], "Contents" => content });
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }));
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}
