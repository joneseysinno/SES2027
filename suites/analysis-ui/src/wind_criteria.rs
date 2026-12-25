//! Wind on the structure, two sheets under Design criteria:
//! * Wind (MWFRS): velocity pressure, the pressure on each face per wind
//!   direction, internal pressure and wind shear (envelope Ch. 28 or
//!   directional Ch. 27) per block.
//! * Wind (C&C): zone pressures on walls and roofs, and on each door, window
//!   or other component the engineer lists (Ch. 30).
//!
//! What is entered is in [`super::wind_inputs`]: the two sheets share it.
//!
//! Each pressure names the building parts it acts on (shown under its label).

use dioxus::prelude::*;
use ses_calc::work::WorkSection;
use ses_calc_ui::SketchView;
use ses_criteria::wind_input_views::input_pictures;
use ses_criteria::{SheetPod, evaluate_wind_building, evaluate_wind_cc};
use ses_ui::{Banner, EmptyState, Page, Pod, Tone, Wide, use_action, use_page_generation, use_project_scope, use_sheet};
use suite_analysis::dto::REVIEW_NOTICE;

use super::criteria_save::use_project_criteria;
use super::design_criteria::{
    SHEET_CSS, SheetPodView, project_picker, status_commands, use_history_restore,
};
use super::result_views::ResultTable;
use super::wind_inputs::{areas_pod, blocks_pod, body_pod, use_entry, building_pod, components_pod, building_wind_pod, method_inputs, site_wind_pod};

#[component]
pub fn WindBuildingCriteriaWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    use_history_restore(save, generation);
    let preview = use_sheet(generation, move || evaluate_wind_building(&save.criteria()));
    let sections = use_sheet(generation, move || ses_criteria::wind_sections(ses_criteria::WIND_BUILDING_ID, &save.criteria()))();
    let sheet = preview().ok();
    let c = save.criteria();
    let asce = c.frame().edition_id("ASCE 7");
    let entry = use_entry(save, generation);
    let part = use_signal(String::new);
    let pics = use_sheet(generation, move || input_pictures(&save.criteria(), ses_criteria::WIND_BUILDING_ID, &part()))();
    let code = ses_criteria::wind_inputs::code_values(&c);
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
            {site_wind_pod(entry, &c, &code, &pics, true)}
            {building_pod(entry, &c, &code, &pics)}
            {body_pod(entry, &pics, part, "Free body: wind on the building")}
            {building_wind_pod(entry, &c, &code, &pics, &["gcpi", "kd", "gust"])}
            {method_inputs(entry, &c, &code, &pics)}
            {blocks_pod(entry, &c, true)}
        }
        super::result_views::ResultsPage {
            doc,
            sheet: Some(save.project_id()).filter(|p| !p.is_empty()),
            title: "Sheet",
            match sheet {
                None => rsx! { EmptyState { message: "Type the length, width and eave height to see its wind." } },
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
                        WindPod { key: "{pod.id}", pod: pod.clone(), section: sections.iter().find(|x| x.pod == pod.id).cloned() }
                    }
                },
            }
        }
    }
}

/// One pod of a wind sheet: the code's figure and tables, then its values.
#[component]
fn WindPod(pod: SheetPod, section: Option<WorkSection>) -> Element {
    rsx! {
        Pod { collapsible: true, stack: true, title: pod.title.clone(),
            if let Some(section) = section {
                CodeFigure { section }
            }
            SheetPodView { pod }
        }
    }
}

/// The code's figure and tables for one pod, over its values.
#[component]
fn CodeFigure(section: WorkSection) -> Element {
    rsx! {
        Wide {
            for v in section.views.iter() {
                p { class: "muted", key: "{v.id}", "{v.title}" }
                SketchView { sketch: v.sketch.clone() }
            }
            for t in section.tables.iter() {
                p { class: "muted", "{t.title}" }
                div { class: "code-table",
                    ResultTable { head: t.head.clone(), rows: t.rows.clone() }
                }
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
    let sections = use_sheet(generation, move || ses_criteria::wind_sections(ses_criteria::WIND_CC_ID, &save.criteria()))();
    let sheet = preview().ok();
    let c = save.criteria();
    let asce = c.frame().edition_id("ASCE 7");
    let entry = use_entry(save, generation);
    let part = use_signal(String::new);
    let pics = use_sheet(generation, move || input_pictures(&save.criteria(), ses_criteria::WIND_CC_ID, &part()))();
    let code = ses_criteria::wind_inputs::code_values(&c);
    let on_commit = move |_| save.save_now();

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
            {site_wind_pod(entry, &c, &code, &pics, true)}
            {building_pod(entry, &c, &code, &pics)}
            {body_pod(entry, &pics, part, "Zones and what the framing takes")}
            {building_wind_pod(entry, &c, &code, &pics, &["gcpi", "kd_cc"])}
            {components_pod(entry, &c, &pics)}
            {areas_pod(entry, &c, &code, &pics, sheet.as_ref().map(|s| s.pods.as_slice()).unwrap_or_default())}
            {blocks_pod(entry, &c, false)}
        }
        super::result_views::ResultsPage {
            doc,
            sheet: Some(save.project_id()).filter(|p| !p.is_empty()),
            title: "Sheet",
            match sheet {
                None => rsx! { EmptyState { message: "Type the length, width and eave height to see its pressures." } },
                Some(s) => rsx! {
                    if !s.notes.is_empty() {
                        Banner { tone: Tone::Warn, message: s.notes.join(" ") }
                    }
                    for pod in s.pods.iter() {
                        WindPod { key: "{pod.id}", pod: pod.clone(), section: sections.iter().find(|x| x.pod == pod.id).cloned() }
                    }
                },
            }
        }
    }
}
