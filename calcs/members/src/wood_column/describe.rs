//! Pictures for the wood column. Its inputs are in `inputs`.

use serde_json::Value;
use ses_calc::sketch::{Anchor, Fill, Item, LoadKind, Sketch, Stroke, Unit, View};
use ses_wood::column::{ColumnKind, Ends, WoodColumnInput, WoodColumnResult, check_column, worst_axial};

pub const GOVERNING: &[&str] = &["Slenderness ℓe/d", "Compression", "Compression and bending", "Bearing", "Post base", "Uplift tension"];

pub fn views(i: &WoodColumnInput) -> Vec<View> {
    let r = check_column(i);
    vec![
        View { id: "height".into(), title: "Height, bracing and buckled shape".into(), sketch: post(i, r.as_ref().ok(), Part::Height) },
        View { id: "bending".into(), title: "What bends the column".into(), sketch: post(i, r.as_ref().ok(), Part::Bending).tinted("w", LoadKind::Wind) },
        View { id: "elevation".into(), title: "Column, bracing and loads".into(), sketch: elevation(i, r.as_ref().ok()).tinted("w", LoadKind::Wind) },
        View { id: "section".into(), title: "Section and the axis that buckles".into(), sketch: section(i, r.as_ref().ok()).in_units(Unit::Inches) },
        View { id: "loads".into(), title: "Axial load by case".into(), sketch: loads(i, r.as_ref().ok()) },
    ]
}

pub fn views_value(input: &Value) -> Vec<View> {
    match serde_json::from_value::<WoodColumnInput>(input.clone()) {
        Ok(i) => views(&i),
        Err(_) => views(&WoodColumnInput::default()),
    }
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

fn n0(x: f64) -> String {
    let r = x.round() as i64;
    let s = r.abs().to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if r < 0 { format!("-{out}") } else { out }
}

/// Which part of the column's picture to draw: a pod shows its own part.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Height,
    Bending,
    All,
}

/// The column standing on its base, the load on its cap (off centre by e),
/// wind on its face, bracing ticks, and the buckled shape about the axis
/// that governs.
pub fn elevation(i: &WoodColumnInput, r: Option<&WoodColumnResult>) -> Sketch {
    post(i, r, Part::All)
}

fn post(i: &WoodColumnInput, r: Option<&WoodColumnResult>, part: Part) -> Sketch {
    let h = i.height_ft.max(1.0);
    let w = r.map(|r| r.section.d / 12.0).unwrap_or(0.3).clamp(0.04 * h, 0.09 * h);
    let ts = 0.03 * h;
    let mut items = vec![
        rect("column".into(), -w / 2.0, 0.0, w / 2.0, h, Fill::Structure),
        rect("base".into(), -2.5 * w, -0.06 * h, 2.5 * w, 0.0, Fill::Concrete),
        rect("cap".into(), -2.0 * w, h, 2.0 * w, h + 0.05 * h, Fill::Structure),
    ];
    if part != Part::Bending {
        items.push(Item::Dim { id: "height".into(), a: [-w / 2.0, 0.0], b: [-w / 2.0, h], offset: 0.25 * h, text: format!("ℓu = {} ft", trim(i.height_ft)), input: Some("/height_ft".into()) });
        // Buckled shape (dashed), by end condition.
        let ke = r.map(|r| r.factors.ke).unwrap_or(1.0);
        let amp = 0.08 * h;
        let shape = |t: f64| -> f64 {
            match i.ends {
                Ends::FixedFree => amp * (1.0 - (std::f64::consts::FRAC_PI_2 * t).cos()),
                Ends::Fixed => amp * 0.5 * (1.0 - (std::f64::consts::TAU * t).cos()),
                _ => amp * (std::f64::consts::PI * t).sin(),
            }
        };
        let n = 24;
        for k in 0..n {
            let (t0, t1) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
            items.push(line([w / 2.0 + 0.03 * h + shape(t0), t0 * h], [w / 2.0 + 0.03 * h + shape(t1), t1 * h], Stroke::Hidden));
        }
        items.push(note("ke", [w / 2.0 + 0.15 * h, 0.5 * h], format!("buckled shape, Ke = {ke:.2}"), ts, Anchor::Start));
        // Weak-axis bracing.
        if i.sheathed {
            items.push(note("braced", [0.0, -0.12 * h], "weak axis braced by sheathing".into(), ts, Anchor::Middle));
        } else if i.weak_unbraced_ft > 0.0 && i.weak_unbraced_ft < i.height_ft {
            let mut y = i.weak_unbraced_ft;
            while y < h - 1e-6 {
                items.push(line([-1.5 * w, y], [1.5 * w, y], Stroke::Outline));
                y += i.weak_unbraced_ft;
            }
            items.push(note("braced", [0.0, -0.12 * h], format!("weak axis braced every {} ft", trim(i.weak_unbraced_ft)), ts, Anchor::Middle));
        }
    }
    if part != Part::Height {
        // The load on the cap, at its eccentricity.
        let e_ft = (i.ecc_in / 12.0).min(1.5 * w);
        // How much P is belongs to the axial loads.
        let p_text = match r {
            Some(r) if part == Part::All => match worst_axial(&r.combos) {
                Some(c) => format!("P = {} lb, {}", n0(c.p), c.name),
                None => "P".to_string(),
            },
            _ => "P".to_string(),
        };
        items.push(Item::Arrow { id: "ecc".into(), at: [e_ft, h + 0.05 * h], dir: [0.0, -0.15 * h], text: p_text, input: Some("/ecc_in".into()) });
        if i.ecc_in > 0.0 {
            items.push(note("e", [e_ft + 0.1 * h, h + 0.1 * h], format!("e = {} in", trim(i.ecc_in)), ts, Anchor::Start));
        }
        if i.ecc_weak_in > 0.0 {
            items.push(note("e2", [e_ft + 0.1 * h, h + 0.15 * h], format!("and {} in the weak way", trim(i.ecc_weak_in)), ts, Anchor::Start));
        }
        // Wind on the face.
        if i.wind_psf > 0.0 {
            for k in 1..5 {
                let y = h * k as f64 / 5.0;
                items.push(Item::Arrow { id: format!("w{k}"), at: [-w / 2.0, y], dir: [0.08 * h, 0.0], text: String::new(), input: None });
            }
            items.push(note("wind", [-w / 2.0 - 0.1 * h, 0.92 * h], format!("wind {} psf × {} ft", trim(i.wind_psf), trim(i.wind_width_ft)), ts, Anchor::End));
        }
    }
    // The whole column also says what it is and what holds it down.
    if let (Part::All, Some(r)) = (part, r) {
        items.push(note("member", [w / 2.0 + 0.15 * h, 0.38 * h], r.section.label.clone(), ts, Anchor::Start));
        let base = match (&r.post_base, r.uplift_lb > 0.0) {
            (Some(b), true) if b.up > b.up_allow => format!("{} short: {} lb up", b.model, n0(r.uplift_lb)),
            (Some(b), true) => format!("{}, holds {} lb up", b.model, n0(r.uplift_lb)),
            (Some(b), false) => b.model.clone(),
            (None, true) => format!("holds {} lb up", n0(r.uplift_lb)),
            (None, false) => String::new(),
        };
        if !base.is_empty() {
            items.push(note("post-base", [w / 2.0 + 0.15 * h, 0.06 * h], base, ts, Anchor::Start));
        }
    }
    Sketch { items, warnings: Vec::new(), ..Default::default() }
}

/// The cross-section, plies drawn, with b and d and the buckling axis.
pub fn section(i: &WoodColumnInput, r: Option<&WoodColumnResult>) -> Sketch {
    let Some(r) = r else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the section.".into()], ..Default::default() };
    };
    let (b, d) = (r.section.b, r.section.d);
    let plies = if i.kind == ColumnKind::BuiltUp { i.plies.round().max(1.0) as usize } else { 1 };
    let pw = b / plies as f64;
    let mut items: Vec<Item> = (0..plies)
        .map(|k| rect(format!("ply-{k}"), k as f64 * pw, 0.0, (k + 1) as f64 * pw, d, Fill::Structure))
        .collect();
    let s = b.max(d);
    let ts = 0.07 * s;
    items.push(Item::Dim { id: "b".into(), a: [0.0, 0.0], b: [b, 0.0], offset: -0.15 * s, text: format!("b = {b:.3} in"), input: Some("/width_in".into()) });
    items.push(Item::Dim { id: "d".into(), a: [b, 0.0], b: [b, d], offset: -0.2 * s, text: format!("d = {d:.3} in"), input: Some("/depth_in".into()) });
    // The axis it buckles about, dashed through the centre.
    let weak = r.factors.buckles == "weak";
    if weak {
        items.push(line([b / 2.0, -0.04 * s], [b / 2.0, d + 0.04 * s], Stroke::Hidden));
    } else {
        items.push(line([-0.04 * s, d / 2.0], [b + 0.04 * s, d / 2.0], Stroke::Hidden));
    }
    items.push(note("label", [b / 2.0, d + 0.36 * s], r.section.label.clone(), ts, Anchor::Middle));
    items.push(note(
        "axis",
        [b / 2.0, d + 0.22 * s],
        format!(
            "buckles about {}: ℓe/d = {:.1}{}",
            // A square post braced alike both ways has no weaker axis.
            if (r.factors.slender_strong - r.factors.slender_weak).abs() < 1e-9 && r.factors.kf_weak == 1.0 { "either axis".to_string() } else { format!("the {} axis", r.factors.buckles) },
            if weak { r.factors.slender_weak } else { r.factors.slender_strong },
            if r.factors.kf < 1.0 { format!(", Kf = {}", r.factors.kf) } else { String::new() }
        ),
        ts * 0.8,
        Anchor::Middle,
    ));
    Sketch { items, warnings: vec![], ..Default::default() }
}

/// The face of a built-up column at its end, with the nails or bolts that
/// join the plies.
pub fn fastening(r: &WoodColumnResult) -> Sketch {
    let Some(j) = &r.joined else {
        return Sketch { items: vec![], warnings: vec!["Not a built-up column.".into()], ..Default::default() };
    };
    let d = r.section.d;
    let top = j.end + 2.5 * j.spacing;
    let mut items = vec![rect("face".into(), 0.0, 0.0, d, top, Fill::Structure)];
    let dot = 0.18;
    let across: Vec<f64> = if j.rows == 2 { vec![j.edge, d - j.edge] } else { vec![d * 0.4, d * 0.6] };
    for k in 0..3 {
        let y = j.end + k as f64 * j.spacing;
        // Two rows side by side; one row staggers about the middle.
        for (n, x) in across.iter().enumerate().filter(|(n, _)| j.rows == 2 || n % 2 == k % 2) {
            items.push(rect(format!("f-{k}-{n}"), x - dot, y - dot, x + dot, y + dot, Fill::Concrete));
        }
    }
    items.push(Item::Dim { id: "end".into(), a: [0.0, 0.0], b: [0.0, j.end], offset: 2.0, text: format!("{} in end", trim(j.end)), input: None });
    items.push(Item::Dim { id: "spacing".into(), a: [0.0, j.end], b: [0.0, j.end + j.spacing], offset: 2.0, text: format!("{} in most", trim(j.spacing)), input: None });
    if j.rows == 2 {
        items.push(Item::Dim { id: "rows".into(), a: [j.edge, 0.0], b: [d - j.edge, 0.0], offset: -1.5, text: format!("{} in", trim(j.row_gap)), input: None });
    }
    items.push(note("what", [d / 2.0, top + 0.8], j.fastener.clone(), 0.8, Anchor::Middle));
    Sketch { items, warnings: vec![], ..Default::default() }
}

/// P′ (D + L, CD = 1.0) against height for this section, the service load
/// as a line, and the column as a dot.
pub fn capacity(i: &WoodColumnInput, r: Option<&WoodColumnResult>) -> Sketch {
    let Some(r) = r else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the capacity curve.".into()], ..Default::default() };
    };
    let h_max = (i.height_ft * 2.0).max(16.0).min(40.0);
    let pts: Vec<(f64, f64)> = (1..=30)
        .filter_map(|k| {
            let h = h_max * k as f64 / 30.0;
            let mut t = i.clone();
            t.height_ft = h;
            if t.weak_unbraced_ft > h {
                t.weak_unbraced_ft = 0.0;
            }
            check_column(&t).ok().map(|x| (h, x.p_allow_lb / 1000.0))
        })
        .collect();
    let p_max = pts.iter().map(|p| p.1).fold(0.0, f64::max).max(1.0);
    let (wd, ht) = (10.0, 6.0);
    let sx = |h: f64| h / h_max * wd;
    let sy = |p: f64| p / p_max * ht;
    let ts = 0.28;
    let mut items = vec![line([0.0, 0.0], [wd, 0.0], Stroke::Outline), line([0.0, 0.0], [0.0, ht], Stroke::Outline)];
    // Flat from zero height to the first point: a short post crushes at Fc*.
    let mut poly = vec![[0.0, 0.0], [0.0, pts.first().map(|p| sy(p.1)).unwrap_or(0.0)]];
    poly.extend(pts.iter().map(|p| [sx(p.0), sy(p.1)]));
    poly.push([sx(h_max), 0.0]);
    items.push(Item::Region { id: "curve".into(), points: poly, fill: Fill::Diagram });
    let demand = (r.by_case[0] + r.by_case[1]) / 1000.0;
    if demand > 0.0 {
        items.push(line([0.0, sy(demand)], [wd, sy(demand)], Stroke::Hidden));
        items.push(note("demand", [wd, sy(demand) + 0.15], format!("D + L = {demand:.1} kips"), ts, Anchor::End));
    }
    let here = r.p_allow_lb / 1000.0;
    let (x, y) = (sx(i.height_ft.min(h_max)), sy(here));
    items.push(Item::Region { id: "you".into(), points: vec![[x - 0.12, y], [x, y + 0.12], [x + 0.12, y], [x, y - 0.12]], fill: Fill::Structure });
    items.push(note("you-t", [x + 0.2, y + 0.2], format!("{} ft: P′ = {:.1} kips", trim(i.height_ft), here), ts, Anchor::Start));
    if r.max_height_ft > 0.0 && r.max_height_ft < h_max {
        let xm = sx(r.max_height_ft);
        items.push(line([xm, 0.0], [xm, ht], Stroke::Hidden));
        items.push(note("max", [xm, ht + 0.15], format!("tallest that passes {:.2} ft", r.max_height_ft), ts, Anchor::Middle));
    }
    for k in 0..=4 {
        let h = h_max * k as f64 / 4.0;
        items.push(note(&format!("hx{k}"), [sx(h), -0.4], format!("{} ft", trim(h)), ts, Anchor::Middle));
        let p = p_max * k as f64 / 4.0;
        items.push(note(&format!("py{k}"), [-0.15, sy(p)], format!("{p:.0}"), ts, Anchor::End));
    }
    items.push(note("ylabel", [0.0, ht + 0.5], "P′ kips (D + L, CD = 1.0)".into(), ts, Anchor::Start));
    Sketch { items, warnings: vec![], ..Default::default() }
}

/// Axial load by case.
pub fn loads(_i: &WoodColumnInput, r: Option<&WoodColumnResult>) -> Sketch {
    axial_bars(r.map(|r| &r.by_case))
}

/// Service axial load by case (D, L, S, Lr, W, E; lb), a bar for each.
pub(crate) fn axial_bars(by_case: Option<&[f64; 6]>) -> Sketch {
    let Some(by_case) = by_case else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to list the loads.".into()], ..Default::default() };
    };
    let pmax = by_case.iter().copied().map(f64::abs).fold(0.0, f64::max).max(1.0);
    let mut items = Vec::new();
    let names = ["D", "L", "S", "Lr", "W", "E"];
    // Only the cases there are, side by side.
    for (n, (k, v)) in by_case.iter().enumerate().filter(|(_, v)| **v != 0.0).enumerate() {
        let x = n as f64 * 1.5;
        let hgt = 4.0 * v.abs() / pmax;
        items.push(rect(format!("bar-{k}"), x, 0.0, x + 1.0, hgt, Fill::Diagram));
        items.push(note(&format!("n-{k}"), [x + 0.5, -0.4], names[k].into(), 0.3, Anchor::Middle));
        items.push(note(&format!("v-{k}"), [x + 0.5, hgt + 0.15], format!("{} lb", n0(*v)), 0.25, Anchor::Middle));
    }
    if items.is_empty() {
        return Sketch { items, warnings: vec!["No axial load yet.".into()], ..Default::default() };
    }
    Sketch { items, warnings: vec![], ..Default::default() }
        .tinted("bar-0", LoadKind::Dead)
        .tinted("bar-1", LoadKind::Live)
        .tinted("bar-2", LoadKind::Snow)
        .tinted("bar-3", LoadKind::RoofLive)
        .tinted("bar-4", LoadKind::Wind)
        .tinted("bar-5", LoadKind::Seismic)
}

fn trim(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 { format!("{x:.0}") } else { format!("{x:.2}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wood_column::schema;
    use serde_json::json;
    use crate::wood_column::WoodColumnCalc;
    use ses_calc::Method;

    #[test]
    fn every_schema_path_exists_and_every_sketch_is_drawn() {
        let s = schema();
        let blank = serde_json::to_value(WoodColumnInput::default()).unwrap();
        assert!(s.validate(&blank).is_empty(), "{:?}", s.validate(&blank));
        let pictures = views(&WoodColumnInput::default());
        for g in &s.groups {
            if let Some(id) = &g.view {
                assert!(pictures.iter().any(|v| v.id == *id), "{id}");
            }
        }
        for spec in &s.inputs {
            assert!(s.groups.iter().any(|g| g.id == spec.group), "{}", spec.group);
            assert!(spec.path.starts_with("/own/") || blank.pointer(&spec.path).is_some(), "missing {}", spec.path);
            if let Some(id) = &spec.sketch {
                let drawn = pictures.iter().any(|v| v.sketch.items.iter().any(|item| item.id() == Some(id.as_str())));
                assert!(drawn, "sketch {id} is not drawn");
            }
            for d in &spec.drives {
                assert!(GOVERNING.contains(&d.as_str()), "{d}");
            }
        }
        let out = WoodColumnCalc.evaluate(ses_calc::Inputs::new(&blank, &Default::default())).unwrap();
        let labels: Vec<_> = out.governing.iter().map(|g| g.label.clone()).collect();
        assert_eq!(labels, GOVERNING);
        for v in &pictures {
            assert!(v.sketch.bounds().is_some(), "{} is empty", v.id);
        }
    }

    #[test]
    fn choosing_glulam_sets_a_glulam_size() {
        let mut v = serde_json::to_value(WoodColumnInput::default()).unwrap();
        WoodColumnCalc.edit(&mut v, "/kind", json!("glulam"));
        let i: WoodColumnInput = serde_json::from_value(v).unwrap();
        assert_eq!((i.width_in, i.depth_in), (5.125, 6.0));
    }

    /// Every value the engineer may replace has a box, and every box
    /// reaches the check.
    #[test]
    fn every_own_value_has_a_box_that_works() {
        use crate::WoodColumnCalc;
        use ses_calc::Method;
        use ses_wood::column::own::OwnValues;
        let s = schema();
        for (name, ..) in OwnValues::FIELDS {
            assert!(s.input(&format!("/own/{name}")).is_some(), "no box for {name}");
        }
        for spec in s.inputs.iter().filter(|i| i.path.starts_with("/own/") && i.path != "/own/why") {
            let mut v = WoodColumnCalc.blank();
            WoodColumnCalc.edit(&mut v, &spec.path, json!(0.5));
            let i: WoodColumnInput = serde_json::from_value(v.clone()).unwrap();
            assert_eq!(v.pointer(&spec.path), Some(&json!(0.5)), "{}", spec.path);
            assert_eq!(i.own_now(), i.own, "{} goes with the member it was typed for", spec.path);
        }
    }

    /// Typing in a box lights the checks it moves, and no check moves that
    /// the box does not name.
    #[test]
    fn a_box_names_every_check_it_moves() {
        use ses_wood::column::own::OwnValues;
        let schema = super::super::schema();
        let loaded = WoodColumnInput { wet: true, ecc_in: 1.0, wind_psf: 25.0, wind_width_ft: 3.0, ..WoodColumnInput::default() };
        let ratios = |i: &WoodColumnInput| super::super::governing(&check_column(i).expect("a column"));
        let base = ratios(&loaded);
        for (name, ..) in OwnValues::FIELDS {
            let spec = schema.input(&format!("/own/{name}")).unwrap_or_else(|| panic!("{name} has no box"));
            let Some(a) = ses_wood::column::own::assumed(&loaded).into_iter().find(|a| a.name == *name) else { continue };
            let mut typed = serde_json::to_value(&loaded).expect("json");
            typed["own"] = serde_json::json!({ *name: a.value * 0.9 });
            let mut i: WoodColumnInput = serde_json::from_value(typed).expect("an input");
            i.claim(name);
            for (g, b) in ratios(&i).iter().zip(&base) {
                assert!((g.ratio - b.ratio).abs() < 1e-9 || spec.drives.contains(&g.label), "{name} moves {}", g.label);
            }
        }
    }
}
