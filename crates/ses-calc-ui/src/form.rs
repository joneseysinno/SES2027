//! A calculator's input screen generated from its description
//! (`ses_calc::Schema`): one widget per input chosen by its kind, groups in
//! one stack of collapsible pods, live governing ratios on the group header,
//! and the method's parametric sketch with click-to-focus both ways.
//!
//! Nothing here knows a particular calculator. The page owns the input JSON
//! and applies each edit through the method (`Method::edit`), so rules that
//! tie inputs together stay in the method, and the same description renders
//! on every platform.

use crate::SketchView;
use crate::exprs::{ExprStore, name_values};

use dioxus::prelude::*;
use serde_json::Value;
use ses_calc::Governing;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Layout, Schema};
use ses_calc::sketch::{Sketch, View};
use ses_calc::units::{convert, metric as metric_unit};
use ses_calc::work::WorkStep;
use ses_report::math::{MATH_CSS, equations_html};

use ses_ui::{
    ChoiceEntry, Citation, EngineerInput, TextEntry, InputUse, Inputs, Pod, UsageButton, UsagePanel, UseCheck, UseStep,
    Wide,
};

const CSS: &str = r#"
.cf { display: flex; flex-direction: column; gap: 14px; }
.cf-bar { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; font-size: 12px; color: var(--muted); }
.cf-bar .seg { display: inline-flex; border: 1px solid var(--line, #ccc); border-radius: 6px; overflow: hidden; }
.cf-bar .seg button { border: 0; background: transparent; padding: 3px 10px; cursor: pointer; font: inherit; color: inherit; }
.cf-bar .seg button.on { background: var(--accent, #2b6cb0); color: #fff; }
.cf-chip { font-size: 11px; border: 1px solid var(--line, #ccc); border-radius: 10px; padding: 1px 7px; font-variant-numeric: tabular-nums; white-space: nowrap; transition: background .12s; }
.cf-chip.bad { color: #c0392b; border-color: #c0392b; }
.cf-chip.lit { background: var(--accent, #2b6cb0); color: #fff; border-color: transparent; }
.cf-row { border-radius: 6px; padding: 2px 4px; margin: 0 -4px; transition: background .12s; }
.cf-row.lit { background: var(--accent-tint, rgba(43,108,176,.10)); }
.cf-row .cf-line { display: flex; align-items: center; gap: 8px; min-height: 30px; }
.cf-row .cf-line > span.lbl { flex: 1 1 auto; font-size: 13px; }
.cf-row .cf-line select, .cf-row .cf-line input[type=text] { max-width: 60%; }
.cf-row .cf-help { font-size: 11px; color: var(--muted); margin: 0 0 4px; }
.cf-row .cf-bad { font-size: 12px; color: #c0392b; margin: 0 0 4px; }
.cf-row .cf-cites { display: flex; gap: 6px; flex-wrap: wrap; margin: 0 0 4px; }
.cf-row .cf-cites span { font-size: 11px; color: var(--muted); border-bottom: 1px dotted var(--muted); cursor: help; }
.cf-table { width: 100%; border-collapse: collapse; font-size: 13px; }
.cf-table th { text-align: left; font-weight: 600; font-size: 12px; color: var(--muted); padding: 2px 4px; }
.cf-table td { padding: 2px 4px; }
.cf-table td input, .cf-table td select { width: 100%; box-sizing: border-box; }
.cf-table td input.cf-cell-bad { border-color: #c0392b; background: rgba(192,57,43,.06); }
.cf-table td .cf-cell-why { font-size: 11px; color: #c0392b; }
.cf-more { align-self: flex-start; }
.cf-view { margin: 0 0 8px; }
.pod .pod { box-shadow: none; border: 1px solid var(--line, #ddd); background: var(--bg-soft, transparent); }
.pod .pod .pod-header h2 { font-size: 14px; }
.cf-view figcaption { font-size: 11px; color: var(--muted); text-align: center; margin-top: 2px; }
"#;

/// Element id of an input's row, so a sketch click can focus it.
fn row_id(path: &str) -> String {
    format!("cf{}", path.replace('/', "-"))
}

fn worst(governing: &[Governing], label: &str) -> Option<Governing> {
    governing
        .iter()
        .filter(|g| g.label == label)
        .max_by(|a, b| a.ratio.total_cmp(&b.ratio))
        .cloned()
}

fn pct(r: f64) -> String {
    if r.is_finite() && r < 1e98 {
        format!("{:.0}%", r * 100.0)
    } else {
        "—".into()
    }
}

/// Where the input at `spec` is used, for its graph button.
fn input_use(
    schema: &Schema,
    spec: &InputSpec,
    steps: &[WorkStep],
    governing: &[Governing],
    views: &[View],
) -> Option<InputUse> {
    let u = ses_calc::usage(schema, &spec.path, steps, governing, views)?;
    Some(InputUse {
        name: match &u.symbol {
            Some(s) => format!("{}, {s}", u.label),
            None => u.label.clone(),
        },
        group: u.group,
        steps: u
            .steps
            .iter()
            .map(|(n, s)| UseStep {
                n: n.clone(),
                title: s.title.clone(),
                html: equations_html(&s.formula, &s.subst, &s.result),
            })
            .collect(),
        checks: u
            .checks
            .iter()
            .map(|g| UseCheck {
                label: g.label.clone(),
                ratio: g.ratio.is_finite().then_some(g.ratio),
                ok: g.ok,
            })
            .collect(),
        clauses: u.clauses,
        pictures: u.pictures,
    })
}

fn citations(code: &[ClauseRef]) -> Vec<Citation> {
    code.iter()
        .map(|c| Citation::new(c.name(), format!("§{}", c.loc), c.title.clone()))
        .collect()
}

#[component]
pub fn CalcForm(
    schema: Schema,
    value: Value,
    on_edit: EventHandler<(String, Value)>,
    /// The live outcome's governing ratios (empty while the inputs are invalid).
    #[props(default)]
    governing: Vec<Governing>,
    #[props(default)] sketch: Option<Sketch>,
    /// Named pictures; a group whose `view` names one draws it full width
    /// at the top of its pod, above the inputs.
    #[props(default)]
    views: Vec<View>,
    /// A page's own arrangement, overriding the method's layout hint. Group
    /// ids it leaves out still show, appended to the last column.
    #[props(default)]
    layout: Option<Layout>,
    /// Inputs that read a project value (`Method::links`): path and why it
    /// cannot be typed here. Shown read only, so an entry is never typed
    /// only to be replaced by the project's value on save.
    #[props(default)]
    locked: Vec<(String, String)>,
    /// Linked inputs and the address answering the graph tree of where the
    /// project value they read is used (ADR 0062). The input's graph button
    /// shows it under "Across the project".
    #[props(default)]
    uses: Vec<(String, String)>,
    /// Group that draws `insert` at the start of its fields. A page uses
    /// this for a control the schema cannot describe, such as picking
    /// another run in the project.
    #[props(default)]
    insert_into: &'static str,
    #[props(default)] insert: Option<Element>,
    /// The live result's worked steps, so each input's graph button can
    /// show where and how the value is used.
    #[props(default)]
    steps: Vec<WorkStep>,
    /// Extra content drawn after a group's picture, keyed by group id (a
    /// readout of what the method decided, such as a design basis).
    #[props(default)]
    extras: Vec<(String, Element)>,
) -> Element {
    let mut hovered = use_signal(|| None::<String>);
    let mut focused = use_signal(|| None::<String>);
    let mut metric_units = use_signal(|| false);
    let mut more = use_signal(|| false);

    // Expressions (when the page keeps them): work every one out whenever
    // an input or an expression moves, hand the changed numbers to the
    // page, and say which cannot be worked (the sheet then stops).
    let store = try_use_context::<ExprStore>();
    {
        let schema = schema.clone();
        use_effect(use_reactive!(|value| {
            let Some(mut store) = store else { return };
            let exprs = (store.exprs)();
            let globals = store.global_names(&ses_calc::exprs::names(&schema, &value));
            let mut worked = value.clone();
            match ses_calc::exprs::apply_with(&schema, &mut worked, &exprs, &globals) {
                Ok(changed) => {
                    if !store.problems.peek().is_empty() {
                        store.problems.set(Vec::new());
                    }
                    for path in changed {
                        if let Some(v) = worked.pointer(&path) {
                            on_edit.call((path, v.clone()));
                        }
                    }
                }
                Err(problems) => {
                    if *store.problems.peek() != problems {
                        store.problems.set(problems);
                    }
                }
            }
        }));
    }
    let names = if store.is_some() { name_values(&schema, &value, store.as_ref()) } else { Vec::new() };

    let lit_path = hovered().or(focused());
    let lit_spec = lit_path.as_deref().and_then(|p| schema.input(p)).cloned();
    let lit_checks: Vec<String> = lit_spec
        .as_ref()
        .map(|s| s.drives.clone())
        .unwrap_or_default();
    let problems = schema.validate(&value);
    let hidden_advanced = schema
        .inputs
        .iter()
        .filter(|i| i.advanced && i.applies(&value))
        .count();

    // Groups stack in schema order. `layout` (columns, sketch side) stays on
    // the method as data; this screen does not place groups side by side.
    let _layout = layout.as_ref().or(schema.layout.as_ref());

    let pick = move |path: String| {
        more.set(true);
        focused.set(Some(path.clone()));
        // The cell, else its row, else the whole list: the first that is there.
        let mut ids = vec![row_id(&path)];
        let mut rest = path.as_str();
        while let Some(cut) = rest.rfind('/').filter(|c| *c > 0) {
            rest = &rest[..cut];
            ids.push(row_id(rest));
        }
        let ids = serde_json::to_string(&ids).unwrap_or_default();
        // Focus the first control in the row and bring it into view.
        let script = format!(
            "const r = {ids}.map((i) => document.getElementById(i)).find((e) => e); if (r) {{ r.scrollIntoView({{block: 'center', behavior: 'smooth'}}); const c = r.querySelector('input, select'); if (c) c.focus(); }}"
        );
        spawn(async move {
            let _ = document::eval(&script).await;
        });
    };

    // Pointing at an item lights its field, as pointing at a field lights its item.
    let point = move |path: Option<String>| hovered.set(path);

    let sketch_el = sketch.clone().map(|s| {
        rsx! {
            SketchView {
                sketch: s,
                highlight: lit_path.clone(),
                on_pick: pick,
                on_point: point,
            }
        }
    });

    let render_group = |g: &Group, extra: Option<Element>, nested: Vec<Element>| -> Element {
        if !g.applies(&value) {
            return rsx! {};
        }
        let rows: Vec<InputSpec> = schema
            .in_group(&g.id)
            .filter(|i| i.applies(&value) && (more() || !i.advanced))
            .cloned()
            .collect();
        // Rarely changed inputs sit in a "More" pod inside their own pod,
        // collapsed (aj, 2026-12-15).
        let advanced: Vec<InputSpec> = if more() {
            Vec::new()
        } else {
            schema.in_group(&g.id).filter(|i| i.applies(&value) && i.advanced).cloned().collect()
        };
        let picture = g
            .view
            .as_ref()
            .and_then(|id| views.iter().find(|v| &v.id == id))
            .cloned();
        let mut extra_els: Vec<Element> = extra.into_iter().collect();
        extra_els.extend(extras.iter().filter(|(id, _)| *id == g.id).map(|(_, e)| e.clone()));
        if rows.is_empty() && advanced.is_empty() && picture.is_none() && nested.is_empty() && extra_els.is_empty() {
            return rsx! {};
        }
        let chips: Vec<(Governing, bool)> = schema
            .drives_of_group(&g.id)
            .iter()
            .filter_map(|l| worst(&governing, l))
            .map(|g| {
                let lit = lit_checks.contains(&g.label);
                (g, lit)
            })
            .collect();
        let chips_el = rsx! {
            for (c , lit) in chips {
                span {
                    class: match (lit, c.ok) {
                        (true, _) => "cf-chip lit",
                        (false, false) => "cf-chip bad",
                        _ => "cf-chip",
                    },
                    title: "Governing {c.label} ratio (demand / capacity)",
                    "{c.label} {pct(c.ratio)}"
                }
            }
        };
        rsx! {
            Pod {
                key: "{g.id}",
                collapsible: true,
                stack: true,
                title: g.label.clone(),
                note: g.note.clone(),
                commands: chips_el,
                if let Some(v) = picture {
                    Wide {
                        figure { class: "cf-view",
                            SketchView { sketch: v.sketch, highlight: lit_path.clone(), on_pick: pick, on_point: point }
                            figcaption { "{v.title}" }
                        }
                    }
                }
                for el in extra_els {
                    {el}
                }
                Inputs {
                for spec in rows {
                    InputRow {
                        key: "{spec.path}",
                        spec: spec.clone(),
                        value: value.pointer(&spec.path).cloned().unwrap_or(Value::Null),
                        problem: problems.iter().find(|p| p.path == spec.path).map(|p| p.message.clone()),
                        metric: metric_units(),
                        locked: locked.iter().find(|(p, _)| *p == spec.path).map(|(_, why)| why.clone()),
                        uses: uses.iter().find(|(p, _)| *p == spec.path).map(|(_, url)| url.clone()),
                        lit: lit_path.as_deref().is_some_and(|p| ses_figure::same_input(p, &spec.path)),
                        names: names.clone(),
                        usage: input_use(&schema, &spec, &steps, &governing, &views),
                        on_hover: move |p: Option<String>| hovered.set(p),
                        on_focus: move |p: String| focused.set(Some(p)),
                        on_edit: move |e| on_edit.call(e),
                    }
                }
                }
                if !advanced.is_empty() {
                    Pod {
                        key: "{g.id}-more",
                        collapsible: true,
                        stack: true,
                        closed: true,
                        title: format!("More ({})", advanced.len()),
                        Inputs {
                        for spec in advanced {
                            InputRow {
                                key: "{spec.path}",
                                spec: spec.clone(),
                                value: value.pointer(&spec.path).cloned().unwrap_or(Value::Null),
                                problem: problems.iter().find(|p| p.path == spec.path).map(|p| p.message.clone()),
                                metric: metric_units(),
                                locked: locked.iter().find(|(p, _)| *p == spec.path).map(|(_, why)| why.clone()),
                                uses: uses.iter().find(|(p, _)| *p == spec.path).map(|(_, url)| url.clone()),
                                lit: lit_path.as_deref().is_some_and(|p| ses_figure::same_input(p, &spec.path)),
                                names: names.clone(),
                                usage: input_use(&schema, &spec, &steps, &governing, &views),
                                on_hover: move |p: Option<String>| hovered.set(p),
                                on_focus: move |p: String| focused.set(Some(p)),
                                on_edit: move |e| on_edit.call(e),
                            }
                        }
                        }
                    }
                }
                for el in nested {
                    {el}
                }
            }
        }
    };
    let mut spare = insert;
    let rendered: Vec<Element> = schema
        .groups
        .iter()
        .filter(|g| g.parent.is_none())
        .map(|g| {
            let extra = if g.id == insert_into {
                spare.take()
            } else {
                None
            };
            let nested: Vec<Element> = schema
                .children_of(&g.id)
                .map(|c| render_group(c, None, Vec::new()))
                .collect();
            render_group(g, extra, nested)
        })
        .collect();

    rsx! {
        style { {CSS} {MATH_CSS} }
        div { class: "cf",
            div { class: "cf-bar",
                span { "Units" }
                div { class: "seg",
                    button { r#type: "button", class: if !metric_units() { "on" } else { "" }, onclick: move |_| metric_units.set(false), "US" }
                    button { r#type: "button", class: if metric_units() { "on" } else { "" }, onclick: move |_| metric_units.set(true), "SI" }
                }
                span { "Stored in US units; SI is shown and typed, then converted." }
            }
            if let Some(sketch_el) = sketch_el {
                Pod { collapsible: true, stack: true, title: "Drawing",
                    Wide { {sketch_el} }
                }
            }
            for el in rendered {
                {el}
            }
            if hidden_advanced > 0 && more() {
                button {
                    class: "btn small cf-more",
                    r#type: "button",
                    onclick: move |_| more.set(false),
                    "Fold the rarely changed inputs back into More"
                }
            }
        }
    }
}

#[component]
fn InputRow(
    spec: InputSpec,
    value: Value,
    problem: Option<String>,
    metric: bool,
    #[props(default)] locked: Option<String>,
    #[props(default)] uses: Option<String>,
    lit: bool,
    #[props(default)] usage: Option<InputUse>,
    /// The sheet's numbers an expression may name.
    #[props(default)]
    names: Vec<ses_ui::NameValue>,
    on_hover: EventHandler<Option<String>>,
    on_focus: EventHandler<String>,
    on_edit: EventHandler<(String, Value)>,
) -> Element {
    let mut graph = use_signal(|| false);
    let store = try_use_context::<ExprStore>();
    let path = spec.path.clone();
    let p_enter = path.clone();
    let p_focus = path.clone();
    // Where the page keeps expressions every number shows the name it goes
    // by (aj, 2026-12-22); elsewhere a symbol joins the label.
    let named = store.is_some() && matches!(spec.kind, Kind::Number { .. });
    let label = match &spec.symbol {
        Some(s) if !named => format!("{}, {s}", spec.label),
        _ => spec.label.clone(),
    };
    let widget = match &spec.kind {
        Kind::Number {
            unit,
            min,
            max,
            optional,
            ..
        } => {
            let shown_unit = if metric {
                metric_unit(unit).to_string()
            } else {
                unit.clone()
            };
            let to_shown = |v: f64| convert(v, unit, &shown_unit).unwrap_or(v);
            let shown = value.as_f64().map(to_shown);
            let limits = match (min, max) {
                (Some(a), Some(b)) => format!(
                    "Between {} and {} {shown_unit}.",
                    nice(to_shown(*a)),
                    nice(to_shown(*b))
                ),
                (Some(a), None) => format!("At least {} {shown_unit}.", nice(to_shown(*a))),
                (None, Some(b)) => format!("At most {} {shown_unit}.", nice(to_shown(*b))),
                (None, None) => String::new(),
            };
            let stored_unit = unit.clone();
            let back_unit = shown_unit.clone();
            let p = path.clone();
            // Expressions are kept in the stored unit, so not while the
            // form shows metric.
            let keep = store.filter(|_| !metric && locked.is_none());
            let expr = keep.and_then(|s| s.exprs.read().get(&path).cloned());
            let invalid = keep.and_then(|s| s.problem(&path));
            let me = expr_name(&spec, &names);
            let own: Vec<ses_ui::NameValue> = names.iter().filter(|n| n.name != me).cloned().collect();
            let p_expr = path.clone();
            let on_expr = keep.map(|s| EventHandler::new(move |e: Option<String>| s.set(&p_expr, e)));
            rsx! {
                EngineerInput {
                    label: label.clone(),
                    unit: shown_unit.clone(),
                    value: shown,
                    expr,
                    on_expr,
                    names: own,
                    invalid,
                    name: keep.map(|_| me.clone()),
                    optional: *optional,
                    locked: locked.clone(),
                    placeholder: if *optional { "default".to_string() } else { String::new() },
                    summary: spec.help.clone().unwrap_or_default(),
                    restrictions: limits,
                    refs: citations(&spec.code),
                    usage: usage.clone(),
                    uses: uses.clone(),
                    on_value: move |v: Option<f64>| {
                        let stored = match v {
                            Some(x) => serde_json::json!(convert(x, &back_unit, &stored_unit).unwrap_or(x)),
                            None => Value::Null,
                        };
                        on_edit.call((p.clone(), stored));
                    },
                }
            }
        }
        Kind::Choice { options } => {
            let p = path.clone();
            let opts = options.clone();
            // Options are named by position; a value that is none of them
            // (blank, or from an older save) shows "Choose…" so that every
            // real choice is a change and reaches the page.
            let now = options
                .iter()
                .position(|o| o.value == value)
                .map(|i| i.to_string())
                .unwrap_or_default();
            let choices: Vec<ses_ui::Choice> = options
                .iter()
                .enumerate()
                .map(|(i, o)| ses_ui::Choice::new(i.to_string(), o.label.clone()).about(o.about.clone()))
                .collect();
            rsx! {
                ChoiceEntry {
                    label: label.clone(),
                    choice: now,
                    choices,
                    locked: locked.clone(),
                    summary: spec.help.clone().unwrap_or_default(),
                    refs: citations(&spec.code),
                    usage: usage.clone(),
                    uses: uses.clone(),
                    on_choice: move |ix: String| {
                        if let Ok(ix) = ix.parse::<usize>()
                            && let Some(o) = opts.get(ix)
                        {
                            on_edit.call((p.clone(), o.value.clone()));
                        }
                    },
                }
            }
        }
        Kind::Toggle => {
            let p = path.clone();
            let on = value.as_bool().unwrap_or(false);
            rsx! {
                label { class: "cf-line",
                    input {
                        r#type: "checkbox",
                        checked: on,
                        onchange: move |e| on_edit.call((p.clone(), Value::Bool(e.checked()))),
                    }
                    span { class: "lbl", "{label}" }
                    if usage.is_some() {
                        UsageButton { on: graph(), onclick: move |_| graph.toggle() }
                    }
                }
            }
        }
        Kind::Text { .. } => {
            let p = path.clone();
            let text = value.as_str().unwrap_or_default().to_string();
            rsx! {
                TextEntry {
                    label: label.clone(),
                    text,
                    live: false,
                    locked: locked.clone(),
                    summary: spec.help.clone().unwrap_or_default(),
                    refs: citations(&spec.code),
                    usage: usage.clone(),
                    uses: uses.clone(),
                    on_text: move |t: String| on_edit.call((p.clone(), Value::String(t))),
                }
            }
        }
        Kind::Table { columns, blank } => {
            let rows = value.as_array().cloned().unwrap_or_default();
            let p_add = path.clone();
            let rows_add = rows.clone();
            let blank = blank.clone();
            let fixed = spec.fixed_rows;
            rsx! {
                table { class: "cf-table",
                    tr {
                        for c in columns.iter() {
                            th { "{c.label}" }
                        }
                        if !fixed {
                            th {}
                        }
                    }
                    for (ix , row) in rows.iter().enumerate() {
                        tr { key: "{ix}",
                            for c in columns.iter() {
                                td {
                                    TableCell {
                                        spec: c.clone(),
                                        value: row.pointer(&c.path).cloned().unwrap_or(Value::Null),
                                        path: format!("{path}/{ix}{}", c.path),
                                        names: names.clone(),
                                        on_edit: move |e| on_edit.call(e),
                                    }
                                }
                            }
                            if !fixed {
                              td {
                                button {
                                    class: "btn small",
                                    r#type: "button",
                                    title: "Remove this row",
                                    onclick: {
                                        let p = path.clone();
                                        let rows = rows.clone();
                                        move |_| {
                                            let mut r = rows.clone();
                                            if ix < r.len() {
                                                r.remove(ix);
                                            }
                                            if let Some(s) = store {
                                                s.remove_row(&p, ix);
                                            }
                                            on_edit.call((p.clone(), Value::Array(r)));
                                        }
                                    },
                                    "×"
                                }
                              }
                            }
                        }
                    }
                }
                if !fixed {
                    button {
                        class: "btn small",
                        r#type: "button",
                        onclick: move |_| {
                            let mut r = rows_add.clone();
                            r.push(blank.clone());
                            on_edit.call((p_add.clone(), Value::Array(r)));
                        },
                        "Add {spec.label.to_lowercase()}"
                    }
                }
            }
        }
    };
    // EngineerInput shows help and citations in its info part.
    let in_input = matches!(spec.kind, Kind::Number { .. } | Kind::Choice { .. } | Kind::Text { .. });
    let cites: Vec<ClauseRef> = if in_input {
        Vec::new()
    } else {
        spec.code.clone()
    };
    rsx! {
        div {
            id: if spec.fixed_rows { format!("{}-fixed", row_id(&path)) } else { row_id(&path) },
            class: if lit { "cf-row lit" } else { "cf-row" },
            onmouseenter: move |_| on_hover.call(Some(p_enter.clone())),
            onmouseleave: move |_| on_hover.call(None),
            onfocusin: move |_| on_focus.call(p_focus.clone()),
            {widget}
            if !cites.is_empty() {
                div { class: "cf-cites",
                    for c in cites {
                        span { title: "{c.title} ({c.address()})", "{c.short()}" }
                    }
                }
            }
            if let (Some(h), false) = (&spec.help, in_input) {
                p { class: "cf-help", "{h}" }
            }
            if let Some(p) = problem {
                p { class: "cf-bad", "{p}" }
            }
            if let (true, Some(u)) = (graph() && matches!(spec.kind, Kind::Toggle), usage.clone()) {
                UsagePanel { usage: u }
            }
        }
    }
}

/// One cell of a table row: a compact control without the info body.
#[component]
fn TableCell(
    spec: InputSpec,
    value: Value,
    path: String,
    /// The sheet's names a cell's expression may use.
    #[props(default)]
    names: Vec<ses_ui::NameValue>,
    on_edit: EventHandler<(String, Value)>,
) -> Element {
    let store = try_use_context::<ExprStore>();
    match &spec.kind {
        Kind::Choice { options } => {
            let opts = options.clone();
            let now = options
                .iter()
                .position(|o| o.value == value)
                .map(|i| i.to_string())
                .unwrap_or_default();
            let choices: Vec<ses_ui::Choice> = options
                .iter()
                .enumerate()
                .map(|(i, o)| ses_ui::Choice::new(i.to_string(), o.label.clone()).about(o.about.clone()))
                .collect();
            rsx! {
                ChoiceEntry {
                    compact: true,
                    choice: now,
                    choices,
                    on_choice: move |ix: String| {
                        if let Ok(ix) = ix.parse::<usize>()
                            && let Some(o) = opts.get(ix)
                        {
                            on_edit.call((path.clone(), o.value.clone()));
                        }
                    },
                }
            }
        }
        Kind::Number { optional, unit, .. } => {
            let optional = *optional;
            // A cell keeps its expression too, and may use the sheet's names.
            let expr = store.and_then(|s| s.exprs.read().get(&path).cloned());
            let invalid = store.and_then(|s| s.problem(&path));
            let p_expr = path.clone();
            let on_expr = store.map(|s| EventHandler::new(move |e: Option<String>| s.set(&p_expr, e)));
            rsx! {
                EngineerInput {
                    compact: true,
                    value: value.as_f64(),
                    unit: unit.clone(),
                    optional,
                    expr,
                    on_expr,
                    names: names.clone(),
                    invalid,
                    placeholder: if optional { "—".to_string() } else { String::new() },
                    on_value: move |v: Option<f64>| {
                        let v = match v {
                            Some(x) => serde_json::json!(x),
                            None => Value::Null,
                        };
                        on_edit.call((path.clone(), v));
                    },
                }
            }
        }
        Kind::Toggle => rsx! {
            input {
                r#type: "checkbox",
                checked: value.as_bool().unwrap_or(false),
                onchange: move |e| on_edit.call((path.clone(), Value::Bool(e.checked()))),
            }
        },
        _ => {
            let text = value.as_str().unwrap_or_default().to_string();
            rsx! {
                TextEntry {
                    compact: true,
                    text,
                    live: false,
                    on_text: move |t: String| on_edit.call((path.clone(), Value::String(t))),
                }
            }
        }
    }
}

/// The name this input goes by in expressions (so it does not offer
/// itself): the sheet's name for its path.
fn expr_name(spec: &InputSpec, names: &[ses_ui::NameValue]) -> String {
    let own = ses_calc::exprs::name_of(&spec.path, spec.symbol.as_deref()).unwrap_or_default();
    // `names` lost the path; a renamed duplicate goes by its whole path.
    let full = spec.path.trim_start_matches('/').replace('/', "_");
    if names.iter().filter(|n| n.name == own).count() <= 1 && !names.iter().any(|n| n.name == full) {
        own
    } else {
        full
    }
}

fn nice(v: f64) -> String {
    ses_ui::format_number(v)
}
