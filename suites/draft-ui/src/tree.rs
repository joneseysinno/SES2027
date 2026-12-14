//! The Drafting department's branch of the project tree.

use dioxus::prelude::*;
use ses_ui::{TreeEmpty, TreeGroup, TreeLeaf, project_path, use_get};
use suite_draft::client;
use suite_draft::dto::{AssemblySummary, TreeDto};

#[component]
pub fn DraftTree(project: ReadSignal<String>, current: ReadSignal<String>) -> Element {
    let list = use_get::<Vec<AssemblySummary>>(move || {
        let _ = current();
        client::assemblies(project())
    });
    let building = use_get::<TreeDto>(move || {
        let _ = current();
        client::tree_path(project())
    });
    let base = project_path(&project(), "drafting");
    let here = current();
    rsx! {
        TreeLeaf { to: base.clone(), label: "Drafting".to_string(), current: here.clone() }
        TreeGroup { label: "Building" }
        // Where the building's shape is entered (ADR 0047): roof, walls,
        // floors and foundation as connected parts.
        TreeLeaf { to: format!("{base}/parts"), label: "Building parts".to_string(), depth: 1, current: here.clone() }
        match &*building.read() {
            Some(Ok(t)) if t.building.is_none() => rsx! { TreeEmpty { message: "No building drawn yet" } },
            Some(Ok(t)) => rsx! {
                TreeLeaf { to: base.clone(), label: format!("Sheets ({} framing nodes)", t.tree.nodes.len()), depth: 1, current: String::new() }
            },
            Some(Err(_)) => rsx! { TreeEmpty { message: "Could not load the building" } },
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
