//! Wood diaphragm calculator workbench.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    Banner, Button, Commands, EmptyState, EngineerInput, Fields, KeyValue, Page, Pod, ProjectSelect,
    TextInput, Tone, use_action, use_api, use_project_scope,
};
use suite_analysis::client;
use suite_analysis::dto::*;
use suite_analysis::wood_diaphragm::{
    CommonNail, FramingFace, ID, LoadEntryMode, NailSpacing, NailingZoneMode, Nominal, Opening,
    PanelCase, PanelGrade, PanelMaterial, PanelThickness, Species, Step, WallSegment,
    WoodDiaphragmInput, WoodDiaphragmResult, evaluate_wood_diaphragm,
};

use super::run_path;

const CSS: &str = r#"
.wd table.checks { width: 100%; border-collapse: collapse; font-size: 12.5px; margin-bottom: 14px; }
.wd table.checks td, .wd table.checks th { border-bottom: 1px solid var(--line-soft); padding: 4px 6px; text-align: left; vertical-align: top; }
.wd table.checks tr.ng td { background: var(--bad-tint); }
.wd table.checks td.num { text-align: right; font-variant-numeric: tabular-nums; }
.wd .step { border: 1px solid var(--line); border-radius: 6px; padding: 8px 10px; margin-bottom: 8px; background: var(--card); }
.wd .step .head { display: flex; gap: 8px; align-items: baseline; }
.wd .step .n { color: var(--muted); font-variant-numeric: tabular-nums; min-width: 36px; }
.wd .step h4 { margin: 0; font-size: 13.5px; }
.wd .refs { list-style: none; margin: 4px 0 6px 38px; padding: 0; font-size: 11.5px; }
.wd .refs li { display: flex; gap: 6px; flex-wrap: wrap; }
.wd .refs .src { font-weight: 600; min-width: 70px; }
.wd .refs .loc { min-width: 140px; }
.wd .math { margin: 4px 0 0 38px; font-size: 12.5px; }
.wd .math .subst { color: var(--muted); }
.wd .check { margin: 6px 0 0 38px; padding: 3px 8px; font-size: 12px; border-radius: 4px; display: flex; gap: 8px; }
.wd .check.ok { background: var(--ok-bg); color: var(--ok); }
.wd .check.ng { background: var(--bad-bg); color: var(--bad); }
.wd .check em { margin-left: auto; font-style: normal; }
.wd .note { margin: 6px 0 0 38px; font-size: 11.5px; color: var(--muted); }
.wd .field select { width: 100%; box-sizing: border-box; }
.wd .row2 { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.wd .listitem { border: 1px solid var(--line); border-radius: 6px; padding: 8px; margin-bottom: 8px; }
.wd label.chk { display: flex; gap: 8px; align-items: center; margin: 6px 0; font-size: 13px; }
"#;

#[component]
pub fn WoodDiaphragmWorkbench(seed: Option<RunDto>) -> Element {
    let api = use_api();
    let nav = navigator();
    let action = use_action();
    let scope = use_project_scope();

    let picked = use_signal(String::new);
    let mut title = use_signal(String::new);
    let mut inp = use_signal(WoodDiaphragmInput::simple_example);
    let mut edited = use_signal(|| false);
    let mut seeded_from = use_signal(|| None::<String>);

    let seed_for_load = seed.clone();
    use_effect(move || {
        let Some(run) = seed_for_load.clone() else {
            if seeded_from().is_some() {
                seeded_from.set(None);
                edited.set(false);
            }
            return;
        };
        let id = run.id.to_string();
        if seeded_from() == Some(id.clone()) {
            return;
        }
        if let Ok(input) = serde_json::from_value::<WoodDiaphragmInput>(run.input.clone()) {
            title.set(run.title.clone());
            inp.set(input);
        }
        edited.set(false);
        seeded_from.set(Some(id));
    });

    let seed_for_edit = seed.clone();
    use_effect(move || {
        let _ = inp();
        let _ = title();
        let Some(run) = seed_for_edit.clone() else {
            return;
        };
        if seeded_from().as_deref() != Some(&run.id.to_string()) {
            return;
        }
        if edited() {
            return;
        }
        let Ok(original) = serde_json::from_value::<WoodDiaphragmInput>(run.input.clone()) else {
            return;
        };
        if inp() != original || title() != run.title {
            edited.set(true);
        }
    });

    let preview = evaluate_wood_diaphragm(&inp()).map_err(|e| e.to_string());
    let preview_ok = preview.is_ok();
    let stored_result = seed
        .as_ref()
        .and_then(|r| serde_json::from_value::<WoodDiaphragmResult>(r.result.clone()).ok());
    let show_stored = seed.is_some() && !edited();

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
            let input = inp();
            if evaluate_wood_diaphragm(&input).is_err() {
                return action.fail("Fix the inputs before saving.");
            }
            let body = NewRun {
                calculator: ID.to_string(),
                title: title(),
                input: serde_json::to_value(&input).unwrap_or_default(),
            };
            action.run(async move {
                let run = client::create_run(&api, project_id, &body).await?;
                nav.push(run_path(scope, &run.id.to_string()));
                Ok(())
            });
        }
    };

    let subtitle = seed.as_ref().map(|r| {
        format!("{} v{} · saved run", r.calculator_name, r.version)
    });
    let i = inp();

    rsx! {
        Page {
            title: "Wood diaphragm",
            subtitle: subtitle.unwrap_or_else(|| {
                "SDPWS 2021 / NDS 2024 · ASD wind and seismic".into()
            }),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            div { class: "wd",
                style { {CSS} }
                Pod { title: "Geometry",
                    div { class: "row2",
                        EngineerInput {
                            label: "Depth W", unit: "ft", value: Some(i.depth_ft),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().depth_ft = x; },
                        }
                        EngineerInput {
                            label: "Backspan L", unit: "ft", value: Some(i.span_ft),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().span_ft = x; },
                        }
                    }
                    div { class: "row2",
                        EngineerInput {
                            label: "Left cantilever", unit: "ft", value: Some(i.cantilever_left_ft),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().cantilever_left_ft = x; },
                        }
                        EngineerInput {
                            label: "Right cantilever", unit: "ft", value: Some(i.cantilever_right_ft),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().cantilever_right_ft = x; },
                        }
                    }
                }

                Pod { title: "Loads (strength-level)",
                    Fields {
                        div { class: "field",
                            label { "Entry mode" }
                            select {
                                value: match i.load_mode { LoadEntryMode::Plf => "plf", LoadEntryMode::Psf => "psf" },
                                onchange: move |e| {
                                    inp.write().load_mode = if e.value() == "psf" { LoadEntryMode::Psf } else { LoadEntryMode::Plf };
                                },
                                option { value: "plf", "plf along span" }
                                option { value: "psf", "psf over plan (x depth)" }
                            }
                        }
                    }
                    div { class: "row2",
                        EngineerInput {
                            label: "Wind W", unit: "plf", value: Some(i.wind),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().wind = x; },
                        }
                        EngineerInput {
                            label: "Seismic E", unit: "plf", value: Some(i.seismic),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().seismic = x; },
                        }
                    }
                    div { class: "row2",
                        EngineerInput {
                            label: "Left tip wind", unit: "lb", value: Some(i.tip_left_wind_lb),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().tip_left_wind_lb = x; },
                        }
                        EngineerInput {
                            label: "Right tip wind", unit: "lb", value: Some(i.tip_right_wind_lb),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().tip_right_wind_lb = x; },
                        }
                    }
                    div { class: "row2",
                        EngineerInput {
                            label: "Left tip seismic", unit: "lb", value: Some(i.tip_left_seismic_lb),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().tip_left_seismic_lb = x; },
                        }
                        EngineerInput {
                            label: "Right tip seismic", unit: "lb", value: Some(i.tip_right_seismic_lb),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().tip_right_seismic_lb = x; },
                        }
                    }
                }

                Pod { title: "Sheathing and nailing",
                    Fields {
                        div { class: "field",
                            label { "Panel grade" }
                            select {
                                value: match i.panel_grade { PanelGrade::StructuralI => "si", PanelGrade::RatedSheathing => "rs" },
                                onchange: move |e| {
                                    inp.write().panel_grade = if e.value() == "si" { PanelGrade::StructuralI } else { PanelGrade::RatedSheathing };
                                },
                                option { value: "si", "Structural I" }
                                option { value: "rs", "Rated Sheathing" }
                            }
                        }
                        div { class: "field",
                            label { "Panel material" }
                            select {
                                value: match i.panel_material { PanelMaterial::Osb => "osb", PanelMaterial::Plywood => "ply" },
                                onchange: move |e| {
                                    inp.write().panel_material = if e.value() == "osb" { PanelMaterial::Osb } else { PanelMaterial::Plywood };
                                },
                                option { value: "osb", "OSB" }
                                option { value: "ply", "Plywood" }
                            }
                        }
                        div { class: "field",
                            label { "Thickness" }
                            select {
                                value: match i.thickness {
                                    PanelThickness::T3_8 => "3_8", PanelThickness::T7_16 => "7_16",
                                    PanelThickness::T15_32 => "15_32", PanelThickness::T19_32 => "19_32",
                                },
                                onchange: move |e| {
                                    inp.write().thickness = match e.value().as_str() {
                                        "3_8" => PanelThickness::T3_8,
                                        "7_16" => PanelThickness::T7_16,
                                        "19_32" => PanelThickness::T19_32,
                                        _ => PanelThickness::T15_32,
                                    };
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
                                value: match i.nail { CommonNail::N6d => "6d", CommonNail::N8d => "8d", CommonNail::N10d => "10d" },
                                onchange: move |e| {
                                    inp.write().nail = match e.value().as_str() {
                                        "6d" => CommonNail::N6d, "8d" => CommonNail::N8d, _ => CommonNail::N10d,
                                    };
                                },
                                option { value: "6d", "6d common" }
                                option { value: "8d", "8d common" }
                                option { value: "10d", "10d common" }
                            }
                        }
                        div { class: "field",
                            label { "Panel case" }
                            select {
                                value: match i.panel_case {
                                    PanelCase::Case1 => "1", PanelCase::Case2 => "2", PanelCase::Case3 => "3",
                                    PanelCase::Case4 => "4", PanelCase::Case5 => "5", PanelCase::Case6 => "6",
                                },
                                onchange: move |e| {
                                    inp.write().panel_case = match e.value().as_str() {
                                        "2" => PanelCase::Case2, "3" => PanelCase::Case3, "4" => PanelCase::Case4,
                                        "5" => PanelCase::Case5, "6" => PanelCase::Case6, _ => PanelCase::Case1,
                                    };
                                },
                                option { value: "1", "Case 1" } option { value: "2", "Case 2" }
                                option { value: "3", "Case 3" } option { value: "4", "Case 4" }
                                option { value: "5", "Case 5" } option { value: "6", "Case 6" }
                            }
                        }
                        div { class: "field",
                            label { "Framing face" }
                            select {
                                value: match i.framing_face { FramingFace::TwoInch => "2", FramingFace::ThreeInch => "3" },
                                onchange: move |e| {
                                    inp.write().framing_face = if e.value() == "3" { FramingFace::ThreeInch } else { FramingFace::TwoInch };
                                },
                                option { value: "2", "2 in nominal" }
                                option { value: "3", "3 in nominal" }
                            }
                        }
                        div { class: "field",
                            label { "Boundary nail spacing" }
                            select {
                                value: spacing_id(i.boundary_spacing),
                                onchange: move |e| { inp.write().boundary_spacing = parse_spacing(&e.value()); },
                                option { value: "6", "6 in" } option { value: "4", "4 in" }
                                option { value: "2_5", "2-1/2 in" } option { value: "2", "2 in" }
                            }
                        }
                        div { class: "field",
                            label { "Blocking" }
                            select {
                                value: if i.blocked { "blocked" } else { "unblocked" },
                                onchange: move |e| { inp.write().blocked = e.value() == "blocked"; },
                                option { value: "blocked", "Blocked" }
                                option { value: "unblocked", "Unblocked" }
                            }
                        }
                        div { class: "field",
                            label { "Nailing zones" }
                            select {
                                value: match i.zone_mode { NailingZoneMode::Uniform => "u", NailingZoneMode::TwoZone => "z" },
                                onchange: move |e| {
                                    inp.write().zone_mode = if e.value() == "z" { NailingZoneMode::TwoZone } else { NailingZoneMode::Uniform };
                                },
                                option { value: "u", "Uniform" }
                                option { value: "z", "Two zones (A/B)" }
                            }
                        }
                    }
                    if i.zone_mode == NailingZoneMode::TwoZone {
                        div { class: "row2",
                            Fields {
                                div { class: "field",
                                    label { "Zone B spacing" }
                                    select {
                                        value: spacing_id(i.zone_b_spacing.unwrap_or(NailSpacing::S6)),
                                        onchange: move |e| { inp.write().zone_b_spacing = Some(parse_spacing(&e.value())); },
                                        option { value: "6", "6 in" } option { value: "4", "4 in" }
                                        option { value: "2_5", "2-1/2 in" } option { value: "2", "2 in" }
                                    }
                                }
                            }
                            EngineerInput {
                                label: "Zone A length", unit: "ft", value: Some(i.zone_a_length_ft),
                                on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().zone_a_length_ft = x; },
                            }
                        }
                    }
                    label { class: "chk",
                        input {
                            r#type: "checkbox",
                            checked: i.high_load,
                            onchange: move |e| inp.write().high_load = e.checked(),
                        }
                        " High-load (two rows, Table 4.2C)"
                    }
                }

                Pod { title: "Framing and chords",
                    Fields {
                        div { class: "field",
                            label { "Species" }
                            select {
                                value: match i.framing_species { Species::DougFirLarch => "dfl", Species::Spf => "spf" },
                                onchange: move |e| {
                                    inp.write().framing_species = if e.value() == "spf" { Species::Spf } else { Species::DougFirLarch };
                                },
                                option { value: "dfl", "Douglas Fir-Larch" }
                                option { value: "spf", "Spruce-Pine-Fir" }
                            }
                        }
                        div { class: "field",
                            label { "Chord / collector size" }
                            select {
                                value: match i.chord_nominal {
                                    Nominal::N2x4 => "2x4", Nominal::N2x6 => "2x6", Nominal::N2x8 => "2x8",
                                    Nominal::N2x10 => "2x10", Nominal::N2x12 => "2x12", Nominal::N4x4 => "4x4",
                                },
                                onchange: move |e| {
                                    inp.write().chord_nominal = match e.value().as_str() {
                                        "2x4" => Nominal::N2x4, "2x8" => Nominal::N2x8, "2x10" => Nominal::N2x10,
                                        "2x12" => Nominal::N2x12, "4x4" => Nominal::N4x4, _ => Nominal::N2x6,
                                    };
                                },
                                option { value: "2x4", "2x4" } option { value: "2x6", "2x6" } option { value: "2x8", "2x8" }
                                option { value: "2x10", "2x10" } option { value: "2x12", "2x12" } option { value: "4x4", "4x4" }
                            }
                        }
                    }
                    div { class: "row2",
                        EngineerInput {
                            label: "Omega0 (collector)", value: Some(i.omega0),
                            summary: "Seismic collector overstrength. Use 1.0 when the ASCE 7 light-frame exception applies.",
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().omega0 = x; },
                        }
                        EngineerInput {
                            label: "Hole area", unit: "in2", value: Some(i.chord_hole_area_in2),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().chord_hole_area_in2 = x; },
                        }
                    }
                }

                Pod { title: "Openings",
                    for (idx, o) in i.openings.clone().into_iter().enumerate() {
                        div { class: "listitem", key: "{idx}",
                            div { class: "row2",
                                EngineerInput {
                                    label: "x from left", unit: "ft", value: Some(o.x_ft),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v { if let Some(o) = inp.write().openings.get_mut(idx) { o.x_ft = x; } }
                                    },
                                }
                                EngineerInput {
                                    label: "Length", unit: "ft", value: Some(o.length_ft),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v { if let Some(o) = inp.write().openings.get_mut(idx) { o.length_ft = x; } }
                                    },
                                }
                            }
                            div { class: "row2",
                                EngineerInput {
                                    label: "Width", unit: "ft", value: Some(o.width_ft),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v { if let Some(o) = inp.write().openings.get_mut(idx) { o.width_ft = x; } }
                                    },
                                }
                                Button {
                                    small: true, danger: true,
                                    onclick: move |_| { let _ = inp.write().openings.remove(idx); },
                                    "Remove"
                                }
                            }
                        }
                    }
                    Commands {
                        Button {
                            small: true,
                            onclick: move |_| {
                                inp.write().openings.push(Opening { x_ft: 10.0, length_ft: 8.0, width_ft: 8.0, y_ft: 0.0 });
                            },
                            "+ Opening"
                        }
                    }
                }

                Pod { title: "Wall lines (collectors)",
                    p { class: "muted", "Left support — y from bottom chord." }
                    for (idx, w) in i.walls_left.clone().into_iter().enumerate() {
                        div { class: "listitem", key: "L{idx}",
                            div { class: "row2",
                                EngineerInput {
                                    label: "y", unit: "ft", value: Some(w.y_ft),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v { if let Some(w) = inp.write().walls_left.get_mut(idx) { w.y_ft = x; } }
                                    },
                                }
                                EngineerInput {
                                    label: "Length", unit: "ft", value: Some(w.length_ft),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v { if let Some(w) = inp.write().walls_left.get_mut(idx) { w.length_ft = x; } }
                                    },
                                }
                            }
                            Button {
                                small: true, danger: true,
                                onclick: move |_| { let _ = inp.write().walls_left.remove(idx); },
                                "Remove"
                            }
                        }
                    }
                    Commands {
                        Button {
                            small: true,
                            onclick: move |_| {
                                inp.write().walls_left.push(WallSegment { y_ft: 0.0, length_ft: 10.0 });
                            },
                            "+ Left wall"
                        }
                    }
                    p { class: "muted", "Right support." }
                    for (idx, w) in i.walls_right.clone().into_iter().enumerate() {
                        div { class: "listitem", key: "R{idx}",
                            div { class: "row2",
                                EngineerInput {
                                    label: "y", unit: "ft", value: Some(w.y_ft),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v { if let Some(w) = inp.write().walls_right.get_mut(idx) { w.y_ft = x; } }
                                    },
                                }
                                EngineerInput {
                                    label: "Length", unit: "ft", value: Some(w.length_ft),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v { if let Some(w) = inp.write().walls_right.get_mut(idx) { w.length_ft = x; } }
                                    },
                                }
                            }
                            Button {
                                small: true, danger: true,
                                onclick: move |_| { let _ = inp.write().walls_right.remove(idx); },
                                "Remove"
                            }
                        }
                    }
                    Commands {
                        Button {
                            small: true,
                            onclick: move |_| {
                                inp.write().walls_right.push(WallSegment { y_ft: 0.0, length_ft: 10.0 });
                            },
                            "+ Right wall"
                        }
                    }
                }

                Pod { title: "Open front (seismic)",
                    label { class: "chk",
                        input {
                            r#type: "checkbox",
                            checked: i.torsionally_irregular,
                            onchange: move |e| inp.write().torsionally_irregular = e.checked(),
                        }
                        " Torsionally irregular"
                    }
                    label { class: "chk",
                        input {
                            r#type: "checkbox",
                            checked: i.multi_story,
                            onchange: move |e| inp.write().multi_story = e.checked(),
                        }
                        " More than one story"
                    }
                    div { class: "row2",
                        EngineerInput {
                            label: "Cd", optional: true, value: i.cd,
                            on_value: move |v: Option<f64>| { inp.write().cd = v; },
                        }
                        EngineerInput {
                            label: "Ie", optional: true, value: i.ie,
                            on_value: move |v: Option<f64>| { inp.write().ie = v; },
                        }
                    }
                    div { class: "row2",
                        EngineerInput {
                            label: "Allowable drift", unit: "in", optional: true, value: i.allowable_drift_in,
                            on_value: move |v: Option<f64>| { inp.write().allowable_drift_in = v; },
                        }
                        EngineerInput {
                            label: "Wall deflection", unit: "in", optional: true, value: i.wall_deflection_in,
                            on_value: move |v: Option<f64>| { inp.write().wall_deflection_in = v; },
                        }
                    }
                }

                Pod {
                    title: "Save this run",
                    note: "The server recomputes the result when you save.",
                    Fields {
                        ProjectSelect { value: picked, active_only: true }
                        TextInput { label: "Title", value: title, placeholder: "Roof diaphragm, N-S" }
                    }
                    Commands {
                        Button {
                            primary: true,
                            disabled: !preview_ok,
                            busy: action.busy(),
                            onclick: save,
                            "Save run to project"
                        }
                        Button {
                            onclick: move |_| inp.set(WoodDiaphragmInput::simple_example()),
                            "Simple example"
                        }
                        Button {
                            onclick: move |_| inp.set(WoodDiaphragmInput::open_front_example()),
                            "Open-front example"
                        }
                    }
                }
            }
        }
        Page { title: "Result",
            div { class: "wd",
                Pod { title: "Result",
                    if show_stored {
                        match stored_result {
                            Some(result) => rsx! { WoodDiaphragmResultView { result } },
                            None => rsx! { EmptyState { message: "Could not read the stored result." } },
                        }
                    } else {
                        match &preview {
                            Err(e) => rsx! { Banner { tone: Tone::Bad, message: e.clone() } },
                            Ok(result) => rsx! { WoodDiaphragmResultView { result: result.clone() } },
                        }
                    }
                }
            }
        }
    }
}

fn spacing_id(s: NailSpacing) -> &'static str {
    match s {
        NailSpacing::S6 => "6",
        NailSpacing::S4 => "4",
        NailSpacing::S2_5 => "2_5",
        NailSpacing::S2 => "2",
    }
}

fn parse_spacing(v: &str) -> NailSpacing {
    match v {
        "4" => NailSpacing::S4,
        "2_5" => NailSpacing::S2_5,
        "2" => NailSpacing::S2,
        _ => NailSpacing::S6,
    }
}

#[component]
pub fn WoodDiaphragmResultView(result: WoodDiaphragmResult) -> Element {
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
        KeyValue { rows: vec![
            ("vn,adj".into(), format!("{:.0} plf", result.vn_plf)),
            ("Ga".into(), format!("{:.1} kip/in", result.ga_kip_in)),
            ("Wind unit shear".into(), format!("{:.1} / {:.1} plf", result.v_wind_plf, result.v_allow_wind_plf)),
            ("Seismic unit shear".into(), format!("{:.1} / {:.1} plf", result.v_seismic_plf, result.v_allow_seismic_plf)),
            ("Chord force".into(), format!("{:.0} lb", result.chord_force_lb)),
            ("Collector L / R".into(), format!("{:.0} / {:.0} lb", result.collector_left_lb, result.collector_right_lb)),
            ("Δ simple".into(), format!("{:.4} in", result.deflection_simple_in)),
            ("Δ cantilever".into(), format!("{:.4} in", result.deflection_cantilever_in)),
        ] }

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
