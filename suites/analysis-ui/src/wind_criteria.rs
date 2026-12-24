//! Wind on the structure, two sheets under Design criteria:
//! * Wind (MWFRS): enclosure and method, then velocity pressure, the
//!   pressure on each face per wind direction, internal pressure and wind
//!   shear (envelope Ch. 28 or directional Ch. 27) per block.
//! * Wind (C&C): enclosure and the effective wind areas of the element
//!   groups, then zone pressures on walls and roofs (Ch. 30).
//! Each pressure names the building parts it acts on (shown under its label).

use dioxus::prelude::*;
use ses_calc_ui::SketchView;
use ses_criteria::{WindMethod, evaluate_wind_building, evaluate_wind_cc};
use ses_ui::{
    Banner, Choice, Citation, EmptyState, EngineerInput, Inputs, Page, Pod, Tone, Wide, bump_generation, use_action,
    use_page_generation, use_project_scope, use_sheet,
};
use suite_analysis::dto::REVIEW_NOTICE;

use super::criteria_save::use_project_criteria;
use super::design_criteria::{
    SHEET_CSS, SheetPodView, project_picker, status_commands, use_history_restore,
};

#[component]
pub fn WindBuildingCriteriaWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    use_history_restore(save, generation);
    let preview = use_sheet(generation, move || evaluate_wind_building(&save.criteria()));
    let sheet = preview().ok();
    let c = save.criteria();
    let frame = c.frame();
    let asce = frame.edition_id("ASCE 7");
    let enclosures: Vec<Choice> = frame
        .lookup_rows("ASCE 7", "GCpi")
        .iter()
        .map(|s| Choice::new(s.clone(), s.replace('_', " ")))
        .collect();
    let wb = c.wind_building.clone();
    let on_commit = move |_| save.save_now();

    let doc = super::report::SheetDoc::criteria(ses_criteria::WIND_BUILDING_ID, &save.criteria(), &ses_ui::use_principal().name);

    rsx! {
        style { {SHEET_CSS} }
        Page {
            title: "Wind (MWFRS)",
            subtitle: Some(format!("{asce} Ch. 26 to 28: main wind force resisting system for each block")),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            Pod { collapsible: true, stack: true, title: "Building wind",
                p { class: "muted", "Wind speed, exposure, Kzt and elevation are on Site criteria; the building is drawn in Drafting. Components and cladding are on Wind (C&C)." }
                Inputs {
                    EngineerInput {
                        label: "Enclosure",
                        choice: Some(wb.enclosure.clone()),
                        choices: enclosures.clone(),
                        summary: "How open the building's walls are. It sets the internal pressure coefficient GCpi.",
                        refs: vec![Citation::new("ASCE 7", "26.12", "Enclosure classification"), Citation::new("ASCE 7", "Table 26.13-1", "Internal pressure coefficient")],
                        uses: save.uses_choice("/wind_building/enclosure", &enclosures),
                        on_choice: move |v: String| {
                            save.edit(|cr| cr.wind_building.enclosure = v);
                            bump_generation(generation);
                        },
                    }
                    EngineerInput {
                        label: "MWFRS method",
                        choice: Some(if wb.method == WindMethod::Directional { "directional" } else { "auto" }.to_string()),
                        choices: vec![
                            Choice::new("auto", "Envelope (Ch. 28) where low-rise, else directional")
                                .about("Low-rise blocks (mean roof height ≤ 60 ft and not over the least width) use the envelope procedure; others use the directional one."),
                            Choice::new("directional", "Directional (Ch. 27) everywhere")
                                .about("Every block uses the directional procedure, low-rise or not."),
                        ],
                        uses: save.uses_choice("/wind_building/method", &[Choice::plain("auto"), Choice::plain("directional")]),
                        on_choice: move |v: String| {
                            let v = if v == "directional" { WindMethod::Directional } else { WindMethod::Auto };
                            save.edit(|cr| cr.wind_building.method = v);
                            bump_generation(generation);
                        },
                    }
                    EngineerInput {
                        label: "Least horizontal dimension", unit: "ft", value: wb.least_dimension_ft,
                        optional: true, placeholder: "auto",
                        summary: "The whole building's, not one wing's. It decides low-rise and the width a of the edge zones; the same answer is used on both wind sheets. Leave blank for the smaller side of the rectangle around the blocks that stand together.",
                        refs: vec![Citation::new("ASCE 7", "26.2", "Low-rise building")],
                        uses: save.uses("/wind_building/least_dimension_ft"),
                        on_value: move |v: Option<f64>| {
                            save.edit(|cr| cr.wind_building.least_dimension_ft = v.filter(|v| *v > 0.0));
                            bump_generation(generation);
                        },
                    }
                }
            }
        }
        super::result_views::ResultsPage {
            doc,
            sheet: Some(save.project_id()).filter(|p| !p.is_empty()),
            title: "Sheet",
            match sheet {
                None => rsx! { EmptyState { message: "Enter the building to see wind pressures." } },
                Some(s) => rsx! {
                    if !s.notes.is_empty() {
                        Banner { tone: Tone::Warn, message: s.notes.join(" ") }
                    }
                    for v in s.views.iter() {
                        Pod { collapsible: true, stack: true, key: "{v.id}", title: v.title.clone(),
                            Wide {
                                SketchView { sketch: v.sketch.clone() }
                            }
                        }
                    }
                    for pod in s.pods.iter() {
                        Pod { collapsible: true, stack: true, key: "{pod.id}", title: pod.title.clone(),
                            SheetPodView { pod: pod.clone() }
                        }
                    }
                },
            }
        }
    }
}

/// Components and cladding: its own sheet, because a stud or a sheathing
/// fastener sees local gust peaks the MWFRS averages away.
#[component]
pub fn WindCcCriteriaWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    use_history_restore(save, generation);
    let preview = use_sheet(generation, move || evaluate_wind_cc(&save.criteria()));
    let sheet = preview().ok();
    let c = save.criteria();
    let frame = c.frame();
    let asce = frame.edition_id("ASCE 7");
    let enclosures: Vec<Choice> = frame
        .lookup_rows("ASCE 7", "GCpi")
        .iter()
        .map(|s| Choice::new(s.clone(), s.replace('_', " ")))
        .collect();
    let wb = c.wind_building.clone();
    let on_commit = move |_| save.save_now();
    let area_refs = || vec![Citation::new("ASCE 7", "26.2", "Effective wind area")];

    let doc = super::report::SheetDoc::criteria(ses_criteria::WIND_CC_ID, &save.criteria(), &ses_ui::use_principal().name);

    rsx! {
        style { {SHEET_CSS} }
        Page {
            title: "Wind (C&C)",
            subtitle: Some(format!("{asce} Ch. 30: components and cladding for each block")),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            Pod { collapsible: true, stack: true, title: "Components and cladding",
                p { class: "muted", "Wind speed and exposure are on Site criteria; heights and spans come from the building drawn in Drafting. The whole-building wind is on Wind (MWFRS)." }
                Inputs {
                    EngineerInput {
                        label: "Enclosure",
                        choice: Some(wb.enclosure.clone()),
                        choices: enclosures.clone(),
                        summary: "How open the building's walls are. It sets the internal pressure coefficient GCpi; the same answer is used on Wind (MWFRS).",
                        refs: vec![Citation::new("ASCE 7", "26.12", "Enclosure classification"), Citation::new("ASCE 7", "Table 26.13-1", "Internal pressure coefficient")],
                        uses: save.uses_choice("/wind_building/enclosure", &enclosures),
                        on_choice: move |v: String| {
                            save.edit(|cr| cr.wind_building.enclosure = v);
                            bump_generation(generation);
                        },
                    }
                    EngineerInput {
                        label: "Cladding effective wind area", unit: "ft²", value: Some(wb.cc_area_ft2),
                        summary: "Sheathing, siding, roofing and their fasteners. 10 ft² (the smallest the figures read) gives the highest pressure.",
                        refs: area_refs(),
                        uses: save.uses("/wind_building/cc_area_ft2"),
                        on_value: move |v: Option<f64>| if let Some(v) = v {
                            save.edit(|cr| cr.wind_building.cc_area_ft2 = v.max(1.0));
                            bump_generation(generation);
                        },
                    }
                    EngineerInput {
                        label: "Wall framing effective wind area", unit: "ft²", value: wb.wall_framing_ft2,
                        optional: true, placeholder: "auto",
                        summary: "One stud's area. Leave blank for span × max(16 in, span/3) from the tallest story of wall.",
                        refs: area_refs(),
                        uses: save.uses("/wind_building/wall_framing_ft2"),
                        on_value: move |v: Option<f64>| {
                            save.edit(|cr| cr.wind_building.wall_framing_ft2 = v.map(|v| v.max(1.0)));
                            bump_generation(generation);
                        },
                    }
                    EngineerInput {
                        label: "Roof framing effective wind area", unit: "ft²", value: wb.roof_framing_ft2,
                        optional: true, placeholder: "auto",
                        summary: "One truss or rafter's area. Leave blank for span × max(24 in, span/3), the span following the Roof framing pick on Building criteria.",
                        refs: area_refs(),
                        uses: save.uses("/wind_building/roof_framing_ft2"),
                        on_value: move |v: Option<f64>| {
                            save.edit(|cr| cr.wind_building.roof_framing_ft2 = v.map(|v| v.max(1.0)));
                            bump_generation(generation);
                        },
                    }
                    EngineerInput {
                        label: "Least horizontal dimension", unit: "ft", value: wb.least_dimension_ft,
                        optional: true, placeholder: "auto",
                        summary: "The whole building's, not one wing's. It decides low-rise and the width a of the edge zones; the same answer is used on both wind sheets. Leave blank for the smaller side of the rectangle around the blocks that stand together.",
                        refs: vec![Citation::new("ASCE 7", "26.2", "Low-rise building")],
                        uses: save.uses("/wind_building/least_dimension_ft"),
                        on_value: move |v: Option<f64>| {
                            save.edit(|cr| cr.wind_building.least_dimension_ft = v.filter(|v| *v > 0.0));
                            bump_generation(generation);
                        },
                    }
                }
            }
        }
        super::result_views::ResultsPage {
            doc,
            sheet: Some(save.project_id()).filter(|p| !p.is_empty()),
            title: "Sheet",
            match sheet {
                None => rsx! { EmptyState { message: "Enter the building to see C&C pressures." } },
                Some(s) => rsx! {
                    if !s.notes.is_empty() {
                        Banner { tone: Tone::Warn, message: s.notes.join(" ") }
                    }
                    for v in s.views.iter() {
                        Pod { collapsible: true, stack: true, key: "{v.id}", title: v.title.clone(),
                            Wide {
                                SketchView { sketch: v.sketch.clone() }
                            }
                        }
                    }
                    for pod in s.pods.iter() {
                        Pod { collapsible: true, stack: true, key: "{pod.id}", title: pod.title.clone(),
                            SheetPodView { pod: pod.clone() }
                        }
                    }
                },
            }
        }
    }
}
