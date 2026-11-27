use dioxus::prelude::*;

/// A small heading inside a branch.
#[component]
pub fn TreeGroup(label: String) -> Element {
    rsx! { div { class: "tree-group", "{label}" } }
}
