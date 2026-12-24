//! One named load to a row, with its types nested in one cell: a small table
//! of type and magnitude (aj, 2026-12-22).
//!
//! The sheet offers a building surface when the project has one, and a
//! diaphragm wall line when the project has a wood-diaphragm run. A quick
//! calc has neither: the engineer labels the load and types the table.

use dioxus::prelude::*;
use serde_json::Value;
use ses_calc::loads::{
    CaseAmount, LoadList, RowRule, TAPER_LOAD, TAPER_WIDTH, TypedLoad, at_to, kind_of, kind_unit, source_building, source_diaphragm, taper_of,
};
use ses_calc::schema::Schema;
use ses_calc_ui::ExprStore;
use ses_criteria::loads::refresh_building;
use ses_ui::{
    AmountLine, AmountType, CellKind, CellValue, Choice, InputTable, ProjectName, TableCell, TableColumn, TableEdit, TableRow, Wide, use_get_when,
    use_project_scope,
};
use suite_analysis::client;
use suite_analysis::dto::RunDto;

use super::criteria_save::use_criteria_doc;

#[derive(Clone, PartialEq)]
pub struct LoadPlaceOpt {
    pub id: &'static str,
    pub label: &'static str,
}

/// The load list at `path` of a method's schema.
pub fn load_list(schema: &Schema, path: &str) -> LoadList {
    schema.load_list(path).cloned().unwrap_or_else(|| LoadList::new(path, "Loads", "", &[]))
}

#[component]
pub fn LoadEntries(
    loads: Vec<TypedLoad>,
    /// The list as the method describes it (`Schema::load_list`): where it
    /// is in the input, its magnitude columns and what a row goes by. In a
    /// list by kind each row is an area load (psf × load width), a line
    /// load (plf, full or from–to) or a point load (lb at x), and width, x
    /// and from–to show where they apply.
    list: LoadList,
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
    /// When false, a linked row is shown but a criteria or diaphragm change
    /// is not written back. A legacy diaphragm link uses this so opening the
    /// sheet does not replace the governing combination.
    #[props(default = true)]
    refresh: bool,
    /// The tag the sheet's picture gives each row without a name (`P1`,
    /// `W2`), shown grey in its Load cell.
    #[props(default)]
    tags: Vec<String>,
    #[props(default)] disabled: bool,
    on_change: EventHandler<Vec<TypedLoad>>,
) -> Element {
    let kinds = list.rows == RowRule::Kind;
    // The page keeps expressions: each number keeps what was typed for it.
    let store = try_use_context::<ExprStore>();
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

    // What the other sheets give, a reaction to a choice (ADR 0163).
    let results: Vec<ResultRow> = store.map(|s| result_rows(&list, &s.project.0.read(), &lines)).unwrap_or_default();
    let mut links = link_choices(&surfaces, &lines);
    links.extend(results.iter().map(ResultRow::choice));
    let table_columns = table_columns(
        &list,
        &places,
        show_width,
        show_x,
        show_ends,
        show_height.then(|| height_label.clone().unwrap_or_else(|| "Height".into())),
        // Only while a row needs it: the table is wide enough as it is.
        loads.iter().any(|l| list.uses(l, "width_to")),
    );
    let rows: Vec<TableRow> = loads
        .iter()
        .enumerate()
        .map(|(ix, load)| {
            let result = store.and_then(|s| result_of(load, &list, ix, &s.exprs.read(), &results));
            let mut row = load_row(load, &table_columns, &list, span_ft, &surfaces, &lines, result.as_deref());
            if let (Some(cell), Some(tag)) = (row.cells.first_mut(), tags.get(ix)) {
                cell.placeholder = tag.clone();
            }
            if let Some(s) = store {
                let fill = |cell: &mut TableCell, id: &str| {
                    if list.uses(load, id) {
                        let at = format!("{}/{ix}/{id}", list.path);
                        cell.expr = s.exprs.read().get(&at).cloned();
                        cell.invalid = s.problem(&at);
                    }
                };
                for (cell, c) in row.cells.iter_mut().zip(&table_columns) {
                    let CellValue::Amounts(lines) = &mut cell.value else {
                        fill(cell, &c.id);
                        continue;
                    };
                    for line in lines.iter_mut() {
                        fill(&mut line.cell, &line.id);
                        if let Some(to) = &mut line.to {
                            fill(to, &at_to(&line.id));
                        }
                    }
                    // An expression the sheet cannot work has no amount yet,
                    // but its line must be there to be fixed.
                    // A row that takes a whole reaction leaves its zeros out.
                    let whole = result.is_some();
                    for m in &list.columns {
                        if lines.iter().any(|l| l.id == m.id) || (whole && s.problem(&format!("{}/{ix}/{}", list.path, m.id)).is_none()) {
                            continue;
                        }
                        let mut number = TableCell::number(None);
                        fill(&mut number, &m.id);
                        let mut line = AmountLine::new(m.id.clone(), number);
                        if list.uses(load, &at_to(&m.id)) {
                            let mut to = TableCell::number(None);
                            fill(&mut to, &at_to(&m.id));
                            line.to = Some(to);
                        }
                        if line.cell.expr.is_some() || line.to.as_ref().is_some_and(|t| t.expr.is_some()) {
                            lines.push(line);
                        }
                    }
                }
            }
            row
        })
        .collect();
    let names = store.map(|s| s.names.read().clone()).unwrap_or_default();
    let anchor = ses_ui::input_id(&list.path);
    let path = list.path.clone();

    let on_edit = move |edit: TableEdit| {
        let mut next = loads.clone();
        let table = list.path.as_str();
        match edit {
            TableEdit::Add { col, value, expr } => {
                let mut load = TypedLoad::entered("");
                if kinds {
                    // A new load is an area load, unless it is started by
                    // saying where it acts.
                    set_kind(&mut load, if col == "x" { "point" } else { "area" });
                }
                set_cell(&mut load, &col, value, &list);
                if let Some(s) = store {
                    s.set(&format!("{table}/{}/{col}", next.len()), expr);
                }
                next.push(load);
            }
            TableEdit::Set { row, col, value } => {
                let Some(load) = next.get_mut(row) else { return };
                set_cell(load, &col, value, &list);
                forget_unused(store, &list, row, load);
            }
            TableEdit::Expr { row, col, expr } => {
                let Some(s) = store else { return };
                let typed = expr.is_some();
                s.set(&format!("{table}/{row}/{col}"), expr);
                // A sheet from before load lists shows rows it has not
                // stored yet. An expression needs its row there, also when
                // it works out to the number already shown.
                if !typed {
                    return;
                }
            }
            TableEdit::Retype { row, from, to } => {
                let Some(load) = next.get_mut(row) else { return };
                retype(load, &from, &to, &list);
                if let Some(s) = store {
                    for (from, to) in [(from.clone(), to.clone()), (at_to(&from), at_to(&to))] {
                        let (old, new) = (format!("{table}/{row}/{from}"), format!("{table}/{row}/{to}"));
                        let expr = s.exprs.peek().get(&old).cloned();
                        s.set(&old, None);
                        s.set(&new, expr);
                    }
                }
            }
            TableEdit::Clear { row, col } => {
                let Some(load) = next.get_mut(row) else { return };
                load.cases.retain(|c| c.load != col);
                if let Some(s) = store {
                    s.set(&format!("{table}/{row}/{col}"), None);
                    s.set(&format!("{table}/{row}/{}", at_to(&col)), None);
                }
            }
            TableEdit::Duplicate { row } => {
                let Some(copy) = next.get(row).cloned() else { return };
                if let Some(s) = store {
                    s.duplicate_row(table, row);
                }
                next.insert(row + 1, copy);
            }
            TableEdit::Delete { row } => {
                if row >= next.len() {
                    return;
                }
                if let Some(s) = store {
                    s.remove_row(table, row);
                }
                next.remove(row);
            }
            TableEdit::Link { row, to } => {
                let ix = row.unwrap_or(next.len());
                if ix == next.len() {
                    next.push(TypedLoad::default());
                }
                let Some(load) = next.get_mut(ix) else { return };
                if let Some(r) = to.strip_prefix(RESULT).and_then(|p| results.iter().find(|r| r.prefix == p)) {
                    let Some(s) = store else { return };
                    link_result(load, r, &list);
                    forget_unused(store, &list, ix, load);
                    for m in &list.columns {
                        let expr = r.cases.iter().any(|(id, _)| *id == m.id).then(|| format!("{}_{}", r.prefix, m.id));
                        s.set(&format!("{table}/{ix}/{}", m.id), expr);
                        s.set(&format!("{table}/{ix}/{}", at_to(&m.id)), None);
                    }
                    on_change.call(next);
                    return;
                }
                if !link_load(load, &to, &lines, kinds) {
                    return;
                }
                if let Some(docs) = docs.as_ref() {
                    ses_calc::loads::refresh_diaphragm(load, docs);
                }
                refresh_building(load, &criteria);
                forget_unused(store, &list, ix, load);
            }
            TableEdit::Unlink { row } => {
                let Some(load) = next.get_mut(row) else { return };
                if let Some(s) = store
                    && result_of(load, &list, row, &s.exprs.peek(), &results).is_some()
                {
                    for m in &list.columns {
                        s.set(&format!("{table}/{row}/{}", m.id), None);
                    }
                }
                unlink_load(load);
            }
        }
        on_change.call(next);
    };

    rsx! {
        Wide {
            // Where "Show the input" brings the reader.
            div { id: anchor,
                InputTable {
                    path,
                    columns: table_columns,
                    rows,
                    expressions: store.is_some(),
                    names,
                    links,
                    no_links: "Nothing to link to: the project has no building surfaces (Building loads) and no other sheet with a result this list takes.",
                    disabled,
                    on_edit,
                }
            }
        }
    }
}

/// Forget the expressions of `row` whose cells `load` no longer types in: a
/// linked row's magnitudes, or x once it is not a point load.
fn forget_unused(store: Option<ExprStore>, list: &LoadList, row: usize, load: &TypedLoad) {
    let Some(s) = store else { return };
    let prefix = format!("{}/{row}/", list.path);
    let gone: Vec<String> = s
        .exprs
        .peek()
        .keys()
        .filter(|p| p.strip_prefix(&prefix).is_some_and(|col| !list.uses(load, col)))
        .cloned()
        .collect();
    for path in gone {
        s.set(&path, None);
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

/// A result of another sheet that comes case by case (a truss's left
/// reaction): one choice fills a whole row.
#[derive(Debug, Clone, PartialEq)]
struct ResultRow {
    /// What the names of its cases start with (`roof_trusses_left`).
    prefix: String,
    sheet: String,
    group: String,
    unit: String,
    /// The load types this list has a column for, and their values now.
    cases: Vec<(String, f64)>,
}

impl ResultRow {
    fn title(&self) -> String {
        if self.group.is_empty() { self.sheet.clone() } else { format!("{}, {}", self.sheet, self.group) }
    }

    fn choice(&self) -> Choice {
        Choice::new(format!("{RESULT}{}", self.prefix), format!("{} ({})", if self.group.is_empty() { &self.sheet } else { &self.group }, self.unit))
            .group(format!("Results of {}", self.sheet))
            .about("Every load type of that result. The row follows its sheet.")
    }
}

/// The results in `names` a row of `list` may take whole. A diaphragm line
/// has its own choice (`lines`).
fn result_rows(list: &LoadList, names: &[ProjectName], lines: &[(String, String, String)]) -> Vec<ResultRow> {
    let mut out: Vec<ResultRow> = Vec::new();
    for n in names {
        let Some(sheet) = &n.sheet else { continue };
        if lines.iter().any(|(run, _, _)| run == sheet) {
            continue;
        }
        // The type is a whole part of the key. `pier_1/tension_wind` is not a
        // wind load: it is combined already, at ASD level.
        let Some(id) = n.key.rsplit('/').next().filter(|id| list.columns.iter().any(|c| c.id == *id)) else { continue };
        let Some(prefix) = n.name.strip_suffix(id).and_then(|p| p.strip_suffix('_')) else { continue };
        let fits = match list.rows {
            RowRule::Kind => matches!(n.unit.as_str(), "lb" | "plf"),
            _ => list.columns.iter().any(|c| c.id == id && (c.unit == n.unit || (c.unit.is_empty() && n.unit == "plf"))),
        };
        if !fits {
            continue;
        }
        match out.iter_mut().find(|r| r.prefix == prefix) {
            Some(r) => r.cases.push((id.to_string(), n.value)),
            None => out.push(ResultRow {
                prefix: prefix.to_string(),
                sheet: n.source.clone(),
                group: n.group.clone(),
                unit: n.unit.clone(),
                cases: vec![(id.to_string(), n.value)],
            }),
        }
    }
    out
}

/// Make `load` the row of `r`. Its place on the member stays.
fn link_result(load: &mut TypedLoad, r: &ResultRow, list: &LoadList) {
    unlink_load(load);
    load.cases.clear();
    if load.label.is_empty() {
        load.label = r.title();
    }
    if list.rows == RowRule::Kind {
        set_kind(load, if r.unit == "lb" { "point" } else { "line" });
    }
    for (id, v) in &r.cases {
        set_cell(load, id, CellValue::Number(Some(*v)), list);
    }
}

/// The result the row `ix` takes whole, in words: each of its load types is
/// the same result's.
fn result_of(load: &TypedLoad, list: &LoadList, ix: usize, exprs: &ses_calc::exprs::Exprs, results: &[ResultRow]) -> Option<String> {
    if !load.is_entered() {
        return None;
    }
    let typed: Vec<(&str, &String)> =
        list.columns.iter().filter_map(|m| Some((m.id.as_str(), exprs.get(&format!("{}/{ix}/{}", list.path, m.id))?))).collect();
    let r = results.iter().find(|r| {
        typed.len() == r.cases.len() && typed.iter().all(|(id, e)| e.strip_prefix(r.prefix.as_str()).and_then(|t| t.strip_prefix('_')) == Some(*id))
    })?;
    load.cases.iter().all(|c| r.cases.iter().any(|(id, _)| *id == c.load)).then(|| r.title())
}

const RESULT: &str = "result:";
const SURFACE: &str = "surface:";
const LINE: &str = "line:";

/// Point `load` at the choice `to`. Its width and place on the member stay.
fn link_load(load: &mut TypedLoad, to: &str, lines: &[(String, String, String)], kinds: bool) -> bool {
    if let Some(id) = to.strip_prefix(SURFACE) {
        unlink_load(load);
        load.source = source_building().into();
        load.surface_id = id.into();
        if kinds {
            // A surface gives pressures: the row is an area load. Its width
            // may still taper.
            let kind = if taper_of(load) == TAPER_WIDTH { AREA_WIDTH } else { "area" };
            set_kind(load, kind);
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
        if kinds && (load.place == "area" || !load.taper.is_empty()) {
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

/// The kinds that taper: what the load is and what runs from From to To.
const AREA_WIDTH: &str = "area_width";
const AREA_LOAD: &str = "area_load";
const LINE_LOAD: &str = "line_load";

/// The kinds a row may be; the tapered ones when the method reads them.
fn load_kinds(tapers: bool) -> Vec<Choice> {
    let mut out = vec![
        Choice::new("area", "Area (psf)").about("psf × load width LW, over the span or from–to"),
        Choice::new("line", "Line (plf)").about("plf, over the span or from–to (a wall above, a ledger)"),
        Choice::new("point", "Point (lb)").about("lb at x (a post, a girder truss)"),
    ];
    if tapers {
        out.extend([
            Choice::new(AREA_WIDTH, "Taper LW")
                .about("psf × a load width that runs straight from LW at From to LW at To (a hip, a wall at an angle to the beam)"),
            Choice::new(AREA_LOAD, "Taper psf")
                .about("Each psf runs straight from its value at From to its value at To (drifted snow), times one load width LW"),
            Choice::new(LINE_LOAD, "Taper plf")
                .about("Each plf runs straight from its value at From to its value at To (a gable wall: one row up, one row down)"),
        ]);
    }
    out
}

/// The choice of [`load_kinds`] that `load` is.
fn kind_choice(load: &TypedLoad) -> &'static str {
    match (kind_of(load), taper_of(load)) {
        ("area", TAPER_WIDTH) => AREA_WIDTH,
        ("area", TAPER_LOAD) => AREA_LOAD,
        ("line", TAPER_LOAD) => LINE_LOAD,
        (kind, _) => kind,
    }
}

/// The table's columns for what this sheet asks of a load.
fn table_columns(
    list: &LoadList,
    places: &[LoadPlaceOpt],
    show_width: bool,
    show_x: bool,
    show_ends: bool,
    height_label: Option<String>,
    width_tapers: bool,
) -> Vec<TableColumn> {
    let kinds = list.rows == RowRule::Kind;
    let ft = |id: &str, label: &str, kind: CellKind| TableColumn::new(id, label, kind).unit("ft");
    let mut out = vec![
        TableColumn::new("label", "Load", CellKind::Text)
            .about("What the load is, as the printed sheet names it."),
    ];
    if kinds {
        out.push(
            TableColumn::new("kind", "Kind", CellKind::Choice(load_kinds(list.tapers)))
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
    if width_tapers {
        out.push(
            ft("width_to", "LW at To", CellKind::optional())
                .about("The load width at the To end of a tapered width. It runs straight from LW at From. Zero for a triangle; blank is the same as LW."),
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
    let unit = match list.rows {
        RowRule::Kind => "psf on an area load, plf on a line load, lb on a point load",
        RowRule::Place => "psf on the backfill, plf on the wall",
        RowRule::Same => "in the unit shown",
    };
    let types = list
        .columns
        .iter()
        .map(|c| AmountType { choice: Choice::new(c.id.clone(), c.label.clone()).about(type_name(&c.id)), unit: c.unit.clone() })
        .collect();
    out.push(
        TableColumn::new("cases", "Load types", CellKind::Amounts(types))
            .start_unit(if kinds { "psf" } else { "plf" })
            .about(format!("What the load is made of: a line for each type, {unit}. Service level; the sheet combines them.")),
    );
    out
}

fn load_row(
    load: &TypedLoad,
    columns: &[TableColumn],
    list: &LoadList,
    span_ft: f64,
    surfaces: &[(String, String)],
    lines: &[(String, String, String)],
    result: Option<&str>,
) -> TableRow {
    let link = result.map(str::to_string).or_else(|| link_name(load, surfaces, lines));
    let why = link.as_ref().map(|l| format!("From {l}. Unlink the row to type over it."));
    let kind = kind_choice(load);
    let cells = columns
        .iter()
        .map(|c| match c.id.as_str() {
            "label" => TableCell::text(load.label.clone()),
            "kind" => TableCell::choice(kind).locked(why.clone()),
            "place" => TableCell::choice(load.place.clone()),
            "width" | "width_to" | "x" | "from" | "to" if !list.uses(load, &c.id) => TableCell::not_used(),
            "width" => TableCell::number(load.width_ft),
            "width_to" => TableCell::number(load.width_to_ft),
            "x" => TableCell::number(load.x_ft),
            "from" => TableCell::number(load.from_ft),
            "to" => TableCell::number(load.to_ft),
            "height" => TableCell::number(load.height_ft),
            _ => {
                let unit = list.columns.iter().find(|m| m.unit.is_empty()).map_or("", |m| list.magnitude_unit(load, m));
                TableCell::new(CellValue::Amounts(amount_lines(load, list, span_ft, result.is_some())))
                    .unit(unit)
                    .tapers(list.tapers && load.is_entered() && taper_of(load) == TAPER_LOAD)
                    .locked(why.clone())
            }
        })
        .collect();
    TableRow { cells, link }
}

/// The load types of `load` this sheet asks for, as lines in the order they
/// were entered. A linked row lists what its source gives, so its zeros are
/// left out (`linked`: also one that takes another sheet's result); a typed
/// row keeps a type whose amount is still to come.
fn amount_lines(load: &TypedLoad, list: &LoadList, span_ft: f64, linked: bool) -> Vec<AmountLine> {
    load.cases
        .iter()
        .filter(|c| (load.is_entered() && !linked) || c.value != 0.0)
        .filter_map(|c| list.columns.iter().find(|m| m.id == c.load))
        .map(|m| {
            let unit = list.magnitude_unit(load, m);
            let mut line = AmountLine::new(m.id.clone(), TableCell::number(load.in_unit(&m.id, unit, span_ft)).unit(unit));
            line.to = list.cell(load, &at_to(&m.id)).map(|c| TableCell::number(c.value).unit(c.unit));
            line
        })
        .collect()
}

/// Make the magnitude `from` of `load` one of the type `to`.
fn retype(load: &mut TypedLoad, from: &str, to: &str, list: &LoadList) {
    let Some(column) = list.columns.iter().find(|c| c.id == to) else { return };
    let unit = list.magnitude_unit(load, column).to_string();
    if load.amount(to).is_some() {
        return;
    }
    if let Some(c) = load.cases.iter_mut().find(|c| c.load == from) {
        c.load = to.into();
        c.unit = unit;
    }
}

/// A load type in words, for the info button.
fn type_name(id: &str) -> &str {
    match id {
        "dead" => "Dead",
        "live" => "Live (floor)",
        "roof_live" => "Roof live",
        "snow" => "Snow",
        "wind" => "Wind",
        "seismic" => "Seismic",
        "earth" => "Earth pressure",
        other => other,
    }
}

/// Write one cell into `load`, a row of `list`.
fn set_cell(load: &mut TypedLoad, col: &str, value: CellValue, list: &LoadList) {
    match (col, value) {
        ("label", CellValue::Text(t)) => load.label = t,
        ("kind", CellValue::Choice(k)) => set_kind(load, &k),
        ("place", CellValue::Choice(p)) => load.place = p,
        ("width", CellValue::Number(v)) => load.width_ft = v.unwrap_or(0.0),
        ("width_to", CellValue::Number(v)) => load.width_to_ft = v,
        // A point load is told by its x, so clearing the box is x = 0.
        ("x", CellValue::Number(v)) => load.x_ft = v.or(Some(0.0)),
        ("from", CellValue::Number(v)) => load.from_ft = v,
        ("to", CellValue::Number(v)) => load.to_ft = v,
        ("height", CellValue::Number(v)) => load.height_ft = v,
        (id, CellValue::Number(v)) => {
            if let Some(c) = list.columns.iter().find(|c| c.id == id) {
                let unit = list.magnitude_unit(load, c);
                let value = v.unwrap_or(0.0);
                load.set_amount(id, value, unit);
                if load.amount(id).is_none() {
                    // A type picked before its amount: a line at 0.
                    load.cases.push(CaseAmount::new(id, value, unit));
                }
            } else if let Some(c) = list.columns.iter().find(|c| at_to(&c.id) == id) {
                let unit = list.magnitude_unit(load, c).to_string();
                load.set_amount_to(&c.id, v, &unit);
            }
        }
        _ => {}
    }
}

/// Make `load` a row of `kind`, keeping the numbers typed (now in the
/// kind's unit).
fn set_kind(load: &mut TypedLoad, kind: &str) {
    let (kind, taper) = match kind {
        AREA_WIDTH => ("area", TAPER_WIDTH),
        AREA_LOAD => ("area", TAPER_LOAD),
        LINE_LOAD => ("line", TAPER_LOAD),
        other => (other, ""),
    };
    load.taper = taper.into();
    // A second value the new kind does not show must not wait unseen.
    if taper != TAPER_WIDTH {
        load.width_to_ft = None;
    }
    if taper != TAPER_LOAD {
        load.cases.iter_mut().for_each(|c| c.to = None);
    }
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
        l.set_amount("dead", 15.0, "psf");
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
    fn a_row_takes_a_whole_reaction() {
        let list = LoadList::new("/loads", "Loads", "", &[("dead", "D"), ("live", "L"), ("roof_live", "Lr"), ("snow", "S")]).rows(RowRule::Kind);
        let n = |key: &str, group: &str, unit: &str, value: f64| ProjectName {
            name: key.replace('/', "_"),
            key: key.into(),
            group: group.into(),
            source: "Roof trusses".into(),
            sheet: Some("run2".into()),
            unit: unit.into(),
            value,
            ..ProjectName::default()
        };
        let mut names = vec![
            n("roof_trusses/left/dead", "Left bearing", "lb", 500.0),
            n("roof_trusses/left/roof_live", "Left bearing", "lb", 0.0),
            n("roof_trusses/left/snow", "Left bearing", "lb", 1500.0),
            n("garage_wall/pier_1/tension_snow", "Pier 1", "lb", 1430.0),
            n("roof_trusses/left/uplift", "Left bearing", "lb", 90.0),
        ];
        // The criteria's surfaces have choices of their own.
        names.push(ProjectName { name: "surface_roof_snow".into(), unit: "psf".into(), ..ProjectName::default() });
        let rows = result_rows(&list, &names, &[]);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].cases.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["dead", "roof_live", "snow"]);
        let mut l = TypedLoad::entered("");
        set_kind(&mut l, "area");
        l.set_amount("live", 40.0, "psf");
        link_result(&mut l, &rows[0], &list);
        assert_eq!((kind_of(&l), l.label.as_str()), ("point", "Roof trusses, Left bearing"));
        assert_eq!(l.amount("snow").map(|c| (c.value, c.unit.as_str())), Some((1500.0, "lb")));
        assert!(l.amount("live").is_none());
        let mut exprs: ses_calc::exprs::Exprs =
            rows[0].cases.iter().map(|(id, _)| (format!("/loads/0/{id}"), format!("roof_trusses_left_{id}"))).collect();
        assert_eq!(result_of(&l, &list, 0, &exprs, &rows).as_deref(), Some("Roof trusses, Left bearing"));
        exprs.insert("/loads/0/snow".into(), "0.7*roof_trusses_left_snow".into());
        assert_eq!(result_of(&l, &list, 0, &exprs, &rows), None, "no longer the reaction as it is");
        assert!(result_rows(&list, &names, &[("run2".into(), "A".into(), String::new())]).is_empty());
    }

    #[test]
    fn unlinking_keeps_the_numbers() {
        let mut l = TypedLoad { source: source_building().into(), surface_id: "roof".into(), ..TypedLoad::default() };
        l.set_amount("dead", 15.0, "psf");
        assert_eq!(link_name(&l, &[("roof".into(), "Roof".into())], &[]).as_deref(), Some("Roof"));
        unlink_load(&mut l);
        assert!(l.is_entered());
        assert_eq!(l.amount("dead").map(|c| c.value), Some(15.0));
        assert_eq!(link_name(&l, &[], &[]), None);
    }

    #[test]
    fn a_cell_writes_in_its_rows_unit() {
        let list = LoadList::new("/loads", "Loads", "", &[("dead", "D"), ("wind", "W")]).unit("wind", "lb");
        let by_kind = list.clone().rows(RowRule::Kind);
        let mut l = TypedLoad::entered("");
        set_kind(&mut l, "point");
        set_cell(&mut l, "dead", CellValue::Number(Some(500.0)), &by_kind);
        assert_eq!(l.amount("dead").map(|c| c.unit.as_str()), Some("lb"));
        set_cell(&mut l, "x", CellValue::Number(None), &by_kind);
        assert_eq!(l.x_ft, Some(0.0), "still a point load");
        set_cell(&mut l, "wind", CellValue::Number(Some(2.0)), &list);
        assert_eq!(l.amount("wind").map(|c| c.unit.as_str()), Some("lb"));
    }

    #[test]
    fn a_tapered_kind_adds_a_second_value_and_leaving_it_drops_it() {
        let list = LoadList::new("/loads", "Loads", "", &[("dead", "D"), ("snow", "S")]).rows(RowRule::Kind).tapers();
        assert_eq!(at_to("dead"), format!("dead{}", ses_ui::AMOUNT_TO), "the table and the list name the second amount alike");
        for k in load_kinds(true) {
            let mut l = TypedLoad::entered("");
            set_kind(&mut l, &k.id);
            assert_eq!(kind_choice(&l), k.id);
        }
        let mut l = TypedLoad::entered("");
        set_kind(&mut l, LINE_LOAD);
        set_cell(&mut l, "snow", CellValue::Number(Some(280.0)), &list);
        assert_eq!(amount_lines(&l, &list, 10.0, false)[0].to, Some(TableCell::number(None).unit("plf")), "blank until typed");
        set_cell(&mut l, "snow_to", CellValue::Number(Some(0.0)), &list);
        assert_eq!(l.in_unit_at_to("snow", "plf", 0.0), 0.0);
        set_cell(&mut l, "snow_to", CellValue::Number(None), &list);
        assert_eq!(l.in_unit_at_to("snow", "plf", 0.0), 280.0);
        // The second value typed first makes the line.
        set_cell(&mut l, "dead_to", CellValue::Number(Some(50.0)), &list);
        assert_eq!((l.in_unit("dead", "plf", 0.0), l.in_unit_at_to("dead", "plf", 0.0)), (0.0, 50.0));
        set_kind(&mut l, "line");
        assert!(l.cases.iter().all(|c| c.to.is_none()) && l.taper.is_empty());

        // A linked row keeps its tapered width, not tapered amounts.
        set_kind(&mut l, AREA_WIDTH);
        l.width_to_ft = Some(0.0);
        assert!(link_load(&mut l, "surface:roof", &lines(), true));
        assert_eq!((kind_choice(&l), l.width_to_ft), (AREA_WIDTH, Some(0.0)));
        assert!(link_load(&mut l, "line:run1/A", &lines(), true));
        assert_eq!((kind_choice(&l), l.width_to_ft), ("line", None));
    }

    #[test]
    fn a_rows_types_are_lines_in_one_cell() {
        let list = LoadList::new("/loads", "Loads", "lb", &[("wind", "W"), ("dead", "D"), ("seismic", "E")]).unit("dead", "plf");
        let ids = |l: &TypedLoad| amount_lines(l, &list, 10.0, false).into_iter().map(|a| (a.id, a.cell.unit)).collect::<Vec<_>>();
        let mut l = TypedLoad::entered("");
        set_cell(&mut l, "wind", CellValue::Number(Some(0.0)), &list);
        assert_eq!(ids(&l), [("wind".to_string(), "lb".to_string())], "a type picked before its amount has its line");
        set_cell(&mut l, "wind", CellValue::Number(Some(900.0)), &list);
        retype(&mut l, "wind", "dead", &list);
        assert_eq!(l.cases, [CaseAmount::new("dead", 900.0, "plf")]);
        set_cell(&mut l, "seismic", CellValue::Number(Some(5.0)), &list);
        retype(&mut l, "seismic", "dead", &list);
        assert_eq!(l.amount("dead").map(|c| c.value), Some(900.0), "a type is on a row once");
        // A linked row: only what its source gives, in the sheet's unit.
        l.source = source_diaphragm().into();
        l.cases = vec![CaseAmount::new("wind", 0.0, "lb"), CaseAmount::new("seismic", 700.0, "lb"), CaseAmount::new("earth", 3.0, "lb")];
        assert_eq!(ids(&l), [("seismic".to_string(), "lb".to_string())]);
    }
}
