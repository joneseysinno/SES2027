//! One named load, with a magnitude for each type.
//!
//! The sheet offers a building surface when the project has one, and a
//! diaphragm wall line when the project has a wood-diaphragm run. A quick
//! calc has neither: the engineer labels the load and types the table.

use dioxus::prelude::*;
use serde_json::Value;
use ses_calc::loads::{CaseAmount, TypedLoad, source_building, source_diaphragm};
use ses_criteria::loads::refresh_building;
use ses_ui::{Button, Choice, EngineerInput, Wide, use_get_when, use_project_scope};
use suite_analysis::client;
use suite_analysis::dto::RunDto;

use super::criteria_save::use_criteria_doc;

const CSS: &str = r#"
.le .tools { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin: 4px 0 8px; }
.le select { max-width: 280px; }
.le .empty { color: var(--muted); font-size: 12px; margin: 4px 0; }
.le table { width: 100%; border-collapse: collapse; font-size: 12px; }
.le th { text-align: left; font-weight: 600; padding: 2px 4px; color: var(--muted); }
.le td { padding: 1px 3px; vertical-align: middle; }
.le .remove { padding: 0 6px; }
"#;

/// A column in the type table. `id` is the load type (`dead`, `wind`, …).
#[derive(Clone, PartialEq)]
pub struct LoadColumn {
    pub id: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
}

#[derive(Clone, PartialEq)]
pub struct LoadPlaceOpt {
    pub id: &'static str,
    pub label: &'static str,
}

#[component]
pub fn LoadEntries(
    loads: Vec<TypedLoad>,
    columns: Vec<LoadColumn>,
    /// Member length, ft. Pressure and a line load become a force over this span.
    #[props(default)]
    span_ft: f64,
    #[props(default)] show_width: bool,
    #[props(default)] show_height: bool,
    /// Header of the height column ("Height (ft)" when not given): a
    /// column's tributary rows use it for the length.
    #[props(default)] height_label: Option<String>,
    #[props(default)] show_x: bool,
    #[props(default)] show_ends: bool,
    #[props(default)] places: Vec<LoadPlaceOpt>,
    /// One list of every kind of load on a member: each row is an area
    /// load (psf × load width), a line load (plf, full or from–to) or a
    /// point load (lb at x), picked in a Kind column. Columns with an empty
    /// unit take the row's unit; width, x and from–to show where they apply.
    #[props(default)]
    kinds: bool,
    /// When false, a linked row is shown but a criteria or diaphragm change
    /// is not written back. A legacy diaphragm link uses this so opening the
    /// sheet does not replace the governing combination.
    #[props(default = true)]
    refresh: bool,
    #[props(default)] disabled: bool,
    on_change: EventHandler<Vec<TypedLoad>>,
) -> Element {
    let scope = use_project_scope();
    let project_id = scope.map(|s| s()).unwrap_or_default();
    let criteria_doc = use_criteria_doc(if project_id.is_empty() {
        None
    } else {
        Some(project_id)
    });
    let runs = use_get_when::<Vec<RunDto>>(move || {
        let project = scope.map(|s| s()).unwrap_or_default();
        if project.is_empty() {
            None
        } else {
            Some(client::project_runs(project))
        }
    });

    let criteria = criteria_doc
        .as_ref()
        .and_then(|d| d.get())
        .unwrap_or_default();
    let listed = listed_runs(&runs);
    let surfaces: Vec<(String, String)> = criteria
        .surfaces
        .iter()
        .map(|s| (s.id.clone(), s.name.clone()))
        .collect();
    let lines = diaphragm_lines(&listed);
    let docs = diaphragm_docs(&listed);

    let mut held = use_signal(|| loads.clone());
    if held.peek().clone() != loads {
        held.set(loads.clone());
    }
    let mut refresh_flag = use_signal(|| refresh);
    if *refresh_flag.peek() != refresh {
        refresh_flag.set(refresh);
    }
    {
        let on_change = on_change;
        use_effect(move || {
            let criteria = criteria_doc
                .as_ref()
                .and_then(|d| d.get())
                .unwrap_or_default();
            let list = listed_runs(&runs);
            if !refresh_flag() {
                return;
            }
            let docs = diaphragm_docs(&list);
            let mut next = held.peek().clone();
            let mut changed = false;
            for load in &mut next {
                let before = load.clone();
                if let Some(docs) = docs.as_ref() {
                    ses_calc::loads::refresh_diaphragm(load, docs);
                }
                refresh_building(load, &criteria);
                if load != &before {
                    changed = true;
                }
            }
            if changed {
                on_change.call(next);
            }
        });
    }

    let add_entered = {
        let loads = loads.clone();
        move |_| {
            let mut next = loads.clone();
            let mut row = TypedLoad::entered("");
            if kinds {
                row.place = "area".into();
            }
            next.push(row);
            on_change.call(next);
        }
    };
    let add_surface = {
        let loads = loads.clone();
        let criteria = criteria.clone();
        move |id: String| {
            if id.is_empty() {
                return;
            }
            let mut load = TypedLoad::default();
            load.source = source_building().into();
            load.surface_id = id;
            refresh_building(&mut load, &criteria);
            let mut next = loads.clone();
            next.push(load);
            on_change.call(next);
        }
    };
    let add_line = {
        let loads = loads.clone();
        let lines = lines.clone();
        let docs = docs.clone();
        move |index: String| {
            let Ok(n) = index.parse::<usize>() else {
                return;
            };
            let Some((run_id, line, title)) = lines.get(n) else {
                return;
            };
            let mut load = TypedLoad::default();
            load.source = source_diaphragm().into();
            load.diaphragm_id = run_id.clone();
            load.line = line.clone();
            load.label = title.clone();
            if let Some(docs) = docs.as_ref() {
                ses_calc::loads::refresh_diaphragm(&mut load, docs);
                if load.label.is_empty() {
                    load.label = title.clone();
                }
            }
            let mut next = loads.clone();
            next.push(load);
            on_change.call(next);
        }
    };

    rsx! {
        style { {CSS} }
        div { class: "le",
            if !disabled {
                div { class: "tools",
                    if !surfaces.is_empty() {
                        select {
                            value: "",
                            onchange: move |e: Event<FormData>| add_surface(e.value()),
                            option { value: "", "Add a building load…" }
                            for (id, name) in surfaces.iter() {
                                option { value: "{id}", "{name}" }
                            }
                        }
                    }
                    if !lines.is_empty() {
                        select {
                            value: "",
                            onchange: move |e: Event<FormData>| add_line(e.value()),
                            option { value: "", "Link a diaphragm line…" }
                            for (n, (_, _, title)) in lines.iter().enumerate() {
                                option { value: "{n}", "{title}" }
                            }
                        }
                    }
                    Button { small: true, onclick: add_entered, "Add load" }
                }
            }
            if loads.is_empty() && surfaces.is_empty() {
                p { class: "empty", "No building loads yet. Label a load and enter each type." }
            }
            if !loads.is_empty() {
                Wide {
                    table {
                        thead {
                            tr {
                                th { "Load" }
                                if kinds { th { "Kind" } }
                                if !places.is_empty() { th { "Where" } }
                                if show_width || kinds { th { if kinds { "LW (ft)" } else { "Width (ft)" } } }
                                if show_x || kinds { th { "x (ft)" } }
                                if show_ends || kinds { th { "From (ft)" } th { "To (ft)" } }
                                if show_height { th { {height_label.clone().unwrap_or_else(|| "Height (ft)".into())} } }
                                for col in columns.iter() {
                                    th {
                                        if col.unit.is_empty() { "{col.label}" } else { "{col.label} ({col.unit})" }
                                    }
                                }
                                th {}
                            }
                        }
                        tbody {
                            for (i, load) in loads.iter().enumerate() {
                                tr { key: "{i}",
                                    td {
                                        EngineerInput {
                                            compact: true,
                                            text: Some(load.label.clone()),
                                            disabled: disabled,
                                            on_text: {
                                                let loads = loads.clone();
                                                move |text: String| {
                                                    let mut next = loads.clone();
                                                    if let Some(l) = next.get_mut(i) {
                                                        l.label = text;
                                                    }
                                                    on_change.call(next);
                                                }
                                            },
                                        }
                                    }
                                    if kinds {
                                        td {
                                            EngineerInput {
                                                compact: true,
                                                disabled: disabled || !load.is_entered(),
                                                choice: Some(kind_of(load).to_string()),
                                                choices: vec![
                                                    Choice::new("area", "Area").about("psf × load width LW, over the span or from–to"),
                                                    Choice::new("line", "Line").about("plf, over the span or from–to (a wall above, a ledger)"),
                                                    Choice::new("point", "Point").about("lb at x (a post, a girder truss)"),
                                                ],
                                                on_choice: {
                                                    let loads = loads.clone();
                                                    move |v: String| {
                                                        let mut next = loads.clone();
                                                        if let Some(l) = next.get_mut(i) {
                                                            set_kind(l, &v);
                                                        }
                                                        on_change.call(next);
                                                    }
                                                },
                                            }
                                        }
                                    }
                                    if !places.is_empty() {
                                        td {
                                            EngineerInput {
                                                compact: true,
                                                disabled: disabled,
                                                choice: Some(load.place.clone()),
                                                choices: std::iter::once(Choice::new("", "—"))
                                                    .chain(places.iter().map(|p| Choice::new(p.id, p.label)))
                                                    .collect::<Vec<_>>(),
                                                on_choice: {
                                                    let loads = loads.clone();
                                                    let places = places.clone();
                                                    move |v: String| {
                                                        let mut next = loads.clone();
                                                        if let Some(l) = next.get_mut(i) {
                                                            if places.iter().any(|p| p.id == v) {
                                                                l.place = v;
                                                            }
                                                        }
                                                        on_change.call(next);
                                                    }
                                                },
                                            }
                                        }
                                    }
                                    if kinds && kind_of(load) != "area" {
                                        td { class: "muted", "—" }
                                    } else if show_width || kinds {
                                        td {
                                            EngineerInput {
                                                compact: true,
                                                unit: "ft",
                                                value: Some(load.width_ft),
                                                disabled: disabled,
                                                on_value: {
                                                    let loads = loads.clone();
                                                    move |v: Option<f64>| {
                                                        let mut next = loads.clone();
                                                        if let Some(l) = next.get_mut(i) {
                                                            l.width_ft = v.unwrap_or(0.0);
                                                        }
                                                        on_change.call(next);
                                                    }
                                                },
                                            }
                                        }
                                    }
                                    if kinds && kind_of(load) != "point" {
                                        td { class: "muted", "—" }
                                    } else if show_x || kinds {
                                        td { {opt_ft(loads.clone(), i, load.x_ft, disabled, on_change, |l, v| l.x_ft = v.or(Some(0.0)))} }
                                    }
                                    if kinds && kind_of(load) == "point" {
                                        td { class: "muted", "—" }
                                        td { class: "muted", "—" }
                                    } else if show_ends || kinds {
                                        td { {opt_ft(loads.clone(), i, load.from_ft, disabled, on_change, |l, v| l.from_ft = v)} }
                                        td { {opt_ft(loads.clone(), i, load.to_ft, disabled, on_change, |l, v| l.to_ft = v)} }
                                    }
                                    if show_height {
                                        td { {opt_ft(loads.clone(), i, load.height_ft, disabled, on_change, |l, v| l.height_ft = v)} }
                                    }
                                    for col in columns.iter() {
                                        {
                                            let unit = if !col.unit.is_empty() { col.unit } else if kinds { kind_unit(kind_of(load)) } else { place_unit(&load.place) };
                                            rsx! { td {
                                                EngineerInput {
                                                    compact: true,
                                                    unit: unit.to_string(),
                                                    value: Some(load.in_unit(col.id, unit, span_ft)),
                                                    disabled: disabled || !load.is_entered(),
                                                    on_value: {
                                                        let loads = loads.clone();
                                                        let id = col.id;
                                                        let unit = unit.to_string();
                                                        move |v: Option<f64>| {
                                                            let mut next = loads.clone();
                                                            if let Some(l) = next.get_mut(i) {
                                                                set_amount(l, id, v.unwrap_or(0.0), &unit);
                                                            }
                                                            on_change.call(next);
                                                        }
                                                    },
                                                }
                                            } }
                                        }
                                    }
                                    td {
                                        if !disabled {
                                            Button {
                                                small: true,
                                                ghost: true,
                                                onclick: {
                                                    let loads = loads.clone();
                                                    move |_| {
                                                        let mut next = loads.clone();
                                                        if i < next.len() {
                                                            next.remove(i);
                                                        }
                                                        on_change.call(next);
                                                    }
                                                },
                                                "Remove"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// What a row of a `kinds` list is: its own choice, else read from it.
pub fn kind_of(load: &TypedLoad) -> &'static str {
    if load.x_ft.is_some() {
        return "point";
    }
    match load.place.as_str() {
        "area" => "area",
        "line" => "line",
        _ if load.width_ft > 0.0 || load.cases.iter().any(|c| c.unit == "psf") => "area",
        _ => "line",
    }
}

fn kind_unit(kind: &str) -> &'static str {
    match kind {
        "area" => "psf",
        "point" => "lb",
        _ => "plf",
    }
}

/// Make `load` a row of `kind`, keeping the numbers typed (now in the
/// kind's unit).
fn set_kind(load: &mut TypedLoad, kind: &str) {
    let unit = kind_unit(kind);
    match kind {
        "point" => {
            load.x_ft = Some(load.x_ft.or(load.from_ft).unwrap_or(0.0));
            load.from_ft = None;
            load.to_ft = None;
            load.place = String::new();
        }
        _ => {
            load.x_ft = None;
            load.place = kind.into();
        }
    }
    for c in &mut load.cases {
        c.unit = unit.into();
    }
}

fn place_unit(place: &str) -> &'static str {
    if place == "Backfill" { "psf" } else { "plf" }
}

fn set_amount(load: &mut TypedLoad, id: &str, value: f64, unit: &str) {
    if let Some(c) = load.cases.iter_mut().find(|c| c.load == id) {
        c.value = value;
        c.unit = unit.into();
    } else if value != 0.0 {
        load.cases.push(CaseAmount::new(id, value, unit));
    }
}

fn opt_ft(
    loads: Vec<TypedLoad>,
    index: usize,
    value: Option<f64>,
    disabled: bool,
    on_change: EventHandler<Vec<TypedLoad>>,
    write: fn(&mut TypedLoad, Option<f64>),
) -> Element {
    rsx! {
        EngineerInput {
            compact: true,
            unit: "ft",
            optional: true,
            value: value,
            disabled: disabled,
            on_value: move |v: Option<f64>| {
                let mut next = loads.clone();
                if let Some(l) = next.get_mut(index) {
                    write(l, v);
                }
                on_change.call(next);
            },
        }
    }
}

fn listed_runs(runs: &Resource<Result<Option<Vec<RunDto>>, ses_ports::client::ApiError>>) -> Vec<RunDto> {
    runs.read()
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .and_then(|list| list.as_ref())
        .cloned()
        .unwrap_or_default()
}

fn diaphragm_lines(list: &[RunDto]) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for run in list.iter().filter(|r| r.calculator == "wood_diaphragm") {
        let title = if run.title.is_empty() {
            "Diaphragm".to_string()
        } else {
            run.title.clone()
        };
        let Some(lines) = run.result.get("lines").and_then(Value::as_array) else {
            continue;
        };
        for line in lines {
            let Some(label) = line.get("label").and_then(Value::as_str) else {
                continue;
            };
            if label.is_empty() {
                continue;
            }
            out.push((
                run.id.to_string(),
                label.to_string(),
                format!("{title} — Line {label}"),
            ));
        }
    }
    out
}

fn diaphragm_docs(list: &[RunDto]) -> Option<Value> {
    let mut map = serde_json::Map::new();
    for run in list.iter().filter(|r| r.calculator == "wood_diaphragm") {
        map.insert(run.id.to_string(), run.result.clone());
    }
    if map.is_empty() {
        None
    } else {
        Some(Value::Object(map))
    }
}
