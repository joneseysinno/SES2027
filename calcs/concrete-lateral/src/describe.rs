//! Inputs and pictures for the special structural wall. The generated page
//! builds itself from this: one field per row, a section in the wall pod,
//! an elevation in the boundary pod.

use serde_json::{Value, json};
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema};
use ses_calc::sketch::{Fill, Item, Sketch, Stroke, View};
use ses_calc::units::Dim;

use crate::shearwall::SpecialWallInput;

pub const GOVERNING: &[&str] = &["Shear", "Flexure", "Axial", "Reinforcement", "Boundary"];

fn aci(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("aci-318-19", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOVERNING)
}

fn opt(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(
        path,
        label,
        group,
        Kind::Number {
            dim,
            unit: unit.into(),
            min: None,
            max: None,
            optional: true,
        },
    )
    .drives(GOVERNING)
}

fn choice(path: &str, label: &str, group: &str, options: &[(&str, &str)]) -> InputSpec {
    InputSpec::new(path, label, group, Kind::choice(options)).drives(GOVERNING)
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
    let groups = vec![
        Group::new("wall", "Wall")
            .view("section")
            .note("One rectangular wall. A boundary zone thicker than the web is a barbell; leave that thickness blank to use the web."),
        Group::new("materials", "Materials"),
        Group::new("web", "Web reinforcement"),
        Group::new("boundary", "Boundary elements")
            .view("elevation")
            .note("Each end may differ. While Symmetric is on, the right end follows the left."),
        Group::new("demands", "Demands").note(
            "Factored combinations at the critical section. Compression is positive. δu/hw and hu are properties of the wall, not of one combination.",
        ),
    ];
    let inputs = vec![
        num("/hw_ft", "Height hw", "wall", "ft", Dim::Length)
            .symbol("hw")
            .sketch("hw")
            .code(aci("18.10.4.1", "hw/ℓw sets αc")),
        num("/lw_ft", "Length ℓw", "wall", "ft", Dim::Length)
            .symbol("ℓw")
            .sketch("lw"),
        num("/tw_in", "Web thickness tw", "wall", "in", Dim::Length)
            .symbol("tw")
            .sketch("tw"),
        num("/cover_in", "Clear cover", "wall", "in", Dim::Length).symbol("cover"),
        choice(
            "/curtains",
            "Curtains",
            "wall",
            &[("one", "One"), ("two", "Two")],
        )
        .code(aci("18.10.2.2", "Two curtains")),
        num("/fc_psi", "f′c", "materials", "psi", Dim::Pressure)
            .symbol("f′c")
            .code(aci("18.2.5", "f′c for special walls")),
        num("/fy_psi", "fy", "materials", "psi", Dim::Pressure)
            .symbol("fy")
            .code(aci("18.2.6", "Longitudinal fy")),
        num("/fyt_psi", "fyt", "materials", "psi", Dim::Pressure)
            .symbol("fyt")
            .help("Unlink when the horizontal bars are a different grade."),
        num("/lambda", "λ", "materials", "", Dim::Ratio).symbol("λ"),
        choice("/vertical_bar", "Vertical bar", "web", &bar_opts),
        num(
            "/vertical_spacing_in",
            "Vertical spacing",
            "web",
            "in",
            Dim::Length,
        )
        .symbol("s")
        .code(aci("18.10.2.1", "Spacing not over 18 in")),
        choice("/horizontal_bar", "Horizontal bar", "web", &bar_opts),
        num(
            "/horizontal_spacing_in",
            "Horizontal spacing",
            "web",
            "in",
            Dim::Length,
        ),
        InputSpec::new("/symmetric", "Symmetric ends", "boundary", Kind::Toggle),
        num(
            "/left/length_in",
            "Left length",
            "boundary",
            "in",
            Dim::Length,
        )
        .sketch("be")
        .code(aci(
            "18.10.6.4",
            "Horizontal length of the boundary element",
        )),
        opt(
            "/left/thickness_in",
            "Left thickness",
            "boundary",
            "in",
            Dim::Length,
        )
        .help("Blank: the web thickness."),
        num("/left/count", "Left bar count", "boundary", "", Dim::Ratio),
        choice("/left/bar", "Left bar", "boundary", &bar_opts),
        num(
            "/right/length_in",
            "Right length",
            "boundary",
            "in",
            Dim::Length,
        ),
        opt(
            "/right/thickness_in",
            "Right thickness",
            "boundary",
            "in",
            Dim::Length,
        )
        .help("Blank: the web thickness."),
        num(
            "/right/count",
            "Right bar count",
            "boundary",
            "",
            Dim::Ratio,
        ),
        choice("/right/bar", "Right bar", "boundary", &bar_opts),
        choice("/tie_bar", "Tie bar", "boundary", &bar_opts),
        num(
            "/tie_spacing_in",
            "Tie spacing",
            "boundary",
            "in",
            Dim::Length,
        )
        .code(aci("18.7.5.3", "Tie spacing")),
        num(
            "/legs_through_thickness",
            "Legs through the thickness",
            "boundary",
            "",
            Dim::Ratio,
        ),
        num(
            "/legs_along_length",
            "Legs along the length",
            "boundary",
            "",
            Dim::Ratio,
        ),
        num("/hx_in", "hx", "boundary", "in", Dim::Length)
            .symbol("hx")
            .code(aci("18.7.5.3", "hx between legs")),
        num(
            "/confinement_ft",
            "Height of confinement",
            "boundary",
            "ft",
            Dim::Length,
        )
        .sketch("confinement")
        .code(aci("18.10.6.4", "Vertical extent of the boundary element")),
        num(
            "/hu_ft",
            "Unsupported height hu",
            "boundary",
            "ft",
            Dim::Length,
        )
        .symbol("hu")
        .sketch("hu"),
        opt("/drift", "δu/hw", "demands", "", Dim::Ratio)
            .symbol("δu/hw")
            .help("Blank: the stress check is used, including when hw/ℓw ≥ 2.")
            .code(aci("18.10.6.2", "Not taken below 0.005")),
        InputSpec::new(
            "/demands",
            "Combinations",
            "demands",
            Kind::Table {
                columns: vec![
                    InputSpec::new("/name", "Name", "", Kind::Text { multiline: false }),
                    InputSpec::new("/pu_kips", "Pu", "", Kind::number(Dim::Force, "kips"))
                        .symbol("Pu"),
                    InputSpec::new("/mu_kip_ft", "Mu", "", Kind::number(Dim::Moment, "kip-ft"))
                        .symbol("Mu"),
                    InputSpec::new("/vu_kips", "Vu", "", Kind::number(Dim::Force, "kips"))
                        .symbol("Vu"),
                ],
                blank: json!({
                    "name": "",
                    "pu_kips": 0.0,
                    "mu_kip_ft": 0.0,
                    "vu_kips": 0.0
                }),
            },
        )
        .code(aci("18.10.3", "Factored shear from analysis")),
    ];
    Schema {
        groups,
        inputs,
        sketch: false,
        layout: None,
    }
}

pub fn views(i: &SpecialWallInput) -> Vec<View> {
    vec![
        View {
            id: "section".into(),
            title: "Section".into(),
            sketch: section(i),
        },
        View {
            id: "elevation".into(),
            title: "Elevation".into(),
            sketch: elevation(i),
        },
    ]
}

pub fn views_value(input: &Value) -> Vec<View> {
    match serde_json::from_value::<SpecialWallInput>(input.clone()) {
        Ok(i) => views(&i),
        Err(_) => views(&SpecialWallInput::example()),
    }
}

fn section(i: &SpecialWallInput) -> Sketch {
    let lw = i.lw_ft.max(0.1);
    let tw = (i.tw_in / 12.0).max(0.05);
    let left = (i.left.length_in / 12.0).clamp(0.0, lw);
    let right = (i.right.length_in / 12.0).clamp(0.0, (lw - left).max(0.0));
    let left_t = zone_t(i.left.thickness_in, i.tw_in);
    let right_t = zone_t(i.right.thickness_in, i.tw_in);
    let mut items = vec![Item::Region {
        id: "web".into(),
        points: rect(0.0, 0.0, lw, tw),
        fill: Fill::Concrete,
    }];
    if left > 0.01 && left_t > tw + 0.01 {
        let extra = (left_t - tw) / 2.0;
        items.push(Item::Region {
            id: "left-flange".into(),
            points: rect(0.0, -extra, left, tw + extra),
            fill: Fill::Concrete,
        });
    }
    if right > 0.01 && right_t > tw + 0.01 {
        let extra = (right_t - tw) / 2.0;
        items.push(Item::Region {
            id: "right-flange".into(),
            points: rect(lw - right, -extra, lw, tw + extra),
            fill: Fill::Concrete,
        });
    }
    items.push(Item::Dim {
        id: "lw".into(),
        a: [0.0, 0.0],
        b: [lw, 0.0],
        offset: -0.6,
        text: format!("ℓw = {lw:.1} ft"),
        input: Some("/lw_ft".into()),
    });
    items.push(Item::Dim {
        id: "tw".into(),
        a: [lw, 0.0],
        b: [lw, tw],
        offset: 0.5,
        text: format!("tw = {:.1} in", i.tw_in),
        input: Some("/tw_in".into()),
    });
    items.push(Item::Dim {
        id: "be".into(),
        a: [0.0, tw],
        b: [left.max(0.05), tw],
        offset: 0.45,
        text: format!("boundary {:.0} in", i.left.length_in),
        input: Some("/left/length_in".into()),
    });
    items.push(Item::Label {
        id: "bars".into(),
        at: [lw / 2.0, tw / 2.0],
        text: format!("{} @ {:.0}", i.vertical_bar.label(), i.vertical_spacing_in),
        input: Some("/vertical_bar".into()),
    });
    Sketch {
        items,
        warnings: Vec::new(),
    }
}

fn elevation(i: &SpecialWallInput) -> Sketch {
    let lw = i.lw_ft.max(0.1);
    let hw = i.hw_ft.max(0.1);
    let left = (i.left.length_in / 12.0).clamp(0.0, lw);
    let right = (i.right.length_in / 12.0).clamp(0.0, (lw - left).max(0.0));
    let conf = i.confinement_ft.clamp(0.0, hw);
    let hu = i.hu_ft.max(0.0);
    let mut items = vec![
        Item::Region {
            id: "wall".into(),
            points: rect(0.0, 0.0, lw, hw),
            fill: Fill::Concrete,
        },
        Item::Region {
            id: "confinement".into(),
            points: rect(0.0, 0.0, left.max(0.05), conf.max(0.05)),
            fill: Fill::Structure,
        },
        Item::Line {
            a: [0.0, 0.0],
            b: [lw, 0.0],
            stroke: Stroke::Ground,
        },
        Item::Dim {
            id: "hw".into(),
            a: [0.0, 0.0],
            b: [0.0, hw],
            offset: -0.7,
            text: format!("hw = {hw:.1} ft"),
            input: Some("/hw_ft".into()),
        },
        Item::Dim {
            id: "hu".into(),
            a: [lw, 0.0],
            b: [lw, hu.min(hw * 2.0).max(0.05)],
            offset: 0.7,
            text: format!("hu = {:.1} ft", i.hu_ft),
            input: Some("/hu_ft".into()),
        },
    ];
    if right > 0.01 {
        items.push(Item::Region {
            id: "confinement-right".into(),
            points: rect(lw - right, 0.0, lw, conf.max(0.05)),
            fill: Fill::Structure,
        });
    }
    Sketch {
        items,
        warnings: Vec::new(),
    }
}

fn zone_t(thickness: Option<f64>, tw: f64) -> f64 {
    match thickness {
        Some(t) if t > tw => t / 12.0,
        _ => tw / 12.0,
    }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shearwall::{SpecialShearwall, SpecialWallInput};
    use ses_calc::Method;

    fn walk_inputs(specs: &[InputSpec], blank: &Value, views: &[View], groups: &[Group]) {
        for spec in specs {
            if spec.group.is_empty() {
                // A table column. Its path is relative to a row.
            } else {
                assert!(groups.iter().any(|g| g.id == spec.group), "{}", spec.group);
                assert!(blank.pointer(&spec.path).is_some(), "missing {}", spec.path);
            }
            if let Some(id) = &spec.sketch {
                let drawn = views.iter().any(|v| {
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
            if let Kind::Table { columns, .. } = &spec.kind {
                walk_inputs(columns, blank, views, groups);
            }
        }
    }

    #[test]
    fn every_schema_path_exists_and_every_sketch_is_drawn() {
        let s = schema();
        let example = SpecialWallInput::example();
        let blank = serde_json::to_value(&example).unwrap();
        assert!(s.validate(&blank).is_empty(), "{:?}", s.validate(&blank));
        let pictures = views(&example);
        for g in &s.groups {
            if let Some(id) = &g.view {
                assert!(pictures.iter().any(|v| v.id == *id), "{id}");
            }
        }
        walk_inputs(&s.inputs, &blank, &pictures, &s.groups);
        let out = SpecialShearwall.evaluate(ses_calc::Inputs::new(&blank, &Default::default()));
        assert!(out.is_ok(), "{out:?}");
    }

    #[test]
    fn symmetric_edits_copy_the_left_end() {
        let mut v = serde_json::to_value(SpecialWallInput::example()).unwrap();
        SpecialShearwall.edit(&mut v, "/left/count", json!(8.0));
        assert_eq!(v.pointer("/right/count").and_then(Value::as_f64), Some(8.0));
        SpecialShearwall.edit(&mut v, "/right/length_in", json!(30.0));
        assert_eq!(
            v.pointer("/symmetric").and_then(Value::as_bool),
            Some(false)
        );
        SpecialShearwall.edit(&mut v, "/symmetric", json!(true));
        assert_eq!(
            v.pointer("/right/length_in").and_then(Value::as_f64),
            Some(24.0)
        );
    }
}
