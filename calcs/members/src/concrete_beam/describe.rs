//! Inputs and pictures for the concrete beam. One field per row. The lintel
//! group is drawn only while the lintel switch is on.

use serde_json::{Value, json};
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema, When};
use ses_calc::sketch::{Fill, Item, Sketch, Stroke, View};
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
        groups: vec![
            Group::new("span", "Span")
                .view("elevation")
                .note("Center to center. For a lintel this is the clear opening plus one bearing length. Shear is taken at d from the inside face of the bearing."),
            Group::new("section", "Section")
                .view("section")
                .note("Rectangular, singly reinforced, normalweight. λ = 1."),
            Group::new("bars", "Bars").note(
                "One layer of tension bars. Stirrup spacing 0 means no stirrups. One fy is used for the bars and the stirrups.",
            ),
            Group::new("loads", "Loads").note(
                "Service line loads, plf. Factored as 1.2D + 1.6L. A lintel's own weight is added on the lintel group.",
            ),
            Group::new("lintel", "Lintel")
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
                .code(aci("Table 21.2.2", "φ from the net tensile strain")),
            InputSpec::new("/stirrup", "Stirrup", "bars", Kind::choice(&bar_opts))
                .code(aci("Table 22.5.5.1", "Vc"))
                .code(aci("22.5.5.1.3", "Size effect factor"))
                .drives(GOVERNING),
            num("/stirrup_legs", "Stirrup legs", "bars", "", Dim::Ratio)
                .code(aci("22.5.8.5.3", "Shear from perpendicular stirrups")),
            num("/stirrup_spacing_in", "Stirrup spacing", "bars", "in", Dim::Length)
                .symbol("s")
                .help("Zero: no stirrups. A beam with h of 10 in. or less may omit Av,min until Vu exceeds φVc.")
                .code(aci("9.6.3.1", "Where Av,min is required"))
                .code(aci("Table 9.6.3.1", "Beams that may omit Av,min"))
                .code(aci("Table 9.6.3.3", "Minimum shear reinforcement"))
                .code(aci("9.7.6.2.2", "Maximum stirrup spacing"))
                .code(aci("22.5.1.2", "Upper limit on Vs")),
            num("/fy", "fy", "bars", "psi", Dim::Pressure)
                .symbol("fy")
                .code(aci("Table 21.2.2", "εty = fy / Es")),
            num("/dead_plf", "Dead", "loads", "plf", Dim::LineLoad)
                .symbol("D")
                .code(aci("5.3.1", "Factored load combinations"))
                .code(aci("Table 24.2.2", "Deflection limits"))
                .code(aci("Table 24.2.3.5", "Effective moment of inertia"))
                .code(aci("24.2.4.1.3", "Time-dependent factor")),
            num("/live_plf", "Live", "loads", "plf", Dim::LineLoad).symbol("L"),
            num("/bearing_in", "Bearing each end", "lintel", "in", Dim::Length)
                .help("Clear span is the center-to-center span minus this length."),
            num("/wall_above_in", "Wall above", "lintel", "in", Dim::Length),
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
            sketch: elevation(i),
        },
        View {
            id: "section".into(),
            title: "Section".into(),
            sketch: section(i),
        },
    ]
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
            offset: -0.55,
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
        warnings: Vec::new(),
    }
}

fn section(i: &ConcreteBeamInput) -> Sketch {
    let b = (i.b_in / 12.0).max(0.05);
    let h = (i.h_in / 12.0).max(0.05);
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
                offset: -0.35,
                text: format!("b = {:.2} in", i.b_in),
                input: Some("/b_in".into()),
            },
            Item::Dim {
                id: "h".into(),
                a: [b, 0.0],
                b: [b, h],
                offset: 0.35,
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
        warnings: Vec::new(),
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
}
