//! Inputs and pictures for the concrete beam. One field per row. The lintel
//! group is drawn only while the lintel switch is on.

use serde_json::{Value, json};
use ses_calc::loads::LoadList;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema, When};
use ses_calc::sketch::{Fill, Item, LoadKind, Sketch, Stroke, Unit, View};
use ses_calc::units::Dim;
use ses_concrete::ConcreteBeamInput;

pub const GOVERNING: &[&str] = &[
    "Flexure",
    "Shear",
    "Minimum steel",
    "Tensile strain",
    "Deflection",
    "Deep beam",
];

fn aci(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("aci-318-19", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOVERNING)
}

fn bars() -> Vec<(&'static str, &'static str)> {
    vec![
        ("N3", "#3"),
        ("N4", "#4"),
        ("N5", "#5"),
        ("N6", "#6"),
        ("N7", "#7"),
        ("N8", "#8"),
        ("N9", "#9"),
        ("N10", "#10"),
        ("N11", "#11"),
    ]
}

pub fn schema() -> Schema {
    let bar_opts = bars();
    let lintel = When::is("/lintel", &[json!(true)]);
    Schema {
        one_picture: None,
        named_cells: Vec::new(),
        loads: vec![LoadList::new("/uniform_loads", "Loads", "plf", &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr")])],
        groups: vec![
            Group::new("span", "Span")
                .view("elevation")
                .note("Center to center. For a lintel this is the clear opening plus one bearing length. Shear is taken at d from the inside face of the bearing."),
            Group::new("section", "Section")
                .view("section")
                .note("Rectangular, singly reinforced, normalweight. λ = 1."),
            Group::new("bars", "Bars").view("bars").note(
                "One layer of tension bars. Stirrup spacing 0 means no stirrups. One fy is used for the bars and the stirrups.",
            ),
            Group::new("loads", "Loads").view("loads").report("factored").note(
                "Add a building surface or label a load and type D, L, S, and Lr, in plf. Factored by the governing strength row of the project's ASCE 7 edition (2.3.1), read from the code library. A lintel's own weight is added on the lintel group.",
            ),
            Group::new("lintel", "Lintel")
                .view("lintel")
                .when(lintel)
                .note("Arching needs running bond, bearing held, no control joint beside the opening, jambs that can take the thrust, and masonry at least L/2 + 8 in above the member. The wall load is then the triangle of height L/2, and floor and roof loads are omitted."),
        ],
        inputs: vec![
            num("/span_ft", "Span", "span", "ft", Dim::Length)
                .symbol("L")
                .sketch("span")
                .code(aci("9.4.3.2", "Critical section for shear"))
                .code(aci("9.9.1.1", "Deep beams")),
            InputSpec::new("/lintel", "Lintel", "span", Kind::Toggle)
                .help("Opening loads: bearing, wall weight, and arching.")
                .drives(GOVERNING),
            num("/b_in", "Width b", "section", "in", Dim::Length)
                .symbol("b")
                .sketch("b")
                .code(aci("22.2.2.4.1", "Equivalent rectangular stress block")),
            num("/h_in", "Height h", "section", "in", Dim::Length)
                .symbol("h")
                .sketch("h")
                .code(aci("9.9.1.1", "Clear span over h of 4 or less")),
            num("/cover_in", "Clear cover", "section", "in", Dim::Length).symbol("cover"),
            num("/fc", "f′c", "section", "psi", Dim::Pressure)
                .symbol("f′c")
                .code(aci("19.2.2.1", "Modulus of elasticity"))
                .code(aci("19.2.3.1", "Modulus of rupture")),
            InputSpec::new("/bar", "Tension bar", "bars", Kind::choice(&bar_opts))
                .code(aci("9.6.1.2", "Minimum flexural reinforcement"))
                .code(aci("9.3.3.1", "Net tensile strain"))
                .drives(GOVERNING),
            num("/bar_count", "Number of bars", "bars", "", Dim::Ratio)
                .sketch("tension")
                .code(aci("Table 21.2.2", "φ from the net tensile strain")),
            InputSpec::new("/stirrup", "Stirrup", "bars", Kind::choice(&bar_opts))
                .code(aci("Table 22.5.5.1", "Vc"))
                .code(aci("22.5.5.1.3", "Size effect factor"))
                .drives(GOVERNING),
            num("/stirrup_legs", "Stirrup legs", "bars", "", Dim::Ratio)
                .code(aci("22.5.8.5.3", "Shear from perpendicular stirrups")),
            num("/stirrup_spacing_in", "Stirrup spacing", "bars", "in", Dim::Length)
                .symbol("s")
                .sketch("s")
                .help("Zero: no stirrups. A beam with h of 10 in. or less may omit Av,min until Vu exceeds φVc.")
                .code(aci("9.6.3.1", "Where Av,min is required"))
                .code(aci("Table 9.6.3.1", "Beams that may omit Av,min"))
                .code(aci("Table 9.6.3.3", "Minimum shear reinforcement"))
                .code(aci("9.7.6.2.2", "Maximum stirrup spacing"))
                .code(aci("22.5.1.2", "Upper limit on Vs")),
            num("/fy", "fy", "bars", "psi", Dim::Pressure)
                .symbol("fy")
                .code(aci("Table 21.2.2", "εty = fy / Es")),
            num("/bearing_in", "Bearing each end", "lintel", "in", Dim::Length)
                .help("Clear span is the center-to-center span minus this length."),
            num("/wall_above_in", "Wall above", "lintel", "in", Dim::Length).sketch("wall"),
            num("/wall_psf", "Wall weight", "lintel", "psf", Dim::Pressure),
            num("/self_weight_plf", "Lintel weight", "lintel", "plf", Dim::LineLoad)
                .help("Zero: b·h/144 × 150 plf."),
            InputSpec::new("/running_bond", "Running bond", "lintel", Kind::Toggle).drives(GOVERNING),
            InputSpec::new("/bearing_held", "Bearing held", "lintel", Kind::Toggle).drives(GOVERNING),
            InputSpec::new(
                "/control_joint",
                "Control joint beside the opening",
                "lintel",
                Kind::Toggle,
            )
            .help("A joint here turns arching off.")
            .drives(GOVERNING),
            InputSpec::new(
                "/jambs_take_thrust",
                "Jambs take the thrust",
                "lintel",
                Kind::Toggle,
            )
            .drives(GOVERNING),
        ],
        sketch: false,
        layout: None,
    }
}

pub fn views(i: &ConcreteBeamInput) -> Vec<View> {
    vec![
        View {
            id: "elevation".into(),
            title: "Elevation".into(),
            sketch: elevation(i).in_units(Unit::Feet),
        },
        View {
            id: "section".into(),
            title: "Section".into(),
            sketch: section(i).in_units(Unit::Feet),
        },
        View {
            id: "bars".into(),
            title: "Bars and stirrups (part elevation)".into(),
            sketch: bars_view(i),
        },
        View {
            id: "loads".into(),
            title: "Loads as entered (service)".into(),
            sketch: loads_view(i).without(&["wu"]).tinted("dead", LoadKind::Dead).tinted("live", LoadKind::Live).tinted("snow", LoadKind::Snow).tinted("roof", LoadKind::RoofLive),
        },
        View {
            id: "factored".into(),
            title: "Service loads and the factored load".into(),
            sketch: loads_view(i).tinted("dead", LoadKind::Dead).tinted("live", LoadKind::Live).tinted("snow", LoadKind::Snow).tinted("roof", LoadKind::RoofLive),
        },
        View {
            id: "lintel".into(),
            title: "Lintel: masonry above and the arching triangle".into(),
            sketch: lintel_view(i),
        },
    ]
}

/// A short length of the beam: the tension bars at d and the stirrups at s.
fn bars_view(i: &ConcreteBeamInput) -> Sketch {
    let h = (i.h_in / 12.0).max(0.25);
    let cover = (i.cover_in / 12.0).clamp(0.0, h / 3.0);
    let db = i.bar.dia() / 12.0;
    let ds = i.stirrup.dia() / 12.0;
    let s = i.stirrup_spacing_in / 12.0;
    let len = (2.5 * h).clamp(2.0, 6.0).min(i.span_ft.max(1.0));
    let y_bar = (cover + ds + db / 2.0).min(h / 2.0);
    let d = h - y_bar;
    let mut items = vec![
        Item::Region { id: "member".into(), points: rect(0.0, 0.0, len, h), fill: Fill::Concrete },
        Item::Line { a: [0.0, y_bar], b: [len, y_bar], stroke: Stroke::Rebar },
        Item::Label {
            id: "tension".into(),
            at: [len * 0.5, -0.12 * h],
            text: format!("{} {} at d", fmt(i.bar_count), i.bar.label()),
            input: Some("/bar_count".into()),
        },
        Item::Dim {
            id: "d".into(),
            a: [len, y_bar],
            b: [len, h],
            offset: -0.22 * h,
            text: format!("d = {:.2} in", d * 12.0),
            input: None,
        },
    ];
    if s > 0.0 {
        let mut x = (s / 2.0).min(len / 2.0);
        let mut xs = Vec::new();
        while x < len && xs.len() < 40 {
            items.push(Item::Line { a: [x, cover], b: [x, h - cover], stroke: Stroke::Rebar });
            xs.push(x);
            x += s;
        }
        if xs.len() >= 2 {
            items.push(Item::Dim {
                id: "s".into(),
                a: [xs[0], h],
                b: [xs[1], h],
                offset: 0.18 * h,
                text: format!("s = {} in", fmt(i.stirrup_spacing_in)),
                input: Some("/stirrup_spacing_in".into()),
            });
        }
        items.push(Item::Label {
            id: "stirrup".into(),
            at: [len * 0.5, h * 1.42],
            text: format!("{} stirrups, {} legs", i.stirrup.label(), fmt(i.stirrup_legs)),
            input: Some("/stirrup".into()),
        });
    } else {
        items.push(Item::Label {
            id: "s".into(),
            at: [len * 0.5, h * 1.3],
            text: "No stirrups (s = 0)".into(),
            input: Some("/stirrup_spacing_in".into()),
        });
    }
    Sketch { items, warnings: Vec::new(), ..Default::default() }
}

/// The service loads as blocks on the span, one a type, and what they factor to.
fn loads_view(i: &ConcreteBeamInput) -> Sketch {
    let span = i.span_ft.max(1.0);
    let h = 0.06 * span;
    let g = i.uniform_by_case();
    let total = (g.d + g.l + g.s + g.lr).max(1.0);
    let tall = 0.22 * span;
    let row = ses_codes::combos::governing(&i.asce7, ses_codes::combos::Set::Strength, &g).ok();
    let wu = row.as_ref().map(|c| c.apply(&g)).unwrap_or(0.0);
    let row = row.map(|c| c.name()).unwrap_or_default();
    let mut items = vec![
        Item::Region { id: "member".into(), points: rect(0.0, 0.0, span, h), fill: Fill::Concrete },
        Item::Region { id: "support-left".into(), points: vec![[0.0, 0.0], [-0.03 * span, -0.05 * span], [0.03 * span, -0.05 * span]], fill: Fill::Structure },
        Item::Region { id: "support-right".into(), points: vec![[span, 0.0], [span - 0.03 * span, -0.05 * span], [span + 0.03 * span, -0.05 * span]], fill: Fill::Structure },
    ];
    let mut y = h;
    for (id, symbol, plf, fill) in [
        ("dead", "D", g.d, Fill::Diagram),
        ("live", "L", g.l, Fill::Snow),
        ("snow", "S", g.s, Fill::Snow),
        ("roof", "Lr", g.lr, Fill::Snow),
    ] {
        if plf <= 0.0 {
            continue;
        }
        let top = y + tall * plf / total;
        items.push(Item::Region { id: format!("{id}-block"), points: rect(0.0, y, span, top), fill });
        items.push(Item::Label {
            id: id.into(),
            at: [span * 0.5, (y + top) * 0.5],
            text: format!("{symbol} = {} plf", fmt(plf)),
            input: Some("/uniform_loads".into()),
        });
        y = top;
    }
    items.push(Item::Note {
        id: "wu".into(),
        at: [span * 0.5, -0.14 * span],
        text: format!("wu = {row} = {} plf, plus the member's own weight", fmt(wu)),
        size: 0.035 * span,
        anchor: ses_calc::sketch::Anchor::Middle,
    });
    Sketch { items, warnings: Vec::new(), ..Default::default() }
}

/// The opening, the lintel over it, the masonry above and the 45° triangle
/// that arching leaves on the lintel.
fn lintel_view(i: &ConcreteBeamInput) -> Sketch {
    let span = i.span_ft.max(1.0);
    let bearing = (i.bearing_in / 12.0).clamp(0.0, span / 3.0);
    let h = (i.h_in / 12.0).max(0.2);
    let above = (i.wall_above_in / 12.0).max(0.0);
    let clear = (span - bearing).max(0.5);
    let x0 = bearing / 2.0;
    let x1 = x0 + clear;
    let pier = 0.25 * span;
    let open_h = 0.45 * span;
    let top = h + above.max(0.1);
    let mut items = vec![
        // Masonry on each side of the opening and above the lintel.
        Item::Region { id: "wall".into(), points: vec![[-pier, -open_h], [x0, -open_h], [x0, 0.0], [-pier, 0.0]], fill: Fill::Structure },
        Item::Region { id: "wall-right".into(), points: vec![[x1, -open_h], [span + pier, -open_h], [span + pier, 0.0], [x1, 0.0]], fill: Fill::Structure },
        Item::Region { id: "opening".into(), points: rect(x0, -open_h, x1, 0.0), fill: Fill::Opening },
        Item::Region { id: "member".into(), points: rect(-bearing / 2.0, 0.0, span + bearing / 2.0, h), fill: Fill::Concrete },
    ];
    if above > 0.0 {
        items.push(Item::Region { id: "wall-above".into(), points: rect(-pier, h, span + pier, top), fill: Fill::Structure });
        items.push(Item::Dim {
            id: "hw".into(),
            a: [span + pier, h],
            b: [span + pier, top],
            offset: -0.1 * span,
            text: format!("{} in", fmt(i.wall_above_in)),
            input: Some("/wall_above_in".into()),
        });
    }
    // The arching triangle: height half the span, between bearing centers.
    let apex = [span / 2.0, h + span / 2.0];
    items.push(Item::Line { a: [0.0, h], b: apex, stroke: Stroke::Hidden });
    items.push(Item::Line { a: apex, b: [span, h], stroke: Stroke::Hidden });
    let arching = i.running_bond && i.bearing_held && !i.control_joint && i.jambs_take_thrust
        && i.wall_above_in / 12.0 >= span / 2.0 + 8.0 / 12.0;
    items.push(Item::Note {
        id: "arch".into(),
        at: [apex[0], -0.5 * open_h],
        text: if arching { "Arching: the wall load is the triangle".into() } else { "No arching: the full wall height loads the lintel".to_string() },
        size: 0.035 * span,
        anchor: ses_calc::sketch::Anchor::Middle,
    });
    items.push(Item::Dim {
        id: "clear".into(),
        a: [x0, -open_h],
        b: [x1, -open_h],
        offset: 0.1 * span,
        text: format!("clear {:.2} ft", clear),
        input: Some("/bearing_in".into()),
    });
    let mut warnings = Vec::new();
    if i.wall_psf > 0.0 {
        warnings.push(format!("Wall weight {} psf.", fmt(i.wall_psf)));
    }
    Sketch { items, warnings, ..Default::default() }
}

fn fmt(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 { format!("{x:.0}") } else { format!("{x:.2}") }
}

pub fn views_value(input: &Value) -> Vec<View> {
    match serde_json::from_value::<ConcreteBeamInput>(input.clone()) {
        Ok(i) => views(&i),
        Err(_) => views(&ConcreteBeamInput::default()),
    }
}

fn elevation(i: &ConcreteBeamInput) -> Sketch {
    let span = i.span_ft.max(0.1);
    let h = (i.h_in / 12.0).max(0.05);
    let bearing = if i.lintel {
        (i.bearing_in / 12.0).clamp(0.0, span / 2.0)
    } else {
        0.0
    };
    let mut items = vec![
        Item::Region {
            id: "member".into(),
            points: rect(0.0, 0.0, span, h),
            fill: Fill::Concrete,
        },
        Item::Line {
            a: [0.0, 0.0],
            b: [0.0, -0.15],
            stroke: Stroke::Outline,
        },
        Item::Line {
            a: [span, 0.0],
            b: [span, -0.15],
            stroke: Stroke::Outline,
        },
        Item::Dim {
            id: "span".into(),
            a: [0.0, 0.0],
            b: [span, 0.0],
            offset: -0.06 * span.max(h * 4.0),
            text: format!("L = {span:.2} ft"),
            input: Some("/span_ft".into()),
        },
    ];
    if bearing > 0.01 {
        items.push(Item::Region {
            id: "bearing-left".into(),
            points: rect(0.0, -0.08, bearing, 0.0),
            fill: Fill::Structure,
        });
        items.push(Item::Region {
            id: "bearing-right".into(),
            points: rect(span - bearing, -0.08, span, 0.0),
            fill: Fill::Structure,
        });
    }
    Sketch {
        items,
        warnings: Vec::new(), ..Default::default()
    }
}

fn section(i: &ConcreteBeamInput) -> Sketch {
    let b = (i.b_in / 12.0).max(0.05);
    let h = (i.h_in / 12.0).max(0.05);
    // Dimension lines sit a fixed share of the section away, whatever its size.
    let off = 0.2 * b.max(h);
    Sketch {
        items: vec![
            Item::Region {
                id: "concrete".into(),
                points: rect(0.0, 0.0, b, h),
                fill: Fill::Concrete,
            },
            Item::Dim {
                id: "b".into(),
                a: [0.0, 0.0],
                b: [b, 0.0],
                offset: -off,
                text: format!("b = {:.2} in", i.b_in),
                input: Some("/b_in".into()),
            },
            Item::Dim {
                id: "h".into(),
                a: [b, 0.0],
                b: [b, h],
                offset: -off,
                text: format!("h = {:.2} in", i.h_in),
                input: Some("/h_in".into()),
            },
            Item::Label {
                id: "bars".into(),
                at: [b / 2.0, h * 0.2],
                text: format!("{} {}", i.bar_count, i.bar.label()),
                input: Some("/bar".into()),
            },
        ],
        warnings: Vec::new(), ..Default::default()
    }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::concrete_beam::ConcreteBeamCalc;
    use ses_calc::Method;

    #[test]
    fn every_schema_path_exists_and_every_sketch_is_drawn() {
        let s = schema();
        let blank = serde_json::to_value(ConcreteBeamInput::default()).unwrap();
        assert!(s.validate(&blank).is_empty(), "{:?}", s.validate(&blank));
        let pictures = views(&ConcreteBeamInput::default());
        for g in &s.groups {
            if let Some(id) = &g.view {
                assert!(pictures.iter().any(|v| v.id == *id), "{id}");
            }
        }
        for spec in &s.inputs {
            assert!(
                s.groups.iter().any(|g| g.id == spec.group),
                "{}",
                spec.group
            );
            assert!(blank.pointer(&spec.path).is_some(), "missing {}", spec.path);
            if let Some(id) = &spec.sketch {
                let drawn = pictures.iter().any(|v| {
                    v.sketch
                        .items
                        .iter()
                        .any(|item| item.id() == Some(id.as_str()))
                });
                assert!(drawn, "sketch {id} is not drawn");
            }
            for d in &spec.drives {
                assert!(GOVERNING.contains(&d.as_str()), "{d}");
            }
        }
        let out = ConcreteBeamCalc.evaluate(ses_calc::Inputs::new(&blank, &Default::default()));
        assert!(out.is_ok(), "{out:?}");
        let labels: Vec<_> = out
            .unwrap()
            .governing
            .iter()
            .map(|g| g.label.clone())
            .collect();
        assert_eq!(labels, GOVERNING);
    }

    /// The picture used to show the two old numbers after the load list
    /// was edited.
    #[test]
    fn the_loads_picture_follows_the_load_list() {
        use ses_calc::loads::{CaseAmount, TypedLoad};
        let texts = |i: &ConcreteBeamInput| -> String {
            let labels = loads_view(i).items.into_iter().filter_map(|item| match item {
                Item::Label { text, .. } | Item::Note { text, .. } => Some(text),
                _ => None,
            });
            labels.collect::<Vec<_>>().join("; ")
        };
        let mut i = ConcreteBeamInput::default();
        assert!(texts(&i).contains(&format!("D = {} plf", fmt(i.dead_plf))));
        let mut roof = TypedLoad::entered("Roof");
        roof.width_ft = 10.0;
        roof.cases = vec![CaseAmount::new("dead", 15.0, "psf"), CaseAmount::new("snow", 43.0, "psf")];
        i.uniform_loads = Some(vec![roof]);
        let t = texts(&i);
        assert!(t.contains("D = 150 plf") && t.contains("S = 430 plf"), "{t}");
        assert!(!t.contains("L = "), "{t}");
        // 1.2D + S: ASCE 7-22 snow is strength level.
        assert!(t.contains("610 plf"), "{t}");
    }
}
