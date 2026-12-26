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
use crate::exprs::{ExprStore, MethodRef, name_values, use_exprs};

use std::collections::BTreeMap;

use dioxus::prelude::*;
use serde_json::Value;
use ses_calc::Governing;
use ses_calc::schema::{ClauseRef, Group, InUse, InputSpec, Kind, Layout, Schema};
use ses_calc::sketch::{Sketch, View};
use ses_calc::units::{convert, metric as metric_unit};
use ses_calc::work::WorkStep;
use ses_report::math::{MATH_CSS, equations_html};

use ses_ui::{
    AmountLine, AmountType, CheckEntry, CellKind, CellValue, ChoiceEntry, Citation, EngineerInput, InfoMore, InputTable, InputUse, Inputs, Pod, QuickEntry, TableCell,
    TableColumn, TableEdit, TableRow, TextEntry, UseCheck, UseStep, Wide, input_id,
};

const CSS: &str = r#"
.cf { display: flex; flex-direction: column; gap: 14px; }
.cf-bar { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; font-size: 12px; color: var(--muted); }
.cf-bar .seg { display: inline-flex; border: 1px solid var(--line, #ccc); border-radius: 6px; overflow: hidden; }
.cf-bar .seg button { border: 0; background: transparent; padding: 3px 10px; cursor: pointer; font: inherit; color: inherit; }
.cf-bar .seg button.on { background: var(--accent, #2b6cb0); color: var(--on-accent, #fff); }
.cf-chip { font-size: 11px; border: 1px solid var(--line, #ccc); border-radius: 10px; padding: 1px 7px; font-variant-numeric: tabular-nums; white-space: nowrap; transition: background .12s; }
.cf-chip.bad { color: var(--bad); border-color: var(--bad); }
.cf-chip.lit { background: var(--accent, #2b6cb0); color: var(--on-accent, #fff); border-color: transparent; }
.cf-chip.yours { color: var(--accent, #2b6cb0); border-color: var(--accent, #2b6cb0); }
.cf-instead { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; font-size: 11px; color: var(--muted); margin: 0 0 4px; }
.cf-instead.idle { color: var(--bad); }
.cf-row { border-radius: 6px; padding: 2px 4px; margin: 0 -4px; transition: background .12s; }
.cf-row.lit { background: var(--accent-tint, rgba(43,108,176,.10)); }
.cf-row .cf-help { font-size: 11px; color: var(--muted); margin: 0 0 4px; }
.cf-row .cf-bad { font-size: 12px; color: var(--bad); margin: 0 0 4px; }
.cf-row .cf-cites { display: flex; gap: 6px; flex-wrap: wrap; margin: 0 0 4px; }
.cf-row .cf-cites span { font-size: 11px; color: var(--muted); border-bottom: 1px dotted var(--muted); cursor: help; }
.cf-more { align-self: flex-start; }
.cf-view { margin: 0 0 8px; }
.pod .pod { box-shadow: none; border: 1px solid var(--line, #ddd); background: var(--bg-soft, transparent); }
.pod .pod .pod-header h2 { font-size: 14px; }
.cf-view figcaption { font-size: 11px; color: var(--muted); text-align: center; margin-top: 2px; }
"#;

/// Put the cursor in the box of the input at `path` and bring it into view:
/// the cell, else its row, else the whole list, the first that is there.
pub fn go_to_input(path: &str) {
    let mut ids = vec![input_id(path)];
    let mut rest = path;
    while let Some(cut) = rest.rfind('/').filter(|c| *c > 0) {
        rest = &rest[..cut];
        ids.push(input_id(rest));
    }
    let ids = serde_json::to_string(&ids).unwrap_or_default();
    let script = format!(
        "await new Promise((r) => setTimeout(r, 60)); const r = {ids}.map((i) => document.getElementById(i)).find((e) => e); if (r) {{ r.scrollIntoView({{block: 'center', behavior: 'smooth'}}); const c = r.querySelector('input, select'); if (c) c.focus(); }}"
    );
    spawn(async move {
        let _ = document::eval(&script).await;
    });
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
    /// The calculator, for what the inputs alone do not say: the value in
    /// use for an input left blank (`Method::in_use`), and the numbers it
    /// works out that expressions may name (`Method::derived`).
    #[props(default)]
    method: Option<MethodRef>,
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
    /// Extra content drawn below a group's inputs, keyed by group id: what
    /// those inputs decide and the engineer picks from (a sizing table).
    #[props(default)]
    after: Vec<(String, Element)>,
    /// What the picture calls each row of a table, by the table's path:
    /// shown grey in the row's first text cell while it is blank.
    #[props(default)]
    row_tags: Vec<(String, Vec<String>)>,
) -> Element {
    let mut hovered = use_signal(|| None::<String>);
    let mut focused = use_signal(|| None::<String>);
    let mut metric_units = use_signal(|| false);
    let mut more = use_signal(|| false);
    // The card a picture's item was picked in, and a count of picks: a
    // closed card opens to show the box.
    let mut revealed = use_signal(|| (String::new(), 0usize));
    let picked_group = schema.clone();

    // Expressions, when the page keeps them.
    let store = try_use_context::<ExprStore>();
    use_exprs(&schema, value.clone(), on_edit, method);
    let names = if store.is_some() { name_values(&schema, &value, method) } else { Vec::new() };
    let in_use = method.map(|m| m.0.in_use(&value)).unwrap_or_default();
    // A stopped sheet has no ratios: these are from an old value.
    let unread = use_hook(try_consume_context::<ses_ui::UnreadInputs>);
    let stopped = store.is_some_and(|s| !s.problems.read().is_empty()) || unread.is_some_and(|u| !u.list().is_empty());
    let governing = if stopped { Vec::new() } else { governing };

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

    let groups_of = use_signal(|| picked_group);
    let pick = move |path: String| {
        more.set(true);
        let group = groups_of.peek().inputs.iter().find(|i| ses_figure::same_input(&i.path, &path)).map(|i| i.group.clone()).unwrap_or_default();
        let n = revealed.peek().1 + 1;
        revealed.set((group, n));
        focused.set(Some(path.clone()));
        go_to_input(&path);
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
        let after_els: Vec<Element> = after.iter().filter(|(id, _)| *id == g.id).map(|(_, e)| e.clone()).collect();
        if rows.is_empty() && advanced.is_empty() && picture.is_none() && nested.is_empty() && extra_els.is_empty() && after_els.is_empty() {
            return rsx! {};
        }
        let mut chips: Vec<(Governing, bool)> = schema
            .drives_of_group(&g.id)
            .iter()
            .filter_map(|l| worst(&governing, l))
            .map(|g| {
                let lit = lit_checks.contains(&g.label);
                (g, lit)
            })
            .collect();
        // A card that moves many checks shows the worst and any that fail, and
        // never more on hover (the card would jump): the page header has all.
        if chips.len() > 2 {
            let worst = chips.iter().max_by(|a, b| a.0.ratio.total_cmp(&b.0.ratio)).map(|c| c.0.label.clone());
            chips.retain(|(g, _)| Some(&g.label) == worst.as_ref() || !g.ok);
        }
        let yours = schema.in_group(&g.id).filter(|i| i.applies(&value) && is_yours(i, &value)).count();
        let chips_el = rsx! {
            if yours > 0 {
                span { class: "cf-chip yours", title: "Values here that you set in place of the calculator's", "{yours} set by you" }
            }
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
                closed: g.folded && yours == 0,
                reveal: if revealed().0 == g.id { revealed().1 } else { 0 },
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
                                cell_locks: cell_locks(&locked, &spec.path),
                                row_tags: row_tags.iter().find(|(p, _)| *p == spec.path).map(|(_, t)| t.clone()).unwrap_or_default(),
                        uses: uses.iter().find(|(p, _)| *p == spec.path).map(|(_, url)| url.clone()),
                        lit: lit_path.as_deref().is_some_and(|p| ses_figure::same_input(p, &spec.path)),
                        names: names.clone(),
                        in_use: in_use.iter().find(|u| u.path == spec.path).cloned(),
                        says_use: !in_use.is_empty(),
                        usage: input_use(&schema, &spec, &steps, &governing, &views),
                        on_hover: move |p: Option<String>| hovered.set(p),
                        on_focus: move |p: String| focused.set(Some(p)),
                        on_edit: move |e| on_edit.call(e),
                    }
                }
                }
                for el in after_els {
                    {el}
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
                                cell_locks: cell_locks(&locked, &spec.path),
                                row_tags: row_tags.iter().find(|(p, _)| *p == spec.path).map(|(_, t)| t.clone()).unwrap_or_default(),
                                uses: uses.iter().find(|(p, _)| *p == spec.path).map(|(_, url)| url.clone()),
                                lit: lit_path.as_deref().is_some_and(|p| ses_figure::same_input(p, &spec.path)),
                                names: names.clone(),
                                in_use: in_use.iter().find(|u| u.path == spec.path).cloned(),
                        says_use: !in_use.is_empty(),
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
    /// Cells of a table that cannot be typed in, and why.
    #[props(default)]
    cell_locks: Vec<(String, String)>,
    /// What the picture calls each row of a table.
    #[props(default)]
    row_tags: Vec<String>,
    #[props(default)] uses: Option<String>,
    lit: bool,
    #[props(default)] usage: Option<InputUse>,
    /// The sheet's numbers an expression may name.
    #[props(default)]
    names: Vec<ses_ui::NameValue>,
    /// The value the calculator uses while this input is blank.
    #[props(default)]
    in_use: Option<InUse>,
    /// The calculator says what each blank input means, so one it says
    /// nothing about is not used on this sheet.
    #[props(default)]
    says_use: bool,
    on_hover: EventHandler<Option<String>>,
    on_focus: EventHandler<String>,
    on_edit: EventHandler<(String, Value)>,
) -> Element {
    let mut lines = use_signal(LineOrder::new);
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
            let limits = limits(*min, *max, &shown_unit, to_shown);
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
            // A value of the engineer's stands beside the one it replaces.
            let instead = in_use.as_ref().filter(|_| *optional && !value.is_null()).map(|u| {
                let theirs = format!("{} {shown_unit}", nice(round4(to_shown(u.value)))).trim().to_string();
                if u.set_aside.is_empty() {
                    (false, format!("Yours. The calculator has {theirs}: {}.", u.why))
                } else {
                    (true, format!("Not used now: {}. The sheet uses {theirs}: {}.", u.set_aside, u.why))
                }
            });
            let p_back = path.clone();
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
                    placeholder: match (&in_use, *optional) {
                        (Some(u), _) => nice(round4(to_shown(u.value))),
                        (None, true) if says_use => "not used".to_string(),
                        (None, true) => "default".to_string(),
                        _ => String::new(),
                    },
                    picks: if locked.is_none() { quick(&spec.picks) } else { Vec::new() },
                    more: InfoMore {
                        blank: in_use
                            .as_ref()
                            .map(|u| format!("The sheet uses {} {}: {}.", nice(round4(to_shown(u.value))), shown_unit, u.why).replace(" :", ":"))
                            .unwrap_or_default(),
                        ..info_more(&spec)
                    },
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
                if let Some((idle, text)) = instead {
                    div { class: if idle { "cf-instead idle" } else { "cf-instead" },
                        span { "{text}" }
                        if locked.is_none() {
                            button {
                                class: "eng-pick",
                                r#type: "button",
                                title: "Clear the box and use the calculator's value",
                                onclick: move |_| {
                                    if let Some(s) = store {
                                        s.set(&p_back, None);
                                    }
                                    on_edit.call((p_back.clone(), Value::Null));
                                },
                                "Use the calculator's"
                            }
                        }
                    }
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
            let choices = choices_of(options);
            rsx! {
                ChoiceEntry {
                    label: label.clone(),
                    choice: now,
                    choices,
                    locked: locked.clone(),
                    summary: spec.help.clone().unwrap_or_default(),
                    refs: citations(&spec.code),
                    more: info_more(&spec),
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
                CheckEntry {
                    label: label.clone(),
                    checked: on,
                    locked: locked.clone(),
                    summary: spec.help.clone().unwrap_or_default(),
                    refs: citations(&spec.code),
                    more: info_more(&spec),
                    usage: usage.clone(),
                    on_check: move |v: bool| on_edit.call((p.clone(), Value::Bool(v))),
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
                    more: info_more(&spec),
                    usage: usage.clone(),
                    uses: uses.clone(),
                    on_text: move |t: String| on_edit.call((p.clone(), Value::String(t))),
                }
            }
        }
        Kind::Table { columns, blank } => {
            let rows = value.as_array().cloned().unwrap_or_default();
            let tag_column = columns.iter().find(|c| matches!(c.kind, Kind::Text { .. })).map(|c| c.path.clone());
            let lines_of = {
                let (path, columns) = (path.clone(), columns.clone());
                move |rows: &[Value], ix: usize| {
                    let has_expr = |col: &str| {
                        store.is_some_and(|s| s.exprs.read().contains_key(&format!("{path}/{ix}{col}")))
                    };
                    line_order(&columns, rows.get(ix).unwrap_or(&Value::Null), lines.read().get(&ix), has_expr)
                }
            };
            let shown: Vec<TableRow> = rows
                .iter()
                .enumerate()
                .map(|(ix, row)| TableRow {
                    cells: cells_of(columns)
                        .into_iter()
                        .map(|c| {
                            let cell = |c: &InputSpec| {
                                let at = format!("{path}/{ix}{}", c.path);
                                if !c.applies(row) {
                                    return TableCell::new(CellValue::NotUsed);
                                }
                                let mut cell = TableCell::new(cell_value(&c.kind, row.pointer(&c.path)));
                                cell.locked = cell_locks.iter().find(|(p, _)| *p == at).map(|(_, why)| why.clone());
                                if Some(&c.path) == tag_column.as_ref() {
                                    cell.placeholder = row_tags.get(ix).cloned().unwrap_or_default();
                                }
                                // A cell keeps its expression too, and may
                                // use the sheet's names.
                                cell.expr = store.and_then(|s| s.exprs.read().get(&at).cloned());
                                cell.invalid = store.and_then(|s| s.problem(&at));
                                cell
                            };
                            match c {
                                Cell::One(c) => cell(c),
                                Cell::Nested(_, types) => TableCell::new(CellValue::Amounts(
                                    lines_of(&rows, ix)
                                        .iter()
                                        .filter_map(|id| types.iter().find(|c| c.path == *id))
                                        .map(|c| AmountLine::new(c.path.clone(), cell(c)))
                                        .collect(),
                                )),
                            }
                        })
                        .collect(),
                    link: None,
                })
                .collect();
            let table = path.clone();
            let cols = columns.clone();
            let blank_row = blank.clone();
            rsx! {
                InputTable {
                    path: (!spec.fixed_rows).then(|| path.clone()),
                    title: label.clone(),
                    columns: cells_of(columns)
                        .into_iter()
                        .map(|c| match c {
                            Cell::One(c) => table_column(c, blank),
                            Cell::Nested(heading, types) => nested_column(heading, &types),
                        })
                        .collect::<Vec<_>>(),
                    rows: shown,
                    expressions: store.is_some(),
                    names: names.clone(),
                    fixed: spec.fixed_rows,
                    on_edit: move |edit: TableEdit| {
                        let mut next = lines.peek().clone();
                        reorder(&mut next, &cols, rows.len(), &edit, |row| lines_of(&rows, row));
                        if *lines.peek() != next {
                            lines.set(next);
                        }
                        table_edit(&table, &cols, &blank_row, &rows, edit, store, on_edit);
                    },
                }
            }
        }
    };
    // EngineerInput shows help and citations in its info part.
    let in_input = !matches!(spec.kind, Kind::Table { .. });
    let cites: Vec<ClauseRef> = if in_input {
        Vec::new()
    } else {
        spec.code.clone()
    };
    rsx! {
        div {
            id: if spec.fixed_rows { format!("{}-fixed", input_id(&path)) } else { input_id(&path) },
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
        }
    }
}

/// Example, notes and basis as the info part shows them.
fn info_more(spec: &InputSpec) -> InfoMore {
    InfoMore {
        example: spec.example.clone().unwrap_or_default(),
        notes: spec.notes.clone(),
        basis: spec.basis.clone().unwrap_or_default(),
        blank: String::new(),
    }
}

/// Whether the box holds a value of the engineer's in place of the
/// calculator's own.
fn is_yours(spec: &InputSpec, value: &Value) -> bool {
    matches!(spec.kind, Kind::Number { optional: true, .. }) && value.pointer(&spec.path).is_some_and(|v| !v.is_null())
}

fn quick(picks: &[ses_calc::schema::Pick]) -> Vec<QuickEntry> {
    picks.iter().map(|p| QuickEntry { label: p.label.clone(), expr: p.expr.clone() }).collect()
}

/// Four significant decimals: enough for a factor shown grey.
fn round4(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

/// The locks on cells of the table at `table`.
fn cell_locks(locked: &[(String, String)], table: &str) -> Vec<(String, String)> {
    locked.iter().filter(|(p, _)| p.strip_prefix(table).is_some_and(|r| r.starts_with('/'))).cloned().collect()
}

/// A cell of a method's table: one column, or the columns nested under one
/// heading ([`InputSpec::nested`]), drawn where the first of them stands.
enum Cell<'a> {
    One(&'a InputSpec),
    Nested(&'a str, Vec<&'a InputSpec>),
}

fn cells_of(columns: &[InputSpec]) -> Vec<Cell<'_>> {
    let mut out: Vec<Cell<'_>> = Vec::new();
    for c in columns {
        let Some(heading) = c.nested.as_deref() else {
            out.push(Cell::One(c));
            continue;
        };
        let there = out.iter_mut().find_map(|x| match x {
            Cell::Nested(h, types) if *h == heading => Some(types),
            _ => None,
        });
        match there {
            Some(types) => types.push(c),
            None => out.push(Cell::Nested(heading, vec![c])),
        }
    }
    out
}

/// The order of the lines of nested cells edited on this page, by row. A row
/// stores 0 for a type it does not have, so the row alone cannot tell a type
/// picked before its amount, or one passing 0 on the way to `0.5`; and the
/// box being typed in must not move.
type LineOrder = BTreeMap<usize, Vec<String>>;

/// The types row `row` shows in its nested cells: the lines this page has
/// touched, then each other type that is not 0 or has an expression.
fn line_order(columns: &[InputSpec], row: &Value, touched: Option<&Vec<String>>, has_expr: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out = touched.cloned().unwrap_or_default();
    for c in columns.iter().filter(|c| c.nested.is_some()) {
        let amount = row.pointer(&c.path).and_then(Value::as_f64).unwrap_or(0.0);
        if !out.contains(&c.path) && (amount != 0.0 || has_expr(&c.path)) {
            out.push(c.path.clone());
        }
    }
    out
}

/// Keep `order` in step with an edit. `shown` answers the lines of a row
/// before it.
fn reorder(order: &mut LineOrder, columns: &[InputSpec], count: usize, edit: &TableEdit, shown: impl Fn(usize) -> Vec<String>) {
    let nested = |col: &str| columns.iter().any(|c| c.path == col && c.nested.is_some());
    match edit {
        TableEdit::Add { col, .. } if nested(col) => {
            order.insert(count, vec![col.clone()]);
        }
        TableEdit::Set { row, col, .. } | TableEdit::Expr { row, col, .. } if nested(col) => {
            let mut lines = shown(*row);
            if !lines.contains(col) {
                lines.push(col.clone());
            }
            order.insert(*row, lines);
        }
        TableEdit::Retype { row, from, to } => {
            let lines = shown(*row).into_iter().map(|l| if l == *from { to.clone() } else { l }).collect();
            order.insert(*row, lines);
        }
        TableEdit::Clear { row, col } => {
            order.insert(*row, shown(*row).into_iter().filter(|l| l != col).collect());
        }
        TableEdit::Duplicate { row } => {
            let copy = order.get(row).cloned();
            *order = std::mem::take(order).into_iter().map(|(r, l)| (if r > *row { r + 1 } else { r }, l)).collect();
            if let Some(l) = copy {
                order.insert(row + 1, l);
            }
        }
        TableEdit::Delete { row } => {
            order.remove(row);
            *order = std::mem::take(order).into_iter().map(|(r, l)| (if r > *row { r - 1 } else { r }, l)).collect();
        }
        _ => {}
    }
}

/// The column of a nested cell.
fn nested_column(heading: &str, types: &[&InputSpec]) -> TableColumn {
    let unit = |c: &InputSpec| match &c.kind {
        Kind::Number { unit, .. } => unit.clone(),
        _ => String::new(),
    };
    let kinds = types
        .iter()
        .map(|c| AmountType {
            choice: ses_ui::Choice::new(c.path.clone(), c.label.clone()).about(c.help.clone().unwrap_or_default()),
            unit: unit(c),
        })
        .collect();
    TableColumn::new(heading, heading, CellKind::Amounts(kinds)).about("A line for each type the row has.")
}

/// A column of a method's table as the shared table draws it. What a new
/// row starts with shows grey in the empty row.
fn table_column(spec: &InputSpec, blank: &Value) -> TableColumn {
    let start = blank.pointer(&spec.path);
    let (kind, unit, start) = match &spec.kind {
        Kind::Number { unit, optional, .. } => (
            CellKind::Number { optional: *optional, integer: false, plain: false },
            unit.clone(),
            start.and_then(Value::as_f64).map(nice).unwrap_or_default(),
        ),
        Kind::Choice { options } => (
            CellKind::Choice(choices_of(options)),
            String::new(),
            options.iter().find(|o| Some(&o.value) == start).map(|o| o.label.clone()).unwrap_or_default(),
        ),
        Kind::Toggle => (CellKind::Toggle, String::new(), String::new()),
        _ => (
            CellKind::Text,
            String::new(),
            start.and_then(Value::as_str).unwrap_or_default().to_string(),
        ),
    };
    let mut c = TableColumn::new(spec.path.clone(), spec.label.clone(), kind)
        .unit(unit)
        .start(start)
        .about(spec.help.clone().unwrap_or_default());
    c.restrictions = match &spec.kind {
        Kind::Number { unit, min, max, .. } => limits(*min, *max, unit, |v| v),
        _ => String::new(),
    };
    c.refs = citations(&spec.code);
    c.more = info_more(spec);
    c
}

/// Options named by position: their values may be any JSON.
fn choices_of(options: &[ses_calc::schema::Choice]) -> Vec<ses_ui::Choice> {
    options
        .iter()
        .enumerate()
        .map(|(i, o)| ses_ui::Choice::new(i.to_string(), o.label.clone()).about(o.about.clone()))
        .collect()
}

fn cell_value(kind: &Kind, v: Option<&Value>) -> CellValue {
    let v = v.unwrap_or(&Value::Null);
    match kind {
        Kind::Number { .. } => CellValue::Number(v.as_f64()),
        Kind::Choice { options } => CellValue::Choice(
            options.iter().position(|o| o.value == *v).map(|i| i.to_string()).unwrap_or_default(),
        ),
        Kind::Toggle => CellValue::Toggle(v.as_bool().unwrap_or(false)),
        _ => CellValue::Text(v.as_str().unwrap_or_default().to_string()),
    }
}

/// A cell's entry as the method stores it. `None`: nothing to store.
fn stored_value(kind: &Kind, value: CellValue) -> Option<Value> {
    Some(match value {
        CellValue::Number(Some(x)) => serde_json::json!(x),
        CellValue::Number(None) => Value::Null,
        CellValue::Text(t) => Value::String(t),
        CellValue::Toggle(b) => Value::Bool(b),
        CellValue::Choice(ix) => {
            let Kind::Choice { options } = kind else { return None };
            options.get(ix.parse::<usize>().ok()?)?.value.clone()
        }
        CellValue::Amounts(_) | CellValue::NotUsed => return None,
    })
}

/// Apply what the person did in the table at `table` (its input path) to
/// the sheet: `rows` as they were drawn, and the expressions beside them.
fn table_edit(
    table: &str,
    columns: &[InputSpec],
    blank: &Value,
    rows: &[Value],
    edit: TableEdit,
    store: Option<ExprStore>,
    on_edit: EventHandler<(String, Value)>,
) {
    let kind = |col: &str| columns.iter().find(|c| c.path == col).map(|c| &c.kind);
    let send = |rows: Vec<Value>| on_edit.call((table.to_string(), Value::Array(rows)));
    match edit {
        TableEdit::Add { col, value, expr } => {
            let Some(v) = kind(&col).and_then(|k| stored_value(k, value)) else { return };
            let mut row = blank.clone();
            ses_calc::schema::set(&mut row, &col, v);
            if let Some(s) = store {
                s.set(&format!("{table}/{}{col}", rows.len()), expr);
            }
            send(rows.iter().cloned().chain([row]).collect());
        }
        TableEdit::Set { row, col, value } => {
            if let Some(v) = kind(&col).and_then(|k| stored_value(k, value)) {
                on_edit.call((format!("{table}/{row}{col}"), v));
            }
        }
        TableEdit::Expr { row, col, expr } => {
            if let Some(s) = store {
                s.set(&format!("{table}/{row}{col}"), expr);
            }
        }
        TableEdit::Duplicate { row } => {
            let Some(copy) = rows.get(row).cloned() else { return };
            if let Some(s) = store {
                s.duplicate_row(table, row);
            }
            let mut next = rows.to_vec();
            next.insert(row + 1, copy);
            send(next);
        }
        TableEdit::Delete { row } => {
            if row >= rows.len() {
                return;
            }
            if let Some(s) = store {
                s.remove_row(table, row);
            }
            let mut next = rows.to_vec();
            next.remove(row);
            send(next);
        }
        TableEdit::Retype { row, from, to } => {
            let Some(mut next) = rows.get(row).cloned() else { return };
            let value = next.pointer(&from).cloned().unwrap_or(Value::Null);
            ses_calc::schema::set(&mut next, &to, value);
            ses_calc::schema::set(&mut next, &from, serde_json::json!(0.0));
            if let Some(s) = store {
                let (old, new) = (format!("{table}/{row}{from}"), format!("{table}/{row}{to}"));
                let expr = s.exprs.peek().get(&old).cloned();
                s.set(&old, None);
                s.set(&new, expr);
            }
            on_edit.call((format!("{table}/{row}"), next));
        }
        TableEdit::Clear { row, col } => {
            if let Some(s) = store {
                s.set(&format!("{table}/{row}{col}"), None);
            }
            on_edit.call((format!("{table}/{row}{col}"), serde_json::json!(0.0)));
        }
        // A method's own table has nothing to link to yet.
        TableEdit::Link { .. } | TableEdit::Unlink { .. } => {}
    }
}

/// "Between 1 and 4 ft.", with each limit put through `shown`.
fn limits(min: Option<f64>, max: Option<f64>, unit: &str, shown: impl Fn(f64) -> f64) -> String {
    match (min, max) {
        (Some(a), Some(b)) => format!("Between {} and {} {unit}.", nice(shown(a)), nice(shown(b))),
        (Some(a), None) => format!("At least {} {unit}.", nice(shown(a))),
        (None, Some(b)) => format!("At most {} {unit}.", nice(shown(b))),
        (None, None) => String::new(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use ses_calc::units::Dim;

    #[test]
    fn nested_columns_are_lines_that_hold_their_place() {
        let col = |p: &str| InputSpec::new(p, p, "", Kind::number(Dim::Force, "kips")).nested("Load types");
        let columns = vec![InputSpec::new("/x", "x", "", Kind::number(Dim::Length, "ft")), col("/d"), col("/l"), col("/s")];
        assert_eq!(cells_of(&columns).len(), 2);
        let row = serde_json::json!({ "x": 1.0, "d": 5.0, "l": 0.0, "s": 2.0 });
        let mut order = LineOrder::new();
        let shown = |o: &LineOrder, row: &Value| line_order(&columns, row, o.get(&0), |_| false);
        assert_eq!(shown(&order, &row), ["/d", "/s"], "a type at 0 is not a line");
        // `0.5` typed over D passes 0, and D stays first.
        let set = |col: &str| TableEdit::Set { row: 0, col: col.into(), value: CellValue::Number(Some(0.0)) };
        let before = shown(&order, &row);
        reorder(&mut order, &columns, 1, &set("/d"), |_| before.clone());
        let row = serde_json::json!({ "x": 1.0, "d": 0.0, "l": 0.0, "s": 2.0 });
        assert_eq!(shown(&order, &row), ["/d", "/s"]);
        // L is picked before its amount, then becomes the first line's type.
        let before = shown(&order, &row);
        reorder(&mut order, &columns, 1, &set("/l"), |_| before.clone());
        assert_eq!(shown(&order, &row), ["/d", "/s", "/l"]);
        let before = shown(&order, &row);
        reorder(&mut order, &columns, 1, &TableEdit::Clear { row: 0, col: "/d".into() }, |_| before.clone());
        assert_eq!(shown(&order, &row), ["/s", "/l"]);
        reorder(&mut order, &columns, 1, &TableEdit::Duplicate { row: 0 }, |_| Vec::new());
        assert_eq!(order[&1], ["/s", "/l"]);
        reorder(&mut order, &columns, 2, &TableEdit::Delete { row: 0 }, |_| Vec::new());
        assert_eq!((order.len(), &order[&0]), (1, &vec!["/s".to_string(), "/l".to_string()]));
    }

    #[test]
    fn a_new_row_shows_what_it_starts_with() {
        let blank = serde_json::json!({ "w_ft": 4.0, "bar": "N5", "name": "", "q": null });
        let w = InputSpec::new("/w_ft", "Width", "", Kind::range(Dim::Length, "ft", Some(1.0), None)).help("Clear width.");
        let c = table_column(&w, &blank);
        assert_eq!((c.start.as_str(), c.unit.as_str(), c.summary.as_str()), ("4", "ft", "Clear width."));
        assert_eq!(c.restrictions, "At least 1 ft.");
        let bar = InputSpec::new("/bar", "Bar", "", Kind::choice(&[("N4", "#4"), ("N5", "#5")]));
        assert_eq!(table_column(&bar, &blank).start, "#5");
        assert_eq!(cell_value(&bar.kind, blank.pointer("/bar")), CellValue::Choice("1".into()));
        assert_eq!(stored_value(&bar.kind, CellValue::Choice("0".into())), Some(serde_json::json!("N4")));
        assert_eq!(stored_value(&bar.kind, CellValue::Choice("".into())), None);
        assert_eq!(stored_value(&w.kind, CellValue::Number(None)), Some(Value::Null));
    }
}
