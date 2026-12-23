//! Inputs and pictures for the crane pad: one pod each for the load, the
//! pad and the ground, each with a picture of what its inputs mean.

use serde_json::Value;
use ses_calc::schema::{Group, InputSpec, Kind, Schema};
use ses_calc::sketch::{Anchor, Fill, Item, Sketch, Stroke, View};
use ses_calc::units::Dim;

use crate::{CranePadInput, evaluate_crane_pad};

const GOVERNING: &[&str] = &["Bearing"];

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(
        path,
        label,
        group,
        Kind::Number { dim, unit: unit.into(), min: Some(0.0), max: None, optional: true },
    )
    .drives(GOVERNING)
}

pub fn schema() -> Schema {
    Schema {
        one_picture: None,
        loads: Vec::new(),
        named_cells: Vec::new(),
        groups: vec![
            Group::new("load", "Outrigger load").view("load").note(
                "The vertical outrigger reaction from the crane's chart for the lift, as entered: no impact or dynamic factor is added here.",
            ),
            Group::new("pad", "Pad").view("pad").note("Rigid pad, load at its centroid: the pressure is uniform over the whole pad."),
            Group::new("ground", "Ground").view("pressure").note(
                "Allowable bearing from the geotechnical report or the mat supplier. It is used as given, not adjusted for pad size or depth.",
            ),
        ],
        inputs: vec![
            num("/outrigger_reaction_kips", "Outrigger reaction", "load", "kips", Dim::Force).symbol("R").sketch("r"),
            num("/pad_self_weight_kips", "Pad self weight", "load", "kips", Dim::Force).symbol("W_pad").sketch("w"),
            num("/pad_length_ft", "Pad length", "pad", "ft", Dim::Length).symbol("L").sketch("len"),
            num("/pad_width_ft", "Pad width", "pad", "ft", Dim::Length).symbol("W").sketch("wid"),
            num("/allowable_pressure_psf", "Allowable pressure", "ground", "psf", Dim::Pressure).symbol("q_a").sketch("qa"),
        ],
        sketch: false,
        layout: None,
    }
}

fn val(v: &Value, k: &str, d: f64) -> f64 {
    v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite() && *x > 0.0).unwrap_or(d)
}

fn rect(id: &str, x0: f64, y0: f64, x1: f64, y1: f64, fill: Fill) -> Item {
    Item::Region { id: id.into(), points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], fill }
}

/// The three pictures. Missing values draw at a typical size.
pub fn views(input: &Value) -> Vec<View> {
    let l = val(input, "pad_length_ft", 4.0);
    let w = val(input, "pad_width_ft", 4.0);
    let r = input.get("outrigger_reaction_kips").and_then(Value::as_f64);
    let wp = input.get("pad_self_weight_kips").and_then(Value::as_f64).unwrap_or(0.0);
    let qa = input.get("allowable_pressure_psf").and_then(Value::as_f64);
    let result = serde_json::from_value::<CranePadInput>(input.clone())
        .ok()
        .and_then(|i| evaluate_crane_pad(&i).ok());
    let t = (l.max(w) * 0.05).max(0.2); // pad thickness drawn
    let kips = |v: Option<f64>| v.map(|x| format!("{x:.1} kips")).unwrap_or_else(|| "—".into());

    // Elevation: outrigger float on the pad on the ground.
    let mut load = Sketch::default();
    let g = -t;
    load.items.push(rect("soil", -0.4 * l, g - 0.35 * l, 1.4 * l, g, Fill::Soil));
    load.items.push(Item::Line { a: [-0.4 * l, g], b: [1.4 * l, g], stroke: Stroke::Ground });
    load.items.push(rect("padel", 0.0, g, l, 0.0, Fill::Concrete));
    let fw = l * 0.22;
    load.items.push(rect("float", l / 2.0 - fw / 2.0, 0.0, l / 2.0 + fw / 2.0, t * 0.6, Fill::Structure));
    load.items.push(rect("jack", l / 2.0 - fw * 0.15, t * 0.6, l / 2.0 + fw * 0.15, 0.45 * l, Fill::Structure));
    load.items.push(Item::Arrow {
        id: "r".into(),
        at: [l / 2.0, 0.47 * l],
        dir: [0.0, -0.3 * l],
        text: format!("R = {}", kips(r)),
        input: Some("/outrigger_reaction_kips".into()),
    });
    load.items.push(Item::Label {
        id: "w".into(),
        at: [0.2 * l, -t / 2.0 + 0.12 * l],
        text: format!("W_pad = {}", kips(Some(wp))),
        input: Some("/pad_self_weight_kips".into()),
    });
    load.items.push(Item::Dim { id: "lenel".into(), a: [0.0, g], b: [l, g], offset: -0.12 * l, text: format!("L = {l:.2} ft"), input: Some("/pad_length_ft".into()) });

    // Plan: the pad with its dimensions and the float at the centroid.
    let mut pad = Sketch::default();
    pad.items.push(rect("padpl", 0.0, 0.0, l, w, Fill::Concrete));
    pad.items.push(rect("floatpl", l / 2.0 - fw / 2.0, w / 2.0 - fw / 2.0, l / 2.0 + fw / 2.0, w / 2.0 + fw / 2.0, Fill::Structure));
    pad.items.push(Item::Dim { id: "len".into(), a: [0.0, 0.0], b: [l, 0.0], offset: -0.12 * l.max(w), text: format!("L = {l:.2} ft"), input: Some("/pad_length_ft".into()) });
    pad.items.push(Item::Dim { id: "wid".into(), a: [l, 0.0], b: [l, w], offset: -0.12 * l.max(w), text: format!("W = {w:.2} ft"), input: Some("/pad_width_ft".into()) });
    pad.items.push(Item::Note {
        id: "area".into(),
        at: [l / 2.0, w * 0.18],
        text: format!("A = {:.1} ft²", l * w),
        size: 0.05 * l.max(w),
        anchor: Anchor::Middle,
    });

    // Pressure: the uniform bearing block against the allowable line.
    let mut pressure = Sketch::default();
    pressure.items.push(rect("padp", 0.0, 0.0, l, t, Fill::Concrete));
    let q = result.as_ref().map(|r| r.applied_pressure_psf);
    let scale = 0.45 * l / q.unwrap_or(1.0).max(qa.unwrap_or(1.0)).max(1.0);
    let qh = q.unwrap_or(0.0) * scale;
    if qh > 0.0 {
        pressure.items.push(rect("q", 0.0, -qh, l, 0.0, Fill::Diagram));
        for k in 0..5 {
            let x = l * (0.1 + 0.2 * k as f64);
            pressure.items.push(Item::Arrow { id: format!("qa{k}"), at: [x, 0.0], dir: [0.0, qh * 0.8], text: String::new(), input: None });
        }
        pressure.items.push(Item::Note {
            id: "qtext".into(),
            at: [l / 2.0, -qh / 2.0],
            text: format!("q = {:.0} psf", q.unwrap_or(0.0)),
            size: 0.05 * l,
            anchor: Anchor::Middle,
        });
    }
    if let Some(a) = qa {
        let y = -a * scale;
        pressure.items.push(Item::Line { a: [-0.15 * l, y], b: [1.15 * l, y], stroke: Stroke::Hidden });
        pressure.items.push(Item::Label { id: "qa".into(), at: [1.15 * l, y - 0.06 * l], text: format!("q_a = {a:.0} psf"), input: Some("/allowable_pressure_psf".into()) });
    }
    if q.is_none() {
        pressure.warnings.push("Enter every value to draw the pressure.".into());
    }

    vec![
        View { id: "load".into(), title: "Outrigger on the pad (elevation)".into(), sketch: load },
        View { id: "pad".into(), title: "Pad (plan)".into(), sketch: pad },
        View { id: "pressure".into(), title: "Bearing pressure against the allowable".into(), sketch: pressure },
    ]
}
