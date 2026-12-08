//! The drafting window (ADR 0025, 0026): the WebGPU view that will
//! replace the field view and the drawing view. It draws a scene (the
//! building, or one field assembly) from the parts' own fields, over the
//! work-plane grid.
//!
//! The window is Rust compiled to wasm (crates/ses-wgpu-web). The server
//! hands out the package at `/assets/wgpu/`; this component makes the
//! canvas, imports the module from there, and starts it. Everything after
//! that (mouse, keys, drawing, the cursor chip) runs inside the wasm.

use dioxus::document;
use dioxus::prelude::*;
use ses_ui::{use_api, use_get};
use suite_draft::client;
use suite_draft::dto::AssemblySummary;

const CANVAS: &str = "ses-wgpu-canvas";
const CHIP: &str = "ses-wgpu-chip";
const STATUS: &str = "ses-wgpu-status";

pub(crate) const WINDOW_CSS: &str = r#"
.dw3 { position: relative; height: calc(100vh - 220px); min-height: 420px; border-radius: 8px; overflow: hidden; background: #17191d; }
.dw3 canvas { width: 100%; height: 100%; display: block; outline: none; cursor: crosshair; }
.dw3-chip { position: absolute; display: none; pointer-events: none; white-space: pre; font: 12px/1.45 ui-monospace, SFMono-Regular, Menlo, monospace; color: #eef2f8; background: rgba(10, 12, 16, 0.82); border: 1px solid rgba(255, 255, 255, 0.12); border-radius: 6px; padding: 4px 8px; }
.dw3-status { position: absolute; left: 10px; bottom: 8px; font-size: 12px; color: #9aa3b2; pointer-events: none; }
.dw3-keys { position: absolute; right: 10px; top: 8px; font-size: 11px; line-height: 1.5; color: #8a93a3; text-align: right; pointer-events: none; }
.dw3-src { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; margin-bottom: 8px; font-size: 12px; }
.dw3-note { color: var(--muted, #7a8494); font-size: 12px; }
.dw3-msg { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; padding: 24px; color: #cfd6e2; font-size: 14px; text-align: center; }
"#;

#[derive(Clone, PartialEq)]
enum Status {
    Loading,
    Running,
    Failed(String),
}

/// What the window shows.
#[derive(Clone, Copy, PartialEq)]
enum Source {
    Building,
    Assembly(ses_ports::NodeRef),
}

#[component]
pub fn DraftWindow(project: ReadSignal<String>) -> Element {
    let api = use_api();
    let mut status = use_signal(|| Status::Loading);
    let mut started = use_signal(|| false);
    let mut source = use_signal(|| Source::Building);
    let assemblies = use_get::<Vec<AssemblySummary>>(move || client::assemblies(project()));
    let scene = use_get::<serde_json::Value>(move || match source() {
        Source::Building => client::building_scene(project()),
        Source::Assembly(id) => client::assembly_scene(id),
    });

    // Hand each scene to the window once it is running.
    use_effect(move || {
        let running = status() == Status::Running;
        if let (true, Some(Ok(v))) = (running, &*scene.read()) {
            let text = serde_json::to_string(v).unwrap_or_default();
            let lit = serde_json::to_string(&text).unwrap_or_else(|_| "\"{}\"".into());
            document::eval(&format!(
                "window.sesWgpu && window.sesWgpu['{CANVAS}'] && window.sesWgpu['{CANVAS}'].set_scene({lit});"
            ));
        }
    });

    let list: Vec<AssemblySummary> = match &*assemblies.read() {
        Some(Ok(a)) => a.clone(),
        _ => Vec::new(),
    };
    let notes: Vec<String> = match &*scene.read() {
        Some(Ok(v)) => v["notes"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|n| n.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
        Some(Err(e)) => vec![e.to_string()],
        None => vec!["Loading…".into()],
    };

    use_drop(|| {
        document::eval(&format!(
            "if (window.sesWgpu && window.sesWgpu['{CANVAS}']) {{ window.sesWgpu['{CANVAS}'].destroy(); delete window.sesWgpu['{CANVAS}']; }}"
        ));
    });

    rsx! {
        style { {WINDOW_CSS} }
        div { class: "dw3-src",
            button {
                class: if source() == Source::Building { "dw-chip on" } else { "dw-chip" },
                onclick: move |_| source.set(Source::Building),
                "Building"
            }
            for a in list {
                button { key: "{a.id}",
                    class: if source() == Source::Assembly(a.id) { "dw-chip on" } else { "dw-chip" },
                    onclick: move |_| source.set(Source::Assembly(a.id)),
                    "{a.name}"
                }
            }
            for n in notes {
                span { class: "dw3-note", "{n}" }
            }
        }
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
                "middle-drag orbit · shift+middle or right-drag pan · wheel zoom · click a part to hook the grid to its face"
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
  if (!window.isSecureContext) throw new Error("this page (" + location.origin + ") is not a secure context, so the webview hides WebGPU");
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
