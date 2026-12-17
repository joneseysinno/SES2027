//! The 3D graph editor screen (ADR 0113): the window, and a panel that
//! says where you stand and where you can go.
//!
//! It asks the server for the graph itself (`POST .../model`, ADR 0110)
//! and hands it to `start_graph3d` in the wasm package, which lays it out
//! (ADR 0112) and draws it (ADR 0111). Asked again on every save, so an
//! edit elsewhere shows here; where you stand and your trail survive it.

use dioxus::document;
use dioxus::prelude::*;
use serde::Deserialize;
use ses_graphview::SceneRequest;
use ses_ports::NodeRef;
use ses_ui::{EngineerInput, use_api, use_doc_store};

use crate::paths;

const CANVAS: &str = "ses-graph3d-canvas";
const LABELS: &str = "ses-graph3d-labels";

pub const CSS: &str = r#"
.g3 { display: flex; height: 100%; min-height: 520px; gap: 8px; }
.g3-view { position: relative; flex: 1; min-width: 0; background: #16181d; border-radius: 6px; overflow: hidden; }
.g3-view canvas { width: 100%; height: 100%; display: block; outline: none; }
.g3-labels { position: absolute; inset: 0; pointer-events: none; overflow: hidden; font: 12px system-ui, sans-serif; }
.g3-labels span { position: absolute; white-space: nowrap; max-width: 220px; overflow: hidden; text-overflow: ellipsis; padding: 1px 4px; border-radius: 3px; }
.g3-labels .g3-name { color: #aab3c5; }
.g3-labels .g3-lit { color: #f2f5fa; background: rgba(20,22,28,.75); }
.g3-labels .g3-count { color: #ffd75e; font-weight: 600; font-size: 11px; background: rgba(20,22,28,.7); }
.g3-labels .g3-here { color: #111318; background: #ffd75e; font-weight: 600; max-width: none; z-index: 2; }
.g3-keys { position: absolute; left: 8px; bottom: 6px; color: #8a93a6; font: 11px system-ui, sans-serif; pointer-events: none; }
.g3-msg { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; color: #c8cfdb; }
.g3-panel { width: 300px; flex: none; display: flex; flex-direction: column; gap: 8px; overflow-y: auto; font-size: 13px; }
.g3-panel h3 { margin: 4px 0 0; font-size: 12px; text-transform: uppercase; letter-spacing: .04em; color: #8a93a6; }
.g3-here-card { border: 1px solid #ffd75e; border-radius: 6px; padding: 8px; }
.g3-here-card .t { font-weight: 600; font-size: 14px; }
.g3-here-card .s { color: #8a93a6; margin-top: 2px; }
.g3-here-card .f { margin-top: 4px; font-size: 12px; }
.g3-row { display: flex; flex-wrap: wrap; gap: 4px; }
.g3-step { display: block; width: 100%; text-align: left; border: 1px solid #343a46; background: transparent; color: inherit; border-radius: 4px; padding: 4px 6px; cursor: pointer; }
.g3-step:hover { background: rgba(255,215,94,.12); }
.g3-step .w { color: #8a93a6; font-size: 11px; }
.g3-trail button.at { border-color: #ffd75e; }
.g3-badge { display: inline-block; font-size: 11px; padding: 0 5px; border-radius: 8px; margin-left: 6px; }
.g3-badge.good { background: #2f6b3a; color: #e8ffe8; }
.g3-badge.bad { background: #7a2b26; color: #ffe8e6; }
.g3-badge.neutral { background: #3a4050; color: #e6e9f0; }
"#;

/// What the window says after each change (see `said` in ses-wgpu-web).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Said {
    here: Option<Card>,
    second: Option<Card>,
    #[serde(default)]
    steps: Vec<StepSaid>,
    #[serde(default)]
    trail: Vec<Stop>,
    #[serde(default)]
    at: usize,
    #[serde(default)]
    light: String,
    path: Option<usize>,
    #[serde(default)]
    nodes: usize,
    #[serde(default)]
    links: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Card {
    i: u32,
    title: String,
    #[serde(default)]
    subtitle: String,
    badge: Option<Badge>,
    #[serde(default)]
    facts: Vec<(String, String)>,
    within: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Badge {
    text: String,
    tone: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct StepSaid {
    n: usize,
    title: String,
    word: String,
    out: bool,
    hub: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Stop {
    i: u32,
    title: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Found {
    i: u32,
    title: String,
    #[serde(default)]
    subtitle: String,
}

fn call(js: &str) -> String {
    format!("window.sesGraph3d && window.sesGraph3d.{js};")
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
  g = await m.start_graph3d("{CANVAS}", "{LABELS}");
  window.sesGraph3d = g;
}} catch (e) {{
  dioxus.send(String(e && e.message || e));
}}
if (g) {{
  dioxus.send("ok");
  g.on_said(function (json) {{ dioxus.send("said:" + json); }});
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

/// The 3D graph editor for `project`, looking into `scope` (a card such as
/// a calculation's page) or at everything. `on_flat` switches to the 2D
/// editor.
#[component]
pub fn Graph3dEditor(project: NodeRef, scope: Option<NodeRef>, on_flat: EventHandler<()>) -> Element {
    let api = use_api();
    let api_base = api.base_url();
    let store = use_doc_store();
    let mut status = use_signal(|| Status::Loading);
    let mut started = use_signal(|| false);
    let mut fitted = use_signal(|| false);
    let mut said = use_signal(Said::default);
    let mut query = use_signal(String::new);
    let mut found = use_signal(Vec::<Found>::new);
    let mut scope_now = use_signal(move || scope);
    use_effect(use_reactive!(|scope| {
        if *scope_now.peek() != scope {
            scope_now.set(scope);
            fitted.set(false);
        }
    }));

    let model = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let req = SceneRequest { scope: scope_now(), ..SceneRequest::default() };
            let _ = store.changes();
            async move { api.post::<_, serde_json::Value>(&paths::model(project), &req).await }
        })
    };
    use_effect(move || {
        if status() != Status::Running {
            return;
        }
        if let Some(Ok(m)) = &*model.read() {
            let text = m.to_string();
            let lit = serde_json::to_string(&text).unwrap_or_else(|_| "\"{}\"".into());
            let fit = !*fitted.peek();
            document::eval(&call(&format!("set_model({lit}, {fit})")));
            fitted.set(true);
        }
    });
    use_drop(|| {
        document::eval("if (window.sesGraph3d) { window.sesGraph3d.destroy(); delete window.sesGraph3d; }");
    });

    let search = move |q: String| {
        query.set(q.clone());
        if q.trim().is_empty() {
            found.set(Vec::new());
            return;
        }
        spawn(async move {
            let lit = serde_json::to_string(&q).unwrap_or_default();
            let mut ev = document::eval(&format!(
                "dioxus.send(window.sesGraph3d ? window.sesGraph3d.find({lit}) : '[]');"
            ));
            if let Ok(j) = ev.recv::<String>().await {
                found.set(serde_json::from_str(&j).unwrap_or_default());
            }
        });
    };
    let go = move |i: u32| {
        document::eval(&call(&format!("go({i})")));
    };
    let key = move |k: &'static str| {
        document::eval(&call(&format!("key('{k}')")));
    };

    let s = said();
    let error = match &*model.read() {
        Some(Err(e)) => Some(e.to_string()),
        _ => None,
    };
    let light = s.light.clone();
    let lit_class = move |l: &str| if light == l { "dw-chip on" } else { "dw-chip" };

    rsx! {
        style { {CSS} }
        div { class: "g3",
            div { class: "g3-view",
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
                                if let Some(json) = m.strip_prefix("said:")
                                    && let Ok(v) = serde_json::from_str::<Said>(json)
                                {
                                    said.set(v);
                                }
                            }
                        });
                    },
                }
                div { id: LABELS, class: "g3-labels" }
                div { class: "g3-keys",
                    "click: stand on it · 1–9: step · Backspace: back · U: what it depends on · D: what depends on it · Shift-click a second, P: the way between, N: next · O: fold or open this pod · zoom out: pods fold, links bundle · drag: orbit · right-drag: pan · wheel: zoom · F: fit · Esc: let go"
                }
                match status() {
                    Status::Loading => rsx! { div { class: "g3-msg", "Starting the 3D graph editor…" } },
                    Status::Failed(m) => rsx! { div { class: "g3-msg", "The 3D graph editor could not start: {m}" } },
                    Status::Running => rsx! {},
                }
            }
            div { class: "g3-panel",
                div { class: "g3-row",
                    button { class: "dw-chip", title: "The flat editor (draw wires by dragging)", onclick: move |_| on_flat.call(()), "3D ▸ 2D" }
                    button { class: "dw-chip", onclick: move |_| key("f"), "Fit" }
                    span { style: "color:#8a93a6;align-self:center", "{s.nodes} nodes · {s.links} links" }
                }
                if let Some(e) = error {
                    div { class: "ge-msg", "{e}" }
                }
                EngineerInput {
                    compact: true,
                    text: query(),
                    placeholder: "Find a node by name",
                    on_text: search,
                }
                for f in found().into_iter().take(8) {
                    button {
                        key: "{f.i}",
                        class: "g3-step",
                        onclick: move |_| {
                            go(f.i);
                            found.set(Vec::new());
                        },
                        "{f.title}"
                        if !f.subtitle.is_empty() { div { class: "w", "{f.subtitle}" } }
                    }
                }
                match s.here.clone() {
                    None => rsx! {
                        div { style: "color:#8a93a6", "Click a node to stand on it. Its links light up and the list below shows where each one goes." }
                    },
                    Some(h) => rsx! {
                        div { class: "g3-here-card",
                            div { class: "t",
                                "{h.title}"
                                if let Some(b) = h.badge.clone() { span { class: "g3-badge {b.tone}", "{b.text}" } }
                            }
                            if !h.subtitle.is_empty() { div { class: "s", "{h.subtitle}" } }
                            if let Some(w) = h.within.clone() { div { class: "s", "in {w}" } }
                            for (k, v) in h.facts.iter().take(8).cloned() {
                                div { class: "f", b { "{k}: " } "{v}" }
                            }
                        }
                        div { class: "g3-row",
                            button { class: "dw-chip", disabled: s.at == 0, onclick: move |_| key("Backspace"), "◀ Back" }
                            button { class: "dw-chip", disabled: s.at + 1 >= s.trail.len(), onclick: move |_| key("ArrowRight"), "Forward ▶" }
                            button { class: lit_class("up"), title: "Everything this depends on (U)", onclick: move |_| key("u"), "Depends on" }
                            button { class: lit_class("down"), title: "Everything that depends on this (D)", onclick: move |_| key("d"), "Feeds" }
                            button {
                                class: lit_class("path"),
                                disabled: s.second.is_none(),
                                title: "Shift-click a second node, then the shortest way between the two (P)",
                                onclick: move |_| key("p"),
                                "Way to second"
                            }
                            button { class: "dw-chip", title: "Fold or open the pod you stand on (O)", onclick: move |_| key("o"), "Fold / open" }
                            if s.path.is_some() {
                                button { class: "dw-chip", onclick: move |_| key("n"), "Next on the way" }
                            }
                        }
                        if let Some(sec) = s.second.clone() {
                            div { class: "s", style: "color:#8a93a6", "Second: {sec.title}" }
                        }
                        h3 { "Where you can go ({s.steps.len()})" }
                        for st in s.steps.clone() {
                            button {
                                key: "{st.n}",
                                class: "g3-step",
                                onclick: move |_| { document::eval(&call(&format!("step({})", st.n))); },
                                if st.n < 9 { b { "{st.n + 1} " } }
                                "{st.title}"
                                div { class: "w",
                                    if st.out { "→ " } else { "← " }
                                    "{st.word}"
                                    if st.hub { " · through a hub" }
                                }
                            }
                        }
                    },
                }
                if s.trail.len() > 1 {
                    h3 { "Trail" }
                    div { class: "g3-row g3-trail",
                        for (k, t) in s.trail.iter().cloned().enumerate() {
                            button {
                                key: "{k}",
                                class: if k == s.at { "dw-chip at" } else { "dw-chip" },
                                onclick: move |_| go(t.i),
                                "{t.title}"
                            }
                        }
                    }
                }
            }
        }
    }
}
