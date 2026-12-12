//! Wood shear wall calculator workbench.

use calc_wood_lateral::shearwall::{
    CommonNail, DesignMethod, EdgeSpacing, FiberboardSpacing, FiberboardThickness, FramingFace,
    GypsumEdgeSpacing, GypsumFastener, GypsumOrientation, GypsumThickness, ID, LumberLayout,
    Nominal, Opening, PanelGrade, PanelMaterial, PanelThickness, PlasterFastener, PlasterSpacing,
    SheathingFace, Species, Step, WoodShearwallInput, WoodShearwallResult, evaluate_wood_shearwall,
};
use dioxus::prelude::*;
use ses_ui::{
    Banner, Button, Commands, EngineerInput, Inputs, KeyValue, Page, Pod, Tone, Wide,
    bump_generation, use_page_generation, use_sheet,
};
use suite_analysis::dto::*;

use super::history::HistoryRestore;
use super::page_save::use_page_save;
use super::print::print_html;
use super::ratios::{RatioChip, wood_shearwall_ratios};
use super::result_views::{
    AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, ResultView, ResultViewTabs,
};

const CSS: &str = r#"
.wsw table.checks { width: 100%; border-collapse: collapse; font-size: 12.5px; margin-bottom: 14px; }
.wsw table.checks td, .wsw table.checks th { border-bottom: 1px solid var(--line-soft); padding: 4px 6px; text-align: left; vertical-align: top; }
.wsw table.checks tr.ng td { background: var(--bad-tint); }
.wsw table.checks td.num { text-align: right; font-variant-numeric: tabular-nums; }
.wsw .step { border: 1px solid var(--line); border-radius: 6px; padding: 8px 10px; margin-bottom: 8px; background: var(--card); }
.wsw .step .head { display: flex; gap: 8px; align-items: baseline; }
.wsw .step .n { color: var(--muted); font-variant-numeric: tabular-nums; min-width: 36px; }
.wsw .step h4 { margin: 0; font-size: 13.5px; }
.wsw .refs { list-style: none; margin: 4px 0 6px 38px; padding: 0; font-size: 11.5px; }
.wsw .refs li { display: flex; gap: 6px; flex-wrap: wrap; }
.wsw .refs .src { font-weight: 600; min-width: 70px; }
.wsw .refs .loc { min-width: 140px; }
.wsw .math { margin: 4px 0 0 38px; font-size: 12.5px; }
.wsw .math .subst { color: var(--muted); }
.wsw .check { margin: 6px 0 0 38px; padding: 3px 8px; font-size: 12px; border-radius: 4px; display: flex; gap: 8px; }
.wsw .check.ok { background: var(--ok-bg); color: var(--ok); }
.wsw .check.ng { background: var(--bad-bg); color: var(--bad); }
.wsw .check em { margin-left: auto; font-style: normal; }
.wsw .note { margin: 6px 0 0 38px; font-size: 11.5px; color: var(--muted); }
.wsw .field select { width: 100%; box-sizing: border-box; }
.wsw .listitem { border: 1px solid var(--line); border-radius: 6px; padding: 8px; margin-bottom: 8px; }
.wsw label.chk { display: flex; gap: 8px; align-items: center; margin: 6px 0; font-size: 13px; }
"#;

const REVIEW_NOTICE: &str = "Design aid only. Confirm tabulated values and citations against the printed SDPWS / NDS before relying on these results.";

#[component]
pub fn WoodShearwallWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Wood shear wall", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(WoodShearwallInput::simple_example);
    let view = use_signal(|| ResultView::DetailSummary);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_input: Option<WoodShearwallInput> = seed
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
        if let Some(input) = seed_input_for_load.clone() {
            inp.set(input);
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
            if let Ok(parsed) = serde_json::from_value::<WoodShearwallInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let preview = use_sheet(generation, move || {
        evaluate_wood_shearwall(&inp()).map_err(|e| e.to_string())
    });
    let i = inp();
    let live_result: Option<WoodShearwallResult> = preview().ok();
    let preview_error = preview().err();
    let ratio_chips = live_result
        .as_ref()
        .map(wood_shearwall_ratios)
        .unwrap_or_default();

    let on_commit = {
        let save = save.clone();
        move |_| save.commit()
    };

    rsx! {
        Page {
            leading: rsx! { AnalysisTitle { save: save.clone() } },
            center: rsx! { RatioChips { chips: ratio_chips.clone() } },
            commands: rsx! {
                AnalysisCommands {
                    save: save.clone(),
                    show_project_picker: save.needs_project(),
                    on_duplicate: {
                        let save = save.clone();
                        move |_| {
                            save.duplicate(serde_json::to_value(&inp()).unwrap_or_default());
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
            div { class: "wsw",
                style { {CSS} }
                Pod { collapsible: true, stack: true, title: "Method",
                    Inputs {
                        div { class: "field",
                            label { "Design method" }
                            select {
                                value: match i.method {
                                    DesignMethod::Segmented => "segmented",
                                    DesignMethod::Perforated => "perforated",
                                    DesignMethod::ForceTransfer => "ftao",
                                },
                                onchange: move |e| {
                                    inp.write().method = match e.value().as_str() {
                                        "perforated" => DesignMethod::Perforated,
                                        "ftao" => DesignMethod::ForceTransfer,
                                        _ => DesignMethod::Segmented,
                                    };
                                },
                                option { value: "segmented", "Segmented" }
                                option { value: "perforated", "Perforated" }
                                option { value: "ftao", "Force transfer around openings" }
                            }
                        }
                    }
                    p { class: "muted",
                        "Perforated and force-transfer require blocked wood structural panels. Gypsum, fiberboard, plaster, and lumber are segmented only."
                    }
                }

                Pod { collapsible: true, stack: true, title: "Geometry",
                    Inputs {
                        EngineerInput {
                            label: "Wall length L", unit: "ft", value: Some(i.length_ft),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().length_ft = x; },
                        }
                        EngineerInput {
                            label: "Wall height h", unit: "ft", value: Some(i.height_ft),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().height_ft = x; },
                        }
                    }
                }

                Pod { collapsible: true, stack: true, title: "Openings",
                    for (idx, o) in i.openings.clone().into_iter().enumerate() {
                        div { class: "listitem", key: "{idx}",
                            Inputs {
                                EngineerInput {
                                    label: "x from left", unit: "ft", value: Some(o.x_ft),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v { if let Some(o) = inp.write().openings.get_mut(idx) { o.x_ft = x; } }
                                    },
                                }
                                EngineerInput {
                                    label: "Width", unit: "ft", value: Some(o.width_ft),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v { if let Some(o) = inp.write().openings.get_mut(idx) { o.width_ft = x; } }
                                    },
                                }
                            }
                            Inputs {
                                EngineerInput {
                                    label: "Sill height", unit: "ft", value: Some(o.sill_ft),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v { if let Some(o) = inp.write().openings.get_mut(idx) { o.sill_ft = x; } }
                                    },
                                }
                                EngineerInput {
                                    label: "Opening height", unit: "ft", value: Some(o.height_ft),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v { if let Some(o) = inp.write().openings.get_mut(idx) { o.height_ft = x; } }
                                    },
                                }
                            }
                            Button {
                                small: true, danger: true,
                                onclick: move |_| { let _ = inp.write().openings.remove(idx); },
                                "Remove"
                            }
                        }
                    }
                    Commands {
                        Button {
                            small: true,
                            onclick: move |_| {
                                let h = inp().height_ft;
                                inp.write().openings.push(Opening {
                                    x_ft: 4.0,
                                    width_ft: 3.0,
                                    sill_ft: 0.0,
                                    height_ft: h,
                                });
                            },
                            "+ Opening"
                        }
                    }
                }

                Pod { collapsible: true, stack: true, title: "Loads (strength-level)",
                    Inputs {
                        EngineerInput {
                            label: "Wind W", unit: "lb", value: Some(i.wind_lb),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().wind_lb = x; },
                        }
                        EngineerInput {
                            label: "Seismic E", unit: "lb", value: Some(i.seismic_lb),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().seismic_lb = x; },
                        }
                    }
                    EngineerInput {
                        label: "Dead load on wall", unit: "plf", value: Some(i.dead_plf),
                        summary: "Resists overturning at 0.6D with ASD wind/seismic.",
                        on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().dead_plf = x; },
                    }
                }

                Pod { collapsible: true, stack: true, title: "Side A sheathing",
                    SheathingEditor {
                        face: i.side_a.clone(),
                        on_change: move |f| { inp.write().side_a = f; },
                    }
                }

                Pod { collapsible: true, stack: true, title: "Side B sheathing (optional)",
                    label { class: "chk",
                        input {
                            r#type: "checkbox",
                            checked: i.side_b.is_some(),
                            onchange: move |e| {
                                if e.checked() {
                                    let a = inp().side_a.clone();
                                    inp.write().side_b = Some(a);
                                } else {
                                    inp.write().side_b = None;
                                }
                            },
                        }
                        " Include side B"
                    }
                    if let Some(b) = i.side_b.clone() {
                        SheathingEditor {
                            face: b,
                            on_change: move |f| { inp.write().side_b = Some(f); },
                        }
                    }
                }

                Pod { collapsible: true, stack: true, title: "End post",
                    Inputs {
                        div { class: "field",
                            label { "Species" }
                            select {
                                value: match i.framing_species { Species::DougFirLarch | Species::HemFir => "dfl", Species::Spf => "spf" },
                                onchange: move |e| {
                                    inp.write().framing_species = if e.value() == "spf" { Species::Spf } else { Species::DougFirLarch };
                                },
                                option { value: "dfl", "Douglas Fir-Larch" }
                                option { value: "spf", "Spruce-Pine-Fir" }
                            }
                        }
                        div { class: "field",
                            label { "Nominal size" }
                            select {
                                value: match i.end_post_nominal {
                                    Nominal::N2x4 => "2x4", Nominal::N2x6 => "2x6", Nominal::N2x8 => "2x8",
                                    Nominal::N2x10 => "2x10", Nominal::N2x12 => "2x12", Nominal::N4x4 => "4x4",
                                },
                                onchange: move |e| {
                                    inp.write().end_post_nominal = match e.value().as_str() {
                                        "2x4" => Nominal::N2x4, "2x6" => Nominal::N2x6, "2x8" => Nominal::N2x8,
                                        "2x10" => Nominal::N2x10, "2x12" => Nominal::N2x12, _ => Nominal::N4x4,
                                    };
                                },
                                option { value: "2x4", "2x4" } option { value: "2x6", "2x6" } option { value: "2x8", "2x8" }
                                option { value: "2x10", "2x10" } option { value: "2x12", "2x12" } option { value: "4x4", "4x4" }
                            }
                        }
                    }
                    Inputs {
                        EngineerInput {
                            label: "Plies", value: Some(i.end_post_plies as f64),
                            on_value: move |v: Option<f64>| if let Some(x) = v {
                                inp.write().end_post_plies = x.round().clamp(1.0, 4.0) as u32;
                            },
                        }
                        EngineerInput {
                            label: "Hole area", unit: "in2", value: Some(i.end_post_hole_area_in2),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().end_post_hole_area_in2 = x; },
                        }
                    }
                    EngineerInput {
                        label: "Unbraced length", unit: "ft", optional: true, value: i.end_post_unbraced_ft,
                        summary: "Defaults to wall height when blank.",
                        on_value: move |v: Option<f64>| { inp.write().end_post_unbraced_ft = v; },
                    }
                }

                Pod { collapsible: true, stack: true, title: "Anchorage",
                    EngineerInput {
                        label: "Anchorage slip Δa", unit: "in", value: Some(i.delta_a_in),
                        summary: "Zero ignores hold-down slip in Eq. 4.3-1.",
                        on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().delta_a_in = x; },
                    }
                    Inputs {
                        EngineerInput {
                            label: "Bolt allowable", unit: "lb", optional: true, value: i.bolt_allowable_lb,
                            on_value: move |v: Option<f64>| { inp.write().bolt_allowable_lb = v; },
                        }
                        EngineerInput {
                            label: "Bolt spacing", unit: "in", optional: true, value: i.bolt_spacing_in,
                            on_value: move |v: Option<f64>| { inp.write().bolt_spacing_in = v; },
                        }
                    }
                }

                Pod { collapsible: true, stack: true, title: "Drift (optional)",
                    Inputs {
                        EngineerInput {
                            label: "Cd", optional: true, value: i.cd,
                            on_value: move |v: Option<f64>| { inp.write().cd = v; },
                        }
                        EngineerInput {
                            label: "Ie", optional: true, value: i.ie,
                            on_value: move |v: Option<f64>| { inp.write().ie = v; },
                        }
                    }
                    EngineerInput {
                        label: "Allowable drift", unit: "in", optional: true, value: i.allowable_drift_in,
                        on_value: move |v: Option<f64>| { inp.write().allowable_drift_in = v; },
                    }
                }

                Pod { collapsible: true, stack: true, title: "Examples",
                    Commands {
                        Button {
                            onclick: move |_| inp.set(WoodShearwallInput::simple_example()),
                            "Segmented example"
                        }
                        Button {
                            onclick: move |_| inp.set(WoodShearwallInput::perforated_example()),
                            "Perforated example"
                        }
                        Button {
                            onclick: move |_| inp.set(WoodShearwallInput::force_transfer_example()),
                            "Force-transfer example"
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
                        let live = live_result.clone();
                        let chips = ratio_chips.clone();
                        let title = (save.title)();
                        move |_| {
                            if let Some(result) = live.clone() {
                                print_html(&wood_shearwall_report_html(
                                    &title,
                                    view(),
                                    &result,
                                    &chips,
                                ));
                            }
                        }
                    },
                }
            },
            div { class: "wsw",
                Pod { collapsible: true, stack: true, title: "Result",
                    Wide {
                    if let Some(e) = preview_error.clone() {
                        Banner { tone: Tone::Bad, message: e }
                    }
                    if let Some(result) = live_result.clone() {
                        match view() {
                            ResultView::OnePage => rsx! {
                                WoodShearwallOnePage { result: result.clone(), chips: ratio_chips.clone() }
                            },
                            ResultView::DetailSummary | ResultView::DetailResults => rsx! {
                                WoodShearwallResultView { result: result.clone() }
                            },
                        }
                    }
                    }
                }
            }
        }
    }
}

#[component]
fn SheathingEditor(face: SheathingFace, on_change: EventHandler<SheathingFace>) -> Element {
    let kind = match &face {
        SheathingFace::WoodStructuralPanel { .. } => "wsp",
        SheathingFace::Gypsum { .. } => "gypsum",
        SheathingFace::Fiberboard { .. } => "fiberboard",
        SheathingFace::Plaster { .. } => "plaster",
        SheathingFace::Lumber { .. } => "lumber",
    };
    let face = std::rc::Rc::new(face);

    rsx! {
        Inputs {
            div { class: "field",
                label { "Material" }
                select {
                    value: kind,
                    onchange: {
                        let on_change = on_change;
                        move |e| {
                            let next = match e.value().as_str() {
                                "gypsum" => SheathingFace::Gypsum {
                                    thickness: GypsumThickness::Half,
                                    fastener: GypsumFastener::Nail,
                                    edge_spacing: GypsumEdgeSpacing::S7,
                                    blocked: true,
                                    orientation: GypsumOrientation::Perpendicular,
                                },
                                "fiberboard" => SheathingFace::Fiberboard {
                                    thickness: FiberboardThickness::Half,
                                    spacing: FiberboardSpacing::S4,
                                },
                                "plaster" => SheathingFace::Plaster {
                                    fastener: PlasterFastener::NailNo11,
                                    spacing: PlasterSpacing::S6,
                                },
                                "lumber" => SheathingFace::Lumber {
                                    layout: LumberLayout::Horizontal,
                                },
                                _ => SheathingFace::WoodStructuralPanel {
                                    grade: PanelGrade::RatedSheathing,
                                    material: PanelMaterial::Osb,
                                    thickness: PanelThickness::T7_16,
                                    nail: CommonNail::N8d,
                                    spacing: EdgeSpacing::S6,
                                    face: FramingFace::TwoInch,
                                    blocked: true,
                                    inside_face_holdown: false,
                                },
                            };
                            on_change.call(next);
                        }
                    },
                    option { value: "wsp", "Wood structural panel" }
                    option { value: "gypsum", "Gypsum" }
                    option { value: "fiberboard", "Structural fiberboard" }
                    option { value: "plaster", "Portland cement plaster" }
                    option { value: "lumber", "Lumber sheathing" }
                }
            }
        }
        match (*face).clone() {
            SheathingFace::WoodStructuralPanel {
                grade, material, thickness, nail, spacing, face: framing, blocked, inside_face_holdown,
            } => rsx! {
                Inputs {
                    div { class: "field",
                        label { "Panel grade" }
                        select {
                            value: match grade { PanelGrade::StructuralI => "si", PanelGrade::RatedSheathing => "rs" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { grade, .. } = &mut f {
                                        *grade = if e.value() == "si" { PanelGrade::StructuralI } else { PanelGrade::RatedSheathing };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "si", "Structural I" }
                            option { value: "rs", "Rated Sheathing" }
                        }
                    }
                    div { class: "field",
                        label { "Panel material" }
                        select {
                            value: match material { PanelMaterial::Osb => "osb", PanelMaterial::Plywood => "ply" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { material, .. } = &mut f {
                                        *material = if e.value() == "osb" { PanelMaterial::Osb } else { PanelMaterial::Plywood };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "osb", "OSB" }
                            option { value: "ply", "Plywood" }
                        }
                    }
                    div { class: "field",
                        label { "Thickness" }
                        select {
                            value: match thickness {
                                PanelThickness::T3_8 => "3_8", PanelThickness::T7_16 => "7_16",
                                PanelThickness::T15_32 => "15_32", PanelThickness::T19_32 => "19_32",
                            },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { thickness, .. } = &mut f {
                                        *thickness = match e.value().as_str() {
                                            "3_8" => PanelThickness::T3_8,
                                            "7_16" => PanelThickness::T7_16,
                                            "19_32" => PanelThickness::T19_32,
                                            _ => PanelThickness::T15_32,
                                        };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "3_8", "3/8" }
                            option { value: "7_16", "7/16" }
                            option { value: "15_32", "15/32" }
                            option { value: "19_32", "19/32" }
                        }
                    }
                    div { class: "field",
                        label { "Nail" }
                        select {
                            value: match nail { CommonNail::N6d => "6d", CommonNail::N8d => "8d", CommonNail::N10d => "10d" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { nail, .. } = &mut f {
                                        *nail = match e.value().as_str() {
                                            "6d" => CommonNail::N6d, "8d" => CommonNail::N8d, _ => CommonNail::N10d,
                                        };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "6d", "6d common" }
                            option { value: "8d", "8d common" }
                            option { value: "10d", "10d common" }
                        }
                    }
                    div { class: "field",
                        label { "Edge spacing" }
                        select {
                            value: match spacing {
                                EdgeSpacing::S6 => "6", EdgeSpacing::S4 => "4",
                                EdgeSpacing::S3 => "3", EdgeSpacing::S2 => "2",
                            },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { spacing, .. } = &mut f {
                                        *spacing = match e.value().as_str() {
                                            "4" => EdgeSpacing::S4, "3" => EdgeSpacing::S3,
                                            "2" => EdgeSpacing::S2, _ => EdgeSpacing::S6,
                                        };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "6", "6 in" } option { value: "4", "4 in" }
                            option { value: "3", "3 in" } option { value: "2", "2 in" }
                        }
                    }
                    div { class: "field",
                        label { "Framing face" }
                        select {
                            value: match framing { FramingFace::TwoInch => "2", FramingFace::ThreeInch => "3" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { face: framing, .. } = &mut f {
                                        *framing = if e.value() == "3" { FramingFace::ThreeInch } else { FramingFace::TwoInch };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "2", "2 in nominal" }
                            option { value: "3", "3 in nominal" }
                        }
                    }
                    div { class: "field",
                        label { "Blocking" }
                        select {
                            value: if blocked { "blocked" } else { "unblocked" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { blocked, .. } = &mut f {
                                        *blocked = e.value() == "blocked";
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "blocked", "Blocked" }
                            option { value: "unblocked", "Unblocked" }
                        }
                    }
                }
                label { class: "chk",
                    input {
                        r#type: "checkbox",
                        checked: inside_face_holdown,
                        onchange: {
                            let face = face.clone();
                            move |e| {
                                let mut f = (*face).clone();
                                if let SheathingFace::WoodStructuralPanel { inside_face_holdown, .. } = &mut f {
                                    *inside_face_holdown = e.checked();
                                }
                                on_change.call(f);
                            }
                        },
                    }
                    " Hold-down on inside face (Table 4.3A footnote 10, 10d × 0.92)"
                }
            },
            SheathingFace::Gypsum { thickness, fastener, edge_spacing, blocked, orientation } => rsx! {
                Inputs {
                    div { class: "field",
                        label { "Thickness" }
                        select {
                            value: match thickness { GypsumThickness::Half => "half", GypsumThickness::FiveEighths => "58" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Gypsum { thickness, .. } = &mut f {
                                        *thickness = if e.value() == "58" { GypsumThickness::FiveEighths } else { GypsumThickness::Half };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "half", "1/2 in" }
                            option { value: "58", "5/8 in" }
                        }
                    }
                    div { class: "field",
                        label { "Fastener" }
                        select {
                            value: match fastener { GypsumFastener::Nail => "nail", GypsumFastener::Screw => "screw" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Gypsum { fastener, .. } = &mut f {
                                        *fastener = if e.value() == "screw" { GypsumFastener::Screw } else { GypsumFastener::Nail };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "nail", "Nail" }
                            option { value: "screw", "Screw" }
                        }
                    }
                    div { class: "field",
                        label { "Edge spacing" }
                        select {
                            value: match edge_spacing { GypsumEdgeSpacing::S7 => "7", GypsumEdgeSpacing::S4 => "4" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Gypsum { edge_spacing, .. } = &mut f {
                                        *edge_spacing = if e.value() == "4" { GypsumEdgeSpacing::S4 } else { GypsumEdgeSpacing::S7 };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "7", "7 in" }
                            option { value: "4", "4 in" }
                        }
                    }
                    div { class: "field",
                        label { "Blocking" }
                        select {
                            value: if blocked { "blocked" } else { "unblocked" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Gypsum { blocked, .. } = &mut f {
                                        *blocked = e.value() == "blocked";
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "blocked", "Blocked" }
                            option { value: "unblocked", "Unblocked" }
                        }
                    }
                    div { class: "field",
                        label { "Orientation" }
                        select {
                            value: match orientation { GypsumOrientation::Parallel => "par", GypsumOrientation::Perpendicular => "perp" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Gypsum { orientation, .. } = &mut f {
                                        *orientation = if e.value() == "par" { GypsumOrientation::Parallel } else { GypsumOrientation::Perpendicular };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "par", "Parallel to studs" }
                            option { value: "perp", "Perpendicular to studs" }
                        }
                    }
                }
            },
            SheathingFace::Fiberboard { thickness, spacing } => rsx! {
                Inputs {
                    div { class: "field",
                        label { "Thickness" }
                        select {
                            value: match thickness { FiberboardThickness::Half => "half", FiberboardThickness::TwentyFiveThirtySeconds => "2532" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Fiberboard { thickness, .. } = &mut f {
                                        *thickness = if e.value() == "2532" {
                                            FiberboardThickness::TwentyFiveThirtySeconds
                                        } else {
                                            FiberboardThickness::Half
                                        };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "half", "1/2 in" }
                            option { value: "2532", "25/32 in" }
                        }
                    }
                    div { class: "field",
                        label { "Nail spacing" }
                        select {
                            value: match spacing { FiberboardSpacing::S4 => "4", FiberboardSpacing::S3 => "3", FiberboardSpacing::S2 => "2" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Fiberboard { spacing, .. } = &mut f {
                                        *spacing = match e.value().as_str() {
                                            "3" => FiberboardSpacing::S3, "2" => FiberboardSpacing::S2, _ => FiberboardSpacing::S4,
                                        };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "4", "4 in" } option { value: "3", "3 in" } option { value: "2", "2 in" }
                        }
                    }
                }
            },
            SheathingFace::Plaster { fastener, spacing } => rsx! {
                Inputs {
                    div { class: "field",
                        label { "Fastener" }
                        select {
                            value: match fastener { PlasterFastener::NailNo11 => "11", PlasterFastener::NailNo12 => "12" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Plaster { fastener, .. } = &mut f {
                                        *fastener = if e.value() == "12" { PlasterFastener::NailNo12 } else { PlasterFastener::NailNo11 };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "11", "No.11 gage nail" }
                            option { value: "12", "No.12 gage nail" }
                        }
                    }
                    div { class: "field",
                        label { "Spacing" }
                        select {
                            value: match spacing { PlasterSpacing::S6 => "6", PlasterSpacing::S4 => "4" },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Plaster { spacing, .. } = &mut f {
                                        *spacing = if e.value() == "4" { PlasterSpacing::S4 } else { PlasterSpacing::S6 };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "6", "6 in" }
                            option { value: "4", "4 in" }
                        }
                    }
                }
            },
            SheathingFace::Lumber { layout } => rsx! {
                Inputs {
                    div { class: "field",
                        label { "Layout" }
                        select {
                            value: match layout {
                                LumberLayout::Horizontal => "h",
                                LumberLayout::SingleDiagonal => "sd",
                                LumberLayout::DoubleDiagonal => "dd",
                            },
                            onchange: {
                                let face = face.clone();
                                move |e| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Lumber { layout, .. } = &mut f {
                                        *layout = match e.value().as_str() {
                                            "sd" => LumberLayout::SingleDiagonal,
                                            "dd" => LumberLayout::DoubleDiagonal,
                                            _ => LumberLayout::Horizontal,
                                        };
                                    }
                                    on_change.call(f);
                                }
                            },
                            option { value: "h", "Horizontal" }
                            option { value: "sd", "Single diagonal" }
                            option { value: "dd", "Double diagonal" }
                        }
                    }
                }
            },
        }
    }
}

#[component]
fn WoodShearwallOnePage(result: WoodShearwallResult, chips: Vec<RatioChip>) -> Element {
    rsx! {
        div { class: "verdict",
            span { class: if result.passes { "result-pass" } else { "result-fail" },
                if result.passes { "PASSES" } else { "FAILS" }
            }
        }
        RatioChips { chips }
        KeyValue { rows: summary_rows(&result) }
    }
}

fn summary_rows(result: &WoodShearwallResult) -> Vec<(String, String)> {
    let mut rows = vec![
        ("Method".into(), result.method.label().into()),
        (
            "Demand/capacity".into(),
            format!("{:.2}", result.demand_capacity_ratio),
        ),
        ("vn,adj".into(), format!("{:.0} plf", result.vn_plf)),
        (
            "Wind unit shear".into(),
            format!(
                "{:.1} / {:.1} plf",
                result.v_wind_plf, result.v_allow_wind_plf
            ),
        ),
        (
            "Seismic unit shear".into(),
            format!(
                "{:.1} / {:.1} plf",
                result.v_seismic_plf, result.v_allow_seismic_plf
            ),
        ),
        (
            "Holdown tension".into(),
            format!("{:.0} lb", result.governing_tension_lb),
        ),
        (
            "Chord compression".into(),
            format!("{:.0} lb", result.governing_compression_lb),
        ),
        (
            "δ wind / seismic".into(),
            format!(
                "{:.4} / {:.4} in",
                result.deflection_wind_in, result.deflection_seismic_in
            ),
        ),
    ];
    if let Some(c) = result.co {
        rows.insert(2, ("Co".into(), format!("{c:.3}")));
    }
    rows
}

fn wood_shearwall_report_html(
    title: &str,
    view: ResultView,
    result: &WoodShearwallResult,
    chips: &[RatioChip],
) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let mut h = String::new();
    h.push_str("<!doctype html><html><head><meta charset=\"utf-8\"><title>");
    h.push_str(&esc(title));
    h.push_str(" — wood shear wall</title><style>body{font:13px/1.45 Segoe UI,Arial,sans-serif;margin:0.6in}table{border-collapse:collapse;width:100%}td,th{border:1px solid #999;padding:4px 6px;text-align:left;vertical-align:top}.ok{color:#1d6b35;font-weight:700}.ng{color:#a11818;font-weight:700}.r{text-align:right}.step{margin-bottom:10px}.mono{font-family:Consolas,monospace}</style></head><body>");
    h.push_str(&format!(
        "<h1>{}</h1><p>Wood shear wall — {} (SDPWS 2021 / NDS 2024, ASD)</p>",
        esc(title),
        esc(result.method.label())
    ));
    h.push_str(if result.passes {
        "<p class=\"ok\">PASSES</p>"
    } else {
        "<p class=\"ng\">FAILS</p>"
    });
    match view {
        ResultView::OnePage => {
            h.push_str(
                "<h2>Governing ratios</h2><table><tr><th>Check</th><th>Utilization</th></tr>",
            );
            for c in chips {
                h.push_str(&format!(
                    "<tr><td>{}</td><td class=\"r\">{}</td></tr>",
                    esc(&c.label),
                    c.percent()
                ));
            }
            h.push_str("</table>");
        }
        ResultView::DetailSummary | ResultView::DetailResults => {
            h.push_str("<table>");
            for (k, v) in summary_rows(result) {
                h.push_str(&format!(
                    "<tr><td>{}</td><td class=\"r\">{}</td></tr>",
                    esc(&k),
                    esc(&v)
                ));
            }
            h.push_str("</table>");
            if !result.straps.is_empty() {
                h.push_str("<h2>Force-transfer straps</h2><table><tr><th>Opening</th><th>Zone</th><th>Vertical</th><th>Horizontal</th></tr>");
                for s in &result.straps {
                    h.push_str(&format!(
                        "<tr><td>{}</td><td>{}</td><td class=\"r\">{:.0} lb</td><td class=\"r\">{:.0} lb</td></tr>",
                        s.opening_index + 1,
                        esc(s.zone.label()),
                        s.vertical_lb,
                        s.horizontal_lb
                    ));
                }
                h.push_str("</table>");
            }
            if view == ResultView::DetailResults {
                h.push_str("<h2>Calculation sheet</h2>");
                for s in &result.steps {
                    h.push_str(&format!(
                        "<div class=\"step\"><strong>{}. {}</strong>",
                        s.n,
                        esc(&s.title)
                    ));
                    for c in &s.refs {
                        h.push_str(&format!(
                            "<div>{} {}{} — {}</div>",
                            esc(c.source.short()),
                            esc(&c.loc),
                            if c.confirm { "†" } else { "" },
                            esc(&c.title)
                        ));
                    }
                    h.push_str(&format!("<div class=\"mono\">{}</div>", esc(&s.formula)));
                    if !s.subst.is_empty() {
                        h.push_str(&format!("<div class=\"mono\">{}</div>", esc(&s.subst)));
                    }
                    h.push_str(&format!("<div class=\"mono\">{}</div>", esc(&s.result)));
                    if let Some(c) = &s.check {
                        h.push_str(&format!(
                            "<div class=\"{}\">{} — {}{}</div>",
                            if c.ok { "ok" } else { "ng" },
                            if c.ok { "OK" } else { "NOT OK" },
                            esc(&c.text),
                            c.ratio
                                .map(|x| format!(" (D/C = {x:.2})"))
                                .unwrap_or_default()
                        ));
                    }
                    if !s.note.is_empty() {
                        h.push_str(&format!("<div><em>{}</em></div>", esc(&s.note)));
                    }
                    h.push_str("</div>");
                }
            }
            h.push_str("<h2>Assumptions</h2><ul>");
            for a in &result.assumptions {
                h.push_str(&format!("<li>{}</li>", esc(a)));
            }
            h.push_str("</ul>");
        }
    }
    h.push_str("<p>† Confirm flagged citations against the printed SDPWS / NDS.</p>");
    h.push_str("</body></html>");
    h
}

#[component]
pub fn WoodShearwallResultView(result: WoodShearwallResult) -> Element {
    let verdict_class = if result.passes {
        "result-pass"
    } else {
        "result-fail"
    };
    let verdict = if result.passes { "PASSES" } else { "FAILS" };
    let checks: Vec<&Step> = result.steps.iter().filter(|s| s.check.is_some()).collect();
    let failing = checks
        .iter()
        .filter(|s| !s.check.as_ref().unwrap().ok)
        .count();

    rsx! {
        div { class: "verdict",
            span { class: "{verdict_class}", "{verdict}" }
            span { class: "muted", "  demand/capacity {result.demand_capacity_ratio:.2}" }
        }
        KeyValue { rows: summary_rows(&result) }

        if !result.piers.is_empty() {
            h3 { style: "margin-top:14px", "Piers" }
            table { class: "checks",
                thead { tr {
                    th { "#" } th { "Width" } th { "v wind" } th { "v seis" }
                    th { "Tension" } th { "Compression" } th { "h/b" }
                } }
                tbody {
                    for p in result.piers.iter() {
                        tr { key: "{p.index}",
                            td { "{p.index + 1}" }
                            td { class: "num", "{p.width_ft:.2} ft" }
                            td { class: "num", "{p.unit_shear_wind_plf:.1}" }
                            td { class: "num", "{p.unit_shear_seismic_plf:.1}" }
                            td { class: "num", "{p.tension_lb:.0} lb" }
                            td { class: "num", "{p.compression_lb:.0} lb" }
                            td { class: "num", "{p.aspect:.2}" }
                        }
                    }
                }
            }
        }

        if !result.straps.is_empty() {
            h3 { style: "margin-top:14px", "Force-transfer straps" }
            table { class: "checks",
                thead { tr { th { "Opening" } th { "Zone" } th { "Vertical" } th { "Horizontal" } } }
                tbody {
                    for s in result.straps.iter() {
                        tr { key: "{s.opening_index}-{s.zone.label()}",
                            td { "{s.opening_index + 1}" }
                            td { "{s.zone.label()}" }
                            td { class: "num", "{s.vertical_lb:.0} lb" }
                            td { class: "num", "{s.horizontal_lb:.0} lb" }
                        }
                    }
                }
            }
        }

        h3 { style: "margin-top:14px", "Checks" }
        if checks.is_empty() {
            p { class: "muted", "No pass/fail checks in this run." }
        } else {
            p { class: "muted",
                if failing == 0 { "All {checks.len()} checks are satisfied." }
                else { "{failing} of {checks.len()} checks are not satisfied." }
            }
            table { class: "checks",
                thead { tr { th { "Step" } th { "Check" } th { "Result" } th { "D/C" } } }
                tbody {
                    for s in checks.iter() {
                        tr {
                            key: "{s.n}",
                            class: if s.check.as_ref().unwrap().ok { "" } else { "ng" },
                            td { "{s.n}" }
                            td { "{s.title}" }
                            td { "{s.check.as_ref().unwrap().text}" }
                            td { class: "num",
                                {s.check.as_ref().unwrap().ratio.map(|x| format!("{x:.2}")).unwrap_or_else(|| "—".into())}
                            }
                        }
                    }
                }
            }
        }

        h3 { style: "margin-top:14px", "Calculation sheet" }
        for s in result.steps.iter() {
            StepCard { key: "{s.n}", step: s.clone() }
        }

        h3 { style: "margin-top:14px", "Assumptions" }
        ul { class: "muted assumptions",
            for a in result.assumptions.iter() {
                li { "{a}" }
            }
        }
        p { class: "muted", "† Confirm flagged citations against the printed SDPWS / NDS." }
    }
}

#[component]
fn StepCard(step: Step) -> Element {
    rsx! {
        div { class: "step",
            div { class: "head", span { class: "n", "{step.n}" } h4 { "{step.title}" } }
            ul { class: "refs",
                for c in step.refs.iter() {
                    li {
                        span { class: "src", "{c.source.short()}" }
                        span { class: "loc", "{c.loc}" if c.confirm { "†" } }
                        span { "{c.title}" }
                    }
                }
            }
            div { class: "math",
                div { "{step.formula}" }
                if !step.subst.is_empty() {
                    div { class: "subst", "{step.subst}" }
                }
                div { "{step.result}" }
            }
            if let Some(c) = step.check.as_ref() {
                div { class: if c.ok { "check ok" } else { "check ng" },
                    strong { if c.ok { "OK" } else { "NOT OK" } }
                    span { "{c.text}" }
                    if let Some(x) = c.ratio { em { "D/C = {x:.2}" } }
                }
            }
            if !step.note.is_empty() { p { class: "note", "{step.note}" } }
        }
    }
}
