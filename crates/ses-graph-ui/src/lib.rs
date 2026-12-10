//! The node editor window (ADR 0038, G4): every suite's part of one
//! project, drawn on WebGPU by the wasm package the server hands out
//! (`start_graph` in `ses-wgpu-web`).
//!
//! This screen picks the axes, the cut (stacked suite planes or one plane
//! flat) and the suites shown, asks the server for the scene
//! (`POST /api/graph/projects/{id}/scene`), and hands it to the window. It
//! asks again whenever the change feed announces a save, so an edit in the
//! drafting window or a plan shows here. It edits nothing yet (G5).
//!
//! Not a suite: it shows every suite's nodes and imports none of them.

use std::collections::BTreeSet;

use dioxus::document;
use dioxus::prelude::*;
use ses_graphview::{AxisDecl, AxisMap, LinkDecl, SceneRequest};
use ses_ports::NodeRef;
use ses_ui::{WindowRequest, use_api, use_doc_store, use_get, use_windows};

const CANVAS: &str = "ses-graph-canvas";
const LABELS: &str = "ses-graph-labels";

/// Where the routes are.
pub mod paths {
    use std::fmt::Display;

    pub fn declarations() -> String {
        "/api/graph/declarations".into()
    }

    pub fn scene(project: impl Display) -> String {
        format!("/api/graph/projects/{project}/scene")
    }
}

#[derive(Clone, PartialEq, serde::Deserialize)]
struct Declarations {
    suites: Vec<String>,
    axes: Vec<AxisDecl>,
    #[allow(dead_code)]
    links: Vec<LinkDecl>,
}

const CSS: &str = r#"
.ge { display: flex; flex-direction: column; gap: 8px; height: 100%; }
.ge-bar { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; font-size: 12px; }
.ge-bar label { display: flex; gap: 4px; align-items: center; color: var(--muted, #7a8494); }
.ge-bar select { font-size: 12px; padding: 2px 4px; }
.ge-view { position: relative; flex: 1; min-height: 480px; border-radius: 8px; overflow: hidden; background: #111318; font-family: system-ui, sans-serif; }
.ge-view canvas { width: 100%; height: 100%; display: block; outline: none; }
.ge-labels { position: absolute; inset: 0; pointer-events: none; overflow: hidden; }
.ge-msg { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; padding: 24px; color: #cfd6e2; font-size: 14px; text-align: center; }
.ge-keys { position: absolute; right: 10px; bottom: 8px; font-size: 11px; color: #8a93a3; pointer-events: none; text-align: right; }
.ge-note { color: #f0c675; }
.ge-window { padding: 10px; height: calc(100vh - 20px); box-sizing: border-box; }
"#;

fn win_js(call: &str) -> String {
    format!("window.sesGraph && window.sesGraph['{CANVAS}'] && window.sesGraph['{CANVAS}'].{call};")
}

fn start_js(base: &str) -> String {
    let base = base.trim_end_matches('/');
    format!(
        r#"
let g;
try {{
  if (!window.isSecureContext) throw new Error("this page (" + location.origin + ") is not a secure context, so the webview hides WebGPU");
  if (!navigator.gpu) throw new Error("this webview has no WebGPU");
  const m = await import("{base}/assets/wgpu/ses_wgpu_web.js");
  await m.default();
  window.sesGraph = window.sesGraph || {{}};
  g = await m.start_graph("{CANVAS}", "{LABELS}");
  window.sesGraph["{CANVAS}"] = g;
}} catch (e) {{
  dioxus.send(String(e && e.message || e));
}}
if (g) {{
  g.on_said(function (json) {{ dioxus.send(json); }});
  dioxus.send("ok");
  await new Promise(function () {{}});
}}
"#
    )
}

#[derive(Clone, PartialEq)]
enum Status {
    Loading,
    Running,
    Failed(String),
}

/// A button that opens the node editor in a window of its own (or, where
/// there are no windows, says so).
#[component]
pub fn OpenGraphButton(project: NodeRef) -> Element {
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
                    std::rc::Rc::new(move || rsx! { GraphWindow { project } });
                windows.open(WindowRequest {
                    title: "SES graph".into(),
                    width: 1500.0,
                    height: 950.0,
                    body,
                });
            },
            "Graph"
        }
    }
}

/// The editor as a window's whole content.
#[component]
pub fn GraphWindow(project: NodeRef) -> Element {
    rsx! {
        style { {CSS} }
        div { class: "ge-window", GraphEditor { project } }
    }
}

#[component]
pub fn GraphEditor(project: NodeRef) -> Element {
    let api = use_api();
    let api_base = api.base_url();
    let store = use_doc_store();
    let mut status = use_signal(|| Status::Loading);
    let mut started = use_signal(|| false);
    let x = use_signal(|| "containment".to_string());
    let y = use_signal(String::new);
    let plane = use_signal(|| "suite".to_string());
    let mut hide = use_signal(BTreeSet::<String>::new);
    let mut open = use_signal(BTreeSet::<NodeRef>::new);
    let mut picked = use_signal(|| None::<NodeRef>);
    let mut fitted = use_signal(|| None::<AxisMap>);
    let decls = use_get::<Declarations>(paths::declarations);

    let axes = move || {
        let pick = |s: String| (!s.is_empty()).then_some(s);
        AxisMap {
            x: pick(x()),
            y: pick(y()),
            plane: pick(plane()),
            ..AxisMap::default()
        }
    };
    let scene = {
        let store = store.clone();
        use_resource(move || {
            let api = api.clone();
            let req = SceneRequest {
                axes: axes(),
                open: open(),
                hide: hide(),
                ..SceneRequest::default()
            };
            // Any save anywhere: ask again (the scene is cheap to build).
            let _ = store.changes();
            async move {
                api.post::<_, serde_json::Value>(&paths::scene(project), &req)
                    .await
            }
        })
    };

    // Hand each scene to the window; fit when the axes changed.
    use_effect(move || {
        let running = status() == Status::Running;
        if let (true, Some(Ok(v))) = (running, &*scene.read()) {
            let text = serde_json::to_string(v).unwrap_or_default();
            let lit = serde_json::to_string(&text).unwrap_or_else(|_| "\"{}\"".into());
            let now = axes();
            let fit = fitted.peek().as_ref() != Some(&now);
            document::eval(&win_js(&format!("set_scene({lit}, {fit})")));
            fitted.set(Some(now));
        }
    });
    use_drop(|| {
        document::eval(&format!(
            "if (window.sesGraph && window.sesGraph['{CANVAS}']) {{ window.sesGraph['{CANVAS}'].destroy(); delete window.sesGraph['{CANVAS}']; }}"
        ));
    });

    let (suites, axis_list) = match &*decls.read() {
        Some(Ok(d)) => (d.suites.clone(), d.axes.clone()),
        _ => (Vec::new(), Vec::new()),
    };
    let missing: Vec<String> = match &*scene.read() {
        Some(Ok(v)) => v["missing"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|m| m.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
        Some(Err(e)) => vec![e.to_string()],
        None => Vec::new(),
    };
    let counts = match &*scene.read() {
        Some(Ok(v)) => format!(
            "{} cards, {} wires",
            v["scene"]["cards"].as_array().map_or(0, |a| a.len()),
            v["scene"]["wires"].as_array().map_or(0, |a| a.len())
        ),
        _ => String::new(),
    };
    let axis_select = |label: &'static str, mut sig: Signal<String>, list: Vec<AxisDecl>| {
        rsx! {
            label { "{label}"
                select {
                    value: "{sig}",
                    onchange: move |e| sig.set(e.value()),
                    option { value: "", "none" }
                    for a in list {
                        option { key: "{a.id}", value: "{a.id}", selected: sig() == a.id, "{a.label}" }
                    }
                }
            }
        }
    };

    rsx! {
        style { {CSS} }
        div { class: "ge",
            div { class: "ge-bar",
                {axis_select("Across", x, axis_list.clone())}
                {axis_select("Down", y, axis_list.clone())}
                {axis_select("Planes", plane, axis_list.clone())}
                button { class: "dw-chip", onclick: move |_| { document::eval(&win_js("key('s')")); }, "Stacked / flat" }
                button { class: "dw-chip", onclick: move |_| { document::eval(&win_js("key('[')")); }, "◀ plane" }
                button { class: "dw-chip", onclick: move |_| { document::eval(&win_js("key(']')")); }, "plane ▶" }
                button { class: "dw-chip", onclick: move |_| { document::eval(&win_js("key('f')")); }, "Fit" }
                for s in suites {
                    label { key: "{s}",
                        input {
                            r#type: "checkbox",
                            checked: !hide().contains(&s),
                            onchange: {
                                let s = s.clone();
                                move |_| {
                                    let mut h = hide.write();
                                    if !h.remove(&s) {
                                        h.insert(s.clone());
                                    }
                                }
                            },
                        }
                        "{s}"
                    }
                }
                span { class: "muted", "{counts}" }
                if let Some(p) = picked() {
                    span { class: "muted", "picked {p}" }
                }
                for m in missing {
                    span { class: "ge-note", "{m}" }
                }
            }
            div { class: "ge-view",
                canvas {
                    id: CANVAS,
                    onmounted: move |_| {
                        if *started.peek() {
                            return;
                        }
                        started.set(true);
                        let base = api_base.clone();
                        spawn(async move {
                            let mut ev = document::eval(&start_js(&base));
                            match ev.recv::<String>().await {
                                Ok(m) if m == "ok" => status.set(Status::Running),
                                Ok(m) => {
                                    status.set(Status::Failed(m));
                                    return;
                                }
                                Err(e) => {
                                    status.set(Status::Failed(e.to_string()));
                                    return;
                                }
                            }
                            while let Ok(m) = ev.recv::<String>().await {
                                match serde_json::from_str::<ses_graphview::controls::Said>(&m) {
                                    Ok(ses_graphview::controls::Said::Picked { node }) => picked.set(node),
                                    Ok(ses_graphview::controls::Said::Toggle { node }) => {
                                        let mut o = open.write();
                                        if !o.remove(&node) {
                                            o.insert(node);
                                        }
                                    }
                                    Err(_) => {}
                                }
                            }
                        });
                    },
                }
                div { id: LABELS, class: "ge-labels" }
                div { class: "ge-keys", "drag: pan · wheel: zoom · click: pick · double-click: open · S stacked/flat · [ ] planes · F fit" }
                match status() {
                    Status::Loading => rsx! { div { class: "ge-msg", "Starting the graph window…" } },
                    Status::Failed(m) => rsx! { div { class: "ge-msg", "The graph window could not start: {m}" } },
                    Status::Running => rsx! {},
                }
            }
        }
    }
}
