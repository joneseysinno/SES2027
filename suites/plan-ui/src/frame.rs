use dioxus::prelude::*;
use ses_ui::{Ribbon, RibbonGroup, RibbonLink, Stage, Suite, is_active_path, use_principal, use_route_path};

/// Ribbon for the planning pages outside a project.
#[component]
pub fn PlanningFrame(children: Element) -> Element {
    let me = use_principal();
    let path = use_route_path();
    let mut library: Vec<(&str, &str)> = vec![("/planning", "Templates")];
    if me.can_create_projects() {
        library.push(("/planning/new", "New planned project"));
    }
    let mine: Vec<(&str, &str)> = vec![("/planning/my-work", "My work"), ("/planning/review", "Review desk")];
    let all: Vec<String> = library
        .iter()
        .chain(mine.iter())
        .map(|(to, _)| to.to_string())
        .collect();
    rsx! {
        Suite {
            ribbon: rsx! {
                Ribbon {
                    RibbonGroup { label: "Work",
                        for (to, label) in mine.iter() {
                            RibbonLink { key: "{to}", to: to.to_string(), label: label.to_string(), active: is_active_path(&path, to, &all) }
                        }
                    }
                    RibbonGroup { label: "Playbook",
                        for (to, label) in library.iter() {
                            RibbonLink { key: "{to}", to: to.to_string(), label: label.to_string(), active: is_active_path(&path, to, &all) }
                        }
                    }
                }
            },
            Stage { {children} }
        }
    }
}
