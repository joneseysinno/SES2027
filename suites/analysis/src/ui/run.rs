use dioxus::prelude::*;
use ses_calc::crane_pad::{CranePadInput, CranePadResult, ID as CRANE_PAD};
use ses_ui::{person_name, show, stamp, use_api, use_directory, Banner, PageHeader};

use super::crane_pad::CranePadResultView;
use crate::dto::*;

#[component]
pub fn RunPage(id: ReadSignal<String>) -> Element {
    let api = use_api();
    let directory = use_directory();
    let run = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let id = id();
            async move { api.get::<RunDto>(&format!("/api/analysis/runs/{id}")).await }
        })
    };

    rsx! {
        {show(run, |r| rsx! {
            PageHeader {
                title: r.title.clone(),
                subtitle: format!(
                    "{} v{} · {} · {}",
                    r.calculator_name, r.version, person_name(&directory, &r.author), stamp(r.created_at)
                ),
            }
            Banner { kind: "warn", message: REVIEW_NOTICE }
            div { class: "cols",
                div { class: "card",
                    h2 { "Inputs" }
                    {inputs_view(r)}
                }
                div { class: "card",
                    h2 { "Result (computed by the server)" }
                    {result_view(r)}
                }
            }
        })}
    }
}

fn inputs_view(run: &RunDto) -> Element {
    if run.calculator == CRANE_PAD {
        if let Ok(i) = serde_json::from_value::<CranePadInput>(run.input.clone()) {
            return rsx! {
                div { class: "kv",
                    div { class: "k", "Outrigger reaction" } div { "{i.outrigger_reaction_kips} kips" }
                    div { class: "k", "Pad length" } div { "{i.pad_length_ft} ft" }
                    div { class: "k", "Pad width" } div { "{i.pad_width_ft} ft" }
                    div { class: "k", "Allowable pressure" } div { "{i.allowable_pressure_psf} psf" }
                    div { class: "k", "Pad self weight" } div { "{i.pad_self_weight_kips} kips" }
                }
            };
        }
    }
    rsx! { pre { class: "mono", "{serde_json::to_string_pretty(&run.input).unwrap_or_default()}" } }
}

fn result_view(run: &RunDto) -> Element {
    if run.calculator == CRANE_PAD {
        if let Ok(result) = serde_json::from_value::<CranePadResult>(run.result.clone()) {
            return rsx! { CranePadResultView { result } };
        }
    }
    rsx! { pre { class: "mono", "{serde_json::to_string_pretty(&run.result).unwrap_or_default()}" } }
}
