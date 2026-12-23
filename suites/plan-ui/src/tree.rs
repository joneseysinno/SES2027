//! The Plan department's branch of the project tree.

use dioxus::prelude::*;
use ses_ui::{TreeEmpty, TreeGroup, TreeLeaf, project_path, use_get};
use suite_plan::client;
use suite_plan::dto::PlanDto;

#[component]
pub fn PlanTree(project: ReadSignal<String>, current: ReadSignal<String>) -> Element {
    let plan = use_get::<PlanDto>(move || {
        let _ = current();
        client::plan(project())
    });
    let base = project_path(&project(), "plan");
    let here = current();
    rsx! {
        match &*plan.read() {
            Some(Ok(p)) => {
                let (done, total) = p.progress();
                let late = p.tasks.iter().filter(|t| t.late).count();
                rsx! {
                    TreeLeaf { to: base.clone(), label: format!("Plan ({done} of {total} done)"), current: here.clone() }
                    if late > 0 { TreeEmpty { message: format!("{late} past due") } }
                    TreeGroup { label: "Phases" }
                    if p.phases.is_empty() { TreeEmpty { message: "No plan yet" } }
                    for ph in p.phases.iter() {
                        {
                            let in_phase: Vec<_> = p.tasks.iter().filter(|t| t.phase == ph.key && t.flow.needed).collect();
                            let finished = in_phase.iter().filter(|t| t.done()).count();
                            rsx! {
                                TreeLeaf {
                                    key: "{ph.key}",
                                    to: base.clone(),
                                    label: format!("{} ({finished}/{})", ph.name, in_phase.len()),
                                    depth: 1,
                                    current: String::new(),
                                    done: !in_phase.is_empty() && finished == in_phase.len(),
                                }
                            }
                        }
                    }
                }
            }
            Some(Err(_)) => rsx! { TreeEmpty { message: "Could not load the plan" } },
            None => rsx! { TreeEmpty { message: "Loading…" } },
        }
    }
}
