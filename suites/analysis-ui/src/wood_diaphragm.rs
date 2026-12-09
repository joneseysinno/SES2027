//! Wood diaphragm calculator workbench.

use calc_wood_lateral::diaphragm::{
    CommonNail, FramingFace, ID, LineLoad, LineLoadKind, LoadEntryMode, NailSpacing,
    NailingZoneMode, Nominal, Opening, PanelCase, PanelGrade, PanelMaterial, PanelThickness,
    Species, Step, WallLine, WallSegment, WoodDiaphragmInput, WoodDiaphragmResult,
    evaluate_wood_diaphragm,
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
use super::ratios::{RatioChip, wood_diaphragm_ratios};
use super::result_views::{
    AnalysisCommands, AnalysisTitle, PrintCommand, RatioChips, ResultView, ResultViewTabs,
};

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
.wd .listitem { border: 1px solid var(--line); border-radius: 6px; padding: 8px; margin-bottom: 8px; }
.wd label.chk { display: flex; gap: 8px; align-items: center; margin: 6px 0; font-size: 13px; }
"#;

#[component]
pub fn WoodDiaphragmWorkbench(seed: Option<RunDto>) -> Element {
    let save = use_page_save(ID, "Wood diaphragm", seed.as_ref());
    let action = save.action();

    let mut inp = use_signal(WoodDiaphragmInput::simple_example);
    let view = use_signal(|| ResultView::DetailSummary);
    let mut seeded_from = use_signal(|| None::<String>);
    let generation = use_page_generation();

    let seed_input: Option<WoodDiaphragmInput> = seed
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

    if let Some(HistoryRestore(mut restore)) = try_use_context::<HistoryRestore>() {
        let save = save.clone();
        use_effect(move || {
            let Some(entry) = restore() else {
                return;
            };
            if let Ok(parsed) = serde_json::from_value::<WoodDiaphragmInput>(entry.input.clone()) {
                inp.set(parsed);
                bump_generation(generation);
                save.restore_from_history(entry.title.clone(), entry.input.clone());
            }
            restore.set(None);
        });
    }

    let preview = use_sheet(generation, move || {
        evaluate_wood_diaphragm(&inp()).map_err(|e| e.to_string())
    });
    let i = inp();
    let live_result: Option<WoodDiaphragmResult> = preview().ok();
    let preview_error = preview().err();
    let ratio_chips = live_result
        .as_ref()
        .map(wood_diaphragm_ratios)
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
            div { class: "wd",
                style { {CSS} }
                Pod { collapsible: true, stack: true, title: "Geometry",
                    Inputs {
                        EngineerInput {
                            label: "Depth W", unit: "ft", value: Some(i.depth_ft),
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().depth_ft = x; },
                        }
                        EngineerInput {
                            label: "Length", unit: "ft", value: Some(i.length_ft),
                            summary: "Overall length along the load. Wall lines sit on this length; overhang beyond the first and last line is a cantilever.",
                            on_value: move |v: Option<f64>| if let Some(x) = v { inp.write().length_ft = x; },
                        }
                    }
                }

                Pod { collapsible: true, stack: true, title: "Wall lines",
                    p { class: "muted", "Position x from the left end. Add segments for the collector on each line." }
                    for (idx, line) in i.wall_lines.clone().into_iter().enumerate() {
                        div { class: "listitem", key: "WL{idx}",
                            Inputs {
                                EngineerInput {
                                    label: "x", unit: "ft", value: Some(line.x_ft),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v {
                                            if let Some(line) = inp.write().wall_lines.get_mut(idx) {
                                                line.x_ft = x;
                                            }
                                        }
                                    },
                                }
                                Button {
                                    small: true, danger: true,
                                    onclick: move |_| { let _ = inp.write().wall_lines.remove(idx); },
                                    "Remove line"
                                }
                            }
                            for (sidx, seg) in line.segments.clone().into_iter().enumerate() {
                                Inputs { key: "S{idx}-{sidx}",
                                    EngineerInput {
                                        label: "y", unit: "ft", value: Some(seg.y_ft),
                                        on_value: move |v: Option<f64>| {
                                            if let Some(x) = v {
                                                if let Some(line) = inp.write().wall_lines.get_mut(idx) {
                                                    if let Some(seg) = line.segments.get_mut(sidx) {
                                                        seg.y_ft = x;
                                                    }
                                                }
                                            }
                                        },
                                    }
                                    EngineerInput {
                                        label: "Length", unit: "ft", value: Some(seg.length_ft),
                                        on_value: move |v: Option<f64>| {
                                            if let Some(x) = v {
                                                if let Some(line) = inp.write().wall_lines.get_mut(idx) {
                                                    if let Some(seg) = line.segments.get_mut(sidx) {
                                                        seg.length_ft = x;
                                                    }
                                                }
                                            }
                                        },
                                    }
                                    Button {
                                        small: true, danger: true,
                                        onclick: move |_| {
                                            if let Some(line) = inp.write().wall_lines.get_mut(idx) {
                                                let _ = line.segments.remove(sidx);
                                            }
                                        },
                                        "Remove"
                                    }
                                }
                            }
                            Commands {
                                Button {
                                    small: true,
                                    onclick: move |_| {
                                        if let Some(line) = inp.write().wall_lines.get_mut(idx) {
                                            line.segments.push(WallSegment { y_ft: 0.0, length_ft: 10.0 });
                                        }
                                    },
                                    "+ Segment"
                                }
                            }
                        }
                    }
                    Commands {
                        Button {
                            small: true,
                            onclick: move |_| {
                                let x = inp.read().wall_lines.last().map(|l| l.x_ft + 20.0).unwrap_or(0.0);
                                inp.write().wall_lines.push(WallLine { x_ft: x, segments: Vec::new() });
                            },
                            "+ Wall line"
                        }
                    }
                }

                Pod { collapsible: true, stack: true, title: "Line loads",
                    Inputs {
                        div { class: "field",
                            label { "Entry mode" }
                            select {
                                value: match i.load_mode { LoadEntryMode::Plf => "plf", LoadEntryMode::Psf => "psf" },
                                onchange: move |e| {
                                    inp.write().load_mode = if e.value() == "psf" { LoadEntryMode::Psf } else { LoadEntryMode::Plf };
                                },
                                option { value: "plf", "plf along length" }
                                option { value: "psf", "psf over plan (× depth)" }
                            }
                        }
                    }
                    p { class: "muted", "Strength-level W and E; earth H at service. The solver builds the ASD combinations." }
                    for (idx, load) in i.line_loads.clone().into_iter().enumerate() {
                        div { class: "listitem", key: "LL{idx}",
                            Inputs {
                                div { class: "field",
                                    label { "Type" }
                                    select {
                                        value: match load.kind {
                                            LineLoadKind::Wind => "wind",
                                            LineLoadKind::Seismic => "seismic",
                                            LineLoadKind::Earth => "earth",
                                        },
                                        onchange: move |e| {
                                            if let Some(load) = inp.write().line_loads.get_mut(idx) {
                                                load.kind = match e.value().as_str() {
                                                    "seismic" => LineLoadKind::Seismic,
                                                    "earth" => LineLoadKind::Earth,
                                                    _ => LineLoadKind::Wind,
                                                };
                                            }
                                        },
                                        option { value: "wind", "Wind W" }
                                        option { value: "seismic", "Seismic E" }
                                        option { value: "earth", "Earth H" }
                                    }
                                }
                            }
                            Inputs {
                                EngineerInput {
                                    label: "Intensity", unit: if i.load_mode == LoadEntryMode::Psf { "psf" } else { "plf" },
                                    value: Some(load.intensity),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v {
                                            if let Some(load) = inp.write().line_loads.get_mut(idx) {
                                                load.intensity = x;
                                            }
                                        }
                                    },
                                }
                                Button {
                                    small: true, danger: true,
                                    onclick: move |_| { let _ = inp.write().line_loads.remove(idx); },
                                    "Remove"
                                }
                            }
                            Inputs {
                                EngineerInput {
                                    label: "Left tip", unit: "lb", value: Some(load.tip_left_lb),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v {
                                            if let Some(load) = inp.write().line_loads.get_mut(idx) {
                                                load.tip_left_lb = x;
                                            }
                                        }
                                    },
                                }
                                EngineerInput {
                                    label: "Right tip", unit: "lb", value: Some(load.tip_right_lb),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v {
                                            if let Some(load) = inp.write().line_loads.get_mut(idx) {
                                                load.tip_right_lb = x;
                                            }
                                        }
                                    },
                                }
                            }
                        }
                    }
                    Commands {
                        Button {
                            small: true,
                            onclick: move |_| {
                                inp.write().line_loads.push(LineLoad {
                                    kind: LineLoadKind::Wind,
                                    intensity: 0.0,
                                    tip_left_lb: 0.0,
                                    tip_right_lb: 0.0,
                                });
                            },
                            "+ Line load"
                        }
                    }
                }

                Pod { collapsible: true, stack: true, title: "Sheathing and nailing",
                    Inputs {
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
                        Inputs {
                            Inputs {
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

                Pod { collapsible: true, stack: true, title: "Framing and chords",
                    Inputs {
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
                    Inputs {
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
                                    label: "Length", unit: "ft", value: Some(o.length_ft),
                                    on_value: move |v: Option<f64>| {
                                        if let Some(x) = v { if let Some(o) = inp.write().openings.get_mut(idx) { o.length_ft = x; } }
                                    },
                                }
                            }
                            Inputs {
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

                Pod { collapsible: true, stack: true, title: "Open front (seismic)",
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
                    Inputs {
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

                Pod { collapsible: true, stack: true, title: "Examples",
                    Commands {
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
                                print_html(&wood_diaphragm_report_html(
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
            div { class: "wd",
                Pod { collapsible: true, stack: true, title: "Result",
                    Wide {
                    if let Some(e) = preview_error.clone() {
                        Banner { tone: Tone::Bad, message: e }
                    }
                    if let Some(result) = live_result.clone() {
                        match view() {
                            ResultView::OnePage => rsx! {
                                WoodDiaphragmOnePage { result: result.clone(), chips: ratio_chips.clone() }
                            },
                            ResultView::DetailSummary => rsx! {
                                WoodDiaphragmResultView { result: result.clone() }
                            },
                            // The calculation sheet in the result view already carries
                            // each step's formula, substitution, and code references.
                            ResultView::DetailResults => rsx! {
                                WoodDiaphragmResultView { result: result.clone() }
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
fn WoodDiaphragmOnePage(result: WoodDiaphragmResult, chips: Vec<RatioChip>) -> Element {
    rsx! {
        div { class: "verdict",
            span { class: if result.passes { "result-pass" } else { "result-fail" },
                if result.passes { "PASSES" } else { "FAILS" }
            }
        }
        RatioChips { chips }
        KeyValue { rows: vec![
            ("Demand/capacity".into(), format!("{:.2}", result.demand_capacity_ratio)),
            ("Governing combo".into(), result.governing_combination.clone()),
            ("vn,adj".into(), format!("{:.0} plf", result.vn_plf)),
            ("Wind unit shear".into(), format!("{:.1} / {:.1} plf", result.v_wind_plf, result.v_allow_wind_plf)),
            ("Seismic unit shear".into(), format!("{:.1} / {:.1} plf", result.v_seismic_plf, result.v_allow_seismic_plf)),
            ("Earth unit shear".into(), format!("{:.1} / {:.1} plf", result.v_earth_plf, result.v_allow_earth_plf)),
        ] }
    }
}

fn wood_diaphragm_report_html(
    title: &str,
    view: ResultView,
    result: &WoodDiaphragmResult,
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
    h.push_str(" — wood diaphragm</title><style>body{font:13px/1.45 Segoe UI,Arial,sans-serif;margin:0.6in}table{border-collapse:collapse;width:100%}td,th{border:1px solid #999;padding:4px 6px;text-align:left;vertical-align:top}.ok{color:#1d6b35;font-weight:700}.ng{color:#a11818;font-weight:700}.r{text-align:right}.step{margin-bottom:10px}.mono{font-family:Consolas,monospace}</style></head><body>");
    h.push_str(&format!(
        "<h1>{}</h1><p>Wood diaphragm (SDPWS 2021 / NDS 2024, ASD)</p>",
        esc(title)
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
            h.push_str(&format!(
                "<table><tr><td>Demand/capacity</td><td class=\"r\">{:.2}</td></tr>\
                 <tr><td>Governing combo</td><td class=\"r\">{}</td></tr>\
                 <tr><td>vn,adj</td><td class=\"r\">{:.0} plf</td></tr>\
                 <tr><td>Wind unit shear</td><td class=\"r\">{:.1} / {:.1} plf</td></tr>\
                 <tr><td>Seismic unit shear</td><td class=\"r\">{:.1} / {:.1} plf</td></tr>\
                 <tr><td>Earth unit shear</td><td class=\"r\">{:.1} / {:.1} plf</td></tr></table>",
                result.demand_capacity_ratio,
                esc(&result.governing_combination),
                result.vn_plf,
                result.v_wind_plf,
                result.v_allow_wind_plf,
                result.v_seismic_plf,
                result.v_allow_seismic_plf,
                result.v_earth_plf,
                result.v_allow_earth_plf
            ));
        }
        ResultView::DetailSummary | ResultView::DetailResults => {
            h.push_str(&format!(
                "<table><tr><td>Demand/capacity</td><td class=\"r\">{:.2}</td></tr>\
                 <tr><td>Governing combo</td><td class=\"r\">{}</td></tr>\
                 <tr><td>vn,adj</td><td class=\"r\">{:.0} plf</td></tr>\
                 <tr><td>Ga</td><td class=\"r\">{:.1} kip/in</td></tr>\
                 <tr><td>Wind unit shear</td><td class=\"r\">{:.1} / {:.1} plf</td></tr>\
                 <tr><td>Seismic unit shear</td><td class=\"r\">{:.1} / {:.1} plf</td></tr>\
                 <tr><td>Earth unit shear</td><td class=\"r\">{:.1} / {:.1} plf</td></tr>\
                 <tr><td>Chord force</td><td class=\"r\">{:.0} lb</td></tr>\
                 <tr><td>Collector L / R</td><td class=\"r\">{:.0} / {:.0} lb</td></tr>\
                 <tr><td>Δ simple</td><td class=\"r\">{:.4} in</td></tr>\
                 <tr><td>Δ cantilever</td><td class=\"r\">{:.4} in</td></tr></table>",
                result.demand_capacity_ratio,
                esc(&result.governing_combination),
                result.vn_plf,
                result.ga_kip_in,
                result.v_wind_plf,
                result.v_allow_wind_plf,
                result.v_seismic_plf,
                result.v_allow_seismic_plf,
                result.v_earth_plf,
                result.v_allow_earth_plf,
                result.chord_force_lb,
                result.collector_left_lb,
                result.collector_right_lb,
                result.deflection_simple_in,
                result.deflection_cantilever_in
            ));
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
    h.push_str("</body></html>");
    h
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
            ("Governing combo".into(), result.governing_combination.clone()),
            ("vn,adj".into(), format!("{:.0} plf", result.vn_plf)),
            ("Ga".into(), format!("{:.1} kip/in", result.ga_kip_in)),
            ("Wind unit shear".into(), format!("{:.1} / {:.1} plf", result.v_wind_plf, result.v_allow_wind_plf)),
            ("Seismic unit shear".into(), format!("{:.1} / {:.1} plf", result.v_seismic_plf, result.v_allow_seismic_plf)),
            ("Earth unit shear".into(), format!("{:.1} / {:.1} plf", result.v_earth_plf, result.v_allow_earth_plf)),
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
