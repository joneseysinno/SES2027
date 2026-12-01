//! Sections: a plane through the field, coloured by the distance to the
//! nearest solid. The zero contour is the outline; the faint rings outside
//! are offsets, so clearances read straight off the picture.

use dioxus::document;
use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{Pod, use_action, use_api};
use suite_draft::client;
use suite_draft::dto::SliceRequest;
use suite_draft::geom::V3;
use suite_draft::model::Assembly;
use suite_draft::view::MAX_SLICE_CELLS;

use crate::SLICE_CANVAS;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cut {
    /// Through the middle in Y: looking at the web face.
    Elevation,
    /// Through the middle in Z: looking down.
    Plan,
    /// Across the member at the picked part (or the middle).
    Cross,
}

impl Cut {
    const ALL: [Cut; 3] = [Cut::Elevation, Cut::Plan, Cut::Cross];
    fn label(self) -> &'static str {
        match self {
            Cut::Elevation => "Elevation (XZ)",
            Cut::Plan => "Plan (XY)",
            Cut::Cross => "Cross-section (YZ)",
        }
    }
}

/// The plane for a cut through `asm`, centred on `at` where it matters.
fn request(asm: &Assembly, cut: Cut, at: V3) -> SliceRequest {
    let b = asm.bounds().expand(2.0);
    let size = b.size();
    let (origin, u, v, w, h, name) = match cut {
        Cut::Elevation => (
            [b.min[0], at[1], b.min[2]],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            size[0],
            size[2],
            format!("Elevation at y = {:.2}", at[1]),
        ),
        Cut::Plan => (
            [b.min[0], b.min[1], at[2]],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            size[0],
            size[1],
            format!("Plan at z = {:.2}", at[2]),
        ),
        Cut::Cross => (
            [at[0], b.min[1], b.min[2]],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            size[1],
            size[2],
            format!("Section at x = {:.2}", at[0]),
        ),
    };
    // As fine as the cell budget allows, but not finer than 1/16.
    let fine = if asm.units == "mm" { 1.5 } else { 0.0625 };
    let budget = (MAX_SLICE_CELLS as f64) * 0.9;
    let step = ((w * h) / budget).sqrt().max(fine);
    SliceRequest {
        name,
        origin,
        u,
        v,
        width: w,
        height: h,
        step,
    }
}

#[component]
pub fn Sections(
    id: NodeRef,
    revision: u32,
    units: String,
    assembly: Assembly,
    focus: Vec<String>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let mut cut = use_signal(|| Cut::Elevation);
    // The middle of the picked solids, or of the whole assembly.
    let at = {
        let picked: Vec<_> = assembly
            .parts
            .iter()
            .filter(|p| focus.contains(&p.mark))
            .collect();
        let b = if picked.is_empty() {
            assembly.bounds()
        } else {
            picked
                .iter()
                .fold(suite_draft::geom::Aabb::EMPTY, |acc, p| {
                    acc.union(p.shape.bounds())
                })
        };
        b.center()
    };
    let req = request(&assembly, cut(), at);
    let focus_json = serde_json::to_string(&focus).unwrap_or_else(|_| "[]".into());
    // Cut again whenever the plane or the focus changes. The assembly's
    // revision is part of the plane's key, so an edit re-cuts too.
    let want = (req, focus_json, revision);
    use_effect(use_reactive!(|want| {
        let (req, focus_json, _) = want;
        let api = api.clone();
        action.run(async move {
            let s = client::slice(&api, id, &req).await?;
            if let Ok(json) = serde_json::to_string(&s) {
                document::eval(&format!(
                    "window.sesDraft.drawSlice('{SLICE_CANVAS}', {json}, {focus_json});"
                ));
            }
            Ok(())
        });
    }));
    rsx! {
        Pod { title: "Sections".to_string(),
            note: format!("Distance to the nearest solid on a plane ({units}). Solid fill is inside a part; the rings outside are offsets, so a clearance is a count of rings. Pick a part to cut through it."),
            div { class: "chips", style: "margin-bottom: 8px",
                for c in Cut::ALL {
                    button { key: "{c.label()}", class: if cut() == c { "chip active" } else { "chip" },
                        onclick: move |_| cut.set(c), "{c.label()}" }
                }
            }
            {action.error()}
            canvas { id: SLICE_CANVAS, class: "draft-slice" }
            if action.busy() {
                div { class: "draft-hint", "Cutting through the fields…" }
            }
        }
    }
}
