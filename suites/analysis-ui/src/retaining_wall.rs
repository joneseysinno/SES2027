//! Retaining wall workbench: criteria on the left page; the designed wall, its
//! cited calculation sheet and drawings on the right.
//!
//! The entered values are design criteria. Every change redesigns the wall
//! (thickness unless fixed, bars, footing) with `calc_retaining_wall::solve`,
//! the same function the server runs when the run is saved.

use calc_retaining_wall::rebar::Bar;
use calc_retaining_wall::{
    BaseFixity, Curtain, ID, Inputs, LateralMode, LayerOverride, LoadKind, LoadLine, LoadPlace,
    MATH_CSS, RetainingWallResult, SeismicMethod, Step, ValueSource, WallType, detail_results_html,
    detail_summary_html, detail_svg, evaluate_retaining_wall, fbd_svg, fbd_table_html,
    load_presets, loads_svg, one_page_html, presets, schedule_html, sdc_requires_seismic_earth,
    section_detail_html, step_html, text_html,
};
use calc_retaining_wall::{RetainingWall, describe};
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc_ui::CalcForm;
use ses_criteria::DesignCriteria;
use ses_ui::{
    Banner, Button, Commands, EngineerInput, EngineerOutput, Inputs as InputColumn, Page, Pod,
    Tone, Wide, bump_generation, use_page_generation, use_project_scope, use_sheet,
};
use suite_analysis::dto::*;

use super::criteria_save::use_criteria_doc;
use super::history::HistoryRestore;
use super::page_save::use_page_save;
use super::print::print_html;
use super::ratios::retaining_wall_ratios;
use super::result_views::{
    AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, ResultView, ResultViewTabs,
};

/// Styles for the calculation sheet and the drawings, scoped under `.rw`.
const CSS: &str = r#"
.rw-view { display: flex; gap: 8px; align-items: center; font-size: 12px; color: var(--muted); margin-bottom: 8px; }
.rw-view .seg { display: inline-flex; border: 1px solid var(--line, #ccc); border-radius: 6px; overflow: hidden; }
.rw-view .seg button { border: 0; background: transparent; padding: 3px 10px; cursor: pointer; font: inherit; color: inherit; }
.rw-view .seg button.on { background: var(--accent, #2b6cb0); color: #fff; }
.rw .field input, .rw .field select { width: 100%; box-sizing: border-box; }
.rw .loadline { border: 1px solid var(--line); border-radius: 6px; padding: 8px; margin-bottom: 8px; }
.rw .loadline .head { display: flex; gap: 6px; margin-bottom: 6px; }
.rw .loadline .head input { flex: 1; }
.rw .loadline .body { display: flex; flex-direction: column; gap: 6px; width: min(28rem, 100%); margin-inline: auto; margin-bottom: 6px; }
.rw .addrow { display: flex; flex-wrap: wrap; gap: 6px; }
.rw .svg svg { width: 100%; height: auto; display: block; border: 1px solid var(--line); }
.rw .one-page { display: flex; flex-direction: column; gap: 12px; }
.rw .fbd-wrap table, .rw .sched-wrap table { width: 100%; border-collapse: collapse; font-size: 12px; }
.rw .fbd-wrap td, .rw .fbd-wrap th, .rw .sched-wrap td, .rw .sched-wrap th { border-bottom: 1px solid var(--line-soft); padding: 3px 6px; text-align: left; vertical-align: top; }
.rw .fbd-wrap .r, .rw .sched-wrap .r { text-align: right; font-variant-numeric: tabular-nums; }
.rw .fbd-wrap table.fbd-sums { width: auto; margin-top: 6px; }
.rw .sched-wrap tr.fixed td { background: var(--warn-bg, #fff6d6); }
.rw .fbd-wrap .note, .rw .sched-wrap .note { margin: 4px 0 0; }
.rw .ratio-row { display: flex; flex-wrap: wrap; gap: 8px; }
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
.rw .check { margin: 6px 0 0 38px; padding: 3px 8px; font-size: 12px; border-radius: 4px; display: flex; gap: 8px; }
.rw .check.ok { background: var(--ok-bg); color: var(--ok); }
.rw .check.ng { background: var(--bad-bg); color: var(--bad); }
.rw .check em { margin-left: auto; font-style: normal; }
.rw .note { margin: 6px 0 0 38px; font-size: 11.5px; color: var(--muted); }
"#;

/// Workbench for the retaining wall calculator. A saved run seeds the criteria;
/// until they change, the stored (server) result is shown.
#[component]
pub fn RetainingWallWorkbench(seed: Option<RunDto>) -> Element {
    let scope = use_project_scope();
    let save = use_page_save(ID, "Retaining wall", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(Inputs::cantilever_example);
    // Pilot: the input screen generated from the method's description.
    let mut generated = use_signal(|| true);
    let schema = use_hook(describe::schema);
    let view = use_signal(|| ResultView::DetailSummary);
    let mut seeded_from = use_signal(|| None::<String>);
    let mut criteria = use_signal(DesignCriteria::default);
    let generation = use_page_generation();

    let seed_input: Option<Inputs> = seed
        .as_ref()
        .and_then(|r| serde_json::from_value(r.input.clone()).ok());

    // The project's criteria come from the shared store, so an edit on a
    // criteria page reaches this sheet at once (no reload, no tick).
    let project = match scope {
        Some(id) => id(),
        None => (save.picked)(),
    };
    let criteria_doc = use_criteria_doc(Some(project));
    let mut criteria_seen = use_signal(|| None::<DesignCriteria>);
    use_effect(use_reactive!(|criteria_doc| {
        let Some(c) = criteria_doc.and_then(|d| d.get()) else {
            return;
        };
        if criteria_seen.peek().as_ref() == Some(&c) {
            return;
        }
        criteria.set(c.clone());
        criteria_seen.set(Some(c));
        bump_generation(generation);
    }));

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
            bump_generation(generation);
        }
        seeded_from.set(Some(id));
    });

    {
        let save = save.clone();
        use_effect(move || {
            let _ = (save.title)();
            let _ = (save.picked)();
            let snapshot = inp();
            save.track(serde_json::to_value(&snapshot).ok());
        });
    }
    save.use_follow(inp, generation, |i| serde_json::to_value(i).ok());

    if let Some(HistoryRestore(mut restore)) = try_use_context::<HistoryRestore>() {
        let save = save.clone();
        use_effect(move || {
            let Some(entry) = restore() else {
                return;
            };
            if let Ok(parsed) = serde_json::from_value::<Inputs>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let preview = use_sheet(generation, move || {
        let input = inp();
        let site = criteria();
        evaluate_retaining_wall(&input, &site)
    });
    let result = preview();
    let i = inp();
    let linked_now = save.locked();
    let locked_why = |p: &str| {
        linked_now
            .iter()
            .find(|(q, _)| q == p)
            .map(|(_, why)| why.clone())
    };
    let ratio_chips = retaining_wall_ratios(&result.sheet);
    let sdc = criteria.read().seismic.as_ref().map(|s| s.sdc.clone());
    let pgam = criteria.read().seismic.as_ref().map(|s| s.pgam);
    let kh_summary = {
        let hint = match pgam.filter(|p| *p > 0.0) {
            Some(p) => format!(
                " Prefill for this method: {:.3} g (⅔ × PGA_M = ⅔ × {:.3} g{}).",
                i.soil.seismic.kh_from_pgam(p),
                p,
                if i.soil.seismic.yielding() {
                    ", halved because the wall can yield"
                } else {
                    ""
                }
            ),
            None => String::new(),
        };
        format!(
            "Horizontal seismic coefficient as a fraction of g: ⅔ PGA_M for the design earthquake (ASCE 7 §11.4.5), halved for a wall that can slide or tilt a little (Mononobe–Okabe, Seed–Whitman: AASHTO 11.6.5.2.2). Use the geotechnical engineer's value where given.{hint}"
        )
    };

    let cant = i.kind == WallType::Cantilever;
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

    let on_commit = {
        let save = save.clone();
        move |_| save.commit()
    };

    rsx! {
        style { {CSS} {MATH_CSS} }
        Page {
            leading: rsx! { AnalysisTitle { save: save.clone() } },
            center: rsx! { RatioChips { chips: ratio_chips.clone() } },
            commands: rsx! {
                AnalysisCommands {
                    save: save.clone(),
                    show_project_picker: save.needs_project(),
                    on_duplicate: {
                        let inp = inp;
                        let save = save.clone();
                        move |_| {
                            let v = serde_json::to_value(&inp()).unwrap_or_default();
                            save.duplicate(v);
                        }
                    },
                }
            },
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {save.calc_status()}
                {action.error()}
            },
            on_commit,
            generation,
            div { class: "rw-view",
                span { "Inputs" }
                div { class: "seg",
                    button { r#type: "button", class: if generated() { "on" } else { "" }, onclick: move |_| generated.set(true), "Generated (pilot)" }
                    button { r#type: "button", class: if !generated() { "on" } else { "" }, onclick: move |_| generated.set(false), "Classic" }
                }
            }
            if generated() {
                div { class: "rw",
                    CalcForm {
                        schema: schema.clone(),
                        locked: save.locked(),
                        value: serde_json::to_value(&i).unwrap_or_default(),
                        governing: calc_retaining_wall::governing(&result.sheet),
                        sketch: Some(describe::sketch(&i)),
                        on_edit: move |(path, val): (String, serde_json::Value)| {
                            let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
                            RetainingWall.edit(&mut v, &path, val);
                            if let Ok(next) = serde_json::from_value::<Inputs>(v) {
                                inp.set(next);
                            }
                        },
                    }
                    Pod { collapsible: true, stack: true, title: "Examples",
                        Commands {
                            Button { onclick: move |_| inp.set(Inputs::cantilever_example()), "Cantilever example" }
                            Button { onclick: move |_| inp.set(Inputs::basement_open_example()), "Basement wall open above" }
                            Button { onclick: move |_| inp.set(Inputs::default()), "Basement wall example" }
                        }
                    }
                }
            } else {
            div { class: "rw",
                Pod { collapsible: true, stack: true, title: "Wall",
                    label { class: "field",
                        span { "Wall type" }
                        select {
                            onchange: move |e| {
                                let kind = if e.value() == "cantilever" { WallType::Cantilever } else { WallType::Propped };
                                if inp.peek().kind == kind { return; }
                                // Each type has its usual pressure and bearing basis.
                                inp.write().set_kind(kind);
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
                        label { class: "field",
                            span { "Stem curtains" }
                            select {
                                onchange: move |e| {
                                    let v = e.value();
                                    let mut w = inp.write();
                                    w.design.curtain_cheapest = v == "cheapest";
                                    w.design.curtain = match v.as_str() {
                                        "double" => Some(Curtain::Double),
                                        "center" => Some(Curtain::Center),
                                        _ => None,
                                    };
                                },
                                option { value: "soil", selected: !i.design.curtain_cheapest && i.design.curtain.unwrap_or(Curtain::SoilFace) == Curtain::SoilFace, "One, at the soil face (default)" }
                                option { value: "double", selected: !i.design.curtain_cheapest && i.design.curtain == Some(Curtain::Double), "Two curtains" }
                                option { value: "center", selected: !i.design.curtain_cheapest && i.design.curtain == Some(Curtain::Center), "One, centered" }
                                option { value: "cheapest", selected: i.design.curtain_cheapest, "Cheapest that passes (designer picks)" }
                            }
                        }
                        p { class: "muted", "Designed: {i.wall.curtain.name().to_lowercase()}. ACI 318-19 11.7.2.3 lets a cantilever retaining wall have one curtain at any thickness." }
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
                        InputColumn {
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

                Pod { collapsible: true, stack: true, title: "Soil",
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
                                    w.soil.sources = Some(calc_retaining_wall::SoilSources::all(src));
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
                            inp.write().soil.edit(calc_retaining_wall::SoilValue::Gamma, v);
                        },
                    }
                    EngineerInput {
                        label: "Friction angle φ",
                        unit: "deg",
                        value: Some(i.soil.phi),
                        summary: "Effective friction angle of the retained soil.",
                        restrictions: "Between 0 and 50 degrees.",
                        on_value: move |v: Option<f64>| if let Some(v) = v {
                            inp.write().soil.edit(calc_retaining_wall::SoilValue::Phi, v.clamp(0.0, 50.0));
                        },
                    }
                    EngineerInput {
                        label: "Cohesion c",
                        unit: "psf",
                        value: Some(i.soil.cohesion),
                        summary: "Soil cohesion used where the lateral-pressure model needs it.",
                        restrictions: "Finite number in pounds per square foot.",
                        on_value: move |v| if let Some(v) = v {
                            inp.write().soil.edit(calc_retaining_wall::SoilValue::Cohesion, v);
                        },
                    }
                    EngineerInput {
                        label: "Allowable bearing qₐ",
                        unit: "psf",
                        value: Some(i.soil.q_allow),
                        locked: locked_why("/soil/q_allow"),
                        summary: "Allowable soil bearing pressure under the footing.",
                        restrictions: "Finite number in pounds per square foot.",
                        on_value: move |v| if let Some(v) = v {
                            inp.write().soil.edit(calc_retaining_wall::SoilValue::QAllow, v);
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
                    EngineerInput {
                        label: "Geotechnical report reference",
                        text: i.soil.report.clone(),
                        live: false,
                        on_text: move |t: String| inp.write().soil.report = t,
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
                            option { value: "report_uniform", selected: i.soil.seismic == SeismicMethod::ReportUniform, "{SeismicMethod::ReportUniform.name()}" }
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
                    if i.soil.seismic == SeismicMethod::ReportUniform {
                        EngineerInput {
                            label: "Seismic pressure from the report",
                            unit: "psf",
                            value: Some(i.soil.seismic_psf),
                            summary: "The report's seismic increment as a constant pressure, for example 150 psf. It is added to the static pressure as a uniform block over the retained height, resultant at H/2.",
                            restrictions: "Zero or greater.",
                            on_value: move |v: Option<f64>| if let Some(v) = v { inp.write().soil.seismic_psf = v.max(0.0) },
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

                Pod { collapsible: true, stack: true, title: "Materials and cover",
                    EngineerInput {
                        label: "f′c",
                        unit: "psi",
                        value: Some(i.wall.fc),
                        locked: locked_why("/wall/fc"),
                        summary: "Specified compressive strength of concrete.",
                        restrictions: "Finite number in psi.",
                        on_value: move |v| if let Some(v) = v { inp.write().wall.fc = v },
                    }
                    EngineerInput {
                        label: "f_y",
                        unit: "psi",
                        value: Some(i.wall.fy),
                        locked: locked_why("/wall/fy"),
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

                Pod { collapsible: true, stack: true, title: "Reinforcement what-if",
                    note: "Leave a size on Designer and a spacing blank to let the designer choose. Anything you set is held, the rest is designed around it, and every check reruns against it.".to_string(),
                    LayerPick {
                        label: "Stem bars, soil face",
                        value: i.design.overrides.stem_soil,
                        on_change: move |o| inp.write().design.overrides.stem_soil = o,
                    }
                    LayerPick {
                        label: if cant { "Stem bars, exposed face" } else { "Wall bars, interior face" },
                        value: i.design.overrides.stem_front,
                        on_change: move |o| inp.write().design.overrides.stem_front = o,
                    }
                    LayerPick {
                        label: "Horizontal bars, each face",
                        value: i.design.overrides.horiz,
                        on_change: move |o| inp.write().design.overrides.horiz = o,
                    }
                    LayerPick {
                        label: "Footing bottom bars",
                        value: i.design.overrides.footing_bottom,
                        on_change: move |o| inp.write().design.overrides.footing_bottom = o,
                    }
                    if cant {
                        LayerPick {
                            label: "Footing top (heel) bars",
                            value: i.design.overrides.footing_top,
                            on_change: move |o| inp.write().design.overrides.footing_top = o,
                        }
                    }
                    InputColumn {
                        BarPick {
                            label: "Footing longitudinal",
                            value: i.design.overrides.long_bar,
                            on_change: move |b| inp.write().design.overrides.long_bar = b,
                        }
                        EngineerInput {
                            label: "number of bars",
                            value: i.design.overrides.long_count.map(|n| n as f64),
                            optional: true,
                            placeholder: "designer",
                            summary: "Number of continuous longitudinal footing bars. Blank: 0.0018 of the gross section, at least 3.",
                            on_value: move |v: Option<f64>| {
                                inp.write().design.overrides.long_count =
                                    v.filter(|x| x.is_finite() && *x >= 1.0).map(|x| x.round() as u32);
                            },
                        }
                    }
                    if !i.design.overrides.is_empty() {
                        Button {
                            small: true,
                            onclick: move |_| inp.write().design.overrides = Default::default(),
                            "Clear what-if (let the designer choose every bar)"
                        }
                    }
                }

                Pod { collapsible: true, stack: true, title: "Loads", note: "A wall or building above is a top-of-wall line. The kind sets the load factor; roof live and snow are never added together.".to_string(),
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

                Pod { collapsible: true, stack: true, title: "Examples",
                    Commands {
                        Button { onclick: move |_| inp.set(Inputs::cantilever_example()), "Cantilever example" }
                        Button { onclick: move |_| inp.set(Inputs::basement_open_example()), "Basement wall open above" }
                        Button { onclick: move |_| inp.set(Inputs::default()), "Basement wall example" }
                    }
                }
            }
            }
        }
        Page {
            title: "Results",
            center: rsx! { ResultViewTabs { view } },
            commands: rsx! {
                PrintCommand {
                    on_print: {
                        let result = result.clone();
                        let chips = ratio_chips.clone();
                        move |_| {
                            let ratios: Vec<(String, f64, bool)> = chips
                                .iter()
                                .map(|c| (c.label.to_string(), c.ratio, !c.bad()))
                                .collect();
                            let html = match view() {
                                ResultView::OnePage => one_page_html(
                                    &result.wall,
                                    &result.sheet,
                                    &result.message,
                                    &ratios,
                                ),
                                ResultView::DetailSummary => detail_summary_html(
                                    &result.wall,
                                    &result.sheet,
                                    &result.message,
                                ),
                                ResultView::DetailResults => detail_results_html(
                                    &result.wall,
                                    &result.sheet,
                                    &result.message,
                                ),
                            };
                            print_html(&html);
                        }
                    },
                }
                Commands {
                    Button {
                        small: true,
                        disabled: result.sheet.steps.is_empty(),
                        onclick: {
                            let result = result.clone();
                            move |_| print_html(&section_detail_html(&result.wall, &result.sheet))
                        },
                        "Print section detail"
                    }
                }
            },
            Pod { collapsible: true, stack: true, title: "Result",
                Wide {
            div { class: "rw",
                Banner { tone: if result.designed { Tone::Ok } else { Tone::Bad }, message: result.message.clone() }
                for s in result.sheet.steps.iter().filter(|s| s.check.as_ref().is_some_and(|c| !c.ok)) {
                    Banner {
                        tone: Tone::Bad,
                        message: format!("{}: {}", s.title, s.check.as_ref().unwrap().text),
                    }
                }
                match view() {
                    ResultView::OnePage => rsx! {
                        OnePageView { result: result.clone(), chips: ratio_chips.clone() }
                    },
                    ResultView::DetailSummary => rsx! {
                        if !result.sheet.steps.is_empty() {
                            LeadDrawings { result: result.clone() }
                            ResultOutputs { result: result.clone() }
                        }
                        CalcSheet { result: result.clone(), detail: false }
                    },
                    ResultView::DetailResults => rsx! {
                        if !result.sheet.steps.is_empty() {
                            ResultOutputs { result: result.clone() }
                        }
                        CalcSheet { result: result.clone(), detail: true }
                        if !result.sheet.steps.is_empty() {
                            h3 { class: "group", "Section detail and design diagrams" }
                            div { class: "svg", dangerous_inner_html: detail_svg(&result.wall, &result.sheet) }
                            h3 { class: "group", "Loads on the wall" }
                            div { class: "svg", dangerous_inner_html: loads_svg(&result.wall, &result.sheet) }
                        }
                    },
                }
            }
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
                EngineerInput { compact: true, text: line.title.clone(), placeholder: "Title, e.g. Wall above", live: false,
                    on_text: move |t: String| on_change.call(LoadLine { title: t, ..l1.clone() }) }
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
            if r.cant.is_none() && r.magnifier > 0.0 {
                EngineerOutput {
                    label: "Factored span moment with P–Δ",
                    unit: "lb-ft/ft",
                    value: r.mu_span,
                    summary: "M_u = M_ua × δ for the governing combination (ACI 318-19 11.8.3.1). The maximum moment above is first-order and service.",
                }
                EngineerOutput {
                    label: "P–Δ magnifier δ",
                    value: r.magnifier,
                    summary: "1 / [1 − 5 P_u ℓc² / (0.75 × 48 E_c I_cr)] for the governing combination. Grows with the axial load and the wall height.",
                }
            }
            if r.base_bar_top > 0.0 {
                EngineerOutput {
                    label: "Soil-face base bars stop at",
                    unit: "ft",
                    value: r.base_bar_top,
                    summary: "Height above the top of footing where the extra soil-face bars of the fixed base end (ACI 318-19 7.7.3).",
                }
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

#[component]
fn OnePageView(result: RetainingWallResult, chips: Vec<super::ratios::RatioChip>) -> Element {
    rsx! {
        div { class: "one-page",
            if result.sheet.steps.is_empty() {
                Banner { tone: Tone::Bad, message: "Enter valid criteria to run the analysis.".to_string() }
            } else {
                LeadDrawings { result: result.clone() }
                p { class: "muted", "{result.message}" }
                div { class: "ratio-row",
                    RatioChips { chips }
                }
                ResultOutputs { result: result.clone() }
                h3 { class: "group", "Free body diagram" }
                div { class: "svg", dangerous_inner_html: fbd_svg(&result.wall, &result.sheet) }
                div { class: "fbd-wrap", dangerous_inner_html: fbd_table_html(&result.wall, &result.sheet) }
                h3 { class: "group", "Reinforcement schedule" }
                div { class: "sched-wrap", dangerous_inner_html: schedule_html(&result.wall) }
            }
        }
    }
}

/// The loads on the wall and the section detail, shown first on the summaries.
#[component]
fn LeadDrawings(result: RetainingWallResult) -> Element {
    rsx! {
        h3 { class: "group", "Loads on the wall" }
        div { class: "svg", dangerous_inner_html: loads_svg(&result.wall, &result.sheet) }
        h3 { class: "group", "Section detail and design diagrams" }
        div { class: "svg", dangerous_inner_html: detail_svg(&result.wall, &result.sheet) }
    }
}

/// A bar size the engineer may fix, or Designer.
#[component]
fn BarPick(label: String, value: Option<Bar>, on_change: EventHandler<Option<Bar>>) -> Element {
    rsx! {
        label { class: "field",
            span { "{label}" }
            select {
                onchange: move |e| on_change.call(e.value().parse::<u32>().ok().and_then(Bar::from_number)),
                option { value: "", selected: value.is_none(), "Designer" }
                for b in Bar::ALL {
                    option { value: "{b.number()}", selected: Some(b) == value, "{b.label()}" }
                }
            }
        }
    }
}

/// One bar layer the engineer may fix in part: size, spacing, or both.
#[component]
fn LayerPick(
    label: String,
    value: LayerOverride,
    on_change: EventHandler<LayerOverride>,
) -> Element {
    rsx! {
        InputColumn {
            BarPick {
                label,
                value: value.bar,
                on_change: move |b| on_change.call(LayerOverride { bar: b, ..value }),
            }
            EngineerInput {
                label: "spacing",
                unit: "in",
                value: value.spacing,
                optional: true,
                placeholder: "designer",
                summary: "Centre-to-centre spacing to hold. Blank lets the designer choose.",
                restrictions: "Blank, or a positive spacing in inches.",
                on_value: move |v: Option<f64>| {
                    if v.is_none() || v.is_some_and(|x| x > 0.0) {
                        on_change.call(LayerOverride { spacing: v, ..value });
                    }
                },
            }
        }
    }
}

/// The cited calculation sheet: summary of checks, then every step by group.
#[component]
fn CalcSheet(result: RetainingWallResult, detail: bool) -> Element {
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
                        StepCard { key: "{s.n}", step: s.clone(), detail }
                    }
                }
            }
            p { class: "muted", "† Bowles section confirmed against the 5th edition contents; the equation or table number should be checked against the printed copy." }
        }
    }
}

#[component]
fn StepCard(step: Step, detail: bool) -> Element {
    let code: Vec<_> = step
        .refs
        .iter()
        .filter(|c| !c.source.literature())
        .cloned()
        .collect();
    let lit: Vec<_> = step
        .refs
        .iter()
        .filter(|c| c.source.literature())
        .cloned()
        .collect();
    rsx! {
        div { class: "step",
            div { class: "head", span { class: "n", "{step.n}" } h4 { "{step.title}" } }
            if detail {
                if !code.is_empty() {
                    p { class: "subhead", "Code" }
                    ul { class: "refs",
                        for c in code.iter() {
                            li { class: "aci",
                                span { class: "src", "{c.source.short()}" }
                                span { class: "loc", "{c.loc}" if c.confirm { "†" } }
                                span { dangerous_inner_html: text_html(&c.title) }
                            }
                        }
                    }
                }
                if !lit.is_empty() {
                    p { class: "subhead", "Literature" }
                    ul { class: "refs",
                        for c in lit.iter() {
                            li { class: "bowles",
                                span { class: "src", "{c.source.short()}" }
                                span { class: "loc", "{c.loc}" if c.confirm { "†" } }
                                span { dangerous_inner_html: text_html(&c.title) }
                            }
                        }
                    }
                }
            } else {
                ul { class: "refs",
                    for c in step.refs.iter() {
                        li { class: if c.source.literature() { "bowles" } else { "aci" },
                            span { class: "src", "{c.source.short()}" }
                            span { class: "loc", "{c.loc}" if c.confirm { "†" } }
                            span { dangerous_inner_html: text_html(&c.title) }
                        }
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
