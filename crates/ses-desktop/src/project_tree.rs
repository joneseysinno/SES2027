//! The sidebar shown while a project is open: an icon bar of departments on
//! top, and under it a tree of that department's items for the project.

use dioxus::prelude::*;
use ses_ports::ProjectSection;
use ses_ui::{use_api, use_principal, Icon};
use suite_analysis::dto::{CalculatorInfo, RunDto};
use suite_invoice::dto::InvoiceSummary;
use suite_project::dto::{ProjectDetail, TaskStatus};

use crate::departments::departments;
use crate::routes::Route;

/// `project` and `section` come from the path; `path` is the full current
/// path, used to highlight the open item and to refresh the lists when the
/// person moves around (for example after saving a run).
#[component]
pub fn ProjectTree(project: ReadSignal<String>, section: ReadSignal<String>, path: ReadSignal<String>) -> Element {
    let me = use_principal();
    let api = use_api();
    let sections = departments(&me);

    let detail = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let id = project();
            let _ = path();
            async move { api.get::<ProjectDetail>(&format!("/api/project/projects/{id}")).await }
        })
    };
    let calculators = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let wanted = section() == "engineering";
            async move {
                if !wanted {
                    return Ok(Vec::new());
                }
                api.get::<Vec<CalculatorInfo>>("/api/analysis/calculators").await
            }
        })
    };
    let runs = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let wanted = section() == "engineering";
            let id = project();
            let _ = path();
            async move {
                if !wanted {
                    return Ok(Vec::new());
                }
                api.get::<Vec<RunDto>>(&format!("/api/analysis/projects/{id}/runs")).await
            }
        })
    };
    let invoices = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let wanted = section() == "billing";
            let id = project();
            let _ = path();
            async move {
                if !wanted {
                    return Ok(Vec::new());
                }
                api.get::<Vec<InvoiceSummary>>(&format!("/api/invoice/invoices?project={id}")).await
            }
        })
    };

    let id = project();
    let current = path();
    let active = section();
    let title = match &*detail.read() {
        Some(Ok(d)) => format!("{} · {}", d.project.code, d.project.name),
        _ => "Project".to_string(),
    };
    let base = format!("/projects/{id}");

    rsx! {
        div { class: "icon-bar",
            for s in sections.iter() {
                SectionIcon { key: "{s.id}", section: s.clone(), project: id.clone(), active: s.id == active }
            }
        }
        div { class: "tree",
            Link { to: Route::Home {}, class: "tree-back",
                Icon { name: "home", size: 14 }
                "Home"
            }
            div { class: "tree-project", title: "{title}", "{title}" }

            match active.as_str() {
                "overview" => rsx! {
                    Leaf { to: base.clone(), label: "Summary", depth: 0, current: current.clone() }
                    {
                        let (open, total) = match &*detail.read() {
                            Some(Ok(d)) => (
                                d.tasks.iter().filter(|t| t.status != TaskStatus::Done).count(),
                                d.tasks.len(),
                            ),
                            _ => (0, 0),
                        };
                        rsx! {
                            Leaf { to: format!("{base}/tasks"), label: format!("Tasks ({open} open of {total})"), depth: 0, current: current.clone() }
                        }
                    }
                    if let Some(Ok(d)) = &*detail.read() {
                        for t in d.tasks.iter() {
                            Leaf {
                                key: "{t.id}",
                                to: format!("{base}/tasks"),
                                label: t.name.clone(),
                                depth: 1,
                                current: String::new(),
                                done: t.status == TaskStatus::Done,
                            }
                        }
                    }
                    {
                        let members = match &*detail.read() {
                            Some(Ok(d)) => d.members.len(),
                            _ => 0,
                        };
                        rsx! {
                            Leaf { to: format!("{base}/team"), label: format!("Team ({members})"), depth: 0, current: current.clone() }
                        }
                    }
                    Leaf { to: format!("{base}/time"), label: "Time", depth: 0, current: current.clone() }
                    Leaf { to: format!("{base}/activity"), label: "Activity", depth: 0, current: current.clone() }
                },
                "engineering" => rsx! {
                    Leaf { to: format!("{base}/engineering"), label: "Engineering home", depth: 0, current: current.clone() }
                    if me.can_run_analysis() {
                        div { class: "tree-group", "Calculators" }
                        if let Some(Ok(list)) = &*calculators.read() {
                            for c in list.iter() {
                                Leaf {
                                    key: "{c.id}",
                                    to: format!("{base}/engineering/{}", c.id),
                                    label: c.name.clone(),
                                    depth: 1,
                                    current: current.clone(),
                                }
                            }
                        }
                    }
                    div { class: "tree-group", "Saved runs" }
                    match &*runs.read() {
                        Some(Ok(list)) if list.is_empty() => rsx! { div { class: "tree-empty", "None yet" } },
                        Some(Ok(list)) => rsx! {
                            for r in list.iter() {
                                Leaf {
                                    key: "{r.id}",
                                    to: format!("{base}/engineering/runs/{}", r.id),
                                    label: if r.title.is_empty() { r.calculator_name.clone() } else { r.title.clone() },
                                    depth: 1,
                                    current: current.clone(),
                                }
                            }
                        },
                        Some(Err(_)) => rsx! { div { class: "tree-empty", "Could not load runs" } },
                        None => rsx! { div { class: "tree-empty", "Loading…" } },
                    }
                },
                "billing" => rsx! {
                    Leaf { to: format!("{base}/billing"), label: "All invoices", depth: 0, current: current.clone() }
                    Leaf { to: format!("{base}/billing/rate"), label: "Hourly rate", depth: 0, current: current.clone() }
                    div { class: "tree-group", "Invoices" }
                    match &*invoices.read() {
                        Some(Ok(list)) if list.is_empty() => rsx! { div { class: "tree-empty", "None yet" } },
                        Some(Ok(list)) => rsx! {
                            for i in list.iter() {
                                Leaf {
                                    key: "{i.id}",
                                    to: format!("{base}/billing/invoices/{}", i.id),
                                    label: format!(
                                        "{} ({})",
                                        i.number.clone().unwrap_or_else(|| "Draft".to_string()),
                                        i.status.label()
                                    ),
                                    depth: 1,
                                    current: current.clone(),
                                }
                            }
                        },
                        Some(Err(_)) => rsx! { div { class: "tree-empty", "Could not load invoices" } },
                        None => rsx! { div { class: "tree-empty", "Loading…" } },
                    }
                },
                other => {
                    let label = sections
                        .iter()
                        .find(|s| s.id == other)
                        .map(|s| s.label.clone())
                        .unwrap_or_else(|| other.to_string());
                    rsx! {
                        Leaf { to: format!("{base}/{other}"), label, depth: 0, current: current.clone() }
                        div { class: "tree-empty", "Nothing here yet" }
                    }
                }
            }
        }
    }
}

#[component]
fn SectionIcon(section: ProjectSection, project: String, active: bool) -> Element {
    rsx! {
        Link {
            to: section.path(&project),
            class: if active { "icon-btn active" } else { "icon-btn" },
            title: "{section.label}",
            Icon { name: section.icon.clone() }
        }
    }
}

/// One row of the tree. `depth` indents it; `current` is the open path, and
/// the row is highlighted when it equals the row's own path.
#[component]
fn Leaf(to: String, label: String, depth: u8, current: String, done: Option<bool>) -> Element {
    let mut class = format!("tree-row d{depth}");
    if to == current {
        class.push_str(" active");
    }
    if done.unwrap_or(false) {
        class.push_str(" done");
    }
    rsx! {
        Link { to: to.clone(), class: "{class}", title: "{label}", "{label}" }
    }
}