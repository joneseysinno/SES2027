//! Retaining wall workbench: criteria on the left page; the designed wall, its
//! cited calculation sheet and drawings on the right.
//!
//! The entered values are design criteria. Every change redesigns the wall
//! (thickness unless fixed, bars, footing) with `suite_analysis::retaining_wall::solve`,
//! the same function the server runs when the run is saved.

use dioxus::prelude::*;
use suite_analysis::retaining_wall::rebar::Bar;
use suite_analysis::retaining_wall::{
    BaseFixity, ID, Inputs, LateralMode, LoadKind, LoadLine, LoadPlace, MATH_CSS,
    RetainingWallResult, Source, Step, ValueSource, WallType, detail_svg, evaluate_retaining_wall,
    load_presets, loads_svg, presets, report_html, step_html, text_html,
};
use ses_ports::NodeRef;
use ses_ui::{
    Banner, Button, Commands, Page, Pod, ProjectSelect, TextInput, Tone, use_action, use_api,
    use_project_scope,
};
use suite_analysis::client;
use suite_analysis::dto::*;

use super::run_path;

/// Styles for the calculation sheet and the drawings, scoped under `.rw`.
const CSS: &str = r#"
.rw .row2 { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.rw .field input, .rw .field select { width: 100%; box-sizing: border-box; }
.rw .unit { display: flex; align-items: center; gap: 6px; }
.rw .unit em { font-style: normal; color: var(--muted); font-size: 12px; min-width: 24px; }
.rw .loadline { border: 1px solid var(--line); border-radius: 6px; padding: 8px; margin-bottom: 8px; }
.rw .loadline .head { display: flex; gap: 6px; margin-bottom: 6px; }
.rw .loadline .head input { flex: 1; }
.rw .loadline .body { display: grid; grid-template-columns: 1fr 1fr 1fr; gap: 6px; }
.rw .addrow { display: flex; flex-wrap: wrap; gap: 6px; }
.rw .tabs { display: flex; gap: 6px; margin-bottom: 10px; }
.rw .tabs button { border: 1px solid var(--line); background: var(--card); border-radius: 999px; padding: 4px 12px; cursor: pointer; }
.rw .tabs button.on { background: var(--navy); color: #fff; border-color: var(--navy); }
.rw .svg svg { width: 100%; height: auto; display: block; border: 1px solid var(--line); }
.rw table.checks { width: 100%; border-collapse: collapse; font-size: 12.5px; margin-bottom: 14px; }
.rw table.checks td, .rw table.checks th { border-bottom: 1px solid var(--line-soft); padding: 4px 6px; text-align: left; vertical-align: top; }
.rw table.checks tr.ng td { background: var(--bad-tint); }
.rw table.checks td.num { text-align: right; font-variant-numeric: tabular-nums; }
.rw h3.group { margin: 18px 0 8px; font-size: 15px; }
.rw .step { border: 1px solid var(--line); border-radius: 6px; padding: 8px 10px; margin-bottom: 8px; background: var(--card); }
.rw .step .head { display: flex; gap: 8px; align-items: baseline; }
.rw .step .n { color: var(--muted); font-variant-numeric: tabular-nums; min-width: 30px; }
.rw .step h4 { margin: 0; font-size: 13.5px; }
.rw .refs { list-style: none; margin: 4px 0 6px 38px; padding: 0; font-size: 11.5px; }
.rw .refs li { display: flex; gap: 6px; }
.rw .refs .src { font-weight: 600; min-width: 70px; }
.rw .refs .aci .src { color: var(--info-text); }
.rw .refs .bowles .src { color: var(--warn); }
.rw .refs .loc { min-width: 120px; }
.rw .math { margin: 4px 0 0 38px; overflow-x: auto; }
.rw .math .mx { font-size: 14px; }
.rw .math .mx .res { color: var(--navy-2); }
.rw .subhead { margin: 12px 0 4px; font-size: 12px; font-weight: 600; color: var(--muted); text-transform: uppercase; letter-spacing: .04em; }
.rw .printbar { display: flex; gap: 6px; justify-content: flex-end; margin-bottom: 8px; }
.rw .check { margin: 6px 0 0 38px; padding: 3px 8px; font-size: 12px; border-radius: 4px; display: flex; gap: 8px; }
.rw .check.ok { background: var(--ok-bg); color: var(--ok); }
.rw .check.ng { background: var(--bad-bg); color: var(--bad); }
.rw .check em { margin-left: auto; font-style: normal; }
.rw .note { margin: 6px 0 0 38px; font-size: 11.5px; color: var(--muted); }
"#;

#[derive(Clone, Copy, PartialEq)]
enum Sheet {
    Calcs,
    Detail,
    Loads,
}

fn trim(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Number bound to a field of the criteria; applies on change.
#[component]
fn Num(label: String, unit: String, value: f64, on_value: EventHandler<f64>) -> Element {
    rsx! {
        label { class: "field",
            span { "{label}" }
            div { class: "unit",
                input {
                    inputmode: "decimal",
                    value: "{trim(value)}",
                    onchange: move |e| {
                        if let Ok(v) = e.value().trim().parse::<f64>()
                            && v.is_finite() { on_value.call(v); }
                    },
                }
                em { "{unit}" }
            }
        }
    }
}

/// Number that may be left blank.
#[component]
fn OptNum(
    label: String,
    unit: String,
    placeholder: String,
    value: Option<f64>,
    on_value: EventHandler<Option<f64>>,
) -> Element {
    let shown = value.map(trim).unwrap_or_default();
    rsx! {
        label { class: "field",
            span { "{label}" }
            div { class: "unit",
                input {
                    inputmode: "decimal",
                    placeholder: "{placeholder}",
                    value: "{shown}",
                    onchange: move |e| {
                        let t = e.value();
                        let t = t.trim();
                        if t.is_empty() {
                            on_value.call(None);
                        } else if let Ok(v) = t.parse::<f64>()
                            && v.is_finite() && v > 0.0 { on_value.call(Some(v)); }
                    },
                }
                em { "{unit}" }
            }
        }
    }
}

/// Workbench for the retaining wall calculator. A saved run seeds the criteria;
/// until they change, the stored (server) result is shown.
#[component]
pub fn RetainingWallWorkbench(seed: Option<RunDto>) -> Element {
    let api = use_api();
    let nav = navigator();
    let action = use_action();
    let scope = use_project_scope();

    let picked = use_signal(String::new);
    let mut title = use_signal(String::new);
    let mut inp = use_signal(Inputs::cantilever_example);
    let mut sheet = use_signal(|| Sheet::Calcs);
    let mut seeded_from = use_signal(|| None::<String>);

    let seed_input: Option<Inputs> = seed
        .as_ref()
        .and_then(|r| serde_json::from_value(r.input.clone()).ok());
    let seed_for_load = seed.clone();
    let seed_input_for_load = seed_input.clone();
    use_effect(move || {
        let Some(run) = seed_for_load.clone() else {
            if seeded_from().is_some() {
                seeded_from.set(None);
            }
            return;
        };
        let id = run.id.to_string();
        if seeded_from() == Some(id.clone()) {
            return;
        }
        if let Some(i) = seed_input_for_load.clone() {
            inp.set(i);
        }
        title.set(run.title.clone());
        seeded_from.set(Some(id));
    });

    let i = inp.read().clone();
    let stored: Option<RetainingWallResult> = seed
        .as_ref()
        .and_then(|r| serde_json::from_value(r.result.clone()).ok());
    let show_stored = stored.is_some() && seed_input.as_ref() == Some(&i);
    let preview = use_memo(move || evaluate_retaining_wall(&inp.read()));
    let result = if show_stored {
        stored.clone().unwrap()
    } else {
        preview.read().clone()
    };

    let save = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let project = match scope {
                Some(id) => id(),
                None => picked(),
            };
            let Ok(project_id) = project.parse::<NodeRef>() else {
                return action.fail("Choose the project this run belongs to.");
            };
            let body = NewRun {
                calculator: ID.to_string(),
                title: title(),
                input: serde_json::to_value(&*inp.read()).unwrap_or_default(),
            };
            action.run(async move {
                let run = client::create_run(&api, project_id, &body).await?;
                nav.push(run_path(scope, &run.id.to_string()));
                Ok(())
            });
        }
    };

    let cant = i.kind == WallType::Cantilever;
    let subtitle = seed.as_ref().map(|r| format!("{} v{} · saved run", r.calculator_name, r.version)).unwrap_or_else(|| {
        "Cantilever or top-supported wall · ACI 318-19 and Bowles, 5th ed. · every change redesigns the wall".into()
    });
    let soil_src = i.soil.sources();
    let soil_choice = if i.soil.preset == "custom" {
        if soil_src.every(ValueSource::Estimated) {
            "custom-est".to_string()
        } else {
            "custom-report".to_string()
        }
    } else {
        i.soil.preset.clone()
    };

    rsx! {
        style { {CSS} {MATH_CSS} }
        Page {
            title: "Retaining wall",
            subtitle,
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            div { class: "rw",
                Pod { title: "Wall",
                    label { class: "field",
                        span { "Wall type" }
                        select {
                            onchange: move |e| {
                                let kind = if e.value() == "cantilever" { WallType::Cantilever } else { WallType::Propped };
                                let mut w = inp.write();
                                if w.kind == kind { return; }
                                w.kind = kind;
                                // Each type has its usual pressure: a propped wall cannot yield
                                // (at rest); a cantilever wall does (active).
                                match (kind, w.soil.lateral) {
                                    (WallType::Cantilever, LateralMode::AtRest) => w.soil.lateral = LateralMode::Active,
                                    (WallType::Propped, LateralMode::Active) => w.soil.lateral = LateralMode::AtRest,
                                    _ => {}
                                }
                            },
                            option { value: "cantilever", selected: cant, "Cantilever retaining wall" }
                            option { value: "propped", selected: !cant, "Supported at the top (basement wall)" }
                        }
                    }
                    div { class: "row2",
                        Num { label: if cant { "Stem height" } else { "Wall height ℓc" }, unit: "ft", value: i.wall.height, on_value: move |v| inp.write().wall.height = v }
                        Num { label: "Soil height Hₛ", unit: "ft", value: i.wall.backfill, on_value: move |v| inp.write().wall.backfill = v }
                    }
                    div { class: "row2",
                        OptNum { label: "Wall thickness", unit: "in", placeholder: "blank: designer picks", value: i.design.thickness, on_value: move |v| inp.write().design.thickness = v }
                        label { class: "field",
                            span { "Largest bar" }
                            select {
                                onchange: move |e| {
                                    if let Some(b) = e.value().parse::<u32>().ok().and_then(Bar::from_number) { inp.write().design.max_bar = b; }
                                },
                                for b in Bar::ALL.into_iter().filter(|b| b.number() >= 4) {
                                    option { value: "{b.number()}", selected: b == i.design.max_bar, "{b.label()}" }
                                }
                            }
                        }
                    }
                    if cant {
                        div { class: "row2",
                            Num { label: "Backfill slope β", unit: "deg", value: i.cant.slope, on_value: move |v: f64| inp.write().cant.slope = v.max(0.0) }
                            Num { label: "Soil over the toe", unit: "ft", value: i.cant.toe_soil, on_value: move |v: f64| inp.write().cant.toe_soil = v.max(0.0) }
                        }
                        p { class: "subhead", "Base of the stem" }
                        label { class: "inline-check",
                            input { r#type: "checkbox", checked: i.cant.slab, onchange: move |e| inp.write().cant.slab = e.checked() }
                            "Basement floor slab against the stem holds the base (pinned at the slab: no sliding)"
                        }
                        if i.cant.slab {
                            Num { label: "Slab thickness (for the drawing)", unit: "in", value: i.footing.slab, on_value: move |v: f64| inp.write().footing.slab = v.max(0.0) }
                        }
                        div { class: "row2",
                            Num { label: "FS overturning", unit: "", value: i.cant.fs_overturning, on_value: move |v| inp.write().cant.fs_overturning = v }
                            Num { label: if i.cant.slab { "FS sliding (before the slab)" } else { "FS sliding" }, unit: "", value: i.cant.fs_sliding, on_value: move |v| inp.write().cant.fs_sliding = v }
                        }
                        div { class: "row2",
                            OptNum { label: "Base friction μ", unit: "", placeholder: "blank: tan(⅔φ)", value: i.cant.friction, on_value: move |v| inp.write().cant.friction = v }
                            Num { label: "Eccentricity of load on top (+ toward exposed face)", unit: "in", value: i.cant.top_ecc, on_value: move |v| inp.write().cant.top_ecc = v }
                        }
                        if !i.cant.slab {
                            label { class: "inline-check",
                                input { r#type: "checkbox", checked: i.cant.passive, onchange: move |e| inp.write().cant.passive = e.checked() }
                                "Count passive resistance in front of the toe (sliding FS then at least 2.0)"
                            }
                        }
                    } else {
                        div { class: "row2",
                            label { class: "field",
                                span { "Base restraint" }
                                select {
                                    onchange: move |e| inp.write().wall.base = if e.value() == "fixed" { BaseFixity::Fixed } else { BaseFixity::Pinned },
                                    option { value: "pinned", selected: i.wall.base == BaseFixity::Pinned, "Pinned at the footing" }
                                    option { value: "fixed", selected: i.wall.base == BaseFixity::Fixed, "Fixed: footing prevents rotation" }
                                }
                            }
                            label { class: "field",
                                span { "Bearing basis" }
                                select {
                                    onchange: move |e| inp.write().footing.gross_bearing = e.value() == "gross",
                                    option { value: "net", selected: !i.footing.gross_bearing, "Net" }
                                    option { value: "gross", selected: i.footing.gross_bearing, "Gross" }
                                }
                            }
                        }
                        Num { label: "Slab-on-grade", unit: "in", value: i.footing.slab, on_value: move |v| inp.write().footing.slab = v }
                    }
                }

                Pod { title: "Soil",
                    label { class: "field",
                        span { "Soil type" }
                        select {
                            onchange: move |e| {
                                let id = e.value();
                                let mut w = inp.write();
                                if let Some(p) = presets().into_iter().find(|p| p.id == id) {
                                    w.soil.preset = p.id.clone();
                                    w.soil.description = format!("{} ({})", p.name, p.uscs);
                                    w.soil.gamma = p.gamma;
                                    w.soil.phi = p.phi;
                                    w.soil.cohesion = p.cohesion;
                                    w.soil.q_allow = p.q_allow;
                                    w.soil.sources = None;
                                } else {
                                    let src = if id == "custom-est" { ValueSource::Estimated } else { ValueSource::Report };
                                    w.soil.sources = Some(suite_analysis::retaining_wall::SoilSources::all(src));
                                    w.soil.preset = "custom".into();
                                }
                            },
                            optgroup { label: "General values (Bowles)",
                                for p in presets() {
                                    option { value: "{p.id}", selected: p.id == soil_choice, "{p.name} — {p.uscs}" }
                                }
                            }
                            optgroup { label: "Entered values",
                                option { value: "custom-report", selected: soil_choice == "custom-report", "Geotechnical report values" }
                                option { value: "custom-est", selected: soil_choice == "custom-est", "Estimated by engineer" }
                            }
                        }
                    }
                    div { class: "row2",
                        Num { label: "Unit weight γ", unit: "pcf", value: i.soil.gamma, on_value: move |v| inp.write().soil.edit(suite_analysis::retaining_wall::SoilValue::Gamma, v) }
                        Num { label: "Friction angle φ", unit: "deg", value: i.soil.phi, on_value: move |v: f64| inp.write().soil.edit(suite_analysis::retaining_wall::SoilValue::Phi, v.clamp(0.0, 50.0)) }
                    }
                    div { class: "row2",
                        Num { label: "Cohesion c", unit: "psf", value: i.soil.cohesion, on_value: move |v| inp.write().soil.edit(suite_analysis::retaining_wall::SoilValue::Cohesion, v) }
                        Num { label: "Allowable bearing qₐ", unit: "psf", value: i.soil.q_allow, on_value: move |v| inp.write().soil.edit(suite_analysis::retaining_wall::SoilValue::QAllow, v) }
                    }
                    label { class: "field",
                        span { "Lateral pressure" }
                        select {
                            onchange: move |e| inp.write().soil.lateral = match e.value().as_str() {
                                "active" => LateralMode::Active,
                                "efp" => LateralMode::EquivalentFluid,
                                _ => LateralMode::AtRest,
                            },
                            option { value: "active", selected: i.soil.lateral == LateralMode::Active, "Rankine active, Kₐ (cantilever)" }
                            option { value: "rest", selected: i.soil.lateral == LateralMode::AtRest, "At rest, K₀ (wall that cannot yield)" }
                            option { value: "efp", selected: i.soil.lateral == LateralMode::EquivalentFluid, "Equivalent fluid pressure from report" }
                        }
                    }
                    if i.soil.lateral == LateralMode::EquivalentFluid {
                        Num { label: "Equivalent fluid pressure", unit: "pcf", value: i.soil.efp, on_value: move |v| inp.write().soil.efp = v }
                    }
                    label { class: "field",
                        span { "Geotechnical report reference" }
                        input { value: "{i.soil.report}", onchange: move |e| inp.write().soil.report = e.value() }
                    }
                }

                Pod { title: "Materials and cover",
                    div { class: "row2",
                        Num { label: "f′c", unit: "psi", value: i.wall.fc, on_value: move |v| inp.write().wall.fc = v }
                        Num { label: "f_y", unit: "psi", value: i.wall.fy, on_value: move |v| inp.write().wall.fy = v }
                    }
                    div { class: "row2",
                        Num { label: if cant { "Cover, exposed face" } else { "Cover, interior face" }, unit: "in", value: i.wall.cover_inside, on_value: move |v| inp.write().wall.cover_inside = v }
                        Num { label: "Cover, soil face", unit: "in", value: i.wall.cover_outside, on_value: move |v| inp.write().wall.cover_outside = v }
                    }
                    div { class: "row2",
                        Num { label: "Cover, footing bottom", unit: "in", value: i.footing.cover, on_value: move |v| inp.write().footing.cover = v }
                        if cant {
                            Num { label: "Cover, footing top", unit: "in", value: i.footing.top_cover, on_value: move |v| inp.write().footing.top_cover = v }
                        } else {
                            Num { label: "Concrete unit weight", unit: "pcf", value: i.wall.gamma_c, on_value: move |v| inp.write().wall.gamma_c = v }
                        }
                    }
                }

                Pod { title: "Loads", note: "A wall or building above is a top-of-wall line. The kind sets the load factor; roof live and snow are never added together.".to_string(),
                    for (idx, l) in i.loads.lines.iter().cloned().enumerate() {
                        LoadRow {
                            key: "{idx}",
                            line: l,
                            on_change: move |nl: LoadLine| { if let Some(x) = inp.write().loads.lines.get_mut(idx) { *x = nl; } },
                            on_delete: move |_| { let mut w = inp.write(); if idx < w.loads.lines.len() { w.loads.lines.remove(idx); } },
                        }
                    }
                    div { class: "addrow",
                        for lp in load_presets() {
                            Button { small: true, onclick: { let lp = lp.clone(); move |_| inp.write().loads.lines.push(lp.clone()) }, "+ {lp.title}" }
                        }
                    }
                    if cant {
                        p { class: "subhead", "Horizontal load at the top of the wall" }
                        p { class: "muted", "Out-of-plane reaction of the wall above, as a point load at the top of the stem, strength level as ASCE 7 gives it. Checked in both directions." }
                        div { class: "row2",
                            Num { label: "Wind W", unit: "plf", value: i.cant.wind_top, on_value: move |v: f64| inp.write().cant.wind_top = v.max(0.0) }
                            Num { label: "Seismic E", unit: "plf", value: i.cant.seismic_top, on_value: move |v: f64| inp.write().cant.seismic_top = v.max(0.0) }
                        }
                    }
                }

                Pod { title: "Save this run", note: "The server redesigns and recomputes the wall when you save, and keeps its own answer.".to_string(),
                    ProjectSelect { value: picked, active_only: true }
                    TextInput { label: "Title", value: title, placeholder: "Wall W1, gridline A" }
                    Commands {
                        Button { primary: true, busy: action.busy(), onclick: save, "Save run to project" }
                        Button { onclick: move |_| inp.set(Inputs::cantilever_example()), "Cantilever example" }
                        Button { onclick: move |_| inp.set(Inputs::basement_open_example()), "Basement wall open above" }
                        Button { onclick: move |_| inp.set(Inputs::default()), "Basement wall example" }
                    }
                }
            }
        }
        Page { title: "Designed wall",
            div { class: "rw",
                Banner { tone: if result.designed { Tone::Ok } else { Tone::Bad }, message: result.message.clone() }
                for w in result.sheet.warnings.iter() {
                    Banner { tone: Tone::Warn, message: w.clone() }
                }
                if !result.sheet.steps.is_empty() {
                    div { class: "printbar",
                        Button { small: true, onclick: { let r = result.clone(); move |_| print_report(&r) }, "Print report" }
                        Button { small: true, onclick: { let r = result.clone(); move |_| {
                            if let Err(e) = open_report(&r) { action.fail(e); }
                        } }, "Open in browser" }
                    }
                }
                div { class: "tabs",
                    button { class: if sheet() == Sheet::Calcs { "on" } else { "" }, onclick: move |_| sheet.set(Sheet::Calcs), "Calculations" }
                    button { class: if sheet() == Sheet::Detail { "on" } else { "" }, onclick: move |_| sheet.set(Sheet::Detail), "Detail" }
                    button { class: if sheet() == Sheet::Loads { "on" } else { "" }, onclick: move |_| sheet.set(Sheet::Loads), "Loads" }
                }
                match sheet() {
                    Sheet::Calcs => rsx! { CalcSheet { result: result.clone() } },
                    Sheet::Detail => rsx! { div { class: "svg", dangerous_inner_html: detail_svg(&result.wall, &result.sheet) } },
                    Sheet::Loads => rsx! { div { class: "svg", dangerous_inner_html: loads_svg(&result.wall, &result.sheet) } },
                }
            }
        }
    }
}

#[component]
fn LoadRow(
    line: LoadLine,
    on_change: EventHandler<LoadLine>,
    on_delete: EventHandler<()>,
) -> Element {
    let (l1, l2, l3, l4) = (line.clone(), line.clone(), line.clone(), line.clone());
    rsx! {
        div { class: "loadline",
            div { class: "head",
                input { value: "{line.title}", placeholder: "Title, e.g. Wall above", onchange: move |e| on_change.call(LoadLine { title: e.value(), ..l1.clone() }) }
                Button { small: true, danger: true, onclick: move |_| on_delete.call(()), "Remove" }
            }
            div { class: "body",
                select {
                    onchange: move |e| { if let Some(kind) = LoadKind::from_id(&e.value()) { on_change.call(LoadLine { kind, ..l2.clone() }); } },
                    for k in LoadKind::ALL { option { value: "{k.id()}", selected: k == line.kind, "{k.name()} ({k.symbol()})" } }
                }
                select {
                    onchange: move |e| { if let Some(place) = LoadPlace::from_id(&e.value()) { on_change.call(LoadLine { place, ..l3.clone() }); } },
                    for p in LoadPlace::ALL { option { value: "{p.id()}", selected: p == line.place, "{p.name()}" } }
                }
                div { class: "unit",
                    input {
                        inputmode: "decimal",
                        value: "{trim(line.value)}",
                        onchange: move |e| { if let Ok(v) = e.value().trim().parse::<f64>() && v.is_finite() { on_change.call(LoadLine { value: v, ..l4.clone() }); } },
                    }
                    em { "{line.place.unit()}" }
                }
            }
        }
    }
}

/// The cited calculation sheet: summary of checks, then every step by group.
#[component]
fn CalcSheet(result: RetainingWallResult) -> Element {
    let r = &result.sheet;
    let checks: Vec<&Step> = r.steps.iter().filter(|s| s.check.is_some()).collect();
    let failing = checks
        .iter()
        .filter(|s| !s.check.as_ref().unwrap().ok)
        .count();
    rsx! {
        if r.steps.is_empty() {
            Banner { tone: Tone::Bad, message: "Enter valid criteria to run the analysis.".to_string() }
        } else {
            p { class: "muted",
                if failing == 0 { "All {checks.len()} checks are satisfied." } else { "{failing} of {checks.len()} checks are not satisfied." }
            }
            table { class: "checks",
                thead { tr { th { "Step" } th { "Check" } th { "Result" } th { "D/C" } } }
                tbody {
                    for s in checks.iter() {
                        tr { key: "{s.n}", class: if s.check.as_ref().unwrap().ok { "" } else { "ng" },
                            td { "{s.n}" }
                            td { "{s.title}" }
                            td { dangerous_inner_html: text_html(&s.check.as_ref().unwrap().text) }
                            td { class: "num", {s.check.as_ref().unwrap().ratio.map(|x| format!("{x:.2}")).unwrap_or_else(|| "—".into())} }
                        }
                    }
                }
            }
            for g in r.groups().iter().copied() {
                if r.steps.iter().any(|s| s.group == g) {
                    h3 { class: "group", "{g.title_for(r.kind)}" }
                    for s in r.steps.iter().filter(|s| s.group == g) {
                        StepCard { key: "{s.n}", step: s.clone() }
                    }
                }
            }
            p { class: "muted", "† Bowles section confirmed against the 5th edition contents; the equation or table number should be checked against the printed copy." }
        }
    }
}

#[component]
fn StepCard(step: Step) -> Element {
    rsx! {
        div { class: "step",
            div { class: "head", span { class: "n", "{step.n}" } h4 { "{step.title}" } }
            ul { class: "refs",
                for c in step.refs.iter() {
                    li { class: if c.source == Source::Bowles { "bowles" } else { "aci" },
                        span { class: "src", "{c.source.short()}" }
                        span { class: "loc", "{c.loc}" if c.confirm { "†" } }
                        span { dangerous_inner_html: text_html(&c.title) }
                    }
                }
            }
            div { class: "math", dangerous_inner_html: step_html(&step) }
            if let Some(c) = step.check.as_ref() {
                div { class: if c.ok { "check ok" } else { "check ng" },
                    strong { if c.ok { "OK" } else { "NOT OK" } }
                    span { dangerous_inner_html: text_html(&c.text) }
                    if let Some(x) = c.ratio { em { "D/C = {x:.2}" } }
                }
            }
            if !step.note.is_empty() { p { class: "note", dangerous_inner_html: text_html(&step.note) } }
        }
    }
}

/// The printable report: a hidden frame holds it, and the frame prints, so
/// the print dialog sees only the report and not the app around it.
fn print_report(r: &RetainingWallResult) {
    let html = report_html(&r.wall, &r.sheet, &r.message);
    let Ok(doc) = serde_json::to_string(&html) else {
        return;
    };
    let js = format!(
        r#"(function(){{
  var old = document.getElementById('rw-print-frame'); if (old) old.remove();
  var f = document.createElement('iframe');
  f.id = 'rw-print-frame';
  f.setAttribute('aria-hidden', 'true');
  f.style.cssText = 'position:fixed;right:0;bottom:0;width:0;height:0;border:0;visibility:hidden';
  document.body.appendChild(f);
  var d = f.contentWindow.document; d.open(); d.write({doc}); d.close();
  setTimeout(function(){{ f.contentWindow.focus(); f.contentWindow.print(); }}, 250);
}})();"#
    );
    document::eval(&js);
}

/// Saves the report under Documents/SES Retaining walls and opens it in the
/// default browser, for printing to PDF or sending.
fn open_report(r: &RetainingWallResult) -> Result<(), String> {
    let html = report_html(&r.wall, &r.sheet, &r.message);
    let name = r.wall.meta.project.trim();
    let name = if name.is_empty() {
        "Retaining wall"
    } else {
        name
    };
    ses_ui::files::save_and_open(
        "SES Retaining walls",
        &format!("{name}.html"),
        html.as_bytes(),
    )
    .map(|_| ())
}
