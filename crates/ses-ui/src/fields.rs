//! Form fields that write straight into a parent's signal, so a form is a
//! list of fields plus one submit handler.

use dioxus::prelude::*;

use crate::{use_project_scope, use_projects};

/// Any control under the standard label.
#[component]
pub fn Field(label: String, style: Option<String>, children: Element) -> Element {
    rsx! {
        label { class: "field", style,
            span { "{label}" }
            {children}
        }
    }
}

/// A one-line text input. `kind` is the HTML input type (`text`, `date`,
/// `email`, `password`).
#[component]
pub fn TextInput(
    label: String,
    mut value: Signal<String>,
    placeholder: Option<String>,
    #[props(default = "text".to_string())] kind: String,
    autocomplete: Option<String>,
) -> Element {
    rsx! {
        Field { label,
            input { r#type: "{kind}", value: "{value}", placeholder, autocomplete,
                oninput: move |e| value.set(e.value()) }
        }
    }
}

/// A number typed as text, with the decimal keypad on touch screens.
#[component]
pub fn NumberField(
    label: String,
    mut value: Signal<String>,
    placeholder: Option<String>,
) -> Element {
    rsx! {
        Field { label,
            input { inputmode: "decimal", value: "{value}", placeholder,
                oninput: move |e| value.set(e.value()) }
        }
    }
}

#[component]
pub fn TextArea(label: String, mut value: Signal<String>) -> Element {
    rsx! {
        Field { label,
            textarea { value: "{value}", oninput: move |e| value.set(e.value()) }
        }
    }
}

/// A checkbox with its label beside it.
#[component]
pub fn Checkbox(label: String, mut checked: Signal<bool>) -> Element {
    rsx! {
        label { class: "inline-check",
            input { r#type: "checkbox", checked: checked(), onchange: move |e| checked.set(e.checked()) }
            "{label}"
        }
    }
}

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
