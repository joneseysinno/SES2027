//! Pictures for the footing: a section across it, its plan with the bars,
//! the load by case, and the soil's pressure under the row that governs.

use serde_json::Value;
use ses_calc::sketch::{Anchor, Fill, Item, Sketch, Stroke, Unit, View};
use ses_concrete::footing::{FootingInput, FootingKind, FootingResult, ServiceRow, Support, check_footing};

pub fn views(i: &FootingInput) -> Vec<View> {
    let r = check_footing(i);
    let r = r.as_ref().ok();
    // A wall with only a point load on it shows that one.
    let by_case = r.map(|r| if r.loads.p.iter().all(|x| *x == 0.0) { r.loads.point } else { r.loads.p });
    vec![
        View { id: "section".into(), title: "Section across the footing".into(), sketch: section_view(i) },
        View { id: "plan".into(), title: "Plan, bars and support".into(), sketch: plan_view(i, None) },
        View {
            id: "loads".into(),
            title: if spot(i) { "Load by case" } else { "Load by case, per foot of wall" }.into(),
            sketch: crate::wood_column::axial_bars(by_case.as_ref()),
        },
        View {
            id: "pressure".into(),
            title: "Soil pressure, governing combination".into(),
            sketch: pressure_view(i, r.and_then(|r| r.service_row("Bearing").or(r.service.first()))),
        },
    ]
}

pub fn views_value(input: &Value) -> Vec<View> {
    views(&serde_json::from_value::<FootingInput>(input.clone()).unwrap_or_default())
}

pub(super) fn spot(i: &FootingInput) -> bool {
    i.kind == FootingKind::Spot
}

fn note(id: &str, at: [f64; 2], text: String, size: f64, anchor: Anchor) -> Item {
    Item::Note { id: id.into(), at, text, size, anchor }
}

fn rect(id: &str, x0: f64, y0: f64, x1: f64, y1: f64, fill: Fill) -> Item {
    Item::Region { id: id.into(), points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], fill }
}

fn circle(cx: f64, cy: f64, r: f64) -> Vec<[f64; 2]> {
    (0..10)
        .map(|k| {
            let t = std::f64::consts::TAU * k as f64 / 10.0;
            [cx + r * t.cos(), cy + r * t.sin()]
        })
        .collect()
}

fn dim(id: &str, a: [f64; 2], b: [f64; 2], offset: f64, text: String, input: &str) -> Item {
    Item::Dim { id: id.into(), a, b, offset, text, input: Some(input.into()) }
}

/// `24 in`, `2.5 ft`: inches where the plans say inches.
fn inches(ft: f64) -> String {
    trim(ft * 12.0)
}

pub(super) fn trim(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Where `n` bars sit across `width` ft with 3 in at the sides.
fn places(n: f64, width: f64, cover: f64) -> Vec<f64> {
    let n = n.round().clamp(0.0, 60.0) as usize;
    let half = (width / 2.0 - cover).max(0.0);
    match n {
        0 => vec![],
        1 => vec![0.0],
        _ => (0..n).map(|k| -half + 2.0 * half * k as f64 / (n - 1) as f64).collect(),
    }
}

/// The footing cut across B: concrete, soil on it, grade and the bars.
pub fn section_view(i: &FootingInput) -> Sketch {
    let (b, t) = (i.width_ft.max(0.1), (i.thickness_in / 12.0).max(0.05));
    let (off, half) = (i.offset_in / 12.0, i.support_b_in / 24.0);
    let (d, top) = (i.depth_in / 12.0, t + i.stem_ft.max(0.0));
    let cover = i.own.cover_in.unwrap_or(3.0) / 12.0;
    let (l, r) = (-b / 2.0, b / 2.0);
    let out = 0.35 * b;
    let mut items = Vec::new();
    if d > t + 1e-6 {
        items.push(rect("soil-left", l, t, off - half, d, Fill::Soil));
        items.push(rect("soil-right", off + half, t, r, d, Fill::Soil));
    }
    items.push(rect("footing", l, 0.0, r, t, Fill::Concrete));
    if i.stem_ft > 0.0 {
        items.push(rect("stem", off - half, t, off + half, top, Fill::Concrete));
    } else {
        items.push(rect("post", off - half, t, off + half, t + 0.4 * b, Fill::Structure));
    }
    let above = if i.stem_ft > 0.0 { top } else { t + 0.4 * b };
    for (a, z) in [(l - out, off - half), (off + half, r + out)] {
        items.push(Item::Line { a: [a, d], b: [z, d], stroke: Stroke::Ground });
    }
    let y = cover + i.bar.dia() / 24.0;
    if (spot(i) && i.bars_b >= 1.0) || (!spot(i) && i.cross_spacing_in > 0.0) {
        items.push(Item::Line { a: [l + cover, y], b: [r - cover, y], stroke: Stroke::Rebar });
    }
    for (k, x) in places(i.bars_l, b, cover).into_iter().enumerate() {
        items.push(Item::Region { id: format!("bar-{k}"), points: circle(x, y + i.bar.dia() / 12.0, i.bar.dia() / 24.0), fill: Fill::Structure });
    }
    if !spot(i) && i.stem_ft > 0.0 && i.top_bars >= 1.0 {
        items.push(Item::Region { id: "bar-top".into(), points: circle(off, top - 0.2, i.bar.dia() / 24.0), fill: Fill::Structure });
    }
    items.push(dim("b", [l, 0.0], [r, 0.0], -0.18 * b, format!("B = {} in", inches(b)), "/width_ft"));
    items.push(dim("t", [r, 0.0], [r, t], -0.15 * b, format!("t = {} in", trim(i.thickness_in)), "/thickness_in"));
    if d > 0.0 {
        items.push(dim("depth", [l, 0.0], [l, d], 0.2 * b, format!("D = {} in", trim(i.depth_in)), "/depth_in"));
    }
    items.push(dim("cb", [off - half, above], [off + half, above], 0.12 * b, format!("{} in", trim(i.support_b_in)), "/support_b_in"));
    if i.stem_ft > 0.0 {
        items.push(dim("stem", [r, t], [r, top], -0.15 * b, format!("{} in", inches(i.stem_ft)), "/stem_ft"));
    }
    Sketch { items, warnings: vec![], unit: Unit::Feet, ..Default::default() }
}

/// From above: the outline, the bars, the support, and the two-way shear
/// section when it is given (its sides, in). A wall footing shows 3 ft.
pub fn plan_view(i: &FootingInput, punch: Option<(f64, f64)>) -> Sketch {
    let b = i.width_ft.max(0.1);
    let l = if spot(i) { i.length_ft.max(0.1) } else { 3.0 };
    let cover = i.own.cover_in.unwrap_or(3.0) / 12.0;
    let off = i.offset_in / 12.0;
    let (cb, cl) = (i.support_b_in / 24.0, if spot(i) { i.support_l_in / 24.0 } else { l / 2.0 });
    let mut items = vec![rect("footing", -b / 2.0, -l / 2.0, b / 2.0, l / 2.0, Fill::Concrete)];
    let end = if spot(i) { l / 2.0 - cover } else { l / 2.0 };
    for x in places(i.bars_l, b, cover) {
        items.push(Item::Line { a: [x, -end], b: [x, end], stroke: Stroke::Rebar });
    }
    let across = if spot(i) {
        places(i.bars_b, l, cover)
    } else if i.cross_spacing_in > 0.0 {
        let s = i.cross_spacing_in / 12.0;
        let n = ((l / 2.0 - 0.05) / s).floor().min(20.0) as i32;
        (-n..=n).map(|k| k as f64 * s).collect()
    } else {
        Vec::new()
    };
    for y in across {
        items.push(Item::Line { a: [-b / 2.0 + cover, y], b: [b / 2.0 - cover, y], stroke: Stroke::Rebar });
    }
    if i.support == Support::BasePlate {
        let (pb, pl) = (i.plate_b_in / 24.0, if spot(i) { i.plate_l_in / 24.0 } else { cl });
        items.push(rect("plate", off - pb, -pl, off + pb, pl, Fill::Opening));
    }
    items.push(rect("support", off - cb, -cl, off + cb, cl, Fill::Structure));
    if let Some((c1, c2)) = punch {
        let (x, y) = (c1 / 24.0, c2 / 24.0);
        for (p, q) in [([-x, -y], [x, -y]), ([x, -y], [x, y]), ([x, y], [-x, y]), ([-x, y], [-x, -y])] {
            items.push(Item::Line { a: [off + p[0], p[1]], b: [off + q[0], q[1]], stroke: Stroke::Hidden });
        }
    }
    items.push(dim("b", [-b / 2.0, -l / 2.0], [b / 2.0, -l / 2.0], -0.15 * b, format!("B = {} in", inches(b)), "/width_ft"));
    if spot(i) {
        items.push(dim("l", [b / 2.0, -l / 2.0], [b / 2.0, l / 2.0], -0.15 * b, format!("L = {} in", inches(l)), "/length_ft"));
    } else {
        items.push(note("slice", [0.0, l / 2.0 + 0.1 * b], "3 ft of wall".into(), 0.08 * l, Anchor::Middle));
    }
    Sketch { items, warnings: vec![], unit: Unit::Feet, ..Default::default() }
}

/// The soil pushing up under one allowable-stress row.
pub fn pressure_view(i: &FootingInput, s: Option<&ServiceRow>) -> Sketch {
    let Some(s) = s else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the pressure.".into()], ..Default::default() };
    };
    let b = i.width_ft.max(0.1);
    let t = (i.thickness_in / 12.0).max(0.05);
    let mut items = vec![rect("footing", -b / 2.0, 0.0, b / 2.0, t, Fill::Concrete)];
    let ts = 0.06 * b;
    if s.contact_ft <= 0.0 {
        items.push(note("off", [0.0, -0.15 * b], if s.n > 0.0 { "The load is off the footing: it tips".into() } else { "Lifted off the soil".into() }, ts, Anchor::Middle));
        return Sketch { items, warnings: vec![], ..Default::default() };
    }
    let deep = |q: f64| 0.4 * b * q / s.q_max.max(1e-9);
    // The loaded edge is on the side M tips toward.
    let side = if s.m < 0.0 { -1.0 } else { 1.0 };
    let edge = side * b / 2.0;
    let far = edge - side * s.contact_ft;
    items.push(Item::Region { id: "q".into(), points: vec![[far, 0.0], [edge, 0.0], [edge, -deep(s.q_max)], [far, -deep(s.q_min)]], fill: Fill::Diagram });
    let (big, small) = (format!("{:.0} psf", s.q_max), format!("{:.0} psf", s.q_min));
    let gap = 0.09 * b;
    if (s.q_max - s.q_min).abs() < 0.5 {
        items.push(note("qmax", [0.0, -deep(s.q_max) - gap], big, ts, Anchor::Middle));
    } else {
        let (at, to) = if side > 0.0 { (Anchor::End, Anchor::Start) } else { (Anchor::Start, Anchor::End) };
        items.push(note("qmax", [edge, -deep(s.q_max) - gap], big, ts, at));
        items.push(note("qmin", [far, -deep(s.q_min) - gap], small, ts, to));
    }
    let x = s.e_ft;
    items.push(Item::Arrow { id: "n".into(), at: [x, t], dir: [0.0, -0.3 * b], text: format!("N {:.0} lb", s.n), input: None });
    items.push(note("row", [0.0, t + 0.5 * b], format!("{}, qa {:.0} psf", s.name, s.q_allow), ts, Anchor::Middle));
    Sketch { items, warnings: vec![], ..Default::default() }
}

/// The picture of a run's two-way shear section.
pub(super) fn punch_of(r: &FootingResult) -> Option<(f64, f64)> {
    r.punching.as_ref().filter(|p| p.applies).map(|p| (p.c1, p.c2))
}
