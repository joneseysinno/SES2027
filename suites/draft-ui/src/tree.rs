//! The Drafting department's branch of the project tree: the department's
//! navigation (aj 2026-12-17: "the tree should be our navigation with parts
//! and models, systems etc, not the top bar"). Every leaf is one of this
//! project's own things, read from the project's lists on the server, so
//! nothing from another project shows here.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{TreeEmpty, TreeGroup, TreeLeaf, project_path, use_get};
use suite_draft::client;
use suite_draft::dto::{AssemblySummary, DesignSummary, DrawingSummary};
use suite_draft::scan::ScanSummary;

use crate::view::{DraftView, view_path};

/// The set to go on checking: the first with something left, else the first.
pub(crate) fn to_check(sets: &[ScanSummary]) -> Option<NodeRef> {
    sets.iter().find(|s| s.unchecked > 0).or(sets.first()).map(|s| s.id)
}

#[component]
pub fn DraftTree(project: ReadSignal<String>, current: ReadSignal<String>) -> Element {
    let assemblies = use_get::<Vec<AssemblySummary>>(move || {
        let _ = current();
        client::assemblies(project())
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
    // The drafting home is the model under either path.
    let here_model = if here == base { view_path(&p, DraftView::Model) } else { here.clone() };
    let to = |v: DraftView| view_path(&p, v);

    rsx! {
        // Everything drawn: its systems, assemblies, members and drawing set
        // are listed in the window itself (ADR 0187).
        TreeLeaf { to: to(DraftView::Model), label: "3D model".to_string(), depth: 1, current: here_model.clone() }
        // Where a building's shape can be typed (ADR 0047): the wind, snow and
        // seismic sheets read it until they read the model.
        TreeLeaf { to: format!("{base}/parts"), label: "Building sizes, typed".to_string(), depth: 1, current: here.clone() }

        // What is in the model is listed there (ADR 0196).
        match &*designs.read() {
            Some(Ok(l)) if l.iter().all(|d| d.in_model) => rsx! {},
            Some(Ok(l)) => rsx! {
                TreeGroup { label: "Designs not in the model" }
                for d in l.iter().filter(|d| !d.in_model) {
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
            Some(Ok(l)) if l.iter().all(|d| d.in_model) => rsx! {},
            Some(Ok(l)) => rsx! {
                TreeGroup { label: "Loose drawings" }
                for d in l.iter().filter(|d| !d.in_model) {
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
        match &*sets.read() {
            Some(Ok(l)) if !l.is_empty() => rsx! {
                TreeLeaf { to: to(DraftView::Check(to_check(l).unwrap_or(l[0].id))), label: "Check a PDF set".to_string(), depth: 1, current: here.clone() }
                TreeLeaf { to: to(DraftView::Read), label: "Structural sheets".to_string(), depth: 1, current: here.clone() }
            },
            _ => rsx! {},
        }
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
