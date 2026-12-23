//! Inputs and pictures for the crane pad: one pod each for the load, the
//! pad and the ground, each with a picture of what its inputs mean.

use serde_json::Value;
use ses_calc::own_form;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema};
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
    let ibc = |loc: &str, title: &str| ClauseRef::new("ibc-2024", loc, title);
    let own = |field, symbol, label, unit, dim| own_form::own(field, symbol, label, "own", unit, dim).drives(GOVERNING);
    Schema {
        one_picture: None,
        loads: Vec::new(),
        named_cells: Vec::new(),
        groups: vec![
            Group::new("load", "Outrigger load").view("load").note(
                "The vertical outrigger reaction from the crane's chart for the lift. It is used as entered unless you set an impact factor below.",
            ),
            Group::new("pad", "Pad").view("pad").note("Rigid pad, load at its centroid unless you set a distance off centre below."),
            Group::new("ground", "Ground").view("pressure").note(
                "Allowable bearing from the geotechnical report or the mat supplier. It is used as given, not adjusted for pad size or depth.",
            ),
            Group::new("own", "Impact, placement and stiffness").note(
                "A blank box shows the value in use and where it comes from. Type in it to use your own; clear it to go back.",
            ),
        ],
        inputs: vec![
            num("/outrigger_reaction_kips", "Outrigger reaction", "load", "kips", Dim::Force)
                .symbol("R")
                .sketch("r")
                .help("The largest vertical force one outrigger puts on its pad during the lift.")
                .example("60 kips, from the outrigger load table or the lift plan at the working radius.")
                .basis("The crane maker's outrigger load chart, or the lift plan.")
                .note("With the boom over a corner, one outrigger can carry most of the crane and the load."),
            num("/pad_self_weight_kips", "Pad self weight", "load", "kips", Dim::Force)
                .symbol("W_pad")
                .sketch("w")
                .help("The weight of the pad or mat. It presses on the ground with the reaction. Blank is zero.")
                .example("4 ft × 4 ft of 12 in timber at 50 pcf: 0.8 kips.")
                .basis("The supplier's data, or volume times unit weight."),
            num("/pad_length_ft", "Pad length", "pad", "ft", Dim::Length)
                .symbol("L")
                .sketch("len")
                .help("The pad's longer side on the ground.")
                .example("4 ft.")
                .basis("The pad on site."),
            num("/pad_width_ft", "Pad width", "pad", "ft", Dim::Length)
                .symbol("W")
                .sketch("wid")
                .help("The pad's other side on the ground. For several timbers side by side, the total width.")
                .example("4 ft. Type L for a square pad.")
                .basis("The pad on site.")
                .picks(&[("L", "L")]),
            num("/allowable_pressure_psf", "Allowable pressure", "ground", "psf", Dim::Pressure)
                .symbol("q_a")
                .sketch("qa")
                .help("The pressure the ground may carry, with its factor of safety already in it.")
                .example("4,000 psf for dense gravel from a geotechnical report.")
                .code(ibc("1806.2", "Presumptive load-bearing values"))
                .note("Look for buried utilities, trenches and basement walls near the pad. A pressure value does not cover them."),
            own("impact", "I", "Impact factor on the reaction", "", Dim::Ratio)
                .help("Multiplies the outrigger reaction, not the pad's weight.")
                .example("1.25 where the lift plan asks for an allowance for hoisting and swinging.")
                .basis("The lift plan or the crane maker. No factor is added by itself, because many charts already have it.")
                .picks(&[("1.0", "1"), ("1.1", "1.1"), ("1.25", "1.25")]),
            own("contact", "eta", "Part of the pad that bears", "", Dim::Ratio)
                .help("The part of the pad's area that presses on the ground. A flexible mat bends, and its far ends carry little.")
                .example("0.7 where the supplier says a long mat works over 70% of its length.")
                .basis("The mat supplier's effective bearing length, or your own mat bending check.")
                .note("1 is a rigid pad. A long timber mat is not rigid, so 1 is not on the safe side for it."),
            own("e_l_ft", "eL", "Load off centre, along L", "ft", Dim::Length)
                .help("How far the outrigger float sits from the middle of the pad, along its length.")
                .example("0.5 ft, or L/12.")
                .basis("Statics: P/A × (1 + 6e/L) while the whole pad bears, a triangle past L/6.")
                .note("The near edge is checked against the full allowable pressure.")
                .picks(&[("L/12", "L/12"), ("L/6", "L/6")]),
            own("e_w_ft", "eW", "Load off centre, along W", "ft", Dim::Length)
                .help("How far the outrigger float sits from the middle of the pad, across its width.")
                .example("0.25 ft, or W/12.")
                .basis("Statics, as for the distance along L.")
                .picks(&[("W/12", "W/12"), ("W/6", "W/6")]),
            own_form::why("own"),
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
    let own = |k: &str| input.pointer(&format!("/own/{k}")).and_then(Value::as_f64).filter(|x| x.is_finite()).unwrap_or(0.0);
    // The float, where it sits on the pad.
    let (cx, cy) = (l / 2.0 + own("e_l_ft").clamp(0.0, l / 2.0), w / 2.0 + own("e_w_ft").clamp(0.0, w / 2.0));
    let mut load = Sketch::default();
    let g = -t;
    load.items.push(rect("soil", -0.4 * l, g - 0.35 * l, 1.4 * l, g, Fill::Soil));
    load.items.push(Item::Line { a: [-0.4 * l, g], b: [1.4 * l, g], stroke: Stroke::Ground });
    load.items.push(rect("padel", 0.0, g, l, 0.0, Fill::Concrete));
    let fw = l * 0.22;
    load.items.push(rect("float", cx - fw / 2.0, 0.0, cx + fw / 2.0, t * 0.6, Fill::Structure));
    load.items.push(rect("jack", cx - fw * 0.15, t * 0.6, cx + fw * 0.15, 0.45 * l, Fill::Structure));
    load.items.push(Item::Arrow {
        id: "r".into(),
        at: [cx, 0.47 * l],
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
    pad.items.push(rect("floatpl", cx - fw / 2.0, cy - fw / 2.0, cx + fw / 2.0, cy + fw / 2.0, Fill::Structure));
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
