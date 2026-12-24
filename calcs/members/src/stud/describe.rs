//! Pictures for the stud wall. Its inputs are in `inputs`.

use serde_json::Value;
use ses_calc::sketch::{Anchor, Fill, Item, LoadKind, Sketch, Stroke, Unit, View};
use ses_wood::stud::{OpeningCheck, StudCheck, StudInput, check_stud};

pub const GOVERNING: &[&str] = &[
    "Slenderness ℓe/d",
    "Compression",
    "Compression and bending",
    "Shear",
    "Bearing on the plate",
    "Wind deflection",
    "King studs",
    "Trimmer studs",
];

pub fn views(i: &StudInput) -> Vec<View> {
    let r = check_stud(i).ok();
    let r = r.as_ref();
    let view = |id: &str, title: &str, sketch: Sketch| View { id: id.into(), title: title.into(), sketch };
    vec![
        view("height", "Height, bracing and buckled shape", height(i, r)),
        view("loads", "Load on one stud by case", loads(r)),
        view("wind", "Wind on the face, and the wall's bow", wind(i, r).tinted("w", LoadKind::Wind)),
        view("section", "Studs in plan", section(i, r).in_units(Unit::Inches)),
        view("wall", "Kings, trimmers and headers", elevation(i, r)),
    ]
}

pub fn views_value(input: &Value) -> Vec<View> {
    views(&serde_json::from_value::<StudInput>(input.clone()).unwrap_or_default())
}

fn rect(id: String, x0: f64, y0: f64, x1: f64, y1: f64, fill: Fill) -> Item {
    Item::Region { id, points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], fill }
}

fn line(a: [f64; 2], b: [f64; 2], stroke: Stroke) -> Item {
    Item::Line { a, b, stroke }
}

fn note(id: &str, at: [f64; 2], text: String, size: f64, anchor: Anchor) -> Item {
    Item::Note { id: id.into(), at, text, size, anchor }
}

fn empty(why: &str) -> Sketch {
    Sketch { items: vec![], warnings: vec![why.into()], ..Default::default() }
}

fn trim(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// One stud seen from its narrow side, between its plates.
fn one_stud(h: f64, w: f64) -> Vec<Item> {
    let p = 0.03 * h;
    vec![
        rect("stud".into(), -w / 2.0, 0.0, w / 2.0, h, Fill::Structure),
        rect("sill".into(), -w / 2.0, -p, w / 2.0, 0.0, Fill::Structure),
        rect("top-1".into(), -w / 2.0, h, w / 2.0, h + p, Fill::Structure),
        rect("top-2".into(), -w / 2.0, h + p, w / 2.0, h + 2.0 * p, Fill::Structure),
    ]
}

/// The bowed centre line, dashed, `amp` to the right at midheight.
fn bow(items: &mut Vec<Item>, h: f64, x: f64, amp: f64) {
    let at = |k: usize| {
        let t = k as f64 / 20.0;
        [x + amp * (std::f64::consts::PI * t).sin(), t * h]
    };
    items.extend((0..20).map(|k| line(at(k), at(k + 1), Stroke::Hidden)));
}

fn height(i: &StudInput, r: Option<&StudCheck>) -> Sketch {
    let h = i.height_ft.max(1.0);
    let w = 0.06 * h;
    let ts = 0.035 * h;
    let mut items = one_stud(h, w);
    items.push(Item::Dim { id: "height".into(), a: [-w / 2.0, 0.0], b: [-w / 2.0, h], offset: 0.2 * h, text: format!("h = {} ft", trim(i.height_ft)), input: Some("/height_ft".into()) });
    bow(&mut items, h, w / 2.0 + 0.03 * h, 0.08 * h);
    if let Some(r) = r {
        items.push(note("slender", [w / 2.0 + 0.15 * h, 0.5 * h], format!("ℓe/d = {:.1}, limit 50", r.stance.slender()), ts, Anchor::Start));
    }
    let braced = if i.sheathed {
        "narrow way held by sheathing".to_string()
    } else if i.weak_unbraced_ft > 0.0 && i.weak_unbraced_ft < h {
        let mut y = i.weak_unbraced_ft;
        while y < h - 1e-6 {
            items.push(line([-1.2 * w, y], [1.2 * w, y], Stroke::Outline));
            y += i.weak_unbraced_ft;
        }
        format!("blocked every {} ft", trim(i.weak_unbraced_ft))
    } else {
        "narrow way not held".to_string()
    };
    items.push(note("braced", [0.0, -0.12 * h], braced, ts, Anchor::Middle));
    Sketch { items, ..Default::default() }
}

fn wind(i: &StudInput, r: Option<&StudCheck>) -> Sketch {
    let h = i.height_ft.max(1.0);
    let w = 0.06 * h;
    let ts = 0.035 * h;
    let mut items = one_stud(h, w);
    if i.stud_wind() > 0.0 {
        for k in 1..6 {
            let id = if k == 3 { "wind".to_string() } else { format!("w{k}") };
            items.push(Item::Arrow { id, at: [-w / 2.0, h * k as f64 / 6.0], dir: [0.14 * h, 0.0], text: String::new(), input: None });
        }
    } else {
        items.push(line([-w / 2.0 - 0.14 * h, h / 2.0], [-w / 2.0, h / 2.0], Stroke::Hidden));
    }
    items.push(note("pressure", [-w / 2.0 - 0.17 * h, 0.5 * h], format!("{} psf", trim(i.stud_wind())), ts, Anchor::End));
    bow(&mut items, h, w / 2.0 + 0.03 * h, 0.08 * h);
    if let Some(x) = r.and_then(|r| r.items.iter().find(|x| x.name == "Wind deflection")).filter(|x| x.demand > 0.0) {
        items.push(note("bow", [w / 2.0 + 0.15 * h, 0.5 * h], format!("Δ = {:.2} in", x.demand), ts, Anchor::Start));
    }
    items.push(note("own-weight", [0.0, -0.12 * h], format!("wall {} psf", trim(i.wall_psf)), ts, Anchor::Middle));
    Sketch { items, ..Default::default() }
}

fn loads(r: Option<&StudCheck>) -> Sketch {
    crate::wood_column::axial_bars(r.map(|r| [r.loads.axial[0], r.loads.axial[1], r.loads.axial[2], r.loads.axial[3], 0.0, 0.0]).as_ref())
}

/// Two studs from above with the sheathing on them.
fn section(i: &StudInput, r: Option<&StudCheck>) -> Sketch {
    let Some(r) = r else { return empty("Fix the inputs to draw the studs.") };
    let (b, d, s) = (r.section.b, r.section.d, i.spacing_in);
    let ts = 0.055 * s.max(12.0);
    let mut items = vec![
        rect("stud-1".into(), -b / 2.0, 0.0, b / 2.0, d, Fill::Structure),
        rect("stud-2".into(), s - b / 2.0, 0.0, s + b / 2.0, d, Fill::Structure),
    ];
    if i.sheathed {
        items.push(rect("sheathing".into(), -0.25 * s, -0.5, 1.25 * s, 0.0, Fill::Structure));
    }
    items.push(Item::Dim { id: "spacing".into(), a: [0.0, d], b: [s, d], offset: 0.14 * s, text: format!("s = {} in", trim(s)), input: Some("/spacing_in".into()) });
    items.push(Item::Dim { id: "depth".into(), a: [s + b / 2.0, 0.0], b: [s + b / 2.0, d], offset: -0.18 * s, text: format!("d = {} in", trim(d)), input: None });
    items.push(note("label", [s / 2.0, -0.2 * s], r.section.label.clone(), ts, Anchor::Middle));
    Sketch { items, ..Default::default() }
}

/// The wall from outside: a pair of studs, then every opening with the kings
/// and trimmers the check gives it.
pub fn elevation(i: &StudInput, r: Option<&StudCheck>) -> Sketch {
    let Some(r) = r else { return empty("Fix the inputs to draw the wall.") };
    let h = i.height_ft;
    let (t, s) = (r.section.b / 12.0, i.spacing_in / 12.0);
    let mut items = Vec::new();
    let mut n = 0;
    let mut stick = |items: &mut Vec<Item>, x: f64, y0: f64, y1: f64| {
        items.push(rect(format!("s{n}"), x, y0, x + t, y1, Fill::Structure));
        n += 1;
    };
    let mut x = 0.0;
    stick(&mut items, x, 0.0, h);
    x += s;
    if r.openings.is_empty() {
        for _ in 0..5 {
            stick(&mut items, x, 0.0, h);
            x += s;
        }
    }
    // Text is set to the wall's width, which is known from the openings.
    let width: f64 = r.openings.iter().map(|o| o.width_ft + 2.0 * (o.kings + o.trimmers) as f64 * t + s).sum::<f64>() + s;
    let ts = 0.022 * width.max(1.6 * h);
    for (k, o) in r.openings.iter().enumerate() {
        for _ in 0..o.kings {
            stick(&mut items, x, 0.0, h);
            x += t;
        }
        let from = x;
        for _ in 0..o.trimmers {
            stick(&mut items, x, 0.0, o.head_ft);
            x += t;
        }
        let left = x;
        x += o.width_ft;
        for _ in 0..o.trimmers {
            stick(&mut items, x, 0.0, o.head_ft);
            x += t;
        }
        // The header is another sheet's: drawn a foot deep, or to the plate.
        items.push(rect(format!("header-{k}"), from, o.head_ft, x, (o.head_ft + 1.0).min(h), Fill::Structure));
        for _ in 0..o.kings {
            stick(&mut items, x, 0.0, h);
            x += t;
        }
        let mid = left + o.width_ft / 2.0;
        items.push(Item::Dim { id: format!("width-{k}"), a: [left, 0.0], b: [left + o.width_ft, 0.0], offset: -0.12 * h, text: format!("{} ft", trim(o.width_ft)), input: None });
        for (j, text) in captions(o).into_iter().enumerate() {
            items.push(note(&format!("o{k}-{j}"), [mid, 0.62 * o.head_ft - 1.9 * ts * j as f64], text, ts, Anchor::Middle));
        }
        x += s;
        stick(&mut items, x - s / 2.0 - t / 2.0, 0.0, h);
    }
    let end = x - if r.openings.is_empty() { s - t } else { s / 2.0 - t / 2.0 };
    for (id, y) in [("plate-0", -t), ("plate-1", h), ("plate-2", h + t)] {
        items.push(rect(id.into(), 0.0, y, end, y + t, Fill::Structure));
    }
    Sketch { items, ..Default::default() }
}

fn captions(o: &OpeningCheck) -> Vec<String> {
    let of = |n: usize, what: &str| format!("({n}) {what}{}", if n == 1 { "" } else { "s" });
    vec![o.label.clone(), of(o.kings, "king"), of(o.trimmers, "trimmer")]
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use ses_calc::Method;
    use ses_wood::stud::Opening;
    use ses_wood::stud::own::{OwnValues, assumed};

    use super::*;
    use crate::stud::{WallStudCalc, governing, schema};

    #[test]
    fn every_schema_path_exists_and_every_sketch_is_drawn() {
        let s = schema();
        let blank = WallStudCalc.blank();
        assert!(s.validate(&blank).is_empty(), "{:?}", s.validate(&blank));
        let pictures = views(&StudInput::default());
        for g in &s.groups {
            if let Some(id) = &g.view {
                assert!(pictures.iter().any(|v| v.id == *id), "{id}");
            }
        }
        for spec in &s.inputs {
            assert!(s.groups.iter().any(|g| g.id == spec.group), "{}", spec.group);
            assert!(spec.path.starts_with("/own/") || blank.pointer(&spec.path).is_some(), "missing {}", spec.path);
            if let Some(id) = &spec.sketch {
                assert!(pictures.iter().any(|v| v.sketch.items.iter().any(|i| i.id() == Some(id.as_str()))), "sketch {id} is not drawn");
            }
            for d in &spec.drives {
                assert!(GOVERNING.contains(&d.as_str()), "{d}");
            }
        }
        let out = WallStudCalc.evaluate(ses_calc::Inputs::new(&blank, &Default::default())).unwrap();
        assert_eq!(out.governing.iter().map(|g| g.label.as_str()).collect::<Vec<_>>(), GOVERNING);
        for v in &pictures {
            assert!(v.sketch.bounds().is_some(), "{} is empty", v.id);
        }
    }

    /// Every value the engineer may replace has a box, the box reaches the
    /// check, and no check moves that the box does not name.
    #[test]
    fn a_box_names_every_check_it_moves() {
        let s = schema();
        let base = StudInput {
            wet: true,
            sds: Some(0.8),
            sheathed: false,
            weak_unbraced_ft: 3.0,
            openings: vec![Opening { kings: 3.0, trimmers: 2.0, ..Default::default() }],
            ..Default::default()
        };
        let was = governing(&check_stud(&base).unwrap());
        for (name, ..) in OwnValues::FIELDS {
            let spec = s.input(&format!("/own/{name}")).unwrap_or_else(|| panic!("{name} has no box"));
            let a = assumed(&base).into_iter().find(|a| a.name == *name).unwrap_or_else(|| panic!("{name} is not assumed"));
            let mut v = serde_json::to_value(&base).unwrap();
            WallStudCalc.edit(&mut v, &spec.path, json!(a.value * 0.9));
            let i: StudInput = serde_json::from_value(v).unwrap();
            assert_eq!(i.own_now(), i.own, "{name} goes with the stud it was typed for");
            for (g, b) in governing(&check_stud(&i).unwrap()).iter().zip(&was) {
                assert!((g.ratio - b.ratio).abs() < 1e-9 || spec.drives.contains(&g.label), "{name} moves {}", g.label);
            }
        }
    }
}
