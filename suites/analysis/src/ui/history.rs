use dioxus::prelude::*;
use ses_ports::{NodeRef, ProjectSummary};
use ses_ui::{show, stamp, use_api, use_directory, person_name, use_principal, Banner, PageHeader};

use crate::dto::*;

#[component]
pub fn AnalysisPage() -> Element {
    let api = use_api();
    let me = use_principal();
    let nav = navigator();
    let directory = use_directory();
    let mut project = use_signal(String::new);

    let calculators = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<CalculatorInfo>>("/api/analysis/calculators").await }
        })
    };
    let projects = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<ProjectSummary>>("/api/project/projects").await }
        })
    };
    let runs = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let picked = project();
            async move {
                if picked.is_empty() {
                    return Ok(None);
                }
                api.get::<Vec<RunDto>>(&format!("/api/analysis/projects/{picked}/runs")).await.map(Some)
            }
        })
    };

    rsx! {
        PageHeader { title: "Analysis", subtitle: "Run a calculator, keep the result with the project" }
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
                                    let id = c.id.clone();
                                    move |_| { nav.push(format!("/analysis/{id}")); }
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
            label { class: "field", style: "max-width:420px", span { "Project" }
                select { value: "{project}", onchange: move |e| project.set(e.value()),
                    option { value: "", "Select a project…" }
                    if let Some(Ok(list)) = &*projects.read() {
                        for p in list.iter() {
                            option { key: "{p.id}", value: "{p.id}", "{p.code} · {p.name}" }
                        }
                    }
                } }
            {show(runs, |maybe| match maybe {
                None => rsx! { div { class: "empty", "Choose a project to see its runs." } },
                Some(list) if list.is_empty() => rsx! { div { class: "empty", "No runs saved for this project." } },
                Some(list) => rsx! {
                    table {
                        thead { tr { th { "When" } th { "Title" } th { "Calculator" } th { "Result" } th { "By" } } }
                        tbody {
                            for r in list.iter() {
                                tr { key: "{r.id}", class: "clickable",
                                    onclick: {
                                        let id: NodeRef = r.id;
                                        move |_| { nav.push(format!("/analysis/runs/{id}")); }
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
                },
            })}
        }
    }
}

/// One-line result for the history table.
pub(super) fn summary(run: &RunDto) -> Element {
    match run.result.get("passes").and_then(|v| v.as_bool()) {
        Some(true) => rsx! { span { class: "result-pass", "Pass" } " DCR {ratio(run)}" },
        Some(false) => rsx! { span { class: "result-fail", "Fail" } " DCR {ratio(run)}" },
        None => rsx! { span { class: "muted", "see run" } },
    }
}

fn ratio(run: &RunDto) -> String {
    run.result
        .get("demand_capacity_ratio")
        .and_then(|v| v.as_f64())
        .map(|r| format!("{r:.2}"))
        .unwrap_or_default()
}
