//! Retaining wall workbench: criteria on the left page; the designed wall, its
//! cited calculation sheet and drawings on the right.
//!
//! The entered values are design criteria. Every change redesigns the wall
//! (thickness unless fixed, bars, footing) with `suite_analysis::retaining_wall::solve`,
//! the same function the server runs when the run is saved.

use dioxus::prelude::*;
use ses_criteria::DesignCriteria;
use suite_analysis::retaining_wall::rebar::Bar;
use suite_analysis::retaining_wall::{
    BaseFixity, ID, Inputs, LateralMode, LoadKind, LoadLine, LoadPlace, MATH_CSS,
    RetainingWallResult, SeismicMethod, Source, Step, ValueSource, WallType, detail_svg,
    evaluate_retaining_wall, load_presets, loads_svg, presets, report_html, sdc_requires_seismic_earth,
    step_html, text_html,
};
use ses_ports::NodeRef;
use ses_ui::{
    Banner, Button, Commands, EngineerInput, EngineerOutput, Page, Pod, ProjectSelect, TextInput,
    Tone, use_action, use_api, use_get_when, use_project_scope,
};
use suite_analysis::client;
use suite_analysis::dto::*;

use super::run_path;

/// Styles for the calculation sheet and the drawings, scoped under `.rw`.
const CSS: &str = r#"
.rw .row2 { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.rw .field input, .rw .field select { width: 100%; box-sizing: border-box; }
.rw .loadline { border: 1px solid var(--line); border-radius: 6px; padding: 8px; margin-bottom: 8px; }
.rw .loadline .head { display: flex; gap: 6px; margin-bottom: 6px; }
.rw .loadline .head input { flex: 1; }
.rw .loadline .body { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin-bottom: 6px; }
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
.rw button.hist { display: block; width: 100%; text-align: left; border: 1px solid var(--line); background: var(--card); border-radius: 4px; padding: 4px 8px; margin-bottom: 4px; cursor: pointer; font-size: 12.5px; }
.rw button.hist:hover { border-color: var(--navy); }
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
    let mut criteria = use_signal(DesignCriteria::default);

    let seed_input: Option<Inputs> = seed
        .as_ref()
        .and_then(|r| serde_json::from_value(r.input.clone()).ok());
    let mut last_saved = use_signal(|| seed_input.clone());
    let mut save_gen = use_signal(|| 0u64);
    let mut save_status = use_signal(|| {
        if seed_input.is_some() {
            "Saved".into()
        } else {
            String::new()
        }
    });
    let history = use_signal(Vec::<(String, String)>::new);
    let mut autosave_ready = use_signal(|| false);

    let project_id = move || match scope {
        Some(id) => id(),
        None => picked(),
    };
    let loaded_criteria = use_get_when::<CriteriaDto>(move || {
        let id = project_id();
        (!id.is_empty()).then(|| client::project_criteria(id))
    });
    let mut criteria_seeded = use_signal(|| None::<String>);
    use_effect(move || {
        let id = project_id();
        if id.is_empty() || criteria_seeded() == Some(id.clone()) {
            return;
        }
        if let Some(Ok(Some(dto))) = &*loaded_criteria.read() {
            criteria.set(dto.criteria.clone());
            criteria_seeded.set(Some(id));
        }
    });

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
            last_saved.set(Some(i.clone()));
            inp.set(i);
        }
        title.set(run.title.clone());
        seeded_from.set(Some(id));
        save_status.set("Saved".into());
    });

    let i = inp.read().clone();
    let stored: Option<RetainingWallResult> = seed
        .as_ref()
        .and_then(|r| serde_json::from_value(r.result.clone()).ok());
    let show_stored = stored.is_some() && seed_input.as_ref() == Some(&i);
    let preview = use_memo(move || evaluate_retaining_wall(&inp.read(), &criteria.read()));
    let result = if show_stored {
        stored.clone().unwrap()
    } else {
        preview.read().clone()
    };
    let sdc = criteria
        .read()
        .site
        .seismic
        .as_ref()
        .map(|s| s.sdc.clone());
    let pgam = criteria
        .read()
        .site
        .seismic
        .as_ref()
        .map(|s| s.pgam);
    let kh_summary = {
        let hint = match pgam.filter(|p| *p > 0.0) {
            Some(p) => format!(
                " Prefill for this method: {:.3} g (⅔ × PGA_M = ⅔ × {:.3} g{}).",
                i.soil.seismic.kh_from_pgam(p),
                p,
                if i.soil.seismic.yielding() { ", halved because the wall can yield" } else { "" }
            ),
            None => String::new(),
        };
        format!("Horizontal seismic coefficient as a fraction of g: ⅔ PGA_M for the design earthquake (ASCE 7 §11.4.5), halved for a wall that can slide or tilt a little (Mononobe–Okabe, Seed–Whitman: AASHTO 11.6.5.2.2). Use the geotechnical engineer's value where given.{hint}")
    };

    let project_for_save = move || match scope {
        Some(id) => id(),
        None => picked(),
    };

    let persist = {
        let api = api.clone();
        move |navigate: bool| {
            let api = api.clone();
            let project = project_for_save();
            let Ok(project_id) = project.parse::<NodeRef>() else {
                return action.fail("Choose the project this run belongs to.");
            };
            let snapshot = inp.read().clone();
            let body = NewRun {
                calculator: ID.to_string(),
                title: title(),
                input: serde_json::to_value(&snapshot).unwrap_or_default(),
            };
            let mut last_saved = last_saved;
            let mut save_status = save_status;
            let mut history = history;
            save_status.set("Saving…".into());
            action.run(async move {
                let run = client::create_run(&api, project_id, &body).await?;
                last_saved.set(Some(snapshot));
                let label = if run.title.is_empty() {
                    run.calculator_name.clone()
                } else {
                    run.title.clone()
                };
                history.write().insert(0, (run.id.to_string(), label));
                if history.read().len() > 20 {
                    history.write().truncate(20);
                }
                save_status.set("Saved".into());
                if navigate {
                    nav.push(run_path(scope, &run.id.to_string()));
                }
                Ok(())
            });
        }
    };

    // Debounced auto-save: each change becomes a new Saved runs history entry.
    // Skip the first effect so opening the calculator does not invent a run.
    {
        let api = api.clone();
        use_effect(move || {
            let current = inp.read().clone();
            let _title = title();
            if !autosave_ready() {
                last_saved.set(Some(current));
                autosave_ready.set(true);
                return;
            }
            let project = project_for_save();
            if project.parse::<NodeRef>().is_err() {
                return;
            }
            if last_saved.read().as_ref() == Some(&current) {
                return;
            }
            let ticket = {
                let g = save_gen() + 1;
                save_gen.set(g);
                g
            };
            save_status.set("Unsaved changes…".into());
            let api = api.clone();
            let mut last_saved = last_saved;
            let mut save_status = save_status;
            let mut history = history;
            let save_gen = save_gen;
            let action = action;
            let nav = nav;
            let title_now = title();
            spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                if *save_gen.peek() != ticket {
                    return;
                }
                let Ok(project_id) = project.parse::<NodeRef>() else {
                    return;
                };
                if last_saved.peek().as_ref() == Some(&current) {
                    return;
                }
                let body = NewRun {
                    calculator: ID.to_string(),
                    title: title_now,
                    input: serde_json::to_value(&current).unwrap_or_default(),
                };
                save_status.set("Saving…".into());
                match client::create_run(&api, project_id, &body).await {
                    Ok(run) => {
                        if *save_gen.peek() != ticket {
                            return;
                        }
                        last_saved.set(Some(current));
                        let label = if run.title.is_empty() {
                            run.calculator_name.clone()
                        } else {
                            run.title.clone()
                        };
                        history.write().insert(0, (run.id.to_string(), label));
                        if history.read().len() > 20 {
                            history.write().truncate(20);
                        }
                        save_status.set("Saved".into());
                        nav.push(run_path(scope, &run.id.to_string()));
                        action.clear();
                    }
                    Err(e) => {
                        save_status.set("Save failed".into());
                        action.fail(e.to_string());
                    }
                }
            });
        });
    }

    let save_now = {
        let persist = persist;
        move |_| persist(true)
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
                    EngineerInput {
                        label: if cant { "Stem height" } else { "Wall height ℓc" },
                        unit: "ft",
                        value: Some(i.wall.height),
                        summary: if cant {
                            "Height of the stem from the top of footing to the top of the wall."
                        } else {
                            "Clear height between lateral supports (top of footing to diaphragm)."
                        },
                        restrictions: "Finite number in feet.",
                        on_value: move |v| if let Some(v) = v { inp.write().wall.height = v },
                    }
                    EngineerInput {
                        label: "Soil height Hₛ",
                        unit: "ft",
                        value: Some(i.wall.backfill),
                        summary: "Retained soil height above the top of footing.",
                        restrictions: "Finite number in feet.",
                        on_value: move |v| if let Some(v) = v { inp.write().wall.backfill = v },
                    }
                    EngineerInput {
                        label: "Wall thickness",
                        unit: "in",
                        value: i.design.thickness,
                        optional: true,
                        placeholder: "blank: designer picks",
                        summary: "Wall thickness to keep. Leave blank so the designer chooses.",
                        restrictions: "Blank, or a positive thickness in inches.",
                        on_value: move |v: Option<f64>| {
                            if v.is_none() || v.is_some_and(|x| x > 0.0) {
                                inp.write().design.thickness = v;
                            }
                        },
                    }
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
                    if cant {
                        EngineerInput {
                            label: "Backfill slope β",
                            unit: "deg",
                            value: Some(i.cant.slope),
                            summary: "Backfill slope above the top of the wall, degrees from horizontal.",
                            restrictions: "Zero or greater.",
                            on_value: move |v: Option<f64>| if let Some(v) = v { inp.write().cant.slope = v.max(0.0) },
                        }
                        EngineerInput {
                            label: "Soil over the toe",
                            unit: "ft",
                            value: Some(i.cant.toe_soil),
                            summary: "Depth of soil over the toe, above the top of footing. Counted on the footing; also gives passive resistance when passive is checked.",
                            restrictions: "Zero or greater.",
                            on_value: move |v: Option<f64>| if let Some(v) = v { inp.write().cant.toe_soil = v.max(0.0) },
                        }
                        p { class: "subhead", "Base of the stem" }
                        label { class: "inline-check",
                            input { r#type: "checkbox", checked: i.cant.slab, onchange: move |e| inp.write().cant.slab = e.checked() }
                            "Basement floor slab against the stem holds the base (pinned at the slab: no sliding)"
                        }
                        if i.cant.slab {
                            EngineerInput {
                                label: "Slab thickness (for the drawing)",
                                unit: "in",
                                value: Some(i.footing.slab),
                                summary: "Interior slab-on-grade thickness. Drawn; it provides the sliding restraint.",
                                restrictions: "Zero or greater.",
                                on_value: move |v: Option<f64>| if let Some(v) = v { inp.write().footing.slab = v.max(0.0) },
                            }
                        }
                        EngineerInput {
                            label: "FS overturning",
                            unit: "",
                            value: Some(i.cant.fs_overturning),
                            summary: "Required safety factor against overturning about the toe.",
                            restrictions: "Finite number; typically at least 1.5.",
                            on_value: move |v| if let Some(v) = v { inp.write().cant.fs_overturning = v },
                        }
                        EngineerInput {
                            label: if i.cant.slab { "FS sliding (before the slab)" } else { "FS sliding" },
                            unit: "",
                            value: Some(i.cant.fs_sliding),
                            summary: "Required safety factor against sliding. When passive is counted, at least 2.0 is used if this is less.",
                            restrictions: "Finite number; typically at least 1.5.",
                            on_value: move |v| if let Some(v) = v { inp.write().cant.fs_sliding = v },
                        }
                        EngineerInput {
                            label: "Base friction μ",
                            unit: "",
                            value: i.cant.friction,
                            optional: true,
                            placeholder: "blank: tan(⅔φ)",
                            summary: "Base friction coefficient μ = tan δ. Leave blank to use tan(⅔φ).",
                            restrictions: "Blank, or a finite friction coefficient.",
                            on_value: move |v| inp.write().cant.friction = v,
                        }
                        EngineerInput {
                            label: "Eccentricity of load on top (+ toward exposed face)",
                            unit: "in",
                            value: Some(i.cant.top_ecc),
                            summary: "Eccentricity of the loads on top of the wall from the stem centreline. Positive toward the exposed (front) face, which adds to the soil moment.",
                            restrictions: "Finite number in inches.",
                            on_value: move |v| if let Some(v) = v { inp.write().cant.top_ecc = v },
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
                        EngineerInput {
                            label: "Slab-on-grade",
                            unit: "in",
                            value: Some(i.footing.slab),
                            summary: "Interior slab-on-grade thickness. Drawn; it provides the sliding restraint.",
                            restrictions: "Finite number in inches.",
                            on_value: move |v| if let Some(v) = v { inp.write().footing.slab = v },
                        }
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
                    EngineerInput {
                        label: "Unit weight γ",
                        unit: "pcf",
                        value: Some(i.soil.gamma),
                        summary: "Soil unit weight used for earth pressure and bearing.",
                        restrictions: "Finite number in pounds per cubic foot.",
                        on_value: move |v| if let Some(v) = v {
                            inp.write().soil.edit(suite_analysis::retaining_wall::SoilValue::Gamma, v);
                        },
                    }
                    EngineerInput {
                        label: "Friction angle φ",
                        unit: "deg",
                        value: Some(i.soil.phi),
                        summary: "Effective friction angle of the retained soil.",
                        restrictions: "Between 0 and 50 degrees.",
                        on_value: move |v: Option<f64>| if let Some(v) = v {
                            inp.write().soil.edit(suite_analysis::retaining_wall::SoilValue::Phi, v.clamp(0.0, 50.0));
                        },
                    }
                    EngineerInput {
                        label: "Cohesion c",
                        unit: "psf",
                        value: Some(i.soil.cohesion),
                        summary: "Soil cohesion used where the lateral-pressure model needs it.",
                        restrictions: "Finite number in pounds per square foot.",
                        on_value: move |v| if let Some(v) = v {
                            inp.write().soil.edit(suite_analysis::retaining_wall::SoilValue::Cohesion, v);
                        },
                    }
                    EngineerInput {
                        label: "Allowable bearing qₐ",
                        unit: "psf",
                        value: Some(i.soil.q_allow),
                        summary: "Allowable soil bearing pressure under the footing.",
                        restrictions: "Finite number in pounds per square foot.",
                        on_value: move |v| if let Some(v) = v {
                            inp.write().soil.edit(suite_analysis::retaining_wall::SoilValue::QAllow, v);
                        },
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
                        EngineerInput {
                            label: "Equivalent fluid pressure",
                            unit: "pcf",
                            value: Some(i.soil.efp),
                            summary: "Equivalent fluid pressure from the geotechnical report, used when lateral pressure is set to EFP.",
                            restrictions: "Finite number in pounds per cubic foot.",
                            on_value: move |v| if let Some(v) = v { inp.write().soil.efp = v },
                        }
                    }
                    label { class: "field",
                        span { "Geotechnical report reference" }
                        input { value: "{i.soil.report}", onchange: move |e| inp.write().soil.report = e.value() }
                    }
                    p { class: "subhead", "Seismic earth pressure" }
                    {
                        let seismic_note = match (&sdc, pgam) {
                            (Some(cat), Some(p)) if sdc_requires_seismic_earth(cat) => {
                                format!("Project Seismic Design Category {cat} · PGA_M = {p:.3} g — IBC 1803.5.12 requires earthquake earth pressures.")
                            }
                            (Some(cat), Some(p)) => {
                                format!("Project Seismic Design Category {cat} · PGA_M = {p:.3} g.")
                            }
                            (Some(cat), None) => format!("Project Seismic Design Category {cat}."),
                            _ => "No project seismic snapshot loaded. Look up seismic on Design criteria to see SDC and PGA_M.".into(),
                        };
                        rsx! { p { class: "muted", "{seismic_note}" } }
                    }
                    label { class: "field",
                        span { "Seismic earth-pressure method" }
                        select {
                            onchange: move |e| {
                                let method = SeismicMethod::from_id(&e.value());
                                let mut w = inp.write();
                                let old = w.soil.seismic;
                                w.soil.seismic = method;
                                // Prefill k_h from PGA_M, and follow the method while
                                // the value is still the previous method's prefill.
                                if let Some(p) = pgam.filter(|p| *p > 0.0) {
                                    let was_prefill = (w.soil.kh - old.kh_from_pgam(p)).abs() < 1e-9;
                                    if method.computes() && (w.soil.kh <= 0.0 || was_prefill) {
                                        w.soil.kh = method.kh_from_pgam(p);
                                    }
                                }
                            },
                            option { value: "none", selected: i.soil.seismic == SeismicMethod::None, "{SeismicMethod::None.name()}" }
                            option { value: "mononobe_okabe", selected: i.soil.seismic == SeismicMethod::MononobeOkabe, "{SeismicMethod::MononobeOkabe.name()}" }
                            option { value: "seed_whitman", selected: i.soil.seismic == SeismicMethod::SeedWhitman, "{SeismicMethod::SeedWhitman.name()}" }
                            option { value: "wood", selected: i.soil.seismic == SeismicMethod::Wood, "{SeismicMethod::Wood.name()}" }
                            option { value: "report_pressure", selected: i.soil.seismic == SeismicMethod::ReportPressure, "{SeismicMethod::ReportPressure.name()}" }
                            option { value: "included", selected: i.soil.seismic == SeismicMethod::IncludedInReport, "{SeismicMethod::IncludedInReport.name()}" }
                        }
                    }
                    if i.soil.seismic == SeismicMethod::ReportPressure {
                        EngineerInput {
                            label: "Seismic pressure from the report",
                            unit: "psf/ft",
                            value: Some(i.soil.seismic_coef),
                            summary: "The report's seismic increment as a uniform pressure p = c·H (psf per ft of retained height), for example 10H or 16H. It is applied as a uniform block, resultant at H/2.",
                            restrictions: "Zero or greater.",
                            on_value: move |v: Option<f64>| if let Some(v) = v { inp.write().soil.seismic_coef = v.max(0.0) },
                        }
                    }
                    if i.soil.seismic.computes() {
                        EngineerInput {
                            label: "Horizontal seismic coefficient k_h",
                            unit: "g",
                            value: Some(i.soil.kh),
                            summary: kh_summary.clone(),
                            restrictions: "Greater than zero.",
                            on_value: move |v: Option<f64>| if let Some(v) = v { inp.write().soil.kh = v.max(0.0) },
                        }
                        label { class: "inline-check",
                            input { r#type: "checkbox", checked: i.soil.inertia, onchange: move |e| inp.write().soil.inertia = e.checked() }
                            if cant {
                                "Add the inertia of the wall and the soil over the heel (AASHTO 11.6.5.1: two cases)"
                            } else {
                                "Add the inertia of the wall itself (k_h × wall weight, uniform over the height)"
                            }
                        }
                    }
                }

                Pod { title: "Materials and cover",
                    EngineerInput {
                        label: "f′c",
                        unit: "psi",
                        value: Some(i.wall.fc),
                        summary: "Specified compressive strength of concrete.",
                        restrictions: "Finite number in psi.",
                        on_value: move |v| if let Some(v) = v { inp.write().wall.fc = v },
                    }
                    EngineerInput {
                        label: "f_y",
                        unit: "psi",
                        value: Some(i.wall.fy),
                        summary: "Specified yield strength of reinforcement.",
                        restrictions: "Finite number in psi.",
                        on_value: move |v| if let Some(v) = v { inp.write().wall.fy = v },
                    }
                    EngineerInput {
                        label: if cant { "Cover, exposed face" } else { "Cover, interior face" },
                        unit: "in",
                        value: Some(i.wall.cover_inside),
                        summary: "Clear cover to the interior-face (or exposed-face) vertical bars.",
                        restrictions: "Finite number in inches.",
                        on_value: move |v| if let Some(v) = v { inp.write().wall.cover_inside = v },
                    }
                    EngineerInput {
                        label: "Cover, soil face",
                        unit: "in",
                        value: Some(i.wall.cover_outside),
                        summary: "Clear cover to the soil-face vertical bars.",
                        restrictions: "Finite number in inches.",
                        on_value: move |v| if let Some(v) = v { inp.write().wall.cover_outside = v },
                    }
                    EngineerInput {
                        label: "Cover, footing bottom",
                        unit: "in",
                        value: Some(i.footing.cover),
                        summary: "Clear cover to the footing bottom bars.",
                        restrictions: "Finite number in inches.",
                        on_value: move |v| if let Some(v) = v { inp.write().footing.cover = v },
                    }
                    if cant {
                        EngineerInput {
                            label: "Cover, footing top",
                            unit: "in",
                            value: Some(i.footing.top_cover),
                            summary: "Clear cover to the footing top bars (heel of a cantilever wall).",
                            restrictions: "Finite number in inches.",
                            on_value: move |v| if let Some(v) = v { inp.write().footing.top_cover = v },
                        }
                    } else {
                        EngineerInput {
                            label: "Concrete unit weight",
                            unit: "pcf",
                            value: Some(i.wall.gamma_c),
                            summary: "Unit weight of concrete used for self-weight.",
                            restrictions: "Finite number in pounds per cubic foot.",
                            on_value: move |v| if let Some(v) = v { inp.write().wall.gamma_c = v },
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
                        EngineerInput {
                            label: "Wind W",
                            unit: "plf",
                            value: Some(i.cant.wind_top),
                            summary: "Out-of-plane wind from the wall or building above, strength level (ASCE 7 W), as a horizontal point load at the top of the stem.",
                            restrictions: "Zero or greater.",
                            on_value: move |v: Option<f64>| if let Some(v) = v { inp.write().cant.wind_top = v.max(0.0) },
                        }
                        EngineerInput {
                            label: "Seismic E",
                            unit: "plf",
                            value: Some(i.cant.seismic_top),
                            summary: "Out-of-plane seismic load from above, strength level (ASCE 7 E), plf.",
                            restrictions: "Zero or greater.",
                            on_value: move |v: Option<f64>| if let Some(v) = v { inp.write().cant.seismic_top = v.max(0.0) },
                        }
                    }
                }

                Pod { title: "Save and history", note: "Changes save automatically to the project after a short pause. Each save is a new entry under Saved runs.".to_string(),
                    ProjectSelect { value: picked, active_only: true }
                    TextInput { label: "Title", value: title, placeholder: "Wall W1, gridline A" }
                    if !save_status().is_empty() {
                        p { class: "muted", "{save_status}" }
                    }
                    Commands {
                        Button { primary: true, busy: action.busy(), onclick: save_now, "Save now" }
                        Button { onclick: move |_| inp.set(Inputs::cantilever_example()), "Cantilever example" }
                        Button { onclick: move |_| inp.set(Inputs::basement_open_example()), "Basement wall open above" }
                        Button { onclick: move |_| inp.set(Inputs::default()), "Basement wall example" }
                    }
                    if !history().is_empty() {
                        p { class: "subhead", "This session" }
                        for (id, label) in history() {
                            button {
                                class: "hist",
                                onclick: {
                                    let id = id.clone();
                                    move |_| {
                                        nav.push(run_path(scope, &id));
                                    }
                                },
                                "{label}"
                            }
                        }
                    }
                }
            }
        }
        Page { title: "Designed wall",
            div { class: "rw",
                Banner { tone: if result.designed { Tone::Ok } else { Tone::Bad }, message: result.message.clone() }
                for s in result.sheet.steps.iter().filter(|s| s.check.as_ref().is_some_and(|c| !c.ok)) {
                    Banner {
                        tone: Tone::Bad,
                        message: format!("{}: {}", s.title, s.check.as_ref().unwrap().text),
                    }
                }
                if !result.sheet.steps.is_empty() {
                    div { class: "printbar",
                        Button { small: true, onclick: { let r = result.clone(); move |_| print_report(&r) }, "Print report" }
                        Button { small: true, onclick: { let r = result.clone(); move |_| {
                            if let Err(e) = open_report(&r) { action.fail(e); }
                        } }, "Open in browser" }
                    }
                    ResultOutputs { result: result.clone() }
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
    let place_unit = line.place.unit();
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
            }
            EngineerInput {
                label: "Magnitude",
                unit: place_unit,
                value: Some(line.value),
                summary: "plf on the wall top, or psf on the backfill. The kind sets the load factor.",
                restrictions: "Finite number. Roof live and snow are never added together.",
                on_value: move |v| if let Some(v) = v { on_change.call(LoadLine { value: v, ..l4.clone() }); },
            }
        }
    }
}

/// Headline numbers from the designed wall, above the calculation tabs.
#[component]
fn ResultOutputs(result: RetainingWallResult) -> Element {
    let r = &result.sheet;
    rsx! {
        div { class: "eng-strip",
            EngineerOutput {
                label: "Lateral coefficient K",
                value: r.k,
                summary: "Lateral pressure coefficient used for the designed wall.",
            }
            EngineerOutput {
                label: "Base soil pressure",
                unit: "psf",
                value: r.p_soil,
                summary: "Soil pressure at the base of the wall.",
            }
            EngineerOutput {
                label: "Surcharge pressure",
                unit: "psf",
                value: r.p_sur,
                summary: "Horizontal pressure from surcharge on the retained soil.",
            }
            EngineerOutput {
                label: "Top reaction",
                unit: "lb/ft",
                value: r.r_top,
                summary: "Service reaction at the top support, per foot of wall.",
            }
            EngineerOutput {
                label: "Base reaction",
                unit: "lb/ft",
                value: r.r_bot,
                summary: "Service reaction at the base, per foot of wall.",
            }
            EngineerOutput {
                label: "Maximum moment",
                unit: "lb-ft/ft",
                value: r.m_max,
                summary: "Service maximum span moment, per foot of wall.",
            }
            EngineerOutput {
                label: "Bearing at heel",
                unit: "psf",
                value: r.q_heel,
                summary: "Service bearing pressure at the soil-side edge of the footing.",
            }
            EngineerOutput {
                label: "Bearing at toe",
                unit: "psf",
                value: r.q_toe,
                summary: "Service bearing pressure at the interior edge of the footing.",
            }
            if r.delta_pah > 0.0 {
                EngineerOutput {
                    label: "Seismic ΔP_AE",
                    unit: "lb/ft",
                    value: r.delta_pah,
                    summary: "Horizontal seismic earth-pressure increment, applied at 0.6H in seismic combinations.",
                }
            }
            if let Some(c) = r.cant.as_ref() {
                EngineerOutput {
                    label: "Earth thrust (horizontal)",
                    unit: "lb/ft",
                    value: c.pah,
                    summary: "Service earth thrust on the virtual back, horizontal component.",
                }
                EngineerOutput {
                    label: "FS overturning (governing)",
                    value: c.fs_ot_min,
                    summary: "Governing overturning safety factor over every service case.",
                }
                EngineerOutput {
                    label: "FS sliding (governing)",
                    value: c.fs_sl_min,
                    summary: "Governing sliding safety factor over every service case.",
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
