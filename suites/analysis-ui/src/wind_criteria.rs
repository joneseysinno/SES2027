//! Wind (building): enclosure, method and C&C effective area, then the
//! sheet of velocity pressure, MWFRS wind shear (envelope Ch. 28 or
//! directional Ch. 27) and components and cladding pressures per block.

use dioxus::prelude::*;
use ses_calc_ui::SketchView;
use ses_criteria::{WindMethod, evaluate_wind_building};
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
                        label: "C&C effective wind area", unit: "ft²", value: Some(wb.cc_area_ft2),
                        uses: save.uses("/wind_building/cc_area_ft2"),
                        on_value: move |v: Option<f64>| if let Some(v) = v {
                            save.edit(|cr| cr.wind_building.cc_area_ft2 = v.max(1.0));
                            bump_generation(generation);
                        },
                    }
                }
            }
        }
        super::result_views::ResultsPage { method: ses_criteria::WIND_BUILDING_ID.to_string(), title: "Sheet",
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
