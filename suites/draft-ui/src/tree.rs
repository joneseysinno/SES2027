//! The Drafting department's branch of the project tree.

use dioxus::prelude::*;
use ses_ui::{TreeEmpty, TreeGroup, TreeLeaf, project_path, use_get};
use suite_draft::client;
use suite_draft::dto::{AssemblySummary, DrawingSummary};

#[component]
pub fn DraftTree(project: ReadSignal<String>, current: ReadSignal<String>) -> Element {
    let list = use_get::<Vec<AssemblySummary>>(move || {
        let _ = current();
        client::assemblies(project())
    });
    let drawings = use_get::<Vec<DrawingSummary>>(move || {
        let _ = current();
        client::drawings_path(project())
    });
    let base = project_path(&project(), "drafting");
    let here = current();
    rsx! {
        TreeLeaf { to: base.clone(), label: "Drafting".to_string(), current: here.clone() }
        TreeGroup { label: "Drawings" }
        match &*drawings.read() {
            Some(Ok(l)) if l.is_empty() => rsx! { TreeEmpty { message: "None yet" } },
            Some(Ok(l)) => rsx! {
                for d in l.iter() {
                    TreeLeaf { key: "{d.id}", to: base.clone(), label: format!("{} ({} items)", d.name, d.items), depth: 1, current: String::new() }
                }
            },
            Some(Err(_)) => rsx! { TreeEmpty { message: "Could not load drawings" } },
            None => rsx! { TreeEmpty { message: "Loading…" } },
        }
        TreeGroup { label: "Field assemblies" }
        match &*list.read() {
            Some(Ok(l)) if l.is_empty() => rsx! { TreeEmpty { message: "None yet" } },
            Some(Ok(l)) => rsx! {
                for a in l.iter() {
                    TreeLeaf {
                        key: "{a.id}",
                        to: base.clone(),
                        label: format!("{} ({} parts)", a.name, a.parts),
                        depth: 1,
                        current: String::new(),
                    }
                }
            },
            Some(Err(_)) => rsx! { TreeEmpty { message: "Could not load assemblies" } },
            None => rsx! { TreeEmpty { message: "Loading…" } },
        }
    }
}
