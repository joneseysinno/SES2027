use dioxus::prelude::*;

use crate::{use_project_scope, use_projects};

use super::Field;

/// Pick a project. Inside a project (see [`crate::use_project_scope`]) it
/// renders nothing, because the project is already fixed.
#[component]
pub fn ProjectSelect(
    mut value: Signal<String>,
    #[props(default)] active_only: bool,
    #[props(default = "Project".to_string())] label: String,
    style: Option<String>,
    on_change: Option<EventHandler<String>>,
) -> Element {
    let scope = use_project_scope();
    let projects = use_projects();
    if scope.is_some() {
        return rsx! {};
    }
    rsx! {
        Field { label, style,
            select { value: "{value}",
                onchange: move |e| {
                    value.set(e.value());
                    if let Some(handler) = on_change {
                        handler.call(e.value());
                    }
                },
                option { value: "", "Select a project…" }
                if let Some(Ok(list)) = &*projects.read() {
                    for p in list.iter().filter(|p| !active_only || p.is_active()) {
                        option { key: "{p.id}", value: "{p.id}", "{p.code} · {p.name}" }
                    }
                }
            }
        }
    }
}
