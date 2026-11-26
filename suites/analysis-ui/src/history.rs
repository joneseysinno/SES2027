//! Analysis home: the calculators this person may run and saved runs. The
//! same screen serves the global Analysis page and a project's Engineering
//! department; inside a project the project is fixed.

use dioxus::prelude::*;
use ses_ui::{
    Banner, Card, ClickableRow, PageHeader, PersonName, ProjectSelect, Tone, show, stamp, use_get,
    use_get_when, use_principal, use_project_scope,
};

use suite_analysis::client;
use suite_analysis::dto::*;

use super::{calculator_path, run_path};

#[component]
pub fn AnalysisPage() -> Element {
    rsx! { AnalysisHome {} }
}

/// Engineering home inside a project.
#[component]
pub fn ProjectEngineeringPage(id: ReadSignal<String>) -> Element {
    let _ = id;
    rsx! { AnalysisHome {} }
}

#[component]
fn AnalysisHome() -> Element {
    let me = use_principal();
    let nav = navigator();
    let scope = use_project_scope();
    let picked = use_signal(String::new);

    let calculators = use_get::<Vec<CalculatorInfo>>(client::calculators);
    let runs = use_get_when::<Vec<RunDto>>(move || {
        let project = match scope {
            Some(id) => id(),
            None => picked(),
        };
        (!project.is_empty()).then(|| client::project_runs(project))
    });

    let (title, subtitle) = match scope {
        Some(_) => (
            "Engineering",
            "Run a calculator and keep the result with this project",
        ),
        None => (
            "Analysis",
            "Run a calculator, keep the result with the project",
        ),
    };

    rsx! {
        PageHeader { title, subtitle }
        Banner { tone: Tone::Warn, message: REVIEW_NOTICE }
        if me.can_run_analysis() {
            div { class: "cols",
                {show(calculators, |list| rsx! {
                    for c in list.iter() {
                        Card { key: "{c.id}", title: c.name.clone(), note: c.description.clone(),
                            button { class: "btn primary",
                                onclick: {
                                    let path = calculator_path(scope, &c.id);
                                    move |_| { nav.push(path.clone()); }
                                },
                                "Open"
                            }
                        }
                    }
                })}
            }
        }
        Card { title: "Saved runs",
            ProjectSelect { value: picked, style: "max-width:420px" }
            {show(runs, |maybe| match maybe {
                None => rsx! { div { class: "empty", "Choose a project to see its runs." } },
                Some(list) => runs_table(list, scope),
            })}
        }
    }
}

fn runs_table(list: &[RunDto], scope: Option<ReadSignal<String>>) -> Element {
    if list.is_empty() {
        return rsx! { div { class: "empty", "No runs saved for this project." } };
    }
    rsx! {
        table {
            thead { tr { th { "When" } th { "Title" } th { "Calculator" } th { "Result" } th { "By" } } }
            tbody {
                for r in list.iter() {
                    ClickableRow { key: "{r.id}", to: run_path(scope, &r.id.to_string()),
                        td { "{stamp(r.created_at)}" }
                        td { "{r.title}" }
                        td { "{r.calculator_name} v{r.version}" }
                        td { {summary(r)} }
                        td { PersonName { id: r.author } }
                    }
                }
            }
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
