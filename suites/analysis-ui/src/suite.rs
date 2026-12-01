//! The analysis suite frame: a ribbon of calculators and saved runs, and a
//! stage that shows the selected calculator beside its result.

use dioxus::prelude::*;
use ses_ui::{
    Banner, EmptyState, Page, ProjectSelect, RequireRole, Ribbon, RibbonGroup, RibbonLink, Stage,
    Suite, Tone, show, use_get, use_get_when, use_principal, use_project_scope,
};

use suite_analysis::client;
use suite_analysis::dto::*;

use super::crane_pad::CranePadWorkbench;
use super::design_criteria::DesignCriteriaWorkbench;
use super::retaining_wall::RetainingWallWorkbench;
use super::wood_diaphragm::WoodDiaphragmWorkbench;
use super::{calculator_path, run_path};

/// What the route asked for.
#[derive(Clone, PartialEq)]
pub(crate) enum Selection {
    /// Engineering / Analysis home: nothing open yet.
    None,
    /// A calculator by id.
    Calculator(String),
    /// A saved run by id.
    Run(String),
}

/// Global Analysis home.
#[component]
pub fn AnalysisPage() -> Element {
    rsx! { AnalysisSuite { selection: Selection::None } }
}

/// Engineering home inside a project.
#[component]
pub fn ProjectEngineeringPage(id: ReadSignal<String>) -> Element {
    let _ = id;
    rsx! { AnalysisSuite { selection: Selection::None } }
}

/// One calculator's screen.
#[component]
pub fn CalculatorPage(calculator: ReadSignal<String>) -> Element {
    let selection = Selection::Calculator(calculator());
    rsx! { AnalysisSuite { selection } }
}

/// The same screen inside a project.
#[component]
pub fn ProjectCalculatorPage(id: ReadSignal<String>, calculator: ReadSignal<String>) -> Element {
    let _ = id;
    let selection = Selection::Calculator(calculator());
    rsx! { AnalysisSuite { selection } }
}

/// A saved run.
#[component]
pub fn RunPage(id: ReadSignal<String>) -> Element {
    let selection = Selection::Run(id());
    rsx! { AnalysisSuite { selection } }
}

/// One saved run inside a project.
#[component]
pub fn ProjectRunPage(id: ReadSignal<String>, run: ReadSignal<String>) -> Element {
    let _ = id;
    let selection = Selection::Run(run());
    rsx! { AnalysisSuite { selection } }
}

#[component]
fn AnalysisSuite(selection: Selection) -> Element {
    let me = use_principal();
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

    let selection_for_fetch = selection.clone();
    let run = use_get_when::<RunDto>(move || match &selection_for_fetch {
        Selection::Run(id) => Some(client::run(id.clone())),
        _ => None,
    });

    let active_calculator = match &selection {
        Selection::Calculator(id) => Some(id.clone()),
        Selection::Run(_) => match &*run.read() {
            Some(Ok(Some(r))) => Some(r.calculator.clone()),
            _ => None,
        },
        Selection::None => None,
    };
    let active_run = match &selection {
        Selection::Run(id) => Some(id.clone()),
        _ => None,
    };

    rsx! {
        Suite {
            ribbon: rsx! {
                Ribbon {
                    if me.can_run_analysis() {
                        RibbonGroup { label: "Calculators",
                            {show(calculators, |list| rsx! {
                                for c in list.iter() {
                                    RibbonLink {
                                        key: "{c.id}",
                                        to: calculator_path(scope, &c.id),
                                        label: c.name.clone(),
                                        active: active_calculator.as_deref() == Some(c.id.as_str()),
                                    }
                                }
                            })}
                        }
                    }
                    RibbonGroup { label: "Saved runs",
                        ProjectSelect { value: picked, style: "max-width:220px".to_string() }
                        match &*runs.read() {
                            Some(Ok(None)) => rsx! { span { class: "muted", "Choose a project" } },
                            Some(Ok(Some(list))) if list.is_empty() => rsx! { span { class: "muted", "None yet" } },
                            Some(Ok(Some(list))) => rsx! {
                                for r in list.iter() {
                                    RibbonLink {
                                        key: "{r.id}",
                                        to: run_path(scope, &r.id.to_string()),
                                        label: if r.title.is_empty() { r.calculator_name.clone() } else { r.title.clone() },
                                        active: active_run.as_deref() == Some(&r.id.to_string()),
                                    }
                                }
                            },
                            Some(Err(_)) => rsx! { span { class: "muted", "Could not load runs" } },
                            None => rsx! { span { class: "muted", "Loading…" } },
                        }
                    }
                }
            },
            Stage {
                match &selection {
                    Selection::None => rsx! {
                        Page {
                            title: if scope.is_some() { "Engineering" } else { "Analysis" },
                            subtitle: "Choose a calculator from the ribbon".to_string(),
                            notices: rsx! { Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() } },
                            EmptyState { message: "Open a calculator to run a check, or pick a saved run." }
                        }
                    },
                    Selection::Calculator(id) => rsx! {
                        RequireRole { allowed: me.can_run_analysis(), message: "Only engineers can run analyses.",
                            {workbench_for(id, None)}
                        }
                    },
                    Selection::Run(_) => rsx! {
                        {show(run, |maybe| match maybe {
                            None => rsx! { EmptyState { message: "Loading run…" } },
                            Some(r) => workbench_for(&r.calculator, Some(r)),
                        })}
                    },
                }
            }
        }
    }
}

fn workbench_for(calculator: &str, seeded: Option<&RunDto>) -> Element {
    match calculator {
        ses_criteria::ID => {
            rsx! { DesignCriteriaWorkbench {} }
        }
        suite_analysis::crane_pad::ID => {
            let seed = seeded.cloned();
            rsx! { CranePadWorkbench { seed } }
        }
        suite_analysis::retaining_wall::ID => {
            let seed = seeded.cloned();
            rsx! { RetainingWallWorkbench { seed } }
        }
        suite_analysis::wood_diaphragm::ID => {
            let seed = seeded.cloned();
            rsx! { WoodDiaphragmWorkbench { seed } }
        }
        other => rsx! {
            Page { title: "Unknown calculator",
                notices: rsx! {
                    Banner { tone: Tone::Bad, message: format!("There is no screen for '{other}'.") }
                },
                EmptyState { message: "Pick another calculator from the ribbon." }
            }
            Page { title: "Result",
                EmptyState { message: "Nothing to show." }
            }
        },
    }
}
