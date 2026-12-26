use dioxus::prelude::*;
use ses_ui::{Ribbon, RibbonGroup, RibbonLink, Stage, Suite, is_active_path, project_path, use_principal, use_route_path};

/// Ribbon for the planning pages outside a project.
#[component]
pub fn PlanningFrame(children: Element) -> Element {
    let me = use_principal();
    let path = use_route_path();
    let mut library: Vec<(&str, &str, &str)> = vec![("/planning", "Templates", "template")];
    if me.can_create_projects() {
        library.push(("/planning/new", "New planned project", "plus"));
    }
    let mine: Vec<(&str, &str, &str)> = vec![("/planning/my-work", "My work", "tasks"), ("/planning/review", "Review desk", "review")];
    let all: Vec<String> = library
        .iter()
        .chain(mine.iter())
        .map(|(to, _, _)| to.to_string())
        .collect();
    rsx! {
        Suite { rail: true,
            ribbon: rsx! {
                Ribbon {
                    RibbonGroup { label: "Work",
                        for (to, label, icon) in mine.iter() {
                            RibbonLink { key: "{to}", to: to.to_string(), label: label.to_string(), icon: *icon, active: is_active_path(&path, to, &all) }
                        }
                    }
                    RibbonGroup { label: "Playbook",
                        for (to, label, icon) in library.iter() {
                            RibbonLink { key: "{to}", to: to.to_string(), label: label.to_string(), icon: *icon, active: is_active_path(&path, to, &all) }
                        }
                    }
                }
            },
            Stage { {children} }
        }
    }
}

/// A project's plan, with the person's own work and reviews an icon away.
#[component]
pub fn PlanFrame(project: ReadSignal<String>, children: Element) -> Element {
    rsx! {
        Suite { rail: true,
            ribbon: rsx! {
                Ribbon {
                    RibbonGroup { label: "Plan",
                        RibbonLink { to: project_path(&project(), "plan"), label: "Plan", icon: "plan", active: true }
                        RibbonLink { to: "/planning/my-work", label: "My work", icon: "tasks" }
                        RibbonLink { to: "/planning/review", label: "Review desk", icon: "review" }
                    }
                }
            },
            Stage { {children} }
        }
    }
}
