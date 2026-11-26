//! The analysis suite's screens inside a project (the Engineering department).

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{person_name, show, stamp, use_api, use_directory, use_principal, Banner, PageHeader};

use super::history::summary;
use super::run::RunPage;
use crate::dto::*;

/// Engineering home: the calculators this person may run and the project's
/// saved runs.
#[component]
pub fn ProjectEngineeringPage(id: ReadSignal<String>) -> Element {
    let api = use_api();
    let me = use_principal();
    let nav = navigator();
    let directory = use_directory();

    let calculators = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<CalculatorInfo>>("/api/analysis/calculators").await }
        })
    };
    let runs = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let id = id();
            async move { api.get::<Vec<RunDto>>(&format!("/api/analysis/projects/{id}/runs")).await }
        })
    };

    rsx! {
        PageHeader { title: "Engineering", subtitle: "Run a calculator and keep the result with this project" }
        Banner { kind: "warn", message: REVIEW_NOTICE }
        if me.can_run_analysis() {
            div { class: "cols",
                {show(calculators, |list| rsx! {
                    for c in list.iter() {
                        div { key: "{c.id}", class: "card",
                            h2 { "{c.name}" }
                            div { class: "muted", style: "margin-bottom:10px", "{c.description}" }
                            button { class: "btn primary",
                                onclick: {
                                    let calc = c.id.clone();
                                    move |_| { nav.push(format!("/projects/{}/engineering/{calc}", id())); }
                                },
                                "Open"
                            }
                        }
                    }
                })}
            }
        }
        div { class: "card",
            h2 { "Saved runs" }
            {show(runs, |list| {
                if list.is_empty() {
                    return rsx! { div { class: "empty", "No runs saved for this project." } };
                }
                rsx! {
                    table {
                        thead { tr { th { "When" } th { "Title" } th { "Calculator" } th { "Result" } th { "By" } } }
                        tbody {
                            for r in list.iter() {
                                tr { key: "{r.id}", class: "clickable",
                                    onclick: {
                                        let run: NodeRef = r.id;
                                        move |_| { nav.push(format!("/projects/{}/engineering/runs/{run}", id())); }
                                    },
                                    td { "{stamp(r.created_at)}" }
                                    td { "{r.title}" }
                                    td { "{r.calculator_name} v{r.version}" }
                                    td { {summary(r)} }
                                    td { "{person_name(&directory, &r.author)}" }
                                }
                            }
                        }
                    }
                }
            })}
        }
    }
}

/// One saved run, shown with the project tree beside it.
#[component]
pub fn ProjectRunPage(id: ReadSignal<String>, run: ReadSignal<String>) -> Element {
    let _ = id;
    rsx! { RunPage { id: run } }
}
