use dioxus::prelude::*;
use ses_calc::crane_pad::{CranePadInput, CranePadResult, ID as CRANE_PAD};
use ses_ui::{
    Banner, Card, KeyValue, PageHeader, Tone, person_name, show, stamp, use_directory, use_get,
};

use suite_analysis::client;
use suite_analysis::dto::*;

use super::crane_pad::CranePadResultView;

#[component]
pub fn RunPage(id: ReadSignal<String>) -> Element {
    let directory = use_directory();
    let run = use_get::<RunDto>(move || client::run(id()));

    rsx! {
        {show(run, |r| rsx! {
            PageHeader {
                title: r.title.clone(),
                subtitle: format!(
                    "{} v{} · {} · {}",
                    r.calculator_name, r.version, person_name(&directory, &r.author), stamp(r.created_at)
                ),
            }
            Banner { tone: Tone::Warn, message: REVIEW_NOTICE }
            div { class: "cols",
                Card { title: "Inputs", {inputs_view(r)} }
                Card { title: "Result (computed by the server)", {result_view(r)} }
            }
        })}
    }
}

/// One saved run, shown with the project tree beside it.
#[component]
pub fn ProjectRunPage(id: ReadSignal<String>, run: ReadSignal<String>) -> Element {
    let _ = id;
    rsx! { RunPage { id: run } }
}

fn inputs_view(run: &RunDto) -> Element {
    if run.calculator == CRANE_PAD {
        if let Ok(i) = serde_json::from_value::<CranePadInput>(run.input.clone()) {
            return rsx! {
                KeyValue { rows: vec![
                    ("Outrigger reaction".into(), format!("{} kips", i.outrigger_reaction_kips)),
                    ("Pad length".into(), format!("{} ft", i.pad_length_ft)),
                    ("Pad width".into(), format!("{} ft", i.pad_width_ft)),
                    ("Allowable pressure".into(), format!("{} psf", i.allowable_pressure_psf)),
                    ("Pad self weight".into(), format!("{} kips", i.pad_self_weight_kips)),
                ] }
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
