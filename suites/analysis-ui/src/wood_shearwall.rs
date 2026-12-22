//! Wood shear wall calculator workbench.

use calc_wood_lateral::shearwall::{
    CommonNail, DesignMethod, EdgeSpacing, FiberboardSpacing, FiberboardThickness, FramingFace,
    GypsumEdgeSpacing, GypsumFastener, GypsumOrientation, GypsumThickness, ID, LumberLayout,
    Nominal, Opening, PanelGrade, PanelMaterial, PanelThickness, PlasterFastener, PlasterSpacing,
    SheathingFace, Species, WoodShearwall, WoodShearwallInput, WoodShearwallResult, evaluate_wood_shearwall,
};
use dioxus::prelude::*;
use ses_calc::Method;
use ses_calc::loads::{CaseAmount, TypedLoad};
use ses_ui::{
    Choice,
    Banner, Button, Commands, EngineerInput, Inputs, KeyValue, Page, Pod, Tone, Wide,
    bump_generation, use_page_generation, use_principal, use_sheet,
};
use suite_analysis::dto::*;

use super::history::HistoryRestore;
use super::load_entry::{LoadEntries, load_list};
use super::page_save::use_page_save;
use super::print::print_html;
use super::ratios::wood_shearwall_ratios;
use super::report::{SheetDoc, work_steps};
use super::result_views::{
    ResultsPage, AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, ResultTable, StepList, Verdict,
};

const CSS: &str = r#"
.wsw .field select { width: 100%; box-sizing: border-box; }
.wsw .listitem { border: 1px solid var(--line); border-radius: 6px; padding: 6px; margin-bottom: 6px; }
.wsw label.chk { display: flex; gap: 8px; align-items: center; margin: 4px 0; font-size: 12px; }
"#;

const REVIEW_NOTICE: &str = "Design aid only. Confirm tabulated values and citations against the printed SDPWS / NDS before relying on these results.";

#[component]
pub fn WoodShearwallWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Wood shear wall", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(WoodShearwallInput::simple_example);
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
    // The form is built by hand, so the page works the load list's
    // expressions out itself.
    let schema = use_hook(|| WoodShearwall.schema().unwrap_or_default());
    let on_worked = use_callback(move |(path, val): (String, serde_json::Value)| {
        let Ok(mut v) = serde_json::to_value(&*inp.peek()) else { return };
        WoodShearwall.edit(&mut v, &path, val);
        if let Ok(next) = serde_json::from_value::<WoodShearwallInput>(v) {
            inp.set(next);
        }
    });
    ses_calc_ui::use_exprs(&schema, serde_json::to_value(&i).unwrap_or_default(), on_worked);
    let live_result: Option<WoodShearwallResult> = preview().ok();
    let preview_error = preview().err();
    let ratio_chips = live_result
        .as_ref()
        .map(wood_shearwall_ratios)
        .unwrap_or_default();
    let gov = live_result.as_ref().map(calc_wood_lateral::shearwall::governing).unwrap_or_default();
    let work = live_result.as_ref().map(|r| work_steps(&r.steps)).unwrap_or_default();
    let engineer = use_principal().name;
    let doc = SheetDoc::new(&WoodShearwall, &(save.title)(), serde_json::to_value(&i).unwrap_or_default())
        .governing(gov, live_result.as_ref().map(|r| r.passes))
        .steps(work.clone())
        .warnings(live_result.as_ref().map(|r| r.assumptions.clone()).unwrap_or_default())
        .linked(save.locked())
        .engineer(&engineer);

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
                        EngineerInput {
                            label: "Design method",
                            choice: Some((match i.method {
                                    DesignMethod::Segmented => "segmented",
                                    DesignMethod::Perforated => "perforated",
                                    DesignMethod::ForceTransfer => "ftao",
                                }).to_string()),
                            choices: vec![
                                Choice::new("segmented", "Segmented")
                                    .about("Only full-height segments resist shear, each with its own hold-downs (SDPWS 4.3.5.1)."),
                                Choice::new("perforated", "Perforated")
                                    .about("The whole wall, openings and all, with the capacity reduced by Co for the openings; hold-downs at the wall ends only (SDPWS 4.3.5.3)."),
                                Choice::new("ftao", "Force transfer around openings")
                                    .about("Straps and blocking carry forces around each opening, so the piers and the sheathing above and below act together (SDPWS 4.3.5.2)."),
                            ],
                            summary: "Perforated and force-transfer require blocked wood structural panels. Gypsum, fiberboard, plaster, and lumber are segmented only.",
                            on_choice: move |e: String| {
                                    inp.write().method = match e.clone().as_str() {
                                        "perforated" => DesignMethod::Perforated,
                                        "ftao" => DesignMethod::ForceTransfer,
                                        _ => DesignMethod::Segmented,
                                    };
                                },
                        }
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
                    note: Some("Wind and seismic are strength level, in pounds. Dead is plf and resists overturning. Add a building surface, link a diaphragm line, or label the story and enter its load types.".into()),
                    LoadEntries {
                        loads: shown_story(&i),
                        list: load_list(&schema, "/loads"),
                        span_ft: i.length_ft,
                        show_width: true,
                        on_change: move |loads: Vec<TypedLoad>| { inp.write().loads = Some(loads); },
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
                        EngineerInput {
                            label: "Species",
                            choice: Some((match i.framing_species { Species::DougFirLarch | Species::HemFir | Species::SouthernPine => "dfl", Species::Spf => "spf" }).to_string()),
                            choices: vec![
                                Choice::new("dfl", "Douglas Fir-Larch"),
                                Choice::new("spf", "Spruce-Pine-Fir"),
                            ],
                            on_choice: move |e: String| {
                                    inp.write().framing_species = if e.clone() == "spf" { Species::Spf } else { Species::DougFirLarch };
                                },
                        }
                        EngineerInput {
                            label: "Nominal size",
                            choice: Some((match i.end_post_nominal {
                                    Nominal::N2x4 => "2x4", Nominal::N2x6 => "2x6", Nominal::N2x8 => "2x8",
                                    Nominal::N2x10 => "2x10", Nominal::N2x12 => "2x12", Nominal::N4x4 => "4x4",
                                }).to_string()),
                            choices: vec![
                                Choice::new("2x4", "2x4"),
                                Choice::new("2x6", "2x6"),
                                Choice::new("2x8", "2x8"),
                                Choice::new("2x10", "2x10"),
                                Choice::new("2x12", "2x12"),
                                Choice::new("4x4", "4x4"),
                            ],
                            on_choice: move |e: String| {
                                    inp.write().end_post_nominal = match e.clone().as_str() {
                                        "2x4" => Nominal::N2x4, "2x6" => Nominal::N2x6, "2x8" => Nominal::N2x8,
                                        "2x10" => Nominal::N2x10, "2x12" => Nominal::N2x12, _ => Nominal::N4x4,
                                    };
                                },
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
        ResultsPage {
            method: doc.method.clone(),
            steps: doc.steps.clone(),
            title: "Results",
            commands: rsx! {
                PrintCommand {
                    on_print: {
                        let live = live_result.clone();
                        let doc = doc.clone();
                        move |_| {
                            if let Some(result) = live.clone() {
                                print_html(&doc.report(|rep| report_body(rep, &result)));
                            }
                        }
                    },
                    audit: Some(doc.clone()),
                }
            },
            Pod { collapsible: true, stack: true, title: "Result",
                Wide {
                    if let Some(e) = preview_error.clone() {
                        Banner { tone: Tone::Bad, message: e }
                    }
                    if let Some(result) = live_result.clone() {
                        WoodShearwallResultView { result }
                    }
                }
            }
            if !work.is_empty() {
                Pod { collapsible: true, stack: true, title: "How it is checked",
                    Wide { StepList { steps: work.clone() } }
                }
            }
            if let Some(result) = live_result.clone() {
                Pod { collapsible: true, stack: true, title: "Assumptions",
                    ul { class: "muted assumptions",
                        for a in result.assumptions.iter() {
                            li { "{a}" }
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
            EngineerInput {
                label: "Material",
                choice: Some((kind).to_string()),
                choices: vec![
                    Choice::new("wsp", "Wood structural panel"),
                    Choice::new("gypsum", "Gypsum"),
                    Choice::new("fiberboard", "Structural fiberboard"),
                    Choice::new("plaster", "Portland cement plaster"),
                    Choice::new("lumber", "Lumber sheathing"),
                ],
                on_choice: {
                        let on_change = on_change;
                        move |e: String| {
                            let next = match e.clone().as_str() {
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
            }
        }
        match (*face).clone() {
            SheathingFace::WoodStructuralPanel {
                grade, material, thickness, nail, spacing, face: framing, blocked, inside_face_holdown,
            } => rsx! {
                Inputs {
                    EngineerInput {
                        label: "Panel grade",
                        choice: Some((match grade { PanelGrade::StructuralI => "si", PanelGrade::RatedSheathing => "rs" }).to_string()),
                        choices: vec![
                            Choice::new("si", "Structural I"),
                            Choice::new("rs", "Rated Sheathing"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { grade, .. } = &mut f {
                                        *grade = if e.clone() == "si" { PanelGrade::StructuralI } else { PanelGrade::RatedSheathing };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                    EngineerInput {
                        label: "Panel material",
                        choice: Some((match material { PanelMaterial::Osb => "osb", PanelMaterial::Plywood => "ply" }).to_string()),
                        choices: vec![
                            Choice::new("osb", "OSB"),
                            Choice::new("ply", "Plywood"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { material, .. } = &mut f {
                                        *material = if e.clone() == "osb" { PanelMaterial::Osb } else { PanelMaterial::Plywood };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                    EngineerInput {
                        label: "Thickness",
                        choice: Some((match thickness {
                                PanelThickness::T3_8 => "3_8", PanelThickness::T7_16 => "7_16",
                                PanelThickness::T15_32 => "15_32", PanelThickness::T19_32 => "19_32",
                            }).to_string()),
                        choices: vec![
                            Choice::new("3_8", "3/8"),
                            Choice::new("7_16", "7/16"),
                            Choice::new("15_32", "15/32"),
                            Choice::new("19_32", "19/32"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { thickness, .. } = &mut f {
                                        *thickness = match e.clone().as_str() {
                                            "3_8" => PanelThickness::T3_8,
                                            "7_16" => PanelThickness::T7_16,
                                            "19_32" => PanelThickness::T19_32,
                                            _ => PanelThickness::T15_32,
                                        };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                    EngineerInput {
                        label: "Nail",
                        choice: Some((match nail { CommonNail::N6d => "6d", CommonNail::N8d => "8d", CommonNail::N10d => "10d" }).to_string()),
                        choices: vec![
                            Choice::new("6d", "6d common"),
                            Choice::new("8d", "8d common"),
                            Choice::new("10d", "10d common"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { nail, .. } = &mut f {
                                        *nail = match e.clone().as_str() {
                                            "6d" => CommonNail::N6d, "8d" => CommonNail::N8d, _ => CommonNail::N10d,
                                        };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                    EngineerInput {
                        label: "Edge spacing",
                        choice: Some((match spacing {
                                EdgeSpacing::S6 => "6", EdgeSpacing::S4 => "4",
                                EdgeSpacing::S3 => "3", EdgeSpacing::S2 => "2",
                            }).to_string()),
                        choices: vec![
                            Choice::new("6", "6 in"),
                            Choice::new("4", "4 in"),
                            Choice::new("3", "3 in"),
                            Choice::new("2", "2 in"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { spacing, .. } = &mut f {
                                        *spacing = match e.clone().as_str() {
                                            "4" => EdgeSpacing::S4, "3" => EdgeSpacing::S3,
                                            "2" => EdgeSpacing::S2, _ => EdgeSpacing::S6,
                                        };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                    EngineerInput {
                        label: "Framing face",
                        choice: Some((match framing { FramingFace::TwoInch => "2", FramingFace::ThreeInch => "3" }).to_string()),
                        choices: vec![
                            Choice::new("2", "2 in nominal"),
                            Choice::new("3", "3 in nominal"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { face: framing, .. } = &mut f {
                                        *framing = if e.clone() == "3" { FramingFace::ThreeInch } else { FramingFace::TwoInch };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                    EngineerInput {
                        label: "Blocking",
                        choice: Some((if blocked { "blocked" } else { "unblocked" }).to_string()),
                        choices: vec![
                            Choice::new("blocked", "Blocked"),
                            Choice::new("unblocked", "Unblocked"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::WoodStructuralPanel { blocked, .. } = &mut f {
                                        *blocked = e.clone() == "blocked";
                                    }
                                    on_change.call(f);
                                }
                            },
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
                    EngineerInput {
                        label: "Thickness",
                        choice: Some((match thickness { GypsumThickness::Half => "half", GypsumThickness::FiveEighths => "58" }).to_string()),
                        choices: vec![
                            Choice::new("half", "1/2 in"),
                            Choice::new("58", "5/8 in"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Gypsum { thickness, .. } = &mut f {
                                        *thickness = if e.clone() == "58" { GypsumThickness::FiveEighths } else { GypsumThickness::Half };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                    EngineerInput {
                        label: "Fastener",
                        choice: Some((match fastener { GypsumFastener::Nail => "nail", GypsumFastener::Screw => "screw" }).to_string()),
                        choices: vec![
                            Choice::new("nail", "Nail"),
                            Choice::new("screw", "Screw"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Gypsum { fastener, .. } = &mut f {
                                        *fastener = if e.clone() == "screw" { GypsumFastener::Screw } else { GypsumFastener::Nail };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                    EngineerInput {
                        label: "Edge spacing",
                        choice: Some((match edge_spacing { GypsumEdgeSpacing::S7 => "7", GypsumEdgeSpacing::S4 => "4" }).to_string()),
                        choices: vec![
                            Choice::new("7", "7 in"),
                            Choice::new("4", "4 in"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Gypsum { edge_spacing, .. } = &mut f {
                                        *edge_spacing = if e.clone() == "4" { GypsumEdgeSpacing::S4 } else { GypsumEdgeSpacing::S7 };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                    EngineerInput {
                        label: "Blocking",
                        choice: Some((if blocked { "blocked" } else { "unblocked" }).to_string()),
                        choices: vec![
                            Choice::new("blocked", "Blocked"),
                            Choice::new("unblocked", "Unblocked"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Gypsum { blocked, .. } = &mut f {
                                        *blocked = e.clone() == "blocked";
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                    EngineerInput {
                        label: "Orientation",
                        choice: Some((match orientation { GypsumOrientation::Parallel => "par", GypsumOrientation::Perpendicular => "perp" }).to_string()),
                        choices: vec![
                            Choice::new("par", "Parallel to studs"),
                            Choice::new("perp", "Perpendicular to studs"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Gypsum { orientation, .. } = &mut f {
                                        *orientation = if e.clone() == "par" { GypsumOrientation::Parallel } else { GypsumOrientation::Perpendicular };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                }
            },
            SheathingFace::Fiberboard { thickness, spacing } => rsx! {
                Inputs {
                    EngineerInput {
                        label: "Thickness",
                        choice: Some((match thickness { FiberboardThickness::Half => "half", FiberboardThickness::TwentyFiveThirtySeconds => "2532" }).to_string()),
                        choices: vec![
                            Choice::new("half", "1/2 in"),
                            Choice::new("2532", "25/32 in"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Fiberboard { thickness, .. } = &mut f {
                                        *thickness = if e.clone() == "2532" {
                                            FiberboardThickness::TwentyFiveThirtySeconds
                                        } else {
                                            FiberboardThickness::Half
                                        };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                    EngineerInput {
                        label: "Nail spacing",
                        choice: Some((match spacing { FiberboardSpacing::S4 => "4", FiberboardSpacing::S3 => "3", FiberboardSpacing::S2 => "2" }).to_string()),
                        choices: vec![
                            Choice::new("4", "4 in"),
                            Choice::new("3", "3 in"),
                            Choice::new("2", "2 in"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Fiberboard { spacing, .. } = &mut f {
                                        *spacing = match e.clone().as_str() {
                                            "3" => FiberboardSpacing::S3, "2" => FiberboardSpacing::S2, _ => FiberboardSpacing::S4,
                                        };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                }
            },
            SheathingFace::Plaster { fastener, spacing } => rsx! {
                Inputs {
                    EngineerInput {
                        label: "Fastener",
                        choice: Some((match fastener { PlasterFastener::NailNo11 => "11", PlasterFastener::NailNo12 => "12" }).to_string()),
                        choices: vec![
                            Choice::new("11", "No.11 gage nail"),
                            Choice::new("12", "No.12 gage nail"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Plaster { fastener, .. } = &mut f {
                                        *fastener = if e.clone() == "12" { PlasterFastener::NailNo12 } else { PlasterFastener::NailNo11 };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                    EngineerInput {
                        label: "Spacing",
                        choice: Some((match spacing { PlasterSpacing::S6 => "6", PlasterSpacing::S4 => "4" }).to_string()),
                        choices: vec![
                            Choice::new("6", "6 in"),
                            Choice::new("4", "4 in"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Plaster { spacing, .. } = &mut f {
                                        *spacing = if e.clone() == "4" { PlasterSpacing::S4 } else { PlasterSpacing::S6 };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                }
            },
            SheathingFace::Lumber { layout } => rsx! {
                Inputs {
                    EngineerInput {
                        label: "Layout",
                        choice: Some((match layout {
                                LumberLayout::Horizontal => "h",
                                LumberLayout::SingleDiagonal => "sd",
                                LumberLayout::DoubleDiagonal => "dd",
                            }).to_string()),
                        choices: vec![
                            Choice::new("h", "Horizontal"),
                            Choice::new("sd", "Single diagonal"),
                            Choice::new("dd", "Double diagonal"),
                        ],
                        on_choice: {
                                let face = face.clone();
                                move |e: String| {
                                    let mut f = (*face).clone();
                                    if let SheathingFace::Lumber { layout, .. } = &mut f {
                                        *layout = match e.clone().as_str() {
                                            "sd" => LumberLayout::SingleDiagonal,
                                            "dd" => LumberLayout::DoubleDiagonal,
                                            _ => LumberLayout::Horizontal,
                                        };
                                    }
                                    on_change.call(f);
                                }
                            },
                    }
                }
            },
        }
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

fn pier_rows(r: &WoodShearwallResult) -> Vec<Vec<String>> {
    r.piers
        .iter()
        .map(|p| {
            vec![
                format!("{}", p.index + 1),
                format!("{:.2}", p.width_ft),
                format!("{:.1}", p.unit_shear_wind_plf),
                format!("{:.1}", p.unit_shear_seismic_plf),
                format!("{:.0}", p.tension_lb),
                format!("{:.0}", p.compression_lb),
                format!("{:.2}", p.aspect),
            ]
        })
        .collect()
}

const PIER_HEAD: [&str; 7] = ["#", "Width, ft", "v wind, plf", "v seis, plf", "Tension, lb", "Compression, lb", "h/b"];

fn strap_rows(r: &WoodShearwallResult) -> Vec<Vec<String>> {
    r.straps
        .iter()
        .map(|s| {
            vec![
                format!("{}", s.opening_index + 1),
                s.zone.label().to_string(),
                format!("{:.0}", s.vertical_lb),
                format!("{:.0}", s.horizontal_lb),
            ]
        })
        .collect()
}

const STRAP_HEAD: [&str; 4] = ["Opening", "Zone", "Vertical, lb", "Horizontal, lb"];

fn strings(head: &[&str]) -> Vec<String> {
    head.iter().map(|s| s.to_string()).collect()
}

/// The sheet's own part of the printed report.
fn report_body(rep: &mut ses_report::Report, r: &WoodShearwallResult) {
    rep.banner("warn", REVIEW_NOTICE);
    rep.h2("Summary");
    rep.kv(&summary_rows(r));
    if !r.piers.is_empty() {
        rep.h2("Piers");
        rep.table(&PIER_HEAD, &pier_rows(r), None);
    }
    if !r.straps.is_empty() {
        rep.h2("Force-transfer straps");
        rep.table(&STRAP_HEAD, &strap_rows(r), None);
    }
}

#[component]
pub fn WoodShearwallResultView(result: WoodShearwallResult) -> Element {
    rsx! {
        Verdict { passes: Some(result.passes), subject: format!("demand/capacity {:.2}", result.demand_capacity_ratio) }
        KeyValue { rows: summary_rows(&result) }
        if !result.piers.is_empty() {
            div { class: "rs-group", "Piers" }
            ResultTable { head: strings(&PIER_HEAD), rows: pier_rows(&result) }
        }
        if !result.straps.is_empty() {
            div { class: "rs-group", "Force-transfer straps" }
            ResultTable { head: strings(&STRAP_HEAD), rows: strap_rows(&result) }
        }
    }
}

fn shown_story(i: &WoodShearwallInput) -> Vec<TypedLoad> {
    if let Some(loads) = &i.loads {
        return loads.clone();
    }
    let mut t = TypedLoad::entered("Story");
    t.cases = vec![
        CaseAmount::new("wind", i.wind_lb, "lb"),
        CaseAmount::new("seismic", i.seismic_lb, "lb"),
        CaseAmount::new("dead", i.dead_plf, "plf"),
    ];
    vec![t]
}
