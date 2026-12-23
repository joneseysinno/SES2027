//! Pictures of the special structural wall: one for each input card, with
//! what that card edits and nothing else. The inputs are in `inputs`.

use serde_json::Value;
use ses_calc::sketch::{Fill, Item, LoadKind as LoadColor, Sketch, Stroke, Unit, View};

use crate::shearwall::{ExtentMode, LoadKind, LoadSource, SpecialWallInput, WebMode};

pub const GOVERNING: &[&str] = &["Shear", "Flexure", "Axial", "Reinforcement", "Boundary"];

pub use crate::inputs::schema;

/// The drawings of the input pods. Each shows what its pod edits and
/// nothing else: the wall, the loads on it, the construction, the end
/// zones and the bars at an opening's jamb.
pub fn views(i: &SpecialWallInput) -> Vec<View> {
    vec![
        View {
            id: "geometry".into(),
            title: "Wall".into(),
            sketch: geometry(i),
        },
        View {
            id: "loads".into(),
            title: "Loads on the wall".into(),
            sketch: fbd(i).without(&["reactions"]),
        },
        View {
            id: "fbd".into(),
            title: "Free body diagram".into(),
            sketch: fbd(i),
        },
        View {
            id: "section".into(),
            title: "Section".into(),
            sketch: section(i),
        },
        View {
            id: "boundary".into(),
            title: "Boundary elevation".into(),
            sketch: boundary_elevation(i),
        },
        View {
            id: "jamb".into(),
            title: "Jamb".into(),
            sketch: jamb(i),
        },
    ]
}

pub fn views_value(input: &Value) -> Vec<View> {
    match serde_json::from_value::<SpecialWallInput>(input.clone()) {
        Ok(i) => views(&i),
        Err(_) => views(&SpecialWallInput::starter()),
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
        text: match i.extent_mode {
            ExtentMode::Auto => "end zone: cover + s/2".into(),
            ExtentMode::Entered => format!("end zone {:.0} in", i.left.length_in),
        },
        input: Some("/extent_mode".into()),
    });
    items.push(Item::Label {
        id: "bars".into(),
        at: [lw / 2.0, tw / 2.0],
        text: match i.web_mode {
            WebMode::Minimum => "web: code minimum".into(),
            WebMode::Entered => format!(
                "{} @ {:.0} in., {}",
                i.vertical_bar.label(),
                i.vertical_spacing_in,
                if i.curtains.count() == 2 { "2 curtains" } else { "1 curtain" }
            ),
        },
        input: Some("/web_mode".into()),
    });
    items.push(Item::Label {
        id: "cover".into(),
        at: [lw / 2.0, tw + 0.35],
        text: match i.cover_in {
            Some(c) => format!("cover {c:.2} in."),
            None => "cover: Table 20.5.1.3.1".into(),
        },
        input: Some("/cover_condition".into()),
    });
    Sketch {
        items,
        warnings: Vec::new(), ..Default::default()
    }
}

fn wall_items(i: &SpecialWallInput, lw: f64, hw: f64) -> Vec<Item> {
    let mut items = vec![
        Item::Region {
            id: "wall".into(),
            points: rect(0.0, 0.0, lw, hw),
            fill: Fill::Concrete,
        },
        Item::Line {
            a: [0.0, 0.0],
            b: [lw, 0.0],
            stroke: Stroke::Ground,
        },
    ];
    for (n, o) in i.openings.iter().enumerate() {
        let x0 = o.x_ft.clamp(0.0, lw);
        let x1 = (o.x_ft + o.width_ft).clamp(x0, lw);
        let y0 = o.sill_ft.clamp(0.0, hw);
        let y1 = (o.sill_ft + o.height_ft).clamp(y0, hw);
        items.push(Item::Region {
            id: format!("opening-{n}"),
            points: rect(x0, y0, x1.max(x0 + 0.05), y1.max(y0 + 0.05)),
            fill: Fill::Opening,
        });
        let name = o.name.trim();
        items.push(Item::Label {
            id: format!("mark-o-{n}"),
            at: [(x0 + x1) / 2.0, (y0 + y1) / 2.0],
            text: if name.is_empty() {
                format!("O{}", n + 1)
            } else {
                name.to_string()
            },
            input: Some("/openings".into()),
        });
    }
    items
}

/// The wall alone: its size and its openings.
fn geometry(i: &SpecialWallInput) -> Sketch {
    let lw = i.lw_ft.max(0.1);
    let hw = i.hw_ft.max(0.1);
    let mut items = wall_items(i, lw, hw);
    items.push(Item::Dim {
        id: "hw".into(),
        a: [0.0, 0.0],
        b: [0.0, hw],
        offset: -0.7,
        text: format!("hw = {hw:.1} ft"),
        input: Some("/hw_ft".into()),
    });
    items.push(Item::Dim {
        id: "lw".into(),
        a: [0.0, 0.0],
        b: [lw, 0.0],
        offset: -0.7,
        text: format!("ℓw = {lw:.1} ft"),
        input: Some("/lw_ft".into()),
    });
    items.push(Item::Label {
        id: "tw".into(),
        at: [lw / 2.0, hw + 0.4],
        text: format!("tw = {:.1} in", i.tw_in),
        input: Some("/tw_in".into()),
    });
    Sketch {
        items,
        warnings: Vec::new(),
        unit: Unit::Feet,
        ..Default::default()
    }
}

/// The loads on the wall, by type, and the reactions that hold them.
fn fbd(i: &SpecialWallInput) -> Sketch {
    let lw = i.lw_ft.max(0.1);
    let hw = i.hw_ft.max(0.1);
    let mut items = wall_items(i, lw, hw);
    let reach = lw.max(1.0) * 0.18;
    let mut at_height: Vec<f64> = Vec::new();
    let mut kinds = std::collections::BTreeMap::new();
    let forces: Vec<(String, LoadKind, f64, f64)> = match i.load_source {
        LoadSource::Point => {
            let mut out = Vec::new();
            for (n, l) in i.loads.iter().enumerate() {
                let name = if l.name.trim().is_empty() {
                    format!("{} {}", l.kind.label(), n + 1)
                } else {
                    l.name.trim().to_string()
                };
                let h = l.height_ft.unwrap_or(hw).clamp(0.0, hw);
                if l.cases.is_empty() {
                    out.push((name, l.kind, l.kips, h));
                } else {
                    for c in &l.cases {
                        let Some(kind) = LoadKind::from_id(&c.load) else {
                            continue;
                        };
                        let kips = ses_calc::loads::in_unit(c.value, &c.unit, "kips", l.width_ft, i.lw_ft);
                        if kips.abs() > 1e-9 {
                            out.push((name.clone(), kind, kips, h));
                        }
                    }
                }
            }
            out
        }
        LoadSource::Diaphragm => Vec::new(),
    };
    for (n, (name, kind, kips, h)) in forces.iter().enumerate() {
        let stack = at_height.iter().filter(|y| (**y - h).abs() < 1e-6).count() as f64;
        at_height.push(*h);
        let y = (h - stack * hw * 0.05).max(0.0);
        let from_right = *kind == LoadKind::Earth;
        let (x, dx) = if from_right {
            (lw, -reach)
        } else {
            (0.0, reach)
        };
        kinds.insert(
            format!("load-{n}"),
            match kind {
                LoadKind::Wind => LoadColor::Wind,
                LoadKind::Seismic => LoadColor::Seismic,
                LoadKind::Earth => LoadColor::Earth,
            },
        );
        items.push(Item::Arrow {
            id: format!("load-{n}"),
            at: [x, y],
            dir: [dx, 0.0],
            text: format!("{} {} {kips:.1} kip", kind.letter(), name),
            input: Some("/loads".into()),
        });
    }
    if i.load_source == LoadSource::Diaphragm {
        items.push(Item::Arrow {
            id: "load-diaphragm".into(),
            at: [0.0, hw],
            dir: [reach, 0.0],
            text: if i.line_label.trim().is_empty() {
                "diaphragm reaction".into()
            } else {
                format!("diaphragm {}", i.line_label.trim())
            },
            input: Some("/load_source".into()),
        });
    }
    if i.include_self_weight && i.cs > 0.0 {
        let rects = crate::shearwall::forces::rects_of(i);
        if let Ok(net) = ses_concrete::wall::net_wall(lw * 12.0, hw * 12.0, &rects) {
            let w = net.area * i.tw_in / 1728.0 * i.unit_weight_pcf.max(0.0) / 1000.0;
            kinds.insert("cs-w".into(), LoadColor::Seismic);
            items.push(Item::Arrow {
                id: "cs-w".into(),
                at: [0.0, net.y_cg / 12.0],
                // Lateral, like the other seismic forces: the wall's own
                // weight times Cs, at its centroid.
                dir: [reach, 0.0],
                text: format!("E Cs·W = {:.3} × {:.1} = {:.2} kip", i.cs, w, i.cs * w),
                input: Some("/cs".into()),
            });
        }
    }
    if let Some(p) = i.pu_kips.filter(|p| p.abs() > 1e-9) {
        items.push(Item::Arrow {
            id: "pu".into(),
            at: [lw / 2.0, hw],
            dir: [0.0, -hw * 0.18],
            text: format!("Pu {p:.1} kip"),
            input: Some("/pu_kips".into()),
        });
    }
    for (n, p) in i.point_loads.iter().enumerate() {
        let name = if p.name.trim().is_empty() { format!("G{}", n + 1) } else { p.name.trim().to_string() };
        let parts: Vec<String> = [("D", p.dead_kips), ("L", p.live_kips), ("Lr", p.roof_live_kips), ("S", p.snow_kips)]
            .iter()
            .filter(|(_, v)| v.abs() > 1e-9)
            .map(|(k, v)| format!("{k} {v:.1}"))
            .collect();
        items.push(Item::Arrow {
            id: format!("point-{n}"),
            at: [p.x_ft.clamp(0.0, lw), hw],
            dir: [0.0, -hw * 0.15],
            text: if parts.is_empty() { name } else { format!("{name}: {} kip", parts.join(" + ")) },
            input: Some("/point_loads".into()),
        });
    }
    items.push(Item::Label {
        id: "reactions".into(),
        at: [lw / 2.0, -0.5],
        text: "base reactions: V, M, P".into(),
        input: None,
    });
    Sketch {
        items,
        warnings: Vec::new(),
        loads: kinds,
        unit: Unit::Feet,
        ..Default::default()
    }
}

/// Where the end zones and the confinement sit on the elevation.
fn boundary_elevation(i: &SpecialWallInput) -> Sketch {
    let lw = i.lw_ft.max(0.1);
    let hw = i.hw_ft.max(0.1);
    let left = (i.left.length_in / 12.0).clamp(0.0, lw);
    let right = (i.right.length_in / 12.0).clamp(0.0, (lw - left).max(0.0));
    let conf = i.confinement_ft.clamp(0.0, hw);
    let hu = i.hu_ft.max(0.0);
    let mut items = wall_items(i, lw, hw);
    items.push(Item::Region {
        id: "confinement".into(),
        points: rect(0.0, 0.0, left.max(0.05), conf.max(0.05)),
        fill: Fill::Structure,
    });
    if right > 0.01 {
        items.push(Item::Region {
            id: "confinement-right".into(),
            points: rect(lw - right, 0.0, lw, conf.max(0.05)),
            fill: Fill::Structure,
        });
    }
    items.push(Item::Dim {
        id: "hu".into(),
        a: [lw, 0.0],
        b: [lw, hu.min(hw * 2.0).max(0.05)],
        offset: 0.7,
        text: format!("hu = {:.1} ft", i.hu_ft),
        input: Some("/hu_ft".into()),
    });
    items.push(Item::Label {
        id: "mark-bl".into(),
        at: [left.max(0.2) / 2.0, hw * 0.3],
        text: "BE-L".into(),
        input: Some("/left/bar".into()),
    });
    Sketch {
        items,
        warnings: Vec::new(), ..Default::default()
    }
}

/// One bar on the schedule. Lengths are clear lengths; hooks and laps are added in detailing.
#[derive(Debug, Clone, PartialEq)]
pub struct BarMark {
    pub mark: String,
    pub bar: String,
    pub how: String,
    pub length: String,
    pub place: String,
}

pub fn schedule(i: &SpecialWallInput) -> Vec<BarMark> {
    let cover = i.cover_in.unwrap_or(0.0);
    let v_len = (i.hw_ft * 12.0 - 2.0 * cover).max(0.0) / 12.0;
    let h_len = (i.lw_ft * 12.0 - 2.0 * cover).max(0.0) / 12.0;
    let curtains = if i.curtains.count() == 2 {
        "2 curtains"
    } else {
        "1 curtain"
    };
    let mut rows = vec![
        BarMark {
            mark: "V1".into(),
            bar: i.vertical_bar.label(),
            how: format!("{curtains} @ {:.0} in", i.vertical_spacing_in),
            length: format!("{v_len:.2} ft"),
            place: "Web, vertical".into(),
        },
        BarMark {
            mark: "H1".into(),
            bar: i.horizontal_bar.label(),
            how: format!("{curtains} @ {:.0} in", i.horizontal_spacing_in),
            length: format!("{h_len:.2} ft"),
            place: "Web, horizontal".into(),
        },
        end_mark("BE-L", &i.left, v_len, "Left boundary"),
        end_mark("BE-R", &i.right, v_len, "Right boundary"),
        BarMark {
            mark: "T".into(),
            bar: i.tie_bar.label(),
            how: format!(
                "@ {:.0} in, {} through the thickness, {} along the length",
                i.tie_spacing_in, i.legs_through_thickness, i.legs_along_length
            ),
            length: format!("{:.2} ft", i.confinement_ft.max(0.0)),
            place: "Boundary ties, only where the sheet requires them (18.10.6)".into(),
        },
    ];
    for (n, o) in i.openings.iter().enumerate() {
        let who = if o.name.trim().is_empty() {
            format!("opening {}", n + 1)
        } else {
            o.name.trim().to_string()
        };
        rows.push(BarMark {
            mark: format!("J{}", n + 1),
            bar: o.jamb_bar.label(),
            how: format!("{:.0} each side", o.jamb_count),
            length: format!("{:.2} ft", o.height_ft.max(0.0)),
            place: format!("Jambs of {who}"),
        });
        rows.push(BarMark {
            mark: format!("LA{}", n + 1),
            bar: o.lintel_bar.label(),
            how: format!("{:.0}", o.lintel_count),
            length: format!("{:.2} ft", o.width_ft.max(0.0)),
            place: format!("Above {who}"),
        });
        rows.push(BarMark {
            mark: format!("LB{}", n + 1),
            bar: o.lintel_bar.label(),
            how: format!("{:.0}", o.lintel_count),
            length: format!("{:.2} ft", o.width_ft.max(0.0)),
            place: format!("Below {who}"),
        });
    }
    rows
}

fn end_mark(mark: &str, end: &crate::shearwall::EndInput, length_ft: f64, place: &str) -> BarMark {
    BarMark {
        mark: mark.into(),
        bar: end.bar.label(),
        how: format!("{:.0}", end.count),
        length: format!("{length_ft:.2} ft"),
        place: place.into(),
    }
}

/// Elevation, base section, jamb section and schedule, for every result tab.
pub fn detail_views(i: &SpecialWallInput) -> Vec<View> {
    let mut views = views(i);
    views.push(View {
        id: "schedule".into(),
        title: "Bar schedule".into(),
        sketch: schedule_sketch(i),
    });
    views
}

fn jamb(i: &SpecialWallInput) -> Sketch {
    let tw = (i.tw_in / 12.0).max(0.05);
    let cover_in = i.cover_in.unwrap_or(0.75);
    let cover = (cover_in / 12.0).clamp(0.0, tw / 3.0);
    let opening = i.openings.first();
    let depth = opening.map(|o| o.height_ft.max(0.5)).unwrap_or(4.0);
    let items = vec![
        Item::Region {
            id: "jamb-wall".into(),
            points: rect(0.0, 0.0, 1.5, tw),
            fill: Fill::Concrete,
        },
        Item::Region {
            id: "jamb-opening".into(),
            points: rect(1.5, 0.0, 2.4, tw),
            fill: Fill::Opening,
        },
        Item::Line {
            a: [0.2, cover],
            b: [1.5 - cover, cover],
            stroke: Stroke::Outline,
        },
        Item::Line {
            a: [0.2, tw - cover],
            b: [1.5 - cover, tw - cover],
            stroke: Stroke::Outline,
        },
        Item::Line {
            a: [1.5 - cover, cover],
            b: [1.5 - cover, tw - cover],
            stroke: Stroke::Outline,
        },
        Item::Label {
            id: "jamb-hook".into(),
            at: [1.15, tw / 2.0],
            text: "hook at the opening".into(),
            input: Some("/openings".into()),
        },
        Item::Dim {
            id: "jamb-cover".into(),
            a: [1.5, 0.0],
            b: [1.5, cover.max(0.02)],
            offset: 0.35,
            text: format!("cover {cover_in:.2} in"),
            input: Some("/cover_condition".into()),
        },
        Item::Label {
            id: "jamb-bars".into(),
            at: [0.4, tw + 0.15],
            text: match opening {
                Some(o) => format!(
                    "J {} {:.0} each side, height {depth:.1} ft",
                    o.jamb_bar.label(),
                    o.jamb_count
                ),
                None => "No opening: the hook is the free-edge detail".into(),
            },
            input: Some("/openings".into()),
        },
    ];
    Sketch {
        items,
        warnings: vec![
            "Clear lengths are on the schedule. Add hooks and laps when detailing.".into(),
        ], ..Default::default()
    }
}

fn schedule_sketch(i: &SpecialWallInput) -> Sketch {
    let rows = schedule(i);
    let mut items = Vec::new();
    for (n, row) in rows.iter().enumerate() {
        let y = rows.len() as f64 - n as f64;
        items.push(Item::Label {
            id: format!("sched-{}", row.mark),
            at: [0.0, y],
            text: format!(
                "{}  {}  {}  {}  {}",
                row.mark, row.bar, row.how, row.length, row.place
            ),
            input: None,
        });
    }
    Sketch {
        items,
        warnings: vec!["Mark, bar, count or spacing, clear length, where it goes.".into()], ..Default::default()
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
    #[test]
    fn the_walls_own_seismic_force_is_lateral() {
        let i = SpecialWallInput { include_self_weight: true, cs: 0.15, ..SpecialWallInput::starter() };
        let sk = fbd(&i);
        let own = sk.items.iter().find(|x| x.id() == Some("cs-w")).expect("drawn");
        let Item::Arrow { at, dir, .. } = own else { panic!("{own:?}") };
        assert!(dir[0] > 0.0 && dir[1] == 0.0, "pushes sideways, like the other seismic forces: {dir:?}");
        assert!(at[1] > 0.0 && at[1] < i.hw_ft, "at the centroid: {at:?}");
        assert_eq!(sk.loads.get("cs-w"), Some(&LoadColor::Seismic));
    }

    use super::*;
    use serde_json::json;
    use ses_calc::schema::{Group, InputSpec, Kind};
    use crate::shearwall::{SpecialShearwall, SpecialWallInput};
    use ses_calc::Method;

    fn walk_inputs(specs: &[InputSpec], blank: &Value, views: &[View], groups: &[Group]) {
        for spec in specs {
            if spec.group.is_empty() {
                // A table column. Its path is relative to a row.
            } else {
                assert!(groups.iter().any(|g| g.id == spec.group), "{}", spec.group);
                // A value of the engineer's is not stored until it is typed.
                let own = spec.path.strip_prefix("/own/").is_some_and(|n| n == "why" || SpecialWallInput::example().own.slot(n).is_some());
                assert!(own || blank.pointer(&spec.path).is_some(), "missing {}", spec.path);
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
            Some(36.0)
        );
    }
}
