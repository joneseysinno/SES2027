//! The Drafting department's branch of the project tree: the department's
//! navigation (aj 2026-12-17: "the tree should be our navigation with parts
//! and models, systems etc, not the top bar"). Every leaf is one of this
//! project's own things, read from the project's lists on the server, so
//! nothing from another project shows here.

use dioxus::prelude::*;
use ses_ui::{TreeEmpty, TreeGroup, TreeLeaf, project_path, use_get};
use suite_draft::client;
use suite_draft::dto::{AssemblySummary, DesignSummary, DrawingSummary, TreeDto};
use suite_draft::scan::ScanSummary;

use crate::view::{DraftView, view_path};

#[component]
pub fn DraftTree(project: ReadSignal<String>, current: ReadSignal<String>) -> Element {
    let assemblies = use_get::<Vec<AssemblySummary>>(move || {
        let _ = current();
        client::assemblies(project())
    });
    let building = use_get::<TreeDto>(move || {
        let _ = current();
        client::tree_path(project())
    });
    let designs = use_get::<Vec<DesignSummary>>(move || {
        let _ = current();
        client::designs(project())
    });
    let drawings = use_get::<Vec<DrawingSummary>>(move || {
        let _ = current();
        client::drawings(project())
    });
    let sets = use_get::<Vec<ScanSummary>>(move || {
        let _ = current();
        client::scans(project())
    });
    let p = project();
    let base = project_path(&p, "drafting");
    let here = current();
    // The drafting home is the sheets screen under either path.
    let here_sheets = if here == view_path(&p, DraftView::Sheets) {
        base.clone()
    } else {
        here.clone()
    };
    let to = |v: DraftView| view_path(&p, v);

    rsx! {
        TreeGroup { label: "Building" }
        // Where the building's shape is entered (ADR 0047): roof, walls,
        // floors and foundation as connected parts.
        TreeLeaf { to: format!("{base}/parts"), label: "Parts".to_string(), depth: 1, current: here.clone() }
        match &*building.read() {
            Some(Ok(t)) if t.building.is_none() => rsx! {
                TreeLeaf { to: base.clone(), label: "Sheets".to_string(), depth: 1, current: here_sheets.clone() }
            },
            Some(Ok(t)) => rsx! {
                TreeLeaf { to: base.clone(), label: format!("Sheets ({} framing nodes)", t.tree.nodes.len()), depth: 1, current: here_sheets.clone() }
            },
            _ => rsx! {
                TreeLeaf { to: base.clone(), label: "Sheets".to_string(), depth: 1, current: here_sheets.clone() }
            },
        }

        TreeGroup { label: "Models (3D)" }
        // Where everything is drawn: systems and pulled pieces (ADR 0130).
        TreeLeaf { to: to(DraftView::Model), label: "3D model".to_string(), depth: 1, current: here.clone() }
        TreeLeaf { to: to(DraftView::Building), label: "Building (from the sheets)".to_string(), depth: 1, current: here.clone() }
        match &*designs.read() {
            Some(Ok(l)) => rsx! {
                for d in l.iter() {
                    TreeLeaf {
                        key: "{d.id}",
                        to: to(DraftView::Design(d.id)),
                        label: format!("{} ({} parts)", d.name, d.parts),
                        depth: 1,
                        current: here.clone(),
                    }
                }
            },
            Some(Err(_)) => rsx! { TreeEmpty { message: "Could not load designs" } },
            None => rsx! {},
        }

        // Drawings made before the model held them; each can be put in it.
        match &*drawings.read() {
            Some(Ok(l)) if l.is_empty() => rsx! {},
            Some(Ok(l)) => rsx! {
                TreeGroup { label: "Loose drawings (3D)" }
                for d in l.iter() {
                    TreeLeaf {
                        key: "{d.id}",
                        to: to(DraftView::Drawing(d.id)),
                        label: d.name.clone(),
                        depth: 1,
                        current: here.clone(),
                    }
                }
            },
            Some(Err(_)) => rsx! { TreeEmpty { message: "Could not load drawings" } },
            None => rsx! {},
        }

        TreeGroup { label: "Drawing sets" }
        TreeLeaf { to: to(DraftView::Read), label: "Read a PDF set".to_string(), depth: 1, current: here.clone() }
        match &*sets.read() {
            Some(Ok(l)) => rsx! {
                for s in l.iter().filter(|s| s.built) {
                    TreeLeaf {
                        key: "{s.id}",
                        to: to(DraftView::Set(s.id)),
                        label: s.name.clone(),
                        depth: 1,
                        current: here.clone(),
                    }
                }
            },
            Some(Err(_)) => rsx! { TreeEmpty { message: "Could not load drawing sets" } },
            None => rsx! {},
        }

        TreeGroup { label: "Field assemblies" }
        match &*assemblies.read() {
            Some(Ok(l)) if l.is_empty() => rsx! {
                TreeLeaf { to: to(DraftView::Assemblies), label: "Start one".to_string(), depth: 1, current: here.clone() }
            },
            Some(Ok(l)) => rsx! {
                for a in l.iter() {
                    TreeLeaf {
                        key: "{a.id}",
                        to: to(DraftView::Assembly(a.id)),
                        label: format!("{} ({} parts)", a.name, a.parts),
                        depth: 1,
                        current: here.clone(),
                    }
                }
            },
            Some(Err(_)) => rsx! { TreeEmpty { message: "Could not load assemblies" } },
            None => rsx! { TreeEmpty { message: "Loading…" } },
        }
    }
}
