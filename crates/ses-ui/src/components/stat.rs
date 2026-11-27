use dioxus::prelude::*;

/// One figure with a label.
#[component]
pub fn Stat(label: String, value: String, #[props(default)] small: bool) -> Element {
    rsx! {
        div { class: "stat",
            div { class: "label", "{label}" }
            div { class: if small { "value small" } else { "value" }, "{value}" }
        }
    }
}
