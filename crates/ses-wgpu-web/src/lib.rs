//! The drafting window in a browser or a webview (ADR 0025), and the node
//! editor's window (ADR 0038, `start_graph`).
//!
//! Built to wasm with `scripts/build-wgpu-web.sh`; the page calls
//!
//! ```js
//! import init, { start } from "/assets/wgpu/ses_wgpu_web.js";
//! await init();
//! const win = await start("canvas-id", "chip-id", "status-id", "imperial");
//! // ... later
//! win.destroy();
//! ```
//!
//! WebGPU only: where the browser or webview has none, `start` rejects
//! with a message saying so (no WebGL fallback, aj 2026-12-08). The maths
//! (camera, grid, readouts, controls) is ses-view and is the same in a
//! native window; this crate only wires the DOM to it.

#[cfg(target_arch = "wasm32")]
mod graph;
#[cfg(target_arch = "wasm32")]
mod graph3d;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(target_arch = "wasm32")]
pub use graph::*;
#[cfg(target_arch = "wasm32")]
pub use graph3d::*;

#[cfg(target_arch = "wasm32")]
pub use web::*;

/// The chip's text: two readings, each with its tape line.
pub fn chip_text(r: &ses_view::Readout) -> String {
    format!(
        "↔ {}   {}\n↕ {}   {}",
        r.u.text, r.u.tape, r.v.text, r.v.tape
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_units::System;
    use ses_view::{Button, Controls, Mods};

    #[test]
    fn chip_reads_both_axes() {
        let mut c = Controls::new((1000.0, 800.0), System::Imperial);
        c.pointer_down((500.0, 400.0), Button::Left, Mods::default());
        c.pointer_up((500.0, 400.0));
        c.pointer_move((560.0, 400.0));
        let text = chip_text(&c.readout().unwrap());
        assert!(text.starts_with("↔ ≈ "), "{text}");
        assert!(text.contains("\n↕ "), "{text}");
    }
}
