//! The pictures beside a criteria sheet's worked steps (AGENTS.md rule 19):
//! the design spectrum, the ground elevation factor, the footing in its soil,
//! the building in its height limit, and the loads on a surface to one scale.
//! Roof snow draws its own sections ([`crate::roof_snow`]).

use ses_calc::page_sheet::fmt_num as fmt;
use ses_calc::sketch::{Fill, Item, LoadKind, Sketch, Stroke, View};

use crate::frame::Frame;
use crate::sheet::SheetPod;
use crate::site::{DesignCriteria, SeismicSnapshot, SurfaceLine};

fn label(id: &str, at: [f64; 2], text: impl Into<String>) -> Item {
    Item::Label { id: id.into(), at, text: text.into(), input: None }
}

fn line(a: [f64; 2], b: [f64; 2], stroke: Stroke) -> Item {
    Item::Line { a, b, stroke }
}

fn path(points: &[[f64; 2]], stroke: Stroke) -> Vec<Item> {
    points.windows(2).map(|p| line(p[0], p[1], stroke)).collect()
}

fn view(id: &str, title: &str, items: Vec<Item>) -> View {
    View { id: id.into(), title: title.into(), sketch: Sketch { items, ..Default::default() } }
}

/// The picture for a pod's steps, `None` when the pod has nothing to draw.
pub(crate) fn of_pod(method: &str, pod: &SheetPod, c: &DesignCriteria, frame: &Frame) -> Option<View> {
    match (method, pod.id.as_str()) {
        (crate::SITE_ID, "wind") => Some(elevation_factor(c, frame)),
        (crate::SITE_ID, "seismic") => Some(match &c.motion().values {
            Some(s) if s.sds > 0.0 && s.sd1 > 0.0 => spectrum(s),
            _ => empty_spectrum(),
        }),
        (crate::SITE_ID, "soil") => Some(footing(c)),
        (crate::BUILDING_CRITERIA_ID, "lateral") => Some(system(pod, c)),
        _ => None,
    }
}

/// Design response spectrum (11.4.6): 0.4 SDS rising to SDS at T0, flat to
/// Ts, then SD1 / T.
fn spectrum(s: &SeismicSnapshot) -> View {
    // 2 s across 20, SDS up 8.
    let (sx, sy) = (10.0, 8.0 / s.sds);
    let ts = s.sd1 / s.sds;
    let t0 = 0.2 * ts;
    let end = (3.0 * ts).max(2.0);
    let mut curve = vec![[0.0, 0.4 * s.sds * sy], [t0 * sx, s.sds * sy], [ts * sx, s.sds * sy]];
    for k in 1..=24 {
        let t = ts + (end - ts) * f64::from(k) / 24.0;
        curve.push([t * sx, s.sd1 / t * sy]);
    }
    let mut items = vec![line([0.0, 0.0], [end * sx, 0.0], Stroke::Ground), line([0.0, 0.0], [0.0, 10.0], Stroke::Ground)];
    items.push(line([ts * sx, 0.0], [ts * sx, s.sds * sy], Stroke::Hidden));
    items.push(line([sx, 0.0], [sx, s.sd1 * sy], Stroke::Hidden));
    items.extend(path(&curve, Stroke::Outline));
    items.push(label("sds", [(t0 + ts) / 2.0 * sx, 8.9], format!("SDS {} g", fmt(s.sds))));
    items.push(label("sd1", [sx + 3.0, s.sd1 * sy + 0.9], format!("SD1 {} g at 1 s", fmt(s.sd1))));
    items.push(label("ts", [ts * sx, -1.0], format!("Ts {} s", fmt(ts))));
    items.push(label("period", [end * sx * 0.85, -1.0], "period T, s"));
    view("design-spectrum", "Design response spectrum", items)
}

fn empty_spectrum() -> View {
    let items = vec![
        line([0.0, 0.0], [20.0, 0.0], Stroke::Ground),
        line([0.0, 0.0], [0.0, 10.0], Stroke::Ground),
        label("none", [10.0, 5.0], "No SDS and SD1 yet"),
        label("period", [17.0, -1.0], "period T, s"),
    ];
    view("design-spectrum", "Design response spectrum", items)
}

/// Ke falling with ground elevation (26.9), the site marked on it.
fn elevation_factor(c: &DesignCriteria, frame: &Frame) -> View {
    let zg = c.site.elevation_ft.unwrap_or(0.0);
    let f = c.frame();
    let ke = |z: f64| f.eval("ASCE 7", "Ke", &[("zgr", z)]).map_or(1.0, |v| v.value);
    let _ = frame;
    let top = zg.max(8000.0);
    // 20 across, 10 up; Ke from 0.6.
    let at = |z: f64| [20.0 * z / top, ((ke(z) - 0.6) / 0.4 * 9.0).max(0.0)];
    let curve: Vec<[f64; 2]> = (0..=20).map(|k| at(top * f64::from(k) / 20.0)).collect();
    let mut items = vec![line([0.0, 0.0], [20.0, 0.0], Stroke::Ground), line([0.0, 0.0], [0.0, 10.0], Stroke::Ground)];
    items.extend(path(&curve, Stroke::Outline));
    let p = at(zg);
    items.push(line([p[0], 0.0], p, Stroke::Hidden));
    items.push(label("ke", [p[0] + 2.5, p[1] + 1.0], format!("Ke {}", fmt(ke(zg)))));
    items.push(label("zg", [p[0], -1.0], format!("ground at {} ft", fmt(zg))));
    view("ground-elevation", "Ground elevation factor Ke", items)
}

/// A strip footing below frost depth, with the bearing it may use.
fn footing(c: &DesignCriteria) -> View {
    let frost = c.soil.frost_depth_in.unwrap_or(0.0) / 12.0;
    let bottom = -frost.max(1.5);
    let mut items = vec![
        Item::Region { id: "soil".into(), points: vec![[-5.0, 0.0], [5.0, 0.0], [5.0, bottom - 1.5], [-5.0, bottom - 1.5]], fill: Fill::Soil },
        line([-5.0, 0.0], [5.0, 0.0], Stroke::Ground),
        Item::Region { id: "wall".into(), points: vec![[-0.33, bottom + 0.83], [0.33, bottom + 0.83], [0.33, 0.7], [-0.33, 0.7]], fill: Fill::Concrete },
        Item::Region { id: "footing".into(), points: vec![[-0.83, bottom], [0.83, bottom], [0.83, bottom + 0.83], [-0.83, bottom + 0.83]], fill: Fill::Concrete },
        Item::Arrow { id: "qa".into(), at: [0.0, bottom], dir: [0.0, 1.0], text: format!("qa {} psf", fmt(c.materials.soil_bearing_psf)), input: None },
    ];
    if frost > 0.0 {
        items.push(Item::Dim { id: "frost".into(), a: [-3.0, 0.0], b: [-3.0, bottom], offset: 0.0, text: format!("frost {} in", fmt(12.0 * frost)), input: None });
    }
    view("footing-soil", "Footing below frost depth", items)
}

/// The building's height hn beside the limit for its system.
fn system(pod: &SheetPod, c: &DesignCriteria) -> View {
    let value = |k: &str| pod.lines.iter().find(|l| l.key == k).and_then(|l| l.value);
    let hn = c.building.blocks.iter().map(|b| b.eave_ft).fold(0.0, f64::max);
    let limit = value("building/height_limit").filter(|l| *l > 0.0);
    let (h, wide) = if hn > 0.0 { (hn, hn.max(20.0) * 1.5) } else { (10.0, 30.0) };
    let mut items = vec![
        line([-0.3 * wide, 0.0], [1.5 * wide, 0.0], Stroke::Ground),
        Item::Region { id: "building".into(), points: vec![[0.0, 0.0], [wide, 0.0], [wide, h], [0.0, h]], fill: Fill::Structure },
    ];
    if hn > 0.0 {
        items.push(Item::Dim { id: "hn".into(), a: [wide, 0.0], b: [wide, h], offset: -0.15 * wide, text: format!("hn {} ft", fmt(hn)), input: None });
    }
    if let Some(l) = limit {
        items.push(line([-0.3 * wide, l], [1.5 * wide, l], Stroke::Hidden));
        items.push(label("limit", [0.6 * wide, l + 0.08 * l.max(h)], format!("height limit {} ft", fmt(l))));
    }
    if let Some(r) = value("seismic_building/r") {
        items.push(label("r", [0.5 * wide, 0.5 * h], format!("R {}", fmt(r))));
    }
    view("seismic-system", "Seismic system and its height limit", items)
}

/// Every load of a surface as a bar to one scale, then the two totals.
pub(crate) fn surface_loads(s: &SurfaceLine) -> View {
    let mut bars: Vec<(String, f64, LoadKind)> = vec![("D".into(), s.dead_psf, LoadKind::Dead)];
    let roof_live = s.loads.iter().any(|l| l.symbol == "Lr");
    if s.live_psf > 0.0 && !(roof_live && s.occupancy_label == crate::site::LiveLoadOccupancy::OrdinaryRoof.label()) {
        bars.push(("L".into(), s.live_psf, LoadKind::Live));
    }
    for l in &s.loads {
        let kind = match l.symbol.as_str() {
            "Lr" => LoadKind::RoofLive,
            "S" => LoadKind::Snow,
            "W" => LoadKind::Wind,
            "E" => LoadKind::Seismic,
            _ => LoadKind::Live,
        };
        if let Some(v) = l.psf {
            bars.push((l.symbol.clone(), v, kind));
        }
    }
    for t in [&s.asd, &s.strength].into_iter().flatten() {
        bars.push((t.name.clone(), t.psf, LoadKind::Combined));
    }
    let top = bars.iter().map(|b| b.1).fold(0.0, f64::max).max(1e-9);
    let mut items = vec![line([-0.5, 0.0], [5.0 * bars.len() as f64 - 0.5, 0.0], Stroke::Ground)];
    let mut tints = Vec::new();
    for (k, (name, v, kind)) in bars.iter().enumerate() {
        let (x, h) = (5.0 * k as f64, 8.0 * v / top);
        let id = format!("bar-{k}");
        items.push(Item::Region { id: id.clone(), points: vec![[x, 0.0], [x + 4.0, 0.0], [x + 4.0, h], [x, h]], fill: Fill::Diagram });
        items.push(label(&format!("psf-{k}"), [x + 2.0, h + 0.7], format!("{} psf", fmt(*v))));
        items.push(Item::Note { id: format!("name-{k}"), at: [x + 2.0, -0.7], text: name.clone(), size: 0.42, anchor: Default::default() });
        tints.push((id, *kind));
    }
    let mut v = view(&format!("surface-{}", s.id), &format!("{}: loads", s.name), items);
    v.sketch.loads.extend(tints);
    v
}
