//! A page to try the sheet components on as they are built (aj,
//! 2026-12-21). The desktop mounts it at `/dev/components`, linked under
//! Administration in debug builds.
//!
//! The left page is a small sample sheet drawn by the real [`CalcForm`]
//! from a hand-made schema, inside a real [`ExprStore`], so expressions,
//! names, Tab, the solver bubble and "invalid stops the sheet" behave
//! exactly as on a calculator page (nothing is saved). The right page
//! shows its results, or the "not run" banner, and what the sheet would
//! store. Below the sheet, every input state stands on its own, plus the
//! plain entries. The pictures are the ones a sheet has: one beside its
//! inputs, and a free body in the results.

use dioxus::prelude::*;
use serde_json::{Value, json};
use ses_calc::fbd::{Diagram, simple_span};
use ses_calc::schema::{Group, InputSpec, Kind, Schema};
use ses_calc::sketch::{Fill, Item, LoadKind, Sketch, Unit, View};
use ses_calc::units::Dim;
use ses_ui::{
    AmountLine, AmountType, Banner, CellKind, CellValue, CheckEntry, Choice, ChoiceEntry, EngineerInput, EngineerOutput, InfoMore, InputTable, KeyValue, NameValue,
    NumberEntry, Page, Pod, QuickEntry, Row, TableCell, TableColumn, TableEdit, TableRow, TextEntry, Tone, format_number, unread_lines, use_unread_inputs,
};

use ses_calc::work::{Work, WorkStep};
use ses_report::slice::Kind as SliceKind;
use ses_report::{Meta, Report, ResultGraph, Sheet, Slice};

use crate::{CalcForm, Parts, SketchView, SliceEditor, SliceFrame, use_expr_store};

/// The sample sheet: a simple beam with named numbers.
pub fn sample_schema() -> Schema {
    let n = |path: &str, label: &str, group: &str, dim: Dim, unit: &str| {
        InputSpec::new(path, label, group, Kind::number(dim, unit))
    };
    Schema {
        groups: vec![
            Group::new("geom", "Geometry").view("beam"),
            Group::new("loads", "Loads"),
            Group::new("member", "Member"),
        ],
        inputs: vec![
            n("/span_ft", "Span", "geom", Dim::Length, "ft")
                .symbol("L")
                .help("Clear span. Try 8' 6\", 8'6\", 8'-6\" (that one is 7.5 ft: minus is minus), or 102 in."),
            n("/bearing_in", "Bearing length", "geom", Dim::Length, "in")
                .help("Try L/20 (follows the span), or 3 1/2\"."),
            n("/trib_ft", "Tributary width", "geom", Dim::Length, "ft")
                .symbol("trib")
                .help("Try 12'/2 + 1'."),
            n("/dead_psf", "Dead load", "loads", Dim::Pressure, "psf").symbol("D"),
            n("/live_psf", "Live load", "loads", Dim::Pressure, "psf")
                .symbol("Lr")
                .help("Try 0.7*30 psf, or a name that does not exist (Lspan) to see the sheet stop."),
            n("/w_plf", "Line load", "loads", Dim::LineLoad, "plf")
                .symbol("w")
                .help("Try (D + Lr)*trib: pressure times width is plf."),
            InputSpec::new(
                "/points",
                "Point loads",
                "loads",
                Kind::Table {
                    columns: vec![
                        n("/x_ft", "x", "", Dim::Length, "ft"),
                        n("/p_lb", "P", "", Dim::Force, "lb"),
                    ],
                    blank: json!({ "x_ft": 0.0, "p_lb": 0.0 }),
                },
            )
            .help("An InputTable drawn from the schema. Cells keep expressions too. Try L/2 for x and pg*trib*2 ft for P (pg is a criteria value)."),
            InputSpec::new(
                "/species",
                "Species",
                "member",
                Kind::choice(&[("df", "Douglas Fir-Larch"), ("hf", "Hem-Fir"), ("spf", "Spruce-Pine-Fir")]),
            )
            .help("A choice: a ChoiceEntry, no parser."),
            n("/plies", "Plies", "member", Dim::Ratio, "").help("A count. Try 3."),
            InputSpec::new("/note", "Note", "member", Kind::Text { multiline: false })
                .help("Text: a TextEntry, no parser."),
        ],
        ..Schema::default()
    }
}

/// The sample sheet's first input.
pub fn sample_input() -> Value {
    json!({
        "span_ft": 12.0,
        "bearing_in": 3.5,
        "trib_ft": 7.0,
        "dead_psf": 15.0,
        "live_psf": 40.0,
        "w_plf": 385.0,
        "points": [{ "x_ft": 6.0, "p_lb": 500.0 }],
        "species": "df",
        "plies": 2.0,
        "note": "",
    })
}

/// The sample beam as entered. Each item names its input, so the picture and
/// the form light each other.
pub fn sample_view(v: &Value) -> View {
    let l = num(v, "/span_ft").max(0.5);
    let (h, w) = (l * 0.06, num(v, "/w_plf"));
    let support = |id: &str, x: f64| Item::Region { id: id.into(), points: vec![[x, 0.0], [x - 0.03 * l, -0.05 * l], [x + 0.03 * l, -0.05 * l]], fill: Fill::Concrete };
    let rect = |id: &str, y0: f64, y1: f64, fill: Fill| Item::Region { id: id.into(), points: vec![[0.0, y0], [l, y0], [l, y1], [0.0, y1]], fill };
    let (y0, y1) = (h + 0.01 * l, h + 0.09 * l);
    let mut items = vec![
        support("a", 0.0),
        support("b", l),
        rect("beam", 0.0, h, Fill::Structure),
        rect("w", y0, y1, Fill::Diagram),
        Item::Label { id: "w-t".into(), at: [l / 2.0, (y0 + y1) / 2.0], text: format!("w = {} plf", format_number(w)), input: Some("/w_plf".into()) },
        Item::Dim { id: "span".into(), a: [0.0, -0.05 * l], b: [l, -0.05 * l], offset: -0.05 * l, text: format!("L = {} ft", format_number(l)), input: Some("/span_ft".into()) },
    ];
    for (k, p) in v.pointer("/points").and_then(Value::as_array).into_iter().flatten().enumerate() {
        let x = num(p, "/x_ft");
        items.push(Item::Arrow {
            id: format!("p{k}"),
            at: [x, h],
            dir: [0.0, -0.2 * l],
            text: format!("P{} = {} lb at {} ft", k + 1, format_number(num(p, "/p_lb")), format_number(x)),
            input: Some(format!("/points/{k}/p_lb")),
        });
    }
    let sketch = Sketch { items, ..Default::default() }.in_units(Unit::Feet).tinted("w", LoadKind::Combined).tinted("p", LoadKind::Snow);
    View { id: "beam".into(), title: "The beam as entered: point at an item, or click it to edit".into(), sketch }
}

/// The sample beam's free body with V and M, by the shared `FreeBody`.
pub fn sample_body(v: &Value) -> Sketch {
    let l = num(v, "/span_ft").max(0.5);
    let points: Vec<(f64, f64, String)> = v
        .pointer("/points")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(k, p)| (num(p, "/x_ft"), num(p, "/p_lb"), format!("P{}", k + 1)))
        .filter(|p| p.1.abs() > 1e-9)
        .collect();
    let w = num(v, "/w_plf");
    simple_span("lab", "Free body", l, 0.06 * l, &points, &[(0.0, l, w, w, "w".into())], false).with_diagrams("m", &[Diagram::Shear, Diagram::Moment]).sketch()
}

fn num(v: &Value, path: &str) -> f64 {
    v.pointer(path).and_then(Value::as_f64).unwrap_or(0.0)
}

#[component]
pub fn ComponentLab() -> Element {
    let store = use_expr_store();
    // Stand-ins for the project's design criteria values: names on every
    // sheet.
    use_hook(move || {
        let value = |key: &str, label: &str, value: f64, unit: &str, source: &str| crate::FromProject {
            value: ses_calc::exprs::ProjectValue { key: key.into(), label: label.into(), value, unit: unit.into(), typed: true },
            group: String::new(),
            source: source.into(),
            sheet: None,
        };
        store.set_project(vec![
            value("snow/pg", "Ground snow load", 43.0, "psf", "Design criteria"),
            value("material/fc", "Concrete f'c", 2500.0, "psi", "Design criteria"),
            value("seismic/sds", "SDS", 0.95, "g", "Design criteria"),
            value("roof_trusses/left/dead", "Dead reaction", 1200.0, "lb", "Roof trusses"),
        ]);
    });
    let schema = use_hook(sample_schema);
    let mut input = use_signal(sample_input);

    // Standalone states.
    let mut plain = use_signal(|| Some(12.5_f64));
    let mut optional = use_signal(|| None::<f64>);
    let mut assumed = use_signal(|| None::<f64>);
    let mut ticked = use_signal(|| true);
    let mut count = use_signal(|| Some(4.0_f64));
    let mut slope = use_signal(|| Some(6.0_f64));
    let mut kept = use_signal(|| Some(6.0_f64));
    let mut kept_expr = use_signal(|| Some("L/2".to_string()));
    let mut broken_expr = use_signal(|| Some("Lspan/2".to_string()));
    let mut text = use_signal(|| "Garage header B-2".to_string());
    let mut choice = use_signal(|| "C".to_string());
    let mut money = use_signal(|| Some(1250.0_f64));
    let mut pages = use_signal(|| Some(12.0_f64));
    let names = vec![NameValue { name: "L".into(), label: "Span".into(), value: 12.0, unit: "ft".into() }];

    let now = input();
    let exprs = (store.exprs)();
    let problems = (store.problems)();
    // The same rule as a real sheet: an entry that cannot be read stops it.
    let unread = unread_lines(&use_unread_inputs().list());
    let stop: Vec<String> = unread.into_iter().chain(problems.iter().map(|p| format!("{} ({})", p.label, p.why))).collect();
    let w = num(&now, "/w_plf");
    let l = num(&now, "/span_ft");
    let stored: Vec<(String, String)> = schema
        .inputs
        .iter()
        .filter(|s| !matches!(s.kind, Kind::Table { .. }))
        .map(|s| {
            let v = now.pointer(&s.path).cloned().unwrap_or(Value::Null);
            let shown = match (&v, exprs.get(&s.path)) {
                (Value::Number(n), Some(e)) => format!("{}   = {e}", format_number(n.as_f64().unwrap_or(0.0))),
                (Value::Number(n), None) => format_number(n.as_f64().unwrap_or(0.0)),
                (Value::String(t), _) => format!("\"{t}\""),
                (other, _) => other.to_string(),
            };
            (s.label.clone(), shown)
        })
        .chain(exprs.iter().filter(|(p, _)| p.starts_with("/points/")).map(|(p, e)| {
            let v = now.pointer(p).and_then(Value::as_f64).map(format_number).unwrap_or_default();
            (format!("Point load cell {p}"), format!("{v}   = {e}"))
        }))
        .collect();

    // The desktop's admin layout gives the stage; the two pages sit in it.
    rsx! {
            Page {
                title: "Component lab",
                subtitle: "Try the sheet components as they are built. Nothing here is saved.",
                notices: rsx! {
                    Banner {
                        tone: Tone::Info,
                        message: "Type an expression and press Enter or leave the box: it is kept (ƒ). Click back in to see it. Every number's name is beside its label; Tab completes a name. Criteria values pg, fc and sds are names on every sheet. Esc puts the stored value back.",
                    }
                },
                CalcForm {
                    schema: schema.clone(),
                    value: now.clone(),
                    views: vec![sample_view(&now)],
                    on_edit: move |(path, v): (String, Value)| {
                        let mut next = input.peek().clone();
                        if let Some(slot) = next.pointer_mut(&path) {
                            *slot = v;
                            input.set(next);
                        }
                    },
                }
                Pod { title: "InputTable",
                    note: "The table every input table is built on. Fill any cell of the bottom row and a new empty row appears under it.",
                    TableSample {}
                }
                Row {
                    Pod { title: "Every input state", note: "Each EngineerInput on its own.",
                        EngineerInput {
                            label: "Plain number with units",
                            unit: "ft",
                            value: plain(),
                            summary: "Try 25', 300 in, 10ft+6in, 8' 6\".",
                            on_value: move |v| plain.set(v),
                        }
                        EngineerInput {
                            label: "Optional",
                            unit: "psf",
                            value: optional(),
                            optional: true,
                            placeholder: "default",
                            summary: "Clear it to go back to the default.",
                            on_value: move |v| optional.set(v),
                        }
                        EngineerInput {
                            label: "An assumption left to the sheet",
                            value: assumed(),
                            optional: true,
                            placeholder: "1.15",
                            picks: vec![QuickEntry { label: "1.6".into(), expr: "1.6".into() }],
                            summary: "Blank shows the value the calculator uses. Type another to replace it.",
                            more: InfoMore {
                                example: "A roof beam under snow: 1.15. Under wind: 1.6.".into(),
                                notes: vec!["The info part always has the same order: what it is, blank, code, example, notes.".into()],
                                basis: "Standard of practice".into(),
                                blank: "1.15, NDS Table 2.3.2 for snow".into(),
                            },
                            on_value: move |v| assumed.set(v),
                        }
                        CheckEntry {
                            label: "CheckEntry",
                            checked: ticked(),
                            summary: "A yes or no assumption, with the same info part.",
                            on_check: move |v: bool| ticked.set(v),
                        }
                        EngineerInput {
                            label: "Whole number",
                            value: count(),
                            integer: true,
                            summary: "2.5 is refused, not rounded to 0.",
                            on_value: move |v| count.set(v),
                        }
                        EngineerInput {
                            label: "Roof slope",
                            unit: ses_ui::SLOPE_UNIT,
                            value: slope(),
                            summary: "Try 6:12, 3:4, 6, or 26.57deg.",
                            on_value: move |v| slope.set(v),
                        }
                        EngineerInput {
                            label: "Kept expression (L = 12 ft)",
                            unit: "ft",
                            value: kept(),
                            expr: kept_expr(),
                            names: names.clone(),
                            summary: "Stored as L/2. Open the info part for the Worked block.",
                            on_value: move |v| kept.set(v),
                            on_expr: move |e| kept_expr.set(e),
                        }
                        EngineerInput {
                            label: "Invalid expression",
                            unit: "ft",
                            value: None,
                            expr: broken_expr(),
                            names: names.clone(),
                            invalid: broken_expr().filter(|e| e.contains("Lspan")).map(|_| "no value for Lspan".to_string()),
                            summary: "How an input the sheet cannot work looks. Type L/2 to fix it.",
                            on_value: move |_| {},
                            on_expr: move |e| broken_expr.set(e),
                        }
                        EngineerInput {
                            label: "Linked (locked)",
                            unit: "psf",
                            value: Some(30.0),
                            locked: Some("Read from the project criteria: ground snow load.".to_string()),
                            on_value: move |_| {},
                        }
                    }
                    Pod { title: "Plain entries", note: "Not engineering numbers: no parser.",
                        TextEntry {
                            label: "TextEntry",
                            text: text(),
                            on_text: move |t| text.set(t),
                        }
                        ChoiceEntry {
                            label: "ChoiceEntry",
                            choice: choice(),
                            choices: vec![
                                Choice::new("B", "B").about("Urban, suburban and wooded terrain."),
                                Choice::new("C", "C").about("Open terrain with scattered obstructions."),
                                Choice::new("D", "D").about("Flat, unobstructed areas and water."),
                            ],
                            summary: "What each option means is in the info part.",
                            on_choice: move |c| choice.set(c),
                        }
                        NumberEntry {
                            label: "NumberEntry (money)",
                            unit: "$",
                            value: money(),
                            summary: "Try $1,250.50. 2+3 and 12 ft are refused: no math here.",
                            on_value: move |v| money.set(v),
                        }
                        NumberEntry {
                            label: "NumberEntry (pages)",
                            value: pages(),
                            integer: true,
                            on_value: move |v| pages.set(v),
                        }
                        KeyValue {
                            rows: vec![
                                ("Text".into(), text()),
                                ("Choice".into(), choice()),
                                ("Money".into(), money().map(format_number).unwrap_or("—".into())),
                                ("Pages".into(), pages().map(format_number).unwrap_or("—".into())),
                            ],
                        }
                    }
                }
            }
            Page {
                title: "Results",
                subtitle: "From the sample sheet",
                if !stop.is_empty() {
                    div { class: "banner bad sheet-invalid",
                        strong { "The sheet is not run. " }
                        "{ses_calc::exprs::stop_line(&stop)}"
                    }
                } else {
                    Pod { title: "Simple span",
                        EngineerOutput {
                            label: "Maximum moment, M = w L² / 8",
                            unit: "lb-ft",
                            value: w * l * l / 8.0,
                        }
                        EngineerOutput {
                            label: "End reaction, R = w L / 2",
                            unit: "lb",
                            value: w * l / 2.0,
                        }
                    }
                }
                if stop.is_empty() {
                    Pod { title: "Result views", note: "SliceEditor and SliceFrame: tick what a view of this sheet shows, and see the page it prints.",
                        SliceSample { input: now.clone() }
                    }
                }
                if stop.is_empty() {
                    Pod { title: "Picture", note: "Point along the beam to read V and M. Open gives it the whole window. Change the span a little: the scale holds; a lot: it fits again.",
                        SketchView { sketch: sample_body(&now) }
                    }
                }
                Pod { title: "What the sheet stores", note: "Numbers, and the expression each was worked from.",
                    KeyValue { rows: stored }
                }
            }
    }
}

/// A made view of the sample sheet, kept in the lab only.
#[component]
fn SliceSample(input: Value) -> Element {
    let mut slice = use_signal(Slice::one_page);
    let (l, w) = (num(&input, "/span_ft"), num(&input, "/w_plf"));
    let step = WorkStep {
        title: "Maximum moment".into(),
        group: "Bending".into(),
        formula: "M = w L^2 / 8".into(),
        subst: format!("{} × {}^2 / 8", format_number(w), format_number(l)),
        result: format!("{} lb-ft", format_number((w * l * l / 8.0).round())),
        refs: vec!["AWC Beam Formulas, simple span, uniform load".into()],
        ..Default::default()
    };
    let work = Work { key: vec![("Maximum moment".into(), step.result.clone())], steps: vec![step], ..Default::default() };
    let own = Report::parts(|r| {
        r.h2("Loads");
        r.kv(&[("Line load".into(), format!("{} plf", format_number(w)))]);
    });
    let meta = Meta { title: "Sample sheet".into(), ..Default::default() };
    let schema = sample_schema();
    let views = [sample_view(&input)];
    let exprs = Default::default();
    let sheet = Sheet {
        meta: &meta,
        governing: &[],
        passes: None,
        own: &own,
        schedules: &[],
        options: None,
        schema: Some(&schema),
        input: &input,
        exprs: &exprs,
        in_use: &[],
        views: &views,
        work: &work,
        warnings: &[],
        book: None,
    };
    let graph = ResultGraph::of(&sheet);
    let parts: Parts = SliceKind::ALL.into_iter().map(|k| (k, graph.parts(k))).filter(|p| !p.1.is_empty()).collect();
    rsx! {
        SliceEditor { slice: slice(), parts, on_change: move |s| slice.set(s) }
        SliceFrame { html: ses_report::slice::page(&sheet, &slice()), title: "Sample view" }
    }
}

/// One row of the sample table: a header schedule.
#[derive(Clone, PartialEq, Default)]
struct Opening {
    mark: String,
    width_ft: f64,
    load_psf: f64,
    /// (load type, lb) on the header.
    points: Vec<(String, f64)>,
    kind: String,
    cripples: bool,
    link: Option<String>,
}

/// An [`InputTable`] on its own, with every kind of cell and rows that can
/// be linked. A link fills in the load and locks it.
#[component]
fn TableSample() -> Element {
    // What a row may link to, and the load it gives.
    const SURFACES: [(&str, &str, f64); 3] =
        [("roof", "Roof", 58.0), ("floor", "Main floor", 50.0), ("deck", "Deck", 70.0)];
    let kinds = || {
        vec![
            Choice::new("window", "Window").about("Has a sill; cripples below."),
            Choice::new("door", "Door").about("Runs to the floor."),
        ]
    };
    let types = || {
        [("dead", "D", "Dead"), ("live", "L", "Live"), ("snow", "S", "Snow")]
            .map(|(id, short, name)| AmountType { choice: Choice::new(id, short).about(name), unit: String::new() })
            .to_vec()
    };
    let mut rows = use_signal(|| {
        vec![
            Opening { mark: "W1".into(), width_ft: 6.0, load_psf: 40.0, points: vec![("dead".into(), 150.0), ("snow".into(), 400.0)], kind: "window".into(), cripples: true, link: None },
            Opening { mark: "D1".into(), width_ft: 3.0, load_psf: 58.0, points: Vec::new(), kind: "door".into(), cripples: false, link: Some("roof".into()) },
        ]
    });
    let columns = vec![
        TableColumn::new("mark", "Mark", CellKind::Text).about("The name on the plan."),
        TableColumn::new("width", "Width", CellKind::number()).unit("ft").start("3").about("Rough opening width. Try 5' 6\" or 66 in."),
        TableColumn::new("load", "Roof or floor load", CellKind::number())
            .unit("psf")
            .start("40")
            .about("Total load on the header's tributary width. Link the row to take it from a surface."),
        TableColumn::new("points", "Post loads", CellKind::Amounts(types()))
            .start_unit("lb")
            .about("A table in the cell: the load from a post above, by type."),
        TableColumn::new("kind", "Kind", CellKind::Choice(kinds())).start("Window").about("What fills the opening."),
        TableColumn::new("cripples", "Cripples", CellKind::Toggle).about("Short studs over the header."),
    ];
    let name = |id: &str| SURFACES.iter().find(|s| s.0 == id).map(|s| s.1.to_string());
    let shown: Vec<TableRow> = rows()
        .iter()
        .map(|o| {
            let link = o.link.as_deref().and_then(name);
            TableRow {
                cells: vec![
                    TableCell::text(o.mark.clone()),
                    TableCell::number(o.width_ft),
                    TableCell::number(o.load_psf)
                        .locked(link.as_ref().map(|l| format!("From {l}. Unlink the row to type over it."))),
                    TableCell::new(CellValue::Amounts(
                        o.points
                            .iter()
                            .map(|(id, lb)| AmountLine::new(id.clone(), TableCell::number(*lb)))
                            .collect(),
                    ))
                    .unit("lb"),
                    TableCell::choice(o.kind.clone()),
                    TableCell::new(CellValue::Toggle(o.cripples)),
                ],
                link,
            }
        })
        .collect();
    let set = |o: &mut Opening, col: &str, value: CellValue| match (col, value) {
        ("mark", CellValue::Text(t)) => o.mark = t,
        ("width", CellValue::Number(Some(v))) => o.width_ft = v,
        ("load", CellValue::Number(Some(v))) => o.load_psf = v,
        ("kind", CellValue::Choice(k)) => o.kind = k,
        ("cripples", CellValue::Toggle(b)) => o.cripples = b,
        // Any other column is a type of the post loads.
        (id, CellValue::Number(Some(v))) => match o.points.iter_mut().find(|p| p.0 == id) {
            Some(p) => p.1 = v,
            None => o.points.push((id.into(), v)),
        },
        _ => {}
    };
    let start = || Opening { width_ft: 3.0, load_psf: 40.0, kind: "window".into(), ..Opening::default() };
    rsx! {
        InputTable {
            columns,
            rows: shown,
            links: SURFACES
                .iter()
                .map(|(id, name, psf)| Choice::new(*id, *name).group("Building loads").about(format!("{psf} psf")))
                .collect::<Vec<_>>(),
            on_edit: move |edit: TableEdit| {
                let mut all = rows.write();
                match edit {
                    TableEdit::Add { col, value, .. } => {
                        let mut o = start();
                        set(&mut o, &col, value);
                        all.push(o);
                    }
                    TableEdit::Set { row, col, value } => set(&mut all[row], &col, value),
                    TableEdit::Retype { row, from, to } => {
                        if let Some(p) = all[row].points.iter_mut().find(|p| p.0 == from) {
                            p.0 = to;
                        }
                    }
                    TableEdit::Clear { row, col } => all[row].points.retain(|p| p.0 != col),
                    TableEdit::Duplicate { row } => {
                        let copy = all[row].clone();
                        all.insert(row + 1, copy);
                    }
                    TableEdit::Delete { row } => {
                        all.remove(row);
                    }
                    TableEdit::Link { row, to } => {
                        let row = row.unwrap_or_else(|| {
                            all.push(start());
                            all.len() - 1
                        });
                        if let Some(s) = SURFACES.iter().find(|s| s.0 == to) {
                            all[row].load_psf = s.2;
                            all[row].link = Some(to);
                        }
                    }
                    TableEdit::Unlink { row } => all[row].link = None,
                    TableEdit::Expr { .. } => {}
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_sheet_works_its_expressions() {
        let s = sample_schema();
        let mut input = sample_input();
        let exprs: ses_calc::exprs::Exprs = [
            ("/bearing_in".to_string(), "L/20".to_string()),
            ("/w_plf".to_string(), "(D + Lr)*trib".to_string()),
        ]
        .into_iter()
        .collect();
        ses_calc::exprs::apply(&s, &mut input, &exprs).unwrap();
        assert!((num(&input, "/bearing_in") - 7.2).abs() < 1e-9);
        assert!((num(&input, "/w_plf") - 385.0).abs() < 1e-9);
        let bad: ses_calc::exprs::Exprs = [("/live_psf".to_string(), "Lspan".to_string())].into_iter().collect();
        assert!(ses_calc::exprs::apply(&s, &mut input, &bad).is_err());
        let cell: ses_calc::exprs::Exprs = [("/points/0/x_ft".to_string(), "L/2".to_string())].into_iter().collect();
        let mut input = sample_input();
        ses_calc::exprs::apply(&s, &mut input, &cell).unwrap();
        assert!((num(&input, "/points/0/x_ft") - 6.0).abs() < 1e-9);
        // Every item of the sample picture shows an input the sheet has.
        let v = sample_view(&input);
        assert!(v.sketch.items.iter().filter_map(|i| i.input()).all(|p| input.pointer(p).is_some()));
        assert!(sample_body(&input).probe.is_some());
    }
}
