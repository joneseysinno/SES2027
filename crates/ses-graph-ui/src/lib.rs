//! The node editor window (ADR 0038, G4): every suite's part of one
//! project, drawn on WebGPU by the wasm package the server hands out
//! (`start_graph` in `ses-wgpu-web`).
//!
//! This screen picks the axes, the cut (stacked suite planes or one plane
//! flat) and the suites shown, asks the server for the scene
//! (`POST /api/graph/projects/{id}/scene`), and hands it to the window. It
//! asks again whenever the change feed announces a save, so an edit in the
//! drafting window or a plan shows here.
//!
//! Editing (G5): drag from one card to another to draw a wire. The server
//! says which links may be drawn between the two (`offers`); one is sent
//! at once, several are offered as buttons, none is explained. The suite
//! that owns the link's kind applies its own rule. The picked card's
//! links are listed with a button to take each away.
//!
//! Not a suite: it shows every suite's nodes and imports none of them.

use std::collections::BTreeSet;

use dioxus::document;
use dioxus::prelude::*;
use ses_graphview::controls::Said;
use ses_graphview::{AxisDecl, AxisMap, DrawnLink, LinkDecl, SceneReply, SceneRequest};
use ses_ports::{EdgeId, NodeRef};
use ses_ui::{WindowRequest, use_action, use_api, use_doc_store, use_get, use_windows};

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

    pub fn offers(project: impl Display) -> String {
        format!("/api/graph/projects/{project}/offers")
    }

    pub fn links(project: impl Display) -> String {
        format!("/api/graph/projects/{project}/links")
    }

    pub fn unlink(project: impl Display) -> String {
        format!("/api/graph/projects/{project}/unlink")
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

#[derive(serde::Serialize)]
struct Ends {
    from: NodeRef,
    to: NodeRef,
}

#[derive(serde::Serialize)]
struct Unlink {
    edge: EdgeId,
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
    let action = use_action();
    // A wire with more than one kind it could be: (from, to, kinds).
    let mut choices = use_signal(Vec::<(NodeRef, NodeRef, LinkDecl)>::new);
    let mut said = use_signal(String::new);
    let wire_api = api.clone();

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
        let api = api.clone();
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
                api.post::<_, SceneReply>(&paths::scene(project), &req)
                    .await
            }
        })
    };

    // Hand each scene to the window; fit when the axes changed.
    use_effect(move || {
        let running = status() == Status::Running;
        if let (true, Some(Ok(reply))) = (running, &*scene.read()) {
            let text = serde_json::to_string(reply).unwrap_or_default();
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
        Some(Ok(r)) => r.missing.clone(),
        Some(Err(e)) => vec![e.to_string()],
        None => Vec::new(),
    };
    let counts = match &*scene.read() {
        Some(Ok(r)) => format!(
            "{} cards, {} wires",
            r.scene.cards.len(),
            r.scene.wires.len()
        ),
        _ => String::new(),
    };
    // The picked card's wires: (edge, label, the other card's title).
    fn title_of(r: &SceneReply, n: &NodeRef) -> String {
        r.scene
            .card(n)
            .map(|c| c.title.clone())
            .unwrap_or_else(|| n.to_string())
    }
    let (picked_title, picked_wires): (String, Vec<(EdgeId, String, String)>) =
        match (&*scene.read(), picked()) {
            (Some(Ok(r)), Some(p)) => (
                title_of(r, &p),
                r.scene
                    .wires
                    .iter()
                    .filter(|w| w.from.card == p || w.to.card == p)
                    .map(|w| {
                        let other = if w.from.card == p {
                            &w.to.card
                        } else {
                            &w.from.card
                        };
                        (w.edge, w.label.clone(), title_of(r, other))
                    })
                    .collect(),
            ),
            _ => (String::new(), Vec::new()),
        };
    let titles = move |a: NodeRef, b: NodeRef| -> (String, String) {
        match &*scene.peek() {
            Some(Ok(r)) => (title_of(r, &a), title_of(r, &b)),
            _ => (a.to_string(), b.to_string()),
        }
    };
    let draw_link = {
        let api = api.clone();
        move |d: DrawnLink| {
            let api = api.clone();
            choices.set(Vec::new());
            action.run(async move {
                api.post_unit(&paths::links(project), &d).await?;
                said.set(String::new());
                Ok(())
            });
        }
    };
    let remove_link = {
        let api = api.clone();
        move |edge: EdgeId| {
            let api = api.clone();
            action.run(async move {
                api.post_unit(&paths::unlink(project), &Unlink { edge })
                    .await?;
                Ok(())
            });
        }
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
                for (from, to, d) in choices() {
                    button {
                        key: "{d.kind}",
                        class: "dw-chip on",
                        onclick: {
                            let mut draw_link = draw_link.clone();
                            let kind = d.kind.clone();
                            move |_| draw_link(DrawnLink { kind: kind.clone(), from, to })
                        },
                        "{d.label}"
                    }
                }
                if !said().is_empty() {
                    span { class: "ge-note", "{said}" }
                }
                {action.error()}
                for m in missing {
                    span { class: "ge-note", "{m}" }
                }
            }
            if !picked_title.is_empty() {
                div { class: "ge-bar",
                    strong { "{picked_title}" }
                    if picked_wires.is_empty() {
                        span { class: "muted", "no links drawn here" }
                    }
                    for (edge, label, other) in picked_wires {
                        span { key: "{edge.0}", class: "dw-chip",
                            "{label} · {other} "
                            button {
                                class: "dw-chip",
                                title: "Take this link away (the suite that owns it decides)",
                                onclick: {
                                    let remove_link = remove_link.clone();
                                    move |_| remove_link(edge)
                                },
                                "✕"
                            }
                        }
                    }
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
                        let wire_api = wire_api.clone();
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
                                match serde_json::from_str::<Said>(&m) {
                                    Ok(Said::Picked { node }) => picked.set(node),
                                    Ok(Said::Toggle { node }) => {
                                        let mut o = open.write();
                                        if !o.remove(&node) {
                                            o.insert(node);
                                        }
                                    }
                                    Ok(Said::Wire { from, to }) => {
                                        let (a, b) = titles(from, to);
                                        // Either way round: a task about a
                                        // thing, or a thing a task is about.
                                        let mut found = Vec::new();
                                        for (x, y) in [(from, to), (to, from)] {
                                            if let Ok(list) = wire_api
                                                .post::<_, Vec<LinkDecl>>(
                                                    &paths::offers(project),
                                                    &Ends { from: x, to: y },
                                                )
                                                .await
                                            {
                                                found.extend(list.into_iter().map(|d| (x, y, d)));
                                            }
                                        }
                                        match found.len() {
                                            0 => said.set(format!(
                                                "Nothing links {a} and {b}: no suite declares that link."
                                            )),
                                            1 => {
                                                let (x, y, d) = found.remove(0);
                                                let api = wire_api.clone();
                                                let r = api
                                                    .post_unit(
                                                        &paths::links(project),
                                                        &DrawnLink { kind: d.kind.clone(), from: x, to: y },
                                                    )
                                                    .await;
                                                said.set(match r {
                                                    Ok(()) => format!("{a} · {} · {b}", d.label),
                                                    Err(e) => e.to_string(),
                                                });
                                            }
                                            _ => {
                                                said.set(format!("{a} and {b}: pick the link"));
                                                choices.set(found);
                                            }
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
