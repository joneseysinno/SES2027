//! The drafting window (ADR 0025): the WebGPU view that will replace the
//! field view and the drawing view. Step 3 shows the work-plane grid only.
//!
//! The window is Rust compiled to wasm (crates/ses-wgpu-web). The server
//! hands out the package at `/assets/wgpu/`; this component makes the
//! canvas, imports the module from there, and starts it. Everything after
//! that (mouse, keys, drawing, the cursor chip) runs inside the wasm.

use dioxus::document;
use dioxus::prelude::*;
use ses_ui::use_api;

const CANVAS: &str = "ses-wgpu-canvas";
const CHIP: &str = "ses-wgpu-chip";
const STATUS: &str = "ses-wgpu-status";

pub(crate) const WINDOW_CSS: &str = r#"
.dw3 { position: relative; height: calc(100vh - 220px); min-height: 420px; border-radius: 8px; overflow: hidden; background: #17191d; }
.dw3 canvas { width: 100%; height: 100%; display: block; outline: none; cursor: crosshair; }
.dw3-chip { position: absolute; display: none; pointer-events: none; white-space: pre; font: 12px/1.45 ui-monospace, SFMono-Regular, Menlo, monospace; color: #eef2f8; background: rgba(10, 12, 16, 0.82); border: 1px solid rgba(255, 255, 255, 0.12); border-radius: 6px; padding: 4px 8px; }
.dw3-status { position: absolute; left: 10px; bottom: 8px; font-size: 12px; color: #9aa3b2; pointer-events: none; }
.dw3-keys { position: absolute; right: 10px; top: 8px; font-size: 11px; line-height: 1.5; color: #8a93a3; text-align: right; pointer-events: none; }
.dw3-msg { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; padding: 24px; color: #cfd6e2; font-size: 14px; text-align: center; }
"#;

#[derive(Clone, PartialEq)]
enum Status {
    Loading,
    Running,
    Failed(String),
}

#[component]
pub fn DraftWindow() -> Element {
    let api = use_api();
    let mut status = use_signal(|| Status::Loading);
    let mut started = use_signal(|| false);

    use_drop(|| {
        document::eval(&format!(
            "if (window.sesWgpu && window.sesWgpu['{CANVAS}']) {{ window.sesWgpu['{CANVAS}'].destroy(); delete window.sesWgpu['{CANVAS}']; }}"
        ));
    });

    rsx! {
        style { {WINDOW_CSS} }
        div { class: "dw3",
            canvas {
                id: CANVAS,
                onmounted: move |_| {
                    if *started.peek() {
                        return;
                    }
                    started.set(true);
                    let base = api.base_url();
                    spawn(async move {
                        let mut ev = document::eval(&start_js(&base));
                        match ev.recv::<String>().await {
                            Ok(m) if m == "ok" => status.set(Status::Running),
                            Ok(m) => status.set(Status::Failed(m)),
                            Err(e) => status.set(Status::Failed(e.to_string())),
                        }
                    });
                },
            }
            div { id: CHIP, class: "dw3-chip" }
            div { id: STATUS, class: "dw3-status" }
            div { class: "dw3-keys",
                "middle-drag orbit · shift+middle or right-drag pan · wheel zoom · click hooks the zero"
                br {}
                "G grid · Z zero follows/pinned · U units · O ortho · T top · L loupe · F home"
            }
            match status() {
                Status::Loading => rsx! { div { class: "dw3-msg", "Starting the GPU…" } },
                Status::Running => rsx! {},
                Status::Failed(m) => rsx! {
                    div { class: "dw3-msg",
                        "The drafting window needs WebGPU, and this window could not start it: {m}"
                    }
                },
            }
        }
    }
}

/// Import the package from the server and start it on the canvas. Answers
/// "ok" or the reason it could not start.
fn start_js(base: &str) -> String {
    let base = base.trim_end_matches('/');
    format!(
        r#"
try {{
  if (!navigator.gpu) throw new Error("this webview has no WebGPU");
  const m = await import("{base}/assets/wgpu/ses_wgpu_web.js");
  await m.default();
  window.sesWgpu = window.sesWgpu || {{}};
  window.sesWgpu["{CANVAS}"] = await m.start("{CANVAS}", "{CHIP}", "{STATUS}", "imperial");
  dioxus.send("ok");
}} catch (e) {{
  dioxus.send(String(e && e.message || e));
}}
"#
    )
}
