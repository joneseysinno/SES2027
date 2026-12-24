//! The pictures in the wood shear wall's cards: the wall's elevation with
//! its piers and openings, and the loads on it.

use ses_calc::sketch::{Anchor, Fill, Item, LoadKind, Sketch, Stroke, Unit, View, text_width};
use ses_wood::shearwall::{wall_name, Geometry, Transfer, WoodShearwallInput, WoodShearwallResult, applied_story};

fn rect(id: String, x0: f64, y0: f64, x1: f64, y1: f64, fill: Fill) -> Item {
    Item::Region { id, points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], fill }
}

fn ft(v: f64) -> String {
    if (v - v.round()).abs() < 1e-6 { format!("{v:.0}'") } else { format!("{v:.1}'") }
}

fn wall(i: &WoodShearwallInput) -> (Vec<Item>, f64, f64) {
    let (l, h) = (i.length_ft.max(1.0), i.height_ft.max(1.0));
    let mut items = vec![rect("wall".into(), 0.0, 0.0, l, h, Fill::Structure)];
    for (k, o) in i.openings.iter().enumerate() {
        items.push(rect(format!("opening{k}"), o.x_ft, o.sill_ft, o.x_ft + o.width_ft, (o.sill_ft + o.height_ft).min(h), Fill::Opening));
    }
    items.push(Item::Line { a: [-0.06 * l, 0.0], b: [1.06 * l, 0.0], stroke: Stroke::Ground });
    (items, l, h)
}

/// The wall as built: openings, and the piers between them.
fn elevation(i: &WoodShearwallInput) -> Sketch {
    let (mut items, l, h) = wall(i);
    let s = l.max(h);
    let mut warnings = Vec::new();
    let geom = Geometry { length_ft: i.length_ft, height_ft: i.height_ft, openings: i.openings.clone() };
    match geom.piers() {
        // With no opening the only pier is the wall, and L says its width.
        Ok(piers) if !i.openings.is_empty() => {
            for p in piers {
                items.push(Item::Dim { id: format!("pier{}", p.index), a: [p.x_ft, h], b: [p.x_ft + p.width_ft, h], offset: 0.06 * s, text: ft(p.width_ft), input: None });
            }
        }
        Ok(_) => {}
        Err(e) => warnings.push(e.to_string()),
    }
    items.push(Item::Dim { id: "L".into(), a: [0.0, 0.0], b: [l, 0.0], offset: -0.08 * s, text: format!("L = {}", ft(l)), input: Some("/length_ft".into()) });
    items.push(Item::Dim { id: "h".into(), a: [0.0, 0.0], b: [0.0, h], offset: 0.08 * s, text: format!("h = {}", ft(h)), input: Some("/height_ft".into()) });
    Sketch { items, warnings, ..Default::default() }
}

/// The story shear along the top plate and the dead load on it.
fn loads(i: &WoodShearwallInput) -> Sketch {
    let (mut items, l, h) = wall(i);
    let s = l.max(h);
    let (wind, seismic, dead) = applied_story(i);
    let n = |v: f64| format!("{v:.0}");
    let mut arrow = |id: &str, y: f64, text: String| {
        items.push(Item::Arrow { id: id.into(), at: [0.0, y], dir: [0.16 * s, 0.0], text, input: None });
    };
    if wind != 0.0 {
        arrow("wind", h, format!("W {} lb", n(wind)));
    }
    if seismic != 0.0 {
        arrow("seismic", h - 0.16 * s, format!("E {} lb", n(seismic)));
    }
    if dead != 0.0 {
        items.push(rect("dead-block".into(), 0.0, h + 0.02 * s, l, h + 0.1 * s, Fill::Diagram));
        items.push(Item::Label { id: "dead-label".into(), at: [l / 2.0, h + 0.15 * s], text: format!("D {} plf", n(dead)), input: None });
    }
    let warnings = if wind == 0.0 && seismic == 0.0 { vec!["No wind or seismic on the wall.".into()] } else { Vec::new() };
    Sketch { items, warnings, ..Default::default() }
}

/// The wall as built, for the steps that work from its shape.
pub fn built(i: &WoodShearwallInput) -> View {
    View { id: "elevation".into(), title: "The wall and its piers".into(), sketch: elevation(i).in_units(Unit::Feet) }
}

/// Force transfer: the unit shear in each part, and the straps' force at the
/// corners of each opening.
pub fn transfer_view(i: &WoodShearwallInput, t: &Transfer) -> View {
    let (mut items, l, h) = wall(i);
    let s = l.max(h);
    let geom = Geometry { length_ft: i.length_ft, height_ft: i.height_ft, openings: i.openings.clone() };
    let mut label = |id: String, at: [f64; 2], text: String| items.push(Item::Label { id, at, text, input: None });
    for (p, v) in geom.piers().unwrap_or_default().iter().zip(&t.pier_plf) {
        label(format!("pier{}", p.index), [p.x_ft + p.width_ft / 2.0, h / 2.0], format!("{v:.0} plf"));
    }
    for x in &t.straps {
        let Some(o) = i.openings.get(x.opening_index) else { continue };
        let mid = o.x_ft + o.width_ft / 2.0;
        let head = (o.sill_ft + o.height_ft).min(h);
        let y = if h - head > 0.05 * s { (h + head) / 2.0 } else { o.sill_ft / 2.0 };
        label(format!("band{}", x.opening_index), [mid, y], format!("{:.0} plf", t.band_plf));
        label(format!("strap{}", x.opening_index), [mid, (o.sill_ft + head) / 2.0], format!("strap {:.0} lb", x.left_lb.abs().max(x.right_lb.abs())));
    }
    View {
        id: "transfer".into(),
        title: "Unit shear in the piers and above and below the openings, and the larger strap at each opening's corners".into(),
        sketch: Sketch { items, ..Default::default() }.in_units(Unit::Feet),
    }
}

/// Each pier's part of the line's shear, and the one movement they share.
pub fn share_view(i: &WoodShearwallInput, r: &WoodShearwallResult) -> View {
    let mut sketch = elevation(i);
    let geom = Geometry { length_ft: i.length_ft, height_ft: i.height_ft, openings: i.openings.clone() };
    let wind = r.v_wind_plf / r.v_allow_wind_plf.max(1e-9) >= r.v_seismic_plf / r.v_allow_seismic_plf.max(1e-9);
    let size = 0.035 * i.length_ft.max(i.height_ft);
    let mut moved = 0.0_f64;
    for (p, f) in geom.piers().unwrap_or_default().iter().zip(&r.piers) {
        let (part, by) = if wind { (f.share_wind, f.move_wind_in) } else { (f.share_seismic, f.move_seismic_in) };
        moved = moved.max(by);
        sketch.items.push(Item::Note { id: format!("share{}", p.index), at: [p.x_ft + p.width_ft / 2.0, i.height_ft / 2.0], text: format!("{:.0}%", part * 100.0), size, anchor: Anchor::Middle });
    }
    View {
        id: "shares".into(),
        title: format!("Each pier's part of the {} shear (ASD) by stiffness{}; every pier moves {moved:.3} in{}", if wind { "wind" } else { "seismic" }, if i.method == ses_wood::shearwall::DesignMethod::Perforated { ", beside the code's uniform check" } else { "" }, if wind { "" } else { " at strength level" }),
        sketch: sketch.in_units(Unit::Feet),
    }
}

/// The sub-region beside each corner that takes the strap's force, with the
/// strap over the corner.
pub fn strap_view(i: &WoodShearwallInput, r: &WoodShearwallResult) -> View {
    let (mut items, l, h) = wall(i);
    let s = l.max(h);
    let size = 0.028 * s;
    for (n, z) in r.strap_zones.iter().enumerate() {
        let Some(o) = i.openings.get(z.opening_index) else { continue };
        let reach = z.reach_in / 12.0;
        let (corner, out) = if z.left { (o.x_ft, -1.0) } else { (o.x_ft + o.width_ft, 1.0) };
        let (x0, x1) = (corner.min(corner + out * reach), corner.max(corner + out * reach));
        let head = (o.sill_ft + o.height_ft).min(h);
        // One strap across the pier: drawn once.
        if !(z.across && z.left) {
            items.push(rect(format!("zone{n}"), x0, 0.0, x1, h, Fill::Diagram));
            // Its shear, where the strip is wide enough to write in.
            let text = format!("{:.0}", z.beside_plf);
            if x1 - x0 > 1.8 * text_width(&text, size) {
                items.push(Item::Note { id: format!("beside{n}"), at: [(x0 + x1) / 2.0, (o.sill_ft + head) / 2.0], text, size, anchor: Anchor::Middle });
            }
            items.push(Item::Dim { id: format!("reach{n}"), a: [x0, h], b: [x1, h], offset: 0.05 * s, text: format!("{:.0}\"", z.reach_in), input: Some("/strap_reach_in".into()) });
        }
        // The strap: the sub-region, and as far again over the opening's edge
        // as its own nails take.
        let back = corner - out * z.need_strap_ft.min(o.width_ft / 2.0);
        for y in [(head < h - 1e-6).then_some(head), (o.sill_ft > 1e-6).then_some(o.sill_ft)].into_iter().flatten() {
            items.push(Item::Line { a: [back, y], b: [corner + out * reach, y], stroke: Stroke::Tie });
        }
        let y = (o.sill_ft + head) / 2.0 + if z.left { 0.8 } else { -0.8 } * size;
        items.push(Item::Note { id: format!("force{n}"), at: [o.x_ft + o.width_ft / 2.0, y], text: if z.left { format!("← {:.0}", z.force_lb) } else { format!("{:.0} →", z.force_lb) }, size, anchor: Anchor::Middle });
    }
    for (k, o) in i.openings.iter().enumerate() {
        items.push(Item::Dim { id: format!("opening-width{k}"), a: [o.x_ft, 0.0], b: [o.x_ft + o.width_ft, 0.0], offset: -0.05 * s, text: ft(o.width_ft), input: None });
    }
    let may = r.strap_zones.iter().map(|z| z.allow_plf).fold(f64::INFINITY, f64::min);
    View {
        id: "straps".into(),
        title: format!("Corner straps with blocking behind them (heavy lines), their force in lb, how far both run past the corner, and the sheathing that takes the force (shaded): its shear, of the {may:.0} plf it may carry"),
        sketch: Sketch { items, ..Default::default() }.in_units(Unit::Feet),
    }
}

/// At the corner nearest its limit: the force left in the strap, and the
/// shear the sheathing would carry if strap and blocking stopped there.
pub fn strap_fall_view(r: &WoodShearwallResult) -> Option<View> {
    let z = r.strap_zones.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio))?;
    let (b, s, va) = (z.pier_ft, z.reach_in / 12.0, z.allow_plf);
    if s <= 0.0 || va <= 0.0 || z.force_lb <= 0.0 {
        return None;
    }
    // Two plots over one length, each `t` tall, in feet along the pier.
    let t = 0.32 * b;
    let size = 0.034 * b;
    let floor = 1.5 * t;
    // The shear plot tops out at 2.5 times what the sheathing may carry.
    let top = 2.5 * va;
    let y = |v: f64| floor + t * v / top;
    let line = |a, b, stroke| Item::Line { a, b, stroke };
    let note = |id: &str, at, text: String, anchor| Item::Note { id: id.into(), at, text, size, anchor };
    let mut items = vec![
        rect("room".into(), 0.0, floor, b, floor + t, Fill::Structure),
        rect("taken".into(), 0.0, floor, s, floor + t, Fill::Diagram),
        line([0.0, y(va)], [b, y(va)], Stroke::Tie),
        note("may", [0.98 * b, y(va) + if z.plf_at(b) <= va { 0.8 } else { -0.8 } * size], format!("may carry {va:.0} plf"), Anchor::End),
    ];
    // From where the curve comes onto the plot to the far edge.
    let on = z.taken_lb.max(1.0) / top;
    let from = (1..=400).map(|k| b * k as f64 / 400.0).find(|x| z.plf_at(*x) <= top).unwrap_or(b).max(on.min(b));
    let at = |k: usize| from + (b - from) * k as f64 / 40.0;
    items.extend((0..40).map(|k| line([at(k), y(z.plf_at(at(k)).min(top))], [at(k + 1), y(z.plf_at(at(k + 1)).min(top))], Stroke::Outline)));
    items.push(line([s, 0.0], [s, floor + t], Stroke::Hidden));
    let v = z.plf_at(s);
    items.push(note("shear", [0.0, floor + t + 0.6 * size], format!("Sheathing shear with both {:.0} in long: {v:.0} plf", z.reach_in), Anchor::Start));
    // The strap's force, falling to nothing (or to the next opening's).
    let end = z.left_in_strap(s);
    let most = z.force_lb.max(end.abs());
    let (low, tall) = if end < -1e-6 { (0.5 * t, 0.5 * t) } else { (0.0, t) };
    let f = |lb: f64| low + tall * lb / most;
    items.push(Item::Region { id: "force".into(), points: vec![[0.0, low], [0.0, f(z.force_lb)], [s, f(end)], [s, low]], fill: Fill::Diagram });
    items.push(line([0.0, low], [b, low], Stroke::Outline));
    items.push(note("left", [0.0, t + 0.6 * size], match z.across {
        true => format!("Force in the strap: {:.0} lb, to {:.0} lb the other way", z.force_lb, end.abs()),
        false => format!("Force left in the strap: {:.0} lb to 0", z.force_lb),
    }, Anchor::Start));
    items.push(Item::Dim { id: "both".into(), a: [0.0, 0.0], b: [s, 0.0], offset: -0.05 * b, text: format!("strap and blocking {:.0}\"", z.reach_in), input: Some("/strap_reach_in".into()) });
    items.push(Item::Dim { id: "pier".into(), a: [0.0, 0.0], b: [b, 0.0], offset: -0.14 * b, text: format!("pier {:.0}\"", b * 12.0), input: None });
    let side = if z.left { "left" } else { "right" };
    let ends = if z.is_down() { "the sheathing can take it" } else { "still too much for the sheathing" };
    Some(View { id: "strap-fall".into(), title: format!("Opening {} {side}, {}: how the force falls past the corner; {ends}", z.opening_index + 1, z.load), sketch: Sketch { items, ..Default::default() }.in_units(Unit::Feet) })
}

/// Every wall of the line, side by side at its own height, with its part of
/// the shear once it is known.
pub fn line_view(i: &WoodShearwallInput, r: Option<&WoodShearwallResult>) -> View {
    const GAP: f64 = 0.16;
    let mut all = vec![(i.length_ft.max(1.0), i.height_ft.max(1.0), i.openings.iter().map(|o| [o.x_ft, o.sill_ft, o.width_ft, o.height_ft]).collect::<Vec<_>>())];
    for (k, w) in i.line_walls.iter().enumerate() {
        let holes = i.line_openings.iter().filter(|o| o.wall as usize == k + 1).map(|o| [o.x_ft, o.sill_ft, o.width_ft, o.height_ft]).collect();
        all.push((w.length_ft.max(1.0), w.height_ft.max(1.0), holes));
    }
    let total: f64 = all.iter().map(|w| w.0).sum();
    let (gap, tall) = (GAP * total, all.iter().map(|w| w.1).fold(0.0, f64::max));
    let end = total + gap * (all.len() - 1) as f64;
    let s = end.max(tall);
    let size = 0.028 * s;
    let line = r.and_then(|r| r.line.as_ref());
    let wind = line.is_some_and(|l| {
        let most = |of: fn(&ses_wood::shearwall::WallOfLine) -> f64| l.walls.iter().map(of).sum::<f64>();
        most(|p| p.wind_lb) > 0.0 && r.is_some_and(|r| r.v_wind_plf / r.v_allow_wind_plf.max(1e-9) >= r.v_seismic_plf / r.v_allow_seismic_plf.max(1e-9))
    });
    let (mut items, mut x) = (Vec::new(), 0.0);
    for (k, (l, h, holes)) in all.iter().enumerate() {
        items.push(rect(format!("wall{k}"), x, 0.0, x + l, *h, Fill::Structure));
        for (n, o) in holes.iter().enumerate() {
            items.push(rect(format!("wall{k}-opening{n}"), x + o[0], o[1], x + o[0] + o[2], (o[1] + o[3]).min(*h), Fill::Opening));
        }
        items.push(Item::Dim { id: format!("wall{k}-length"), a: [x, 0.0], b: [x + l, 0.0], offset: -0.05 * s, text: ft(*l), input: None });
        items.push(Item::Dim { id: format!("wall{k}-height"), a: [x, 0.0], b: [x, *h], offset: 0.02 * s, text: ft(*h), input: None });
        let part = line.and_then(|p| p.walls.get(k)).map(|p| if wind { p.share_wind } else { p.share_seismic });
        let text = part.map_or(wall_name(k), |p| format!("{}: {:.0}%", wall_name(k), p * 100.0));
        items.push(Item::Note { id: format!("wall{k}-share"), at: [x + l / 2.0, h + 0.03 * s], text, size, anchor: Anchor::Middle });
        x += l + gap;
    }
    items.push(Item::Line { a: [-0.03 * s, 0.0], b: [end + 0.03 * s, 0.0], stroke: Stroke::Ground });
    let title = match line.and_then(|l| l.walls.first()) {
        Some(p) => format!("Every wall of the line with its part of the {} shear; all move {:.3} in{}. Not in plan position", if wind { "wind" } else { "seismic" }, if wind { p.move_wind_in } else { p.move_seismic_in }, if wind { "" } else { " at strength level" }),
        None => "The walls of the line, not in plan position".into(),
    };
    View { id: "line".into(), title, sketch: Sketch { items, ..Default::default() }.in_units(Unit::Feet) }
}

pub fn views(i: &WoodShearwallInput) -> Vec<View> {
    vec![
        line_view(i, None),
        View { id: "elevation".into(), title: "Elevation: the piers are the full-height pieces".into(), sketch: elevation(i).in_units(Unit::Feet) },
        View {
            id: "loads".into(),
            title: "Loads on the wall, strength level".into(),
            sketch: loads(i).tinted("wind", LoadKind::Wind).tinted("seismic", LoadKind::Seismic).tinted("dead", LoadKind::Dead),
        },
    ]
}
