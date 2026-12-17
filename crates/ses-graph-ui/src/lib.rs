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
//! Saved views: the axes, cut, open cards and hidden suites under a name,
//! per project.
//!
//! Not a suite: it shows every suite's nodes and imports none of them.

pub mod editor3d;
pub mod space;

use std::collections::{BTreeMap, BTreeSet};

use dioxus::document;
use dioxus::prelude::*;
use ses_graphview::controls::Said;
use ses_graphview::draw::Cut;
use ses_graphview::views::SavedView;
use ses_graphview::{AxisDecl, AxisMap, DrawnLink, LinkDecl, SceneReply, SceneRequest};
use ses_ports::{EdgeId, NodeRef};
use ses_ui::{
    EngineerInput, WindowRequest, use_action, use_api, use_doc_store, use_get, use_windows,
};

const CANVAS: &str = "ses-graph-canvas";
const LABELS: &str = "ses-graph-labels";
const CHIP: &str = "ses-graph-chip";

/// Where the routes are.
pub mod paths {
    use std::fmt::Display;

    pub fn declarations() -> String {
        "/api/graph/declarations".into()
    }

    pub fn scene(project: impl Display) -> String {
        format!("/api/graph/projects/{project}/scene")
    }

    /// The graph itself, no layout (the 3D graph editor, ADR 0110).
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
.ge-chip { position: absolute; display: none; pointer-events: none; white-space: pre; font: 12px/1.45 ui-monospace, Menlo, monospace; color: #eef2f8; background: rgba(10, 12, 16, 0.82); border: 1px solid rgba(255, 255, 255, 0.12); border-radius: 6px; padding: 4px 8px; }
.ge-labels.three span { position: absolute; white-space: nowrap; max-width: 170px; overflow: hidden; text-overflow: ellipsis; font-size: 12px; line-height: 1; padding: 3px 6px; border-radius: 4px; background: rgba(10,12,16,0.72); color: #dce6f5; }
.ge-labels.three span.lv-System { color: #c9d6ff; font-weight: 600; font-size: 13px; }
.ge-labels.three span.lv-Assembly { color: #8fd6ff; font-weight: 600; }
.ge-labels.three span.lv-Element { color: #f6e2b0; }
.ge-labels.three span.lv-lit { max-width: none; z-index: 2; color: #111318; background: #ffeb73; font-weight: 600; }
.ge-labels.three span.lv-link { max-width: none; z-index: 3; color: #111318; background: #ffeb73; border: 1px solid #fff; }
.ge-window { padding: 10px; height: calc(100vh - 20px); box-sizing: border-box; }
"#;

fn win_js(call: &str) -> String {
    format!("window.sesGraph && window.sesGraph['{CANVAS}'] && window.sesGraph['{CANVAS}'].{call};")
}

/// `three`: the drafting window's graphics in graph mode (3D, curved
/// edges you click, cards you drag); else the flat 2D window.
fn start_js(base: &str, three: bool) -> String {
    let base = base.trim_end_matches('/');
    if three {
        return format!(
            r#"
let g;
try {{
  if (!window.isSecureContext) throw new Error("this page (" + location.origin + ") is not a secure context, so the webview hides WebGPU");
  if (!navigator.gpu) throw new Error("this webview has no WebGPU");
  const m = await import("{base}/assets/wgpu/ses_wgpu_web.js");
  await m.default();
  window.sesGraph = window.sesGraph || {{}};
  g = await m.start("{CANVAS}", "{CHIP}", "", "imperial");
  g.set_graph_mode(true);
  g.set_labels("{LABELS}");
  window.sesGraph["{CANVAS}"] = g;
}} catch (e) {{
  dioxus.send(String(e && e.message || e));
}}
if (g) {{
  g.on_pick(function (json) {{ dioxus.send("pick:" + json); }});
  g.on_moved(function (json) {{ dioxus.send("moved:" + json); }});
  dioxus.send("ok");
  await new Promise(function () {{}});
}}
"#
        );
    }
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

/// What the 3D window says after a click.
#[derive(serde::Deserialize)]
struct Pick {
    node: Option<String>,
    link: Option<usize>,
}

/// What the 3D window says when a dragged card is let go (inches).
#[derive(serde::Deserialize)]
struct Moved {
    node: String,
    by: [f64; 3],
}

#[derive(Clone, PartialEq)]
enum Status {
    Loading,
    Running,
    Failed(String),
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
        style { {CSS} }
        div { class: "ge-window", GraphEditor { project, focus } }
    }
}

#[component]
pub fn GraphEditor(project: NodeRef, #[props(default)] focus: Option<NodeRef>) -> Element {
    // The card looked into: a calc shows its page (None: the whole project).
    let mut scope = use_signal(move || focus);
    let api = use_api();
    let api_base = api.base_url();
    let store = use_doc_store();
    let mut status = use_signal(|| Status::Loading);
    let mut started = use_signal(|| false);
    // Looking into a page: inputs on the left, results on the right.
    let mut x = use_signal(move || if focus.is_some() { "flow_order" } else { "containment" }.to_string());
    let mut y = use_signal(String::new);
    let mut plane = use_signal(|| "suite".to_string());
    let mut view_name = use_signal(String::new);
    let mut views = {
        let store = store.clone();
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let _ = store.changes();
            async move { api.get::<Vec<SavedView>>(&paths::views(project)).await }
        })
    };
    let mut hide = use_signal(BTreeSet::<String>::new);
    let mut open = use_signal(BTreeSet::<NodeRef>::new);
    let mut picked = use_signal(|| None::<NodeRef>);
    // 3D (the drafting window's graphics) unless the person asks for 2D.
    let mut three = use_signal(|| true);
    // Where the person dragged cards to, on top of the axes (inches).
    let mut moves = use_signal(BTreeMap::<NodeRef, [f64; 3]>::new);
    // The edge picked in 3D.
    let mut picked_edge = use_signal(|| None::<EdgeId>);
    // Cards opened for the person once already (closing one keeps it shut).
    let mut auto_opened = use_signal(BTreeSet::<NodeRef>::new);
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
                scope: scope(),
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
        if let (true, true, Some(Ok(reply))) = (running, three(), &*scene.read()) {
            // Look into a page with its pods open: every container opens
            // once by itself; one the person shut stays shut.
            let shut: Vec<NodeRef> = reply
                .scene
                .cards
                .iter()
                .filter(|c| c.container && !c.open && !auto_opened.peek().contains(&c.node))
                .map(|c| c.node)
                .collect();
            if !shut.is_empty() && scope.peek().is_some() {
                auto_opened.write().extend(shut.iter().copied());
                open.write().extend(shut);
                return;
            }
            let s = space::space(&reply.scene, &moves.peek());
            let text = serde_json::to_string(&s).unwrap_or_default();
            let lit = serde_json::to_string(&text).unwrap_or_else(|_| "\"{}\"".into());
            let now = axes();
            let call = if fitted.peek().as_ref() != Some(&now) { "set_scene" } else { "update_scene" };
            document::eval(&win_js(&format!("{call}({lit})")));
            fitted.set(Some(now));
            return;
        }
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
    // The edge picked in 3D: (edge, "A · feeds · B").
    let edge_said: Option<(EdgeId, String)> = match (&*scene.read(), picked_edge()) {
        (Some(Ok(r)), Some(e)) => r.scene.wires.iter().find(|w| w.edge == e).map(|w| {
            (e, format!("{} · {} → {}", title_of(r, &w.from.card), w.label, title_of(r, &w.to.card)))
        }).or_else(|| r.scene.hubs.iter().find(|h| h.edge == e).map(|h| {
            let ends: Vec<String> = h.spokes.iter().map(|(role, end)| format!("{role}: {}", title_of(r, &end.card))).collect();
            (e, format!("{} · {}", h.label, ends.join(", ")))
        })),
        _ => None,
    };
    let picked_container = match (&*scene.read(), picked()) {
        (Some(Ok(r)), Some(p)) => r.scene.card(&p).filter(|c| c.container).map(|c| (p, c.open)),
        _ => None,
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
    let save_view = {
        let api = api.clone();
        move |_| {
            let name = view_name.peek().trim().to_string();
            if name.is_empty() {
                return;
            }
            let api = api.clone();
            let existing = match &*views.peek() {
                Some(Ok(list)) => list
                    .iter()
                    .find(|v| v.name.eq_ignore_ascii_case(&name))
                    .cloned(),
                _ => None,
            };
            let request = SceneRequest {
                axes: axes(),
                open: open.peek().clone(),
                hide: hide.peek().clone(),
                moves: moves.peek().clone(),
                ..SceneRequest::default()
            };
            action.run(async move {
                let mut ev = document::eval(&format!(
                    "dioxus.send(window.sesGraph && window.sesGraph['{CANVAS}'] && window.sesGraph['{CANVAS}'].cut ? window.sesGraph['{CANVAS}'].cut() : '');"
                ));
                let cut = ev
                    .recv::<String>()
                    .await
                    .ok()
                    .and_then(|j| serde_json::from_str::<Cut>(&j).ok())
                    .unwrap_or(Cut::Stacked { tilt: 1.0 });
                let view = SavedView {
                    id: existing.as_ref().and_then(|v| v.id),
                    name,
                    request,
                    cut,
                    version: existing.map_or(0, |v| v.version),
                };
                api.post::<_, SavedView>(&paths::views(project), &view).await?;
                views.restart();
                Ok(())
            });
        }
    };
    let mut apply_view = move |v: SavedView| {
        let pick = |a: &Option<String>| a.clone().unwrap_or_default();
        x.set(pick(&v.request.axes.x));
        y.set(pick(&v.request.axes.y));
        plane.set(pick(&v.request.axes.plane));
        open.set(v.request.open.clone());
        hide.set(v.request.hide.clone());
        moves.set(v.request.moves.clone());
        fitted.set(None);
        view_name.set(v.name.clone());
        let call = match v.cut {
            Cut::Flat { plane } => format!("set_cut('flat', {plane})"),
            Cut::Stacked { tilt } => format!("set_cut('stacked', {tilt})"),
        };
        if !three() {
            document::eval(&win_js(&call));
        }
    };
    let delete_view = {
        let api = api.clone();
        move |id: NodeRef| {
            let api = api.clone();
            action.run(async move {
                api.delete(&paths::view(project, id)).await?;
                views.restart();
                Ok(())
            });
        }
    };
    let saved: Vec<SavedView> = match &*views.read() {
        Some(Ok(list)) => list.clone(),
        _ => Vec::new(),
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

    // 3D: the 3D graph editor (ADR 0113), on the graph model with its
    // own layout and travel. 2D stays until editing moves over (stage 6).
    if three() {
        return rsx! {
            style { {CSS} }
            editor3d::Graph3dEditor {
                project,
                scope: scope(),
                on_flat: move |_| {
                    started.set(false);
                    status.set(Status::Loading);
                    three.set(false);
                },
            }
        };
    }

    rsx! {
        style { {CSS} }
        div { class: "ge",
            div { class: "ge-bar",
                {axis_select("Across", x, axis_list.clone())}
                {axis_select("Down", y, axis_list.clone())}
                {axis_select("Planes", plane, axis_list.clone())}
                button {
                    class: "dw-chip on",
                    title: "3D: the drafting window's graphics (orbit, click an edge, drag a card). 2D: the flat editor (draw wires by dragging)",
                    onclick: move |_| {
                        document::eval(&format!(
                            "if (window.sesGraph && window.sesGraph['{CANVAS}']) {{ window.sesGraph['{CANVAS}'].destroy(); delete window.sesGraph['{CANVAS}']; }}"
                        ));
                        picked_edge.set(None);
                        fitted.set(None);
                        started.set(false);
                        status.set(Status::Loading);
                        three.set(!three());
                    },
                    if three() { "3D ▸ 2D" } else { "2D ▸ 3D" }
                }
                if !three() {
                    button { class: "dw-chip", onclick: move |_| { document::eval(&win_js("key('s')")); }, "Stacked / flat" }
                    button { class: "dw-chip", onclick: move |_| { document::eval(&win_js("key('[')")); }, "◀ plane" }
                    button { class: "dw-chip", onclick: move |_| { document::eval(&win_js("key(']')")); }, "plane ▶" }
                }
                button { class: "dw-chip", onclick: move |_| { document::eval(&win_js("key('f')")); }, "Fit" }
                if three() && !moves().is_empty() {
                    button {
                        class: "dw-chip",
                        title: "Put every dragged card back where the axes place it",
                        onclick: move |_| { moves.set(BTreeMap::new()); fitted.set(None); },
                        "Undo moves"
                    }
                }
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
                if scope().is_some() {
                    button {
                        class: "dw-chip",
                        title: "Leave this card and show the whole project",
                        onclick: move |_| scope.set(None),
                        "Whole project"
                    }
                }
                if let Some(p) = picked() {
                    if scope() != Some(p) {
                        button {
                            class: "dw-chip",
                            title: "Show what is inside the picked card (a calculation opens into its page)",
                            onclick: move |_| scope.set(Some(p)),
                            "Look inside"
                        }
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
            div { class: "ge-bar",
                span { class: "muted", "Views" }
                for v in saved {
                    span { key: "{v.name}", class: "dw-chip",
                        button {
                            class: "dw-chip",
                            onclick: {
                                let v = v.clone();
                                move |_| apply_view(v.clone())
                            },
                            "{v.name}"
                        }
                        if let Some(id) = v.id {
                            button {
                                class: "dw-chip",
                                title: "Delete this view",
                                onclick: {
                                    let delete_view = delete_view.clone();
                                    move |_| delete_view(id)
                                },
                                "✕"
                            }
                        }
                    }
                }
                EngineerInput {
                    compact: true,
                    style: "width:180px",
                    text: view_name(),
                    placeholder: "View name",
                    on_text: move |t: String| view_name.set(t),
                }
                button { class: "dw-chip", onclick: save_view, "Save view" }
            }
            if !picked_title.is_empty() {
                div { class: "ge-bar",
                    strong { "{picked_title}" }
                    if let Some((p, is_open)) = picked_container {
                        button {
                            class: "dw-chip",
                            title: "Show or hide what is inside this card",
                            onclick: move |_| {
                                let mut o = open.write();
                                if !o.remove(&p) {
                                    o.insert(p);
                                }
                            },
                            if is_open { "Close" } else { "Open" }
                        }
                    }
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
            if let Some((edge, text)) = edge_said {
                div { class: "ge-bar",
                    span { class: "dw-chip on", "Edge: {text}" }
                    button {
                        class: "dw-chip",
                        title: "Take this link away (the suite that owns it decides)",
                        onclick: {
                            let remove_link = remove_link.clone();
                            move |_| remove_link(edge)
                        },
                        "✕ unlink"
                    }
                }
            }
            div { class: "ge-view",
                canvas {
                    key: "{three}",
                    id: CANVAS,
                    onmounted: move |_| {
                        if *started.peek() {
                            return;
                        }
                        started.set(true);
                        let base = api_base.clone();
                        let wire_api = wire_api.clone();
                        spawn(async move {
                            let mut ev = document::eval(&start_js(&base, *three.peek()));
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
                                if let Some(json) = m.strip_prefix("pick:") {
                                    if let Ok(p) = serde_json::from_str::<Pick>(json) {
                                        picked.set(p.node.and_then(|k| k.parse().ok()));
                                        let edge = match (&*scene.peek(), p.link) {
                                            (Some(Ok(r)), Some(k)) => space::edges(&r.scene).get(k).copied(),
                                            _ => None,
                                        };
                                        picked_edge.set(edge);
                                    }
                                    continue;
                                }
                                if let Some(json) = m.strip_prefix("moved:") {
                                    if let Ok(mv) = serde_json::from_str::<Moved>(json) {
                                        if let Ok(n) = mv.node.parse::<NodeRef>() {
                                            let mut all = moves.write();
                                            let at = all.entry(n).or_insert([0.0; 3]);
                                            for i in 0..3 {
                                                at[i] += mv.by[i];
                                            }
                                        }
                                    }
                                    continue;
                                }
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
                div { id: LABELS, class: if three() { "ge-labels three" } else { "ge-labels" } }
                div { id: CHIP, class: "ge-chip" }
                if three() {
                    div { class: "ge-keys", "drag a card or pod: move it · drag empty space, Alt-drag or middle-drag: orbit · right-drag: pan · wheel: zoom · click a card or an edge: light it up · F fit" }
                } else {
                    div { class: "ge-keys", "drag: pan · wheel: zoom · click: pick · double-click: open · S stacked/flat · [ ] planes · F fit" }
                }
                match status() {
                    Status::Loading => rsx! { div { class: "ge-msg", "Starting the graph window…" } },
                    Status::Failed(m) => rsx! { div { class: "ge-msg", "The graph window could not start: {m}" } },
                    Status::Running => rsx! {},
                }
            }
        }
    }
}
