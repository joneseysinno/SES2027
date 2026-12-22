//! One named load, with a magnitude for each type.
//!
//! The sheet offers a building surface when the project has one, and a
//! diaphragm wall line when the project has a wood-diaphragm run. A quick
//! calc has neither: the engineer labels the load and types the table.

use dioxus::prelude::*;
use serde_json::Value;
use ses_calc::loads::{CaseAmount, TypedLoad, source_building, source_diaphragm};
use ses_criteria::loads::refresh_building;
use ses_ui::{
    CellKind, CellValue, Choice, InputTable, TableCell, TableColumn, TableEdit, TableRow, Wide, use_get_when,
    use_project_scope,
};
use suite_analysis::client;
use suite_analysis::dto::RunDto;

use super::criteria_save::use_criteria_doc;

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
    /// Header of the height column ("Height" when not given): a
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

    let links = link_choices(&surfaces, &lines);
    let table_columns = table_columns(
        &columns,
        &places,
        kinds,
        show_width,
        show_x,
        show_ends,
        show_height.then(|| height_label.clone().unwrap_or_else(|| "Height".into())),
    );
    let rows: Vec<TableRow> = loads
        .iter()
        .map(|load| load_row(load, &table_columns, kinds, span_ft, &surfaces, &lines))
        .collect();
    let units: Vec<(&'static str, &'static str)> = columns.iter().map(|c| (c.id, c.unit)).collect();

    let on_edit = move |edit: TableEdit| {
        let mut next = loads.clone();
        match edit {
            TableEdit::Add { col, value, .. } => {
                let mut load = TypedLoad::entered("");
                if kinds {
                    // A new load is an area load, unless it is started by
                    // saying where it acts.
                    set_kind(&mut load, if col == "x" { "point" } else { "area" });
                }
                set_cell(&mut load, &col, value, kinds, &units);
                next.push(load);
            }
            TableEdit::Set { row, col, value } => {
                let Some(load) = next.get_mut(row) else { return };
                set_cell(load, &col, value, kinds, &units);
            }
            TableEdit::Duplicate { row } => {
                let Some(copy) = next.get(row).cloned() else { return };
                next.insert(row + 1, copy);
            }
            TableEdit::Delete { row } => {
                if row >= next.len() {
                    return;
                }
                next.remove(row);
            }
            TableEdit::Link { row, to } => {
                let ix = row.unwrap_or(next.len());
                if ix == next.len() {
                    next.push(TypedLoad::default());
                }
                let Some(load) = next.get_mut(ix) else { return };
                if !link_load(load, &to, &lines, kinds) {
                    return;
                }
                if let Some(docs) = docs.as_ref() {
                    ses_calc::loads::refresh_diaphragm(load, docs);
                }
                refresh_building(load, &criteria);
            }
            TableEdit::Unlink { row } => {
                let Some(load) = next.get_mut(row) else { return };
                unlink_load(load);
            }
            TableEdit::Expr { .. } => return,
        }
        on_change.call(next);
    };

    rsx! {
        Wide {
            InputTable {
                columns: table_columns,
                rows,
                links,
                no_links: "Nothing to link to: the project has no building surfaces (Building loads) and no wood diaphragm sheet.",
                disabled,
                on_edit,
            }
        }
    }
}

/// What a load row may follow: a building surface, or a wall line of a
/// diaphragm sheet.
fn link_choices(surfaces: &[(String, String)], lines: &[(String, String, String)]) -> Vec<Choice> {
    surfaces
        .iter()
        .map(|(id, name)| {
            Choice::new(format!("{SURFACE}{id}"), name.clone())
                .group("Building loads")
                .about("The surface's pressures, psf. They follow the building loads sheet.")
        })
        .chain(lines.iter().map(|(run, line, title)| {
            Choice::new(format!("{LINE}{run}/{line}"), title.clone())
                .group("Diaphragm lines")
                .about("The line's wind, seismic and earth reaction, lb. They follow the diaphragm sheet.")
        }))
        .collect()
}

const SURFACE: &str = "surface:";
const LINE: &str = "line:";

/// Point `load` at the choice `to`. Its width and place on the member stay.
fn link_load(load: &mut TypedLoad, to: &str, lines: &[(String, String, String)], kinds: bool) -> bool {
    if let Some(id) = to.strip_prefix(SURFACE) {
        unlink_load(load);
        load.source = source_building().into();
        load.surface_id = id.into();
        if kinds {
            // A surface gives pressures: the row is an area load.
            set_kind(load, "area");
        }
    } else if let Some((run, line, title)) =
        lines.iter().find(|(run, line, _)| to.strip_prefix(LINE) == Some(format!("{run}/{line}").as_str()))
    {
        unlink_load(load);
        load.source = source_diaphragm().into();
        load.diaphragm_id = run.clone();
        load.line = line.clone();
        if load.label.is_empty() {
            load.label = title.clone();
        }
        if kinds && load.place == "area" {
            // A reaction is a force: spread along the member, or at x.
            set_kind(load, "line");
        }
    } else {
        return false;
    }
    // The link's own magnitudes replace the typed ones.
    load.cases.clear();
    true
}

/// Make `load` a typed one again. Its numbers stay.
fn unlink_load(load: &mut TypedLoad) {
    load.source = TypedLoad::entered("").source;
    load.surface_id = String::new();
    load.diaphragm_id = String::new();
    load.line = String::new();
}

/// What `load` is linked to, in words.
fn link_name(load: &TypedLoad, surfaces: &[(String, String)], lines: &[(String, String, String)]) -> Option<String> {
    if load.is_entered() {
        return None;
    }
    let name = if load.source == source_building() {
        surfaces.iter().find(|(id, _)| *id == load.surface_id).map(|(_, name)| name.clone())
    } else {
        lines
            .iter()
            .find(|(run, line, _)| *run == load.diaphragm_id && *line == load.line)
            .map(|(_, _, title)| title.clone())
    };
    Some(name.unwrap_or_else(|| "a source this project no longer has".into()))
}

fn load_kinds() -> Vec<Choice> {
    vec![
        Choice::new("area", "Area (psf)").about("psf × load width LW, over the span or from–to"),
        Choice::new("line", "Line (plf)").about("plf, over the span or from–to (a wall above, a ledger)"),
        Choice::new("point", "Point (lb)").about("lb at x (a post, a girder truss)"),
    ]
}

/// The table's columns for what this sheet asks of a load.
fn table_columns(
    columns: &[LoadColumn],
    places: &[LoadPlaceOpt],
    kinds: bool,
    show_width: bool,
    show_x: bool,
    show_ends: bool,
    height_label: Option<String>,
) -> Vec<TableColumn> {
    let ft = |id: &str, label: &str, kind: CellKind| TableColumn::new(id, label, kind).unit("ft");
    let mut out = vec![
        TableColumn::new("label", "Load", CellKind::Text)
            .about("What the load is, as the printed sheet names it."),
    ];
    if kinds {
        out.push(
            TableColumn::new("kind", "Kind", CellKind::Choice(load_kinds()))
                .start("Area (psf)")
                .about("How the load sits on the member. It sets the unit of the row's magnitudes."),
        );
    }
    if !places.is_empty() {
        let list = std::iter::once(Choice::new("", "—")).chain(places.iter().map(|p| Choice::new(p.id, p.label)));
        out.push(
            TableColumn::new("place", "Where", CellKind::Choice(list.collect()))
                .start("—")
                .about("Where the load acts. It sets the unit: psf on the backfill, plf on the wall."),
        );
    }
    if show_width || kinds {
        out.push(
            ft("width", if kinds { "LW" } else { "Width" }, CellKind::number())
                .start("0")
                .about("Load width: the tributary width a pressure acts on. psf × ft = plf."),
        );
    }
    if show_x || kinds {
        out.push(ft("x", "x", CellKind::optional()).about("Where a point load or moment acts, from the left end."));
    }
    if show_ends || kinds {
        out.push(ft("from", "From", CellKind::optional()).about("Where the load starts, from the left end. Blank: the left end."));
        out.push(ft("to", "To", CellKind::optional()).about("Where the load ends, from the left end. Blank: the right end."));
    }
    if let Some(label) = height_label {
        out.push(
            ft("height", &label, CellKind::optional())
                .about("The height or length the row's pressure or force acts over, where the sheet uses one."),
        );
    }
    for c in columns {
        let about = match c.unit {
            "" if !kinds => format!("{} magnitude: psf on the backfill, plf on the wall. Service level, by type; the sheet combines them.", c.label),
            "" => format!("{} magnitude: psf on an area load, plf on a line load, lb on a point load. Service level, by type; the sheet combines them.", c.label),
            _ => format!("{} magnitude. Service level, by type; the sheet combines them.", c.label),
        };
        out.push(
            TableColumn::new(c.id, c.label, CellKind::number())
                .unit(c.unit)
                .start("0")
                .quiet_unit()
                .start_unit(if kinds { "psf" } else { "plf" })
                .about(about),
        );
    }
    out
}

fn load_row(
    load: &TypedLoad,
    columns: &[TableColumn],
    kinds: bool,
    span_ft: f64,
    surfaces: &[(String, String)],
    lines: &[(String, String, String)],
) -> TableRow {
    let link = link_name(load, surfaces, lines);
    let why = link.as_ref().map(|l| format!("From {l}. Unlink the row to type over it."));
    let kind = kind_of(load);
    let cells = columns
        .iter()
        .map(|c| match c.id.as_str() {
            "label" => TableCell::text(load.label.clone()),
            "kind" => TableCell::choice(kind).locked(why.clone()),
            "place" => TableCell::choice(load.place.clone()),
            "width" if kinds && kind != "area" => TableCell::not_used(),
            "width" => TableCell::number(load.width_ft),
            "x" if kinds && kind != "point" => TableCell::not_used(),
            "x" => TableCell::number(load.x_ft),
            "from" | "to" if kinds && kind == "point" => TableCell::not_used(),
            "from" => TableCell::number(load.from_ft),
            "to" => TableCell::number(load.to_ft),
            "height" => TableCell::number(load.height_ft),
            id => {
                let unit = magnitude_unit(load, &c.unit, kinds);
                TableCell::number(load.in_unit(id, unit, span_ft)).unit(unit).locked(why.clone())
            }
        })
        .collect();
    TableRow { cells, link }
}

/// The unit a magnitude of this row is shown and typed in: the column's,
/// else the row's own.
fn magnitude_unit<'a>(load: &TypedLoad, column: &'a str, kinds: bool) -> &'a str {
    match (column.is_empty(), kinds) {
        (false, _) => column,
        (true, true) => kind_unit(kind_of(load)),
        (true, false) => place_unit(&load.place),
    }
}

/// Write one cell into `load`. `units` are the magnitude columns.
fn set_cell(load: &mut TypedLoad, col: &str, value: CellValue, kinds: bool, units: &[(&'static str, &'static str)]) {
    match (col, value) {
        ("label", CellValue::Text(t)) => load.label = t,
        ("kind", CellValue::Choice(k)) => set_kind(load, &k),
        ("place", CellValue::Choice(p)) => load.place = p,
        ("width", CellValue::Number(v)) => load.width_ft = v.unwrap_or(0.0),
        // A point load is told by its x, so clearing the box is x = 0.
        ("x", CellValue::Number(v)) => load.x_ft = v.or(Some(0.0)),
        ("from", CellValue::Number(v)) => load.from_ft = v,
        ("to", CellValue::Number(v)) => load.to_ft = v,
        ("height", CellValue::Number(v)) => load.height_ft = v,
        (id, CellValue::Number(v)) => {
            if let Some((id, unit)) = units.iter().find(|(c, _)| *c == id) {
                let unit = magnitude_unit(load, unit, kinds);
                set_amount(load, id, v.unwrap_or(0.0), unit);
            }
        }
        _ => {}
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

#[cfg(test)]
mod tests {
    use super::*;

    fn lines() -> Vec<(String, String, String)> {
        vec![("run1".into(), "A".into(), "Roof diaphragm — Line A".into())]
    }

    #[test]
    fn linking_a_row_keeps_its_place_and_drops_the_typed_numbers() {
        let mut l = TypedLoad::entered("");
        set_kind(&mut l, "area");
        l.width_ft = 6.0;
        set_amount(&mut l, "dead", 15.0, "psf");
        assert!(link_load(&mut l, "surface:roof", &lines(), true));
        assert_eq!((l.source.as_str(), l.surface_id.as_str(), l.width_ft), (source_building(), "roof", 6.0));
        assert!(l.cases.is_empty());
        assert_eq!(kind_of(&l), "area");
        // To a diaphragm line instead: a force, not a pressure.
        assert!(link_load(&mut l, "line:run1/A", &lines(), true));
        assert!(l.surface_id.is_empty());
        assert_eq!((l.diaphragm_id.as_str(), l.line.as_str(), kind_of(&l)), ("run1", "A", "line"));
        assert_eq!(l.label, "Roof diaphragm — Line A");
        assert!(!link_load(&mut l, "line:gone/B", &lines(), true));
    }

    #[test]
    fn unlinking_keeps_the_numbers() {
        let mut l = TypedLoad { source: source_building().into(), surface_id: "roof".into(), ..TypedLoad::default() };
        set_amount(&mut l, "dead", 15.0, "psf");
        assert_eq!(link_name(&l, &[("roof".into(), "Roof".into())], &[]).as_deref(), Some("Roof"));
        unlink_load(&mut l);
        assert!(l.is_entered());
        assert_eq!(l.amount("dead").map(|c| c.value), Some(15.0));
        assert_eq!(link_name(&l, &[], &[]), None);
    }

    #[test]
    fn a_cell_writes_in_its_rows_unit() {
        let units = [("dead", ""), ("wind", "lb")];
        let mut l = TypedLoad::entered("");
        set_kind(&mut l, "point");
        set_cell(&mut l, "dead", CellValue::Number(Some(500.0)), true, &units);
        assert_eq!(l.amount("dead").map(|c| c.unit.as_str()), Some("lb"));
        set_cell(&mut l, "x", CellValue::Number(None), true, &units);
        assert_eq!(l.x_ft, Some(0.0), "still a point load");
        set_cell(&mut l, "wind", CellValue::Number(Some(2.0)), false, &units);
        assert_eq!(l.amount("wind").map(|c| c.unit.as_str()), Some("lb"));
    }
}
