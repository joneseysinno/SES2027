//! Pieces of the project tree shown in the sidebar while a project is open.
//! Each suite draws its own department's branch with these.

use dioxus::prelude::*;

/// One row of the tree. `depth` indents it; the row is highlighted when
/// `current` (the open path) equals `to`.
#[component]
pub fn TreeLeaf(
    to: String,
    label: String,
    #[props(default)] depth: u8,
    current: String,
    #[props(default)] done: bool,
) -> Element {
    let mut class = format!("tree-row d{depth}");
    if to == current {
        class.push_str(" active");
    }
    if done {
        class.push_str(" done");
    }
    rsx! {
        Link { to: to.clone(), class: "{class}", title: "{label}", "{label}" }
    }
}

/// A small heading inside a branch.
#[component]
pub fn TreeGroup(label: String) -> Element {
    rsx! { div { class: "tree-group", "{label}" } }
}

/// A muted note inside a branch ("None yet", "Loading…").
#[component]
pub fn TreeEmpty(message: String) -> Element {
    rsx! { div { class: "tree-empty", "{message}" } }
}
