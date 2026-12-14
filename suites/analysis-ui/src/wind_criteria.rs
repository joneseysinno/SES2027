//! Wind (building): enclosure, method and C&C effective area, then the
//! sheet of velocity pressure, MWFRS wind shear (envelope Ch. 28 or
//! directional Ch. 27) and components and cladding pressures per block.

use dioxus::prelude::*;
use ses_calc_ui::SketchView;
use ses_criteria::{WindMethod, evaluate_wind_building};
use ses_ui::{
    Banner, EmptyState, EngineerInput, Inputs, Page, Pod, Tone, Wide, bump_generation, use_action,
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
    let enclosures = frame.lookup_rows("ASCE 7", "GCpi");
    let wb = c.wind_building.clone();
    let on_commit = move |_| save.save_now();

    rsx! {
        style { {SHEET_CSS} }
        Page {
            title: "Wind (building)",
            subtitle: Some(format!("{asce} Ch. 26 to 30 for each block")),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            Pod { collapsible: true, stack: true, title: "Building wind",
                p { class: "muted", "Wind speed, exposure, Kzt and elevation are on Site criteria; the building is drawn in Drafting." }
                Inputs {
                    label { class: "field",
                        span { "Enclosure (Table 26.13-1)" }
                        select {
                            value: "{wb.enclosure}",
                            onchange: move |e| {
                                let v = e.value();
                                save.edit(|cr| cr.wind_building.enclosure = v);
                                bump_generation(generation);
                            },
                            for s in enclosures.iter() {
                                option { key: "{s}", value: "{s}", "{s.replace('_', \" \")}" }
                            }
                        }
                    }
                    label { class: "field",
                        span { "MWFRS method" }
                        select {
                            value: if wb.method == WindMethod::Directional { "directional" } else { "auto" },
                            onchange: move |e| {
                                let v = if e.value() == "directional" { WindMethod::Directional } else { WindMethod::Auto };
                                save.edit(|cr| cr.wind_building.method = v);
                                bump_generation(generation);
                            },
                            option { value: "auto", "Envelope (Ch. 28) where low-rise, else directional" }
                            option { value: "directional", "Directional (Ch. 27) everywhere" }
                        }
                    }
                    EngineerInput {
                        label: "C&C effective wind area", unit: "ft²", value: Some(wb.cc_area_ft2),
                        on_value: move |v: Option<f64>| if let Some(v) = v {
                            save.edit(|cr| cr.wind_building.cc_area_ft2 = v.max(1.0));
                            bump_generation(generation);
                        },
                    }
                }
            }
        }
        Page { title: "Sheet",
            match sheet {
                None => rsx! { EmptyState { message: "Enter the building to see wind pressures." } },
                Some(s) => rsx! {
                    if !s.notes.is_empty() {
                        Banner { tone: Tone::Warn, message: s.notes.join(" ") }
                    }
                    for v in s.views.iter() {
                        Pod { collapsible: true, stack: true, key: "{v.id}", title: v.title.clone(),
                            Wide {
                                SketchView { sketch: v.sketch.clone(), on_pick: move |_: String| {} }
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
