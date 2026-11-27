use dioxus::prelude::*;

/// A muted note inside a branch ("None yet", "Loading…").
#[component]
pub fn TreeEmpty(message: String) -> Element {
    rsx! { div { class: "tree-empty", "{message}" } }
}
