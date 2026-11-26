//! The Overview department's branch of the project tree.

use dioxus::prelude::*;
use ses_ui::{TreeLeaf, project_path, use_get};

use suite_project::client;
use suite_project::dto::{ProjectDetail, TaskStatus};

/// `current` is the open path: it highlights the open row and refetches when
/// the person moves around.
#[component]
pub fn OverviewTree(project: ReadSignal<String>, current: ReadSignal<String>) -> Element {
    let detail = use_get::<ProjectDetail>(move || {
        let _ = current();
        client::project(project())
    });
    let base = project_path(&project(), "");
    let here = current();

    let (open, total, members) = match &*detail.read() {
        Some(Ok(d)) => (
            d.tasks
                .iter()
                .filter(|t| t.status != TaskStatus::Done)
                .count(),
            d.tasks.len(),
            d.members.len(),
        ),
        _ => (0, 0, 0),
    };

    rsx! {
        TreeLeaf { to: base.clone(), label: "Summary", current: here.clone() }
        TreeLeaf { to: format!("{base}/tasks"), label: format!("Tasks ({open} open of {total})"), current: here.clone() }
        if let Some(Ok(d)) = &*detail.read() {
            for t in d.tasks.iter() {
                TreeLeaf {
                    key: "{t.id}",
                    to: format!("{base}/tasks"),
                    label: t.name.clone(),
                    depth: 1,
                    current: String::new(),
                    done: t.status == TaskStatus::Done,
                }
            }
        }
        TreeLeaf { to: format!("{base}/team"), label: format!("Team ({members})"), current: here.clone() }
        TreeLeaf { to: format!("{base}/time"), label: "Time", current: here.clone() }
        TreeLeaf { to: format!("{base}/activity"), label: "Activity", current: here }
    }
}
