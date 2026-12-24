//! The pictures and the detailed results of the floor joist (ADR 0078,
//! AGENTS.md rule 19): the beam sheet's, drawn on one joist, with its own
//! for an I-joist's section.

use serde_json::Value;
use ses_calc::fbd::num;
use ses_calc::sketch::{Anchor, Fill, Item, Sketch, Unit, View};
use ses_calc::work::{StepFigure, Work, WorkStep};
use ses_wood::floor_joist::{FloorJoistInput, FloorJoistResult, JoistKind};
use ses_wood::joist::IJoist;

use super::opened;
use crate::wood_beam::{self, describe};

/// The beam's picture on this sheet. Its load rows are one further down
/// (the floor's own row is first), so a click opens the right box.
fn here(view: View) -> View {
    fn walk(v: &mut Value) {
        match v {
            Value::Array(a) => a.iter_mut().for_each(walk),
            Value::Object(o) => {
                if let Some(input) = o.get_mut("input") {
                    let to = input.as_str().and_then(moved);
                    if input.is_string() {
                        *input = to.map_or(Value::Null, Value::String);
                    }
                }
                // The beam's words for a joist's lengths.
                if let Some(Value::String(t)) = o.get_mut("text") {
                    for (beam, joist) in [("opening ", "clear "), ("beam ", "joist ")] {
                        if let Some(rest) = t.strip_prefix(beam) {
                            *t = format!("{joist}{rest}");
                        }
                    }
                }
                o.values_mut().for_each(walk);
            }
            _ => {}
        }
    }
    let Ok(mut v) = serde_json::to_value(&view) else { return view };
    walk(&mut v);
    serde_json::from_value(v).unwrap_or(view)
}

/// Where a beam input path is on the joist sheet, if it is there.
fn moved(path: &str) -> Option<String> {
    if path == "/width_in" || path.ends_with("/studs") {
        return None;
    }
    let Some(rest) = path.strip_prefix("/loads/") else { return Some(path.to_string()) };
    let (row, field) = rest.split_once('/').unwrap_or((rest, ""));
    match row.parse::<usize>() {
        Ok(0) => Some("/live_psf".into()),
        Ok(k) => Some(format!("/loads/{}/{field}", k - 1)),
        Err(_) => None,
    }
}

/// An I-joist's section: flanges and web, one beside the other for plies.
fn i_section(j: &IJoist, plies: f64) -> Sketch {
    let (b, d) = (j.flange_in, j.depth_in);
    // Sawn or LVL flanges are 1 1/4 to 1 1/2 in deep and the web about
    // 3/8 in: drawn so, not used in any check.
    let (t, web) = (1.375, 0.375);
    let mut items = Vec::new();
    let mut rect = |id: String, x0: f64, y0: f64, x1: f64, y1: f64| {
        items.push(Item::Region { id, points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], fill: Fill::Structure });
    };
    let n = plies.max(1.0) as usize;
    for k in 0..n {
        let x = k as f64 * b;
        rect(format!("bottom-{k}"), x, 0.0, x + b, t);
        rect(format!("web-{k}"), x + (b - web) / 2.0, t, x + (b + web) / 2.0, d - t);
        rect(format!("top-{k}"), x, d - t, x + b, d);
    }
    let w = b * n as f64;
    items.push(Item::Dim { id: "b".into(), a: [0.0, 0.0], b: [w, 0.0], offset: -0.12 * d, text: format!("{w:.2} in"), input: Some("/ijoist".into()) });
    items.push(Item::Dim { id: "d".into(), a: [w, 0.0], b: [w, d], offset: -0.15 * d, text: format!("d = {d:.3} in"), input: Some("/ijoist".into()) });
    items.push(Item::Note { id: "label".into(), at: [w / 2.0, 1.12 * d], text: j.label.into(), size: 0.06 * d, anchor: Anchor::Middle });
    Sketch { items, warnings: vec!["Flange and web thickness are drawn, not checked: the maker's values cover the whole joist.".into()], unit: Unit::Inches, ..Default::default() }
}

fn section_view(j: &IJoist, plies: f64) -> View {
    View { id: "section".into(), title: "Section".into(), sketch: i_section(j, plies) }
}

pub fn views(i: &FloorJoistInput) -> Vec<View> {
    let Ok(b) = i.to_beam() else { return Vec::new() };
    let mut out: Vec<View> = describe::views(&b).into_iter().map(here).collect();
    if i.kind == JoistKind::IJoist && let Ok(j) = i.product() {
        // The factors picture is of NDS factors, which an I-joist has none of.
        out.retain(|v| v.id != "factors");
        for v in out.iter_mut().filter(|v| v.id == "section") {
            *v = section_view(&j, i.plies());
        }
    }
    out
}

/// The steps of a run, each with its pictures, tables and key results.
pub fn work_of(i: &FloorJoistInput, r: &FloorJoistResult) -> Work {
    let (Ok(b), Some(page)) = (i.to_beam(), super::page::page_of(i, r)) else { return Work::default() };
    let mut w = if i.kind == JoistKind::IJoist {
        maker_work(i, r, &b, wood_beam::steps_from(&page, Vec::new()))
    } else {
        let mut inside = wood_beam::work_steps(&r.beam);
        inside.extend(wood_beam::opened::opened(&b, &r.beam).steps);
        wood_beam::work_with(&b, &r.beam, wood_beam::steps_from(&page, inside))
    };
    for f in &mut w.figures {
        f.view = here(f.view.clone());
    }
    for (starts, mut t) in opened::tables(i, r) {
        t.steps = w.steps.iter().enumerate().filter(|(_, s)| s.title.starts_with(starts)).map(|(k, s)| s.number(k)).collect();
        if !t.steps.is_empty() {
            w.tables.push(t);
        }
    }
    w.key = key(i, r);
    w.basis = opened::basis(i, &b);
    w.checks = opened::checks(i, r, &b);
    w.passes_on = Some(opened::passes_on(r));
    w.diagram = Some(View { id: "diagrams".into(), title: "Shear, moment, and deflection".into(), sketch: describe::diagrams(&b, Some(&r.beam)) });
    w.second = opened::second(i, r, &b);
    w
}

/// An I-joist's steps with their pictures.
fn maker_work(i: &FloorJoistInput, r: &FloorJoistResult, b: &ses_wood::beam::WoodBeamInput, steps: Vec<WorkStep>) -> Work {
    let views = describe::views(b);
    let find = |id: &str| views.iter().find(|v| v.id == id).cloned();
    let governing = r.beam.combos.iter().find(|c| c.name == "D + L").or(r.beam.combos.first());
    let body = governing.map(|c| View { id: format!("fbd-{}", c.name), title: format!("Free body, one joist, {}", c.name), sketch: describe::free_body(b, &r.beam, c) });
    let mut figures: Vec<StepFigure> = Vec::new();
    for (k, s) in steps.iter().enumerate() {
        let n = s.number(k);
        let show = match s.group.as_str() {
            "Span and bearing" | "Bearing" => vec![find("supports")],
            "Joist and the maker's values" => vec![i.product().ok().map(|j| section_view(&j, i.plies()))],
            "Moment, shear and reaction" | "Bending" | "Shear" => vec![body.clone(), find("diagrams")],
            "Deflection" => vec![find("deflected")],
            _ => vec![find("elevation")],
        };
        for v in show.into_iter().flatten() {
            match figures.iter_mut().find(|f| f.view.id == v.id) {
                Some(f) => f.steps.push(n.clone()),
                None => figures.push(StepFigure { steps: vec![n.clone()], view: v, body: None }),
            }
        }
    }
    Work { steps, figures, ..Default::default() }
}

/// What goes on the drawings and what the row of joists needs.
pub fn key(i: &FloorJoistInput, r: &FloorJoistResult) -> Vec<(String, String)> {
    let g = &r.beam.geometry;
    let mut key = vec![
        ("Joist".to_string(), format!("{} @ {} in o.c.", r.section, num(r.spacing_in))),
        (if g.is_continuous() { "Spans" } else { "Clear span" }.into(), describe::lengths_text(g).replace("opening", "clear").replace("beam", "joist")),
        ("Floor load".into(), format!("{} psf dead, {} psf live", num(i.dead_psf), num(i.live_psf))),
    ];
    if let Some(c) = r.beam.combos.iter().find(|c| c.name == r.beam.governing_combo) {
        key.push(("Design moment, one joist".into(), format!("{} ft·lb at {:.2} ft ({})", wood_beam::n0(c.m), c.x_m, c.name)));
    }
    let largest = r.beam.combos.iter().flat_map(|c| c.r_max.iter().map(move |v| (*v, &c.name))).max_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((v, name)) = largest {
        key.push(("Largest reaction, one joist".into(), format!("{} lb ({name})", wood_beam::n0(v))));
    }
    let on: Vec<String> = i.beam.in_order().iter().zip(&g.names).map(|((_, s), n)| format!("{n}: {:.2} in on {}", s.length_in, s.on.label().to_lowercase())).collect();
    key.push(("Bearing provided".into(), on.join("; ")));
    if let Some(s) = r.spans.iter().find(|s| (s.spacing_in - r.spacing_in).abs() < 1e-6) {
        key.push(("Longest clear span at this spacing".into(), format!("{} ({} stops it)", ses_wood::beam::ft_in(s.clear_ft), s.governs.to_lowercase())));
    }
    if let Some(f) = r.frequency_hz {
        key.push(("Natural frequency (advice, no code limit)".into(), format!("{f:.1} Hz; 8 Hz or more feels solid")));
    }
    key
}
