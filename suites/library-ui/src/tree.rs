//! The Files department's branch of the project tree.

use dioxus::prelude::*;
use ses_ui::{TreeLeaf, project_path};

#[component]
pub fn FilesTree(project: ReadSignal<String>, current: ReadSignal<String>) -> Element {
    let base = project_path(&project(), "files");
    rsx! {
        TreeLeaf { to: base, label: "All files", current: current() }
    }
}
