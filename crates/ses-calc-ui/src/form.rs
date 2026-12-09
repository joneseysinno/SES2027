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

use dioxus::prelude::*;
use serde_json::Value;
use ses_calc::Governing;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Layout, Schema};
use ses_calc::sketch::{Sketch, View};
use ses_calc::units::{convert, metric as metric_unit};

use ses_ui::{Citation, EngineerInput, Inputs, Pod, Wide};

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
) -> Element {
    let mut hovered = use_signal(|| None::<String>);
    let mut focused = use_signal(|| None::<String>);
    let mut metric_units = use_signal(|| false);
    let mut more = use_signal(|| false);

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
        let id = row_id(&path);
        // Focus the first control in the row and bring it into view.
        let script = format!(
            "const r = document.getElementById('{id}'); if (r) {{ r.scrollIntoView({{block: 'center', behavior: 'smooth'}}); const c = r.querySelector('input, select'); if (c) c.focus(); }}"
        );
        spawn(async move {
            let _ = document::eval(&script).await;
        });
    };

    let sketch_el = sketch.clone().map(|s| {
        rsx! {
            SketchView {
                sketch: s,
                highlight: lit_path.clone(),
                on_pick: pick,
            }
        }
    });

    let render_group = |g: &Group| -> Element {
        if !g.applies(&value) {
            return rsx! {};
        }
        let rows: Vec<InputSpec> = schema
            .in_group(&g.id)
            .filter(|i| i.applies(&value) && (more() || !i.advanced))
            .cloned()
            .collect();
        let picture = g
            .view
            .as_ref()
            .and_then(|id| views.iter().find(|v| &v.id == id))
            .cloned();
        if rows.is_empty() && picture.is_none() {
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
                            SketchView { sketch: v.sketch, highlight: lit_path.clone(), on_pick: pick }
                            figcaption { "{v.title}" }
                        }
                    }
                }
                Inputs {
                for spec in rows {
                    InputRow {
                        key: "{spec.path}",
                        spec: spec.clone(),
                        value: value.pointer(&spec.path).cloned().unwrap_or(Value::Null),
                        problem: problems.iter().find(|p| p.path == spec.path).map(|p| p.message.clone()),
                        metric: metric_units(),
                        lit: lit_path.as_deref() == Some(spec.path.as_str()),
                        on_hover: move |p: Option<String>| hovered.set(p),
                        on_focus: move |p: String| focused.set(Some(p)),
                        on_edit: move |e| on_edit.call(e),
                    }
                }
                }
            }
        }
    };

    rsx! {
        style { {CSS} }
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
            for g in schema.groups.iter() {
                {render_group(g)}
            }
            if hidden_advanced > 0 {
                button {
                    class: "btn small cf-more",
                    r#type: "button",
                    onclick: move |_| more.toggle(),
                    if more() { "Fewer inputs" } else { "More inputs ({hidden_advanced})" }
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
    lit: bool,
    on_hover: EventHandler<Option<String>>,
    on_focus: EventHandler<String>,
    on_edit: EventHandler<(String, Value)>,
) -> Element {
    let path = spec.path.clone();
    let p_enter = path.clone();
    let p_focus = path.clone();
    let label = match &spec.symbol {
        Some(s) => format!("{}, {s}", spec.label),
        None => spec.label.clone(),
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
            rsx! {
                EngineerInput {
                    label: label.clone(),
                    unit: shown_unit.clone(),
                    value: shown,
                    optional: *optional,
                    placeholder: if *optional { "default".to_string() } else { String::new() },
                    summary: spec.help.clone().unwrap_or_default(),
                    restrictions: limits,
                    refs: citations(&spec.code),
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
            rsx! {
                div { class: "cf-line",
                    span { class: "lbl", "{label}" }
                    select {
                        onchange: move |e| {
                            if let Ok(ix) = e.value().parse::<usize>()
                                && let Some(o) = opts.get(ix)
                            {
                                on_edit.call((p.clone(), o.value.clone()));
                            }
                        },
                        // A value that is none of the choices (blank, or from an
                        // older save) shows as "Choose..." so that every real
                        // choice is a change and reaches the page.
                        if !options.iter().any(|o| o.value == value) {
                            option { value: "", selected: true, disabled: true, "Choose…" }
                        }
                        for (ix , o) in options.iter().enumerate() {
                            option { value: "{ix}", selected: o.value == value, "{o.label}" }
                        }
                    }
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
                }
            }
        }
        Kind::Text { .. } => {
            let p = path.clone();
            let text = value.as_str().unwrap_or_default().to_string();
            rsx! {
                div { class: "cf-line",
                    span { class: "lbl", "{label}" }
                    input {
                        r#type: "text",
                        value: "{text}",
                        onchange: move |e| on_edit.call((p.clone(), Value::String(e.value()))),
                    }
                }
            }
        }
        Kind::Table { columns, blank } => {
            let rows = value.as_array().cloned().unwrap_or_default();
            let p_add = path.clone();
            let rows_add = rows.clone();
            let blank = blank.clone();
            rsx! {
                table { class: "cf-table",
                    tr {
                        for c in columns.iter() {
                            th { "{c.label}" }
                        }
                        th {}
                    }
                    for (ix , row) in rows.iter().enumerate() {
                        tr { key: "{ix}",
                            for c in columns.iter() {
                                td {
                                    TableCell {
                                        spec: c.clone(),
                                        value: row.pointer(&c.path).cloned().unwrap_or(Value::Null),
                                        path: format!("{path}/{ix}{}", c.path),
                                        on_edit: move |e| on_edit.call(e),
                                    }
                                }
                            }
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
                                            on_edit.call((p.clone(), Value::Array(r)));
                                        }
                                    },
                                    "×"
                                }
                            }
                        }
                    }
                }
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
    };
    let cites: Vec<ClauseRef> = if matches!(spec.kind, Kind::Number { .. }) {
        Vec::new() // EngineerInput shows them in its info body
    } else {
        spec.code.clone()
    };
    rsx! {
        div {
            id: row_id(&path),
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
            if let (Some(h), false) = (&spec.help, matches!(spec.kind, Kind::Number { .. })) {
                p { class: "cf-help", "{h}" }
            }
            if let Some(p) = problem {
                p { class: "cf-bad", "{p}" }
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
    on_edit: EventHandler<(String, Value)>,
) -> Element {
    match &spec.kind {
        Kind::Choice { options } => {
            let opts = options.clone();
            rsx! {
                select {
                    onchange: move |e| {
                        if let Ok(ix) = e.value().parse::<usize>()
                            && let Some(o) = opts.get(ix)
                        {
                            on_edit.call((path.clone(), o.value.clone()));
                        }
                    },
                    if !options.iter().any(|o| o.value == value) {
                        option { value: "", selected: true, disabled: true, "Choose…" }
                    }
                    for (ix , o) in options.iter().enumerate() {
                        option { value: "{ix}", selected: o.value == value, "{o.label}" }
                    }
                }
            }
        }
        Kind::Number { optional, unit, .. } => {
            let shown = value.as_f64().map(nice).unwrap_or_default();
            let optional = *optional;
            let unit = unit.clone();
            // What was typed and why it was not taken. A cell never drops an
            // entry silently: it keeps the text, turns red and says why.
            // Kept with the value it was typed over, so loading an example or
            // undoing clears it.
            let mut bad = use_signal(|| None::<(String, String, Value)>);
            let now = value.clone();
            let shown_bad = bad().filter(|b| b.2 == value);
            let (text, class, title) = match shown_bad.clone() {
                Some((typed, why, _)) => (typed, "cf-cell-bad", why),
                None => (shown, "", String::new()),
            };
            rsx! {
                input {
                    r#type: "text",
                    inputmode: "decimal",
                    class,
                    title,
                    value: "{text}",
                    placeholder: if optional { "—" } else { "" },
                    onchange: move |e| {
                        let typed = e.value();
                        if optional && typed.trim().is_empty() {
                            bad.set(None);
                            on_edit.call((path.clone(), Value::Null));
                            return;
                        }
                        // Parse in the column's unit, so 25', 25 ft and 300 in
                        // all mean 25 ft in a ft column.
                        let parsed = match ses_ui::evaluate_expression(&typed, &unit) {
                            // A unit the parser does not know: take a plain number.
                            Err(e) if e.starts_with("Unknown field unit") => {
                                ses_ui::evaluate_expression(&typed, "")
                            }
                            other => other,
                        };
                        match parsed {
                            Ok(x) => {
                                bad.set(None);
                                on_edit.call((path.clone(), serde_json::json!(x)));
                            }
                            Err(why) => bad.set(Some((typed, why, now.clone()))),
                        }
                    },
                }
                if let Some((_, why, _)) = shown_bad {
                    div { class: "cf-cell-why", "{why}" }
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
                input {
                    r#type: "text",
                    value: "{text}",
                    onchange: move |e| on_edit.call((path.clone(), Value::String(e.value()))),
                }
            }
        }
    }
}

fn nice(v: f64) -> String {
    ses_ui::format_number(v)
}
