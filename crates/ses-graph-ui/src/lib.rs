//! The node editor window: every suite's part of one project as one graph,
//! in 3D (ADRs 0111–0116), drawn on WebGPU by the wasm package the server
//! hands out (`start_graph3d` in `ses-wgpu-web`).
//!
//! The screen asks the server for the graph itself
//! (`POST /api/graph/projects/{id}/model`) whenever the change feed
//! announces a save, and the window lays it out, draws it and lets you
//! travel it. Editing goes through the suites: the link tool asks which
//! links the suites offer between two nodes (`offers`) and the owning suite
//! applies its own rule (`links`, `unlink`).
//!
//! Not a suite: it shows every suite's nodes and imports none of them.
//! The flat 2D editor (ADR 0038) retired with stage 6 (ADR 0116).

mod beside;
pub mod editor3d;

pub use beside::Beside;

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{WindowRequest, use_windows};


/// Where the routes are.
pub mod paths {
    use std::fmt::Display;

    pub fn declarations() -> String {
        "/api/graph/declarations".into()
    }

    pub fn scene(project: impl Display) -> String {
        format!("/api/graph/projects/{project}/scene")
    }

    /// The graph itself, no layout (the 3D graph editor, ADR 0111).
    pub fn model(project: impl Display) -> String {
        format!("/api/graph/projects/{project}/model")
    }

    pub fn offers(project: impl Display) -> String {
        format!("/api/graph/projects/{project}/offers")
    }

    pub fn links(project: impl Display) -> String {
        format!("/api/graph/projects/{project}/links")
    }

    pub fn views(project: impl Display) -> String {
        format!("/api/graph/projects/{project}/views")
    }

    pub fn view(project: impl Display, view: impl Display) -> String {
        format!("/api/graph/projects/{project}/views/{view}")
    }

    /// One node and everything one step from it.
    pub fn around(project: impl Display, node: impl Display) -> String {
        format!("/api/graph/projects/{project}/around/{node}")
    }

    pub fn unlink(project: impl Display) -> String {
        format!("/api/graph/projects/{project}/unlink")
    }
}

/// A button that opens the node editor in a window of its own (or, where
/// there are no windows, says so).
///
/// `focus`: open the editor looking into that card (a calculation opens
/// into its page: pods, values and the compute nodes that make them;
/// ADR 0100). `label` replaces "Graph".
#[component]
pub fn OpenGraphButton(
    project: NodeRef,
    #[props(default)] focus: Option<NodeRef>,
    #[props(default)] label: Option<String>,
) -> Element {
    let windows = use_windows();
    let Some(windows) = windows else {
        return rsx! {};
    };
    rsx! {
        button {
            class: "dw-chip",
            title: "Every suite's part of this project on one graph (WebGPU)",
            onclick: move |_| {
                let body: std::rc::Rc<dyn Fn() -> Element> =
                    std::rc::Rc::new(move || rsx! { GraphWindow { project, focus } });
                windows.open(WindowRequest {
                    title: "SES graph".into(),
                    width: 1500.0,
                    height: 950.0,
                    body,
                });
            },
            {label.clone().unwrap_or_else(|| "Graph".into())}
        }
    }
}


/// The editor as a window's whole content.
#[component]
pub fn GraphWindow(project: NodeRef, #[props(default)] focus: Option<NodeRef>) -> Element {
    rsx! {
        div { style: "padding:10px;height:calc(100vh - 20px);box-sizing:border-box", GraphEditor { project, focus } }
    }
}

/// The 3D graph editor for `project`; `focus` looks into that card (a
/// calculation opens into its page).
#[component]
pub fn GraphEditor(project: NodeRef, #[props(default)] focus: Option<NodeRef>) -> Element {
    rsx! { editor3d::Graph3dEditor { project, scope: focus } }
}
