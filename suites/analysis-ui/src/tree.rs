//! The Engineering department's branch of the project tree.

use dioxus::prelude::*;
use ses_ui::{TreeEmpty, TreeGroup, TreeLeaf, project_path, use_get, use_principal};

use suite_analysis::client;
use suite_analysis::dto::{CalculatorInfo, RunDto};

/// `current` is the open path: it highlights the open row and refetches the
/// runs when the person moves around (after saving a run, say).
#[component]
pub fn EngineeringTree(project: ReadSignal<String>, current: ReadSignal<String>) -> Element {
    let me = use_principal();
    let calculators = use_get::<Vec<CalculatorInfo>>(client::calculators);
    let runs = use_get::<Vec<RunDto>>(move || {
        let _ = current();
        client::project_runs(project())
    });
    let base = project_path(&project(), "engineering");
    let here = current();

    rsx! {
        TreeLeaf { to: base.clone(), label: "Engineering home", current: here.clone() }
        if me.can_run_analysis() {
            TreeGroup { label: "Calculators" }
            if let Some(Ok(list)) = &*calculators.read() {
                for c in list.iter() {
                    TreeLeaf { key: "{c.id}", to: format!("{base}/{}", c.id), label: c.name.clone(), depth: 1, current: here.clone() }
                }
            }
        }
        TreeGroup { label: "Saved runs" }
        match &*runs.read() {
            Some(Ok(list)) if list.is_empty() => rsx! { TreeEmpty { message: "None yet" } },
            Some(Ok(list)) => rsx! {
                for r in list.iter() {
                    TreeLeaf {
                        key: "{r.id}",
                        to: format!("{base}/runs/{}", r.id),
                        label: if r.title.is_empty() { r.calculator_name.clone() } else { r.title.clone() },
                        depth: 1,
                        current: here.clone(),
                    }
                }
            },
            Some(Err(_)) => rsx! { TreeEmpty { message: "Could not load runs" } },
            None => rsx! { TreeEmpty { message: "Loading…" } },
        }
    }
}
