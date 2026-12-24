//! The pictures in the wood shear wall's cards: the wall's elevation with
//! its piers and openings, and the loads on it.

use ses_calc::sketch::{Fill, Item, LoadKind, Sketch, Stroke, Unit, View};
use ses_wood::shearwall::{Geometry, Transfer, WoodShearwallInput, applied_story};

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
        label(format!("strap{}", x.opening_index), [mid, (o.sill_ft + head) / 2.0], format!("strap {:.0} lb", x.left_lb.max(x.right_lb)));
    }
    View {
        id: "transfer".into(),
        title: "Unit shear in the piers and above and below the openings, and the larger strap at each opening's corners".into(),
        sketch: Sketch { items, ..Default::default() }.in_units(Unit::Feet),
    }
}

pub fn views(i: &WoodShearwallInput) -> Vec<View> {
    vec![
        View { id: "elevation".into(), title: "Elevation: the piers are the full-height pieces".into(), sketch: elevation(i).in_units(Unit::Feet) },
        View {
            id: "loads".into(),
            title: "Loads on the wall, strength level".into(),
            sketch: loads(i).tinted("wind", LoadKind::Wind).tinted("seismic", LoadKind::Seismic).tinted("dead", LoadKind::Dead),
        },
    ]
}
