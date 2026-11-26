use dioxus::prelude::*;
use ses_calc::crane_pad::{CranePadResult, ID, evaluate_crane_pad};
use ses_ports::NodeRef;
use ses_ui::{
    Banner, Card, EmptyState, KeyValue, NumberField, PageHeader, ProjectSelect, TextInput, Tone,
    use_action, use_api, use_project_scope,
};
use suite_analysis::client;
use suite_analysis::dto::*;
use suite_analysis::parse_crane_pad;

use super::run_path;

#[component]
pub fn CranePadScreen() -> Element {
    let api = use_api();
    let nav = navigator();
    let action = use_action();
    // Inside a project the project comes from the scope (and follows the
    // route); otherwise the person picks one.
    let scope = use_project_scope();
    let picked = use_signal(String::new);
    let title = use_signal(String::new);
    let reaction = use_signal(String::new);
    let length = use_signal(String::new);
    let width = use_signal(String::new);
    let allowable = use_signal(String::new);
    let self_weight = use_signal(|| "0".to_string());

    // The live preview runs the same calculator the server will run on save.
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

    rsx! {
        PageHeader { title: "Crane pad bearing check", subtitle: "Outrigger reaction over pad area, against allowable ground pressure" }
        Banner { tone: Tone::Warn, message: REVIEW_NOTICE }
        {action.error()}
        div { class: "cols",
            Card { title: "Inputs",
                div { class: "form-row",
                    NumberField { label: "Outrigger reaction (kips)", value: reaction }
                    NumberField { label: "Allowable pressure (psf)", value: allowable }
                    NumberField { label: "Pad length (ft)", value: length }
                    NumberField { label: "Pad width (ft)", value: width }
                    NumberField { label: "Pad self weight (kips)", value: self_weight }
                }
            }
            Card { title: "Result",
                match preview {
                    None => rsx! { EmptyState { message: "Enter the inputs to see the check." } },
                    Some(Err(e)) => rsx! { Banner { tone: Tone::Bad, message: e } },
                    Some(Ok(result)) => rsx! { CranePadResultView { result } },
                }
            }
        }
        Card { title: "Save this run", note: "The server recomputes the result when you save, and keeps its own answer.",
            div { class: "form-row",
                ProjectSelect { value: picked, active_only: true }
                TextInput { label: "Title", value: title, placeholder: "Pad A, 3rd pick" }
            }
            button { class: "btn primary", disabled: parsed.is_err() || action.busy(), onclick: save, "Save run to project" }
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
