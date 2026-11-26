//! The sidebar shown while a project is open: an icon bar of departments on
//! top, and under it that department's branch of the tree. Each suite draws
//! its own branch (see `routes::tree_branch`); this file knows no suite types.

use dioxus::prelude::*;
use serde::Deserialize;
use ses_ports::{ProjectSection, ProjectSummary};
use ses_ui::{Icon, TreeEmpty, TreeLeaf, use_get, use_principal};
use suite_project::client;

use crate::departments::departments;
use crate::routes::{Route, tree_branch};

/// The part of `GET /api/project/projects/:id` the tree's title needs.
#[derive(Deserialize)]
struct ProjectHead {
    project: ProjectSummary,
}

/// `project` and `section` come from the path; `path` is the full current
/// path, used to highlight the open item and to refresh the lists when the
/// person moves around (for example after saving a run).
#[component]
pub fn ProjectTree(
    project: ReadSignal<String>,
    section: ReadSignal<String>,
    path: ReadSignal<String>,
) -> Element {
    let me = use_principal();
    let sections = departments(&me);
    let head = use_get::<ProjectHead>(move || client::project(project()));

    let id = project();
    let active = section();
    let title = match &*head.read() {
        Some(Ok(h)) => format!("{} · {}", h.project.code, h.project.name),
        _ => "Project".to_string(),
    };

    let branch = tree_branch(&active, project, path).unwrap_or_else(|| {
        let label = sections
            .iter()
            .find(|s| s.id == active)
            .map(|s| s.label.clone())
            .unwrap_or_else(|| active.clone());
        rsx! {
            TreeLeaf { to: format!("/projects/{id}/{active}"), label, current: path() }
            TreeEmpty { message: "Nothing here yet" }
        }
    });

    rsx! {
        div { class: "icon-bar",
            for s in sections.iter() {
                SectionIcon { key: "{s.id}", section: s.clone(), project: id.clone(), active: s.id == active }
            }
        }
        div { class: "tree",
            Link { to: Route::Home {}, class: "tree-back",
                Icon { name: "home", size: 14 }
                "Home"
            }
            div { class: "tree-project", title: "{title}", "{title}" }
            {branch}
        }
    }
}

#[component]
fn SectionIcon(section: ProjectSection, project: String, active: bool) -> Element {
    rsx! {
        Link {
            to: section.path(&project),
            class: if active { "icon-btn active" } else { "icon-btn" },
            title: "{section.label}",
            Icon { name: section.icon.clone() }
        }
    }
}
