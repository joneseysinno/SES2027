//! Crane pad calculator workbench: inputs on the left page, result on the right.

use dioxus::prelude::*;
use suite_analysis::crane_pad::{CranePadInput, CranePadResult, ID, evaluate_crane_pad};
use ses_ports::NodeRef;
use ses_ui::{
    Banner, Button, Commands, EmptyState, Fields, KeyValue, NumberField, Page, Pod, ProjectSelect,
    TextInput, Tone, use_action, use_api, use_project_scope,
};
use suite_analysis::client;
use suite_analysis::dto::*;
use suite_analysis::parse_crane_pad;

use super::run_path;

/// Two-page workbench for the crane pad check. When `seed` is a saved run, the
/// fields start from that run; after the person edits them, the result page
/// shows the live preview instead of the stored result.
#[component]
pub fn CranePadWorkbench(seed: Option<RunDto>) -> Element {
    let api = use_api();
    let nav = navigator();
    let action = use_action();
    let scope = use_project_scope();

    let picked = use_signal(String::new);
    let mut title = use_signal(String::new);
    let mut reaction = use_signal(String::new);
    let mut length = use_signal(String::new);
    let mut width = use_signal(String::new);
    let mut allowable = use_signal(String::new);
    let mut self_weight = use_signal(|| "0".to_string());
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
        if let Ok(input) = serde_json::from_value::<CranePadInput>(run.input.clone()) {
            title.set(run.title.clone());
            reaction.set(input.outrigger_reaction_kips.to_string());
            length.set(input.pad_length_ft.to_string());
            width.set(input.pad_width_ft.to_string());
            allowable.set(input.allowable_pressure_psf.to_string());
            self_weight.set(input.pad_self_weight_kips.to_string());
        }
        edited.set(false);
        seeded_from.set(Some(id));
    });

    // Once the person changes a seeded field, switch the result to the live preview.
    let seed_for_edit = seed.clone();
    use_effect(move || {
        let _ = (
            reaction(),
            length(),
            width(),
            allowable(),
            self_weight(),
            title(),
        );
        let Some(run) = seed_for_edit.clone() else {
            return;
        };
        if seeded_from().as_deref() != Some(&run.id.to_string()) {
            return;
        }
        if edited() {
            return;
        }
        let Ok(input) = serde_json::from_value::<CranePadInput>(run.input.clone()) else {
            return;
        };
        let changed = reaction() != input.outrigger_reaction_kips.to_string()
            || length() != input.pad_length_ft.to_string()
            || width() != input.pad_width_ft.to_string()
            || allowable() != input.allowable_pressure_psf.to_string()
            || self_weight() != input.pad_self_weight_kips.to_string()
            || title() != run.title;
        if changed {
            edited.set(true);
        }
    });

    let parsed = parse_crane_pad(
        &reaction(),
        &length(),
        &width(),
        &allowable(),
        &self_weight(),
    );
    let preview = parsed
        .as_ref()
        .ok()
        .map(|i| evaluate_crane_pad(i).map_err(|e| e.to_string()));

    let stored_result = seed
        .as_ref()
        .and_then(|r| serde_json::from_value::<CranePadResult>(r.result.clone()).ok());

    let save = {
        let api = api.clone();
        let parsed = parsed.clone();
        move |_| {
            let api = api.clone();
            let project = match scope {
                Some(id) => id(),
                None => picked(),
            };
            let Ok(project_id) = project.parse::<NodeRef>() else {
                return action.fail("Choose the project this run belongs to.");
            };
            let Ok(input) = parsed.clone() else {
                return action.fail("Fill in the inputs first.");
            };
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

    let show_stored = seed.is_some() && !edited();

    rsx! {
        Page {
            title: "Crane pad bearing check",
            subtitle: subtitle.unwrap_or_else(|| {
                "Outrigger reaction over pad area, against allowable ground pressure".into()
            }),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            Pod { title: "Inputs",
                Fields {
                    NumberField { label: "Outrigger reaction (kips)", value: reaction }
                    NumberField { label: "Allowable pressure (psf)", value: allowable }
                    NumberField { label: "Pad length (ft)", value: length }
                    NumberField { label: "Pad width (ft)", value: width }
                    NumberField { label: "Pad self weight (kips)", value: self_weight }
                }
            }
            Pod {
                title: "Save this run",
                note: "The server recomputes the result when you save, and keeps its own answer.".to_string(),
                Fields {
                    ProjectSelect { value: picked, active_only: true }
                    TextInput { label: "Title", value: title, placeholder: "Pad A, 3rd pick" }
                }
                Commands {
                    Button {
                        primary: true,
                        disabled: parsed.is_err(),
                        busy: action.busy(),
                        onclick: save,
                        "Save run to project"
                    }
                }
            }
        }
        Page { title: "Result",
            Pod { title: "Result",
                if show_stored {
                    match stored_result {
                        Some(result) => rsx! { CranePadResultView { result } },
                        None => rsx! { EmptyState { message: "Could not read the stored result." } },
                    }
                } else {
                    match preview {
                        None => rsx! { EmptyState { message: "Enter the inputs to see the check." } },
                        Some(Err(e)) => rsx! { Banner { tone: Tone::Bad, message: e } },
                        Some(Ok(result)) => rsx! { CranePadResultView { result } },
                    }
                }
            }
        }
    }
}

#[component]
pub fn CranePadResultView(result: CranePadResult) -> Element {
    let verdict_class = if result.passes {
        "result-pass"
    } else {
        "result-fail"
    };
    let verdict = if result.passes { "PASSES" } else { "FAILS" };
    rsx! {
        div { class: "verdict",
            span { class: "{verdict_class}", "{verdict}" }
            span { class: "muted", "  demand/capacity {result.demand_capacity_ratio:.2}" }
        }
        KeyValue { rows: vec![
            ("Contact area".into(), format!("{:.1} sf", result.area_sf)),
            ("Total load".into(), format!("{:.1} kips", result.total_load_kips)),
            ("Applied pressure".into(), format!("{:.0} psf", result.applied_pressure_psf)),
            ("Smallest square pad".into(), format!("{:.2} ft per side", result.min_square_pad_side_ft)),
        ] }
        h3 { style: "margin-top:14px", "Assumptions" }
        ul { class: "muted assumptions",
            for a in result.assumptions.iter() {
                li { "{a}" }
            }
        }
    }
}
