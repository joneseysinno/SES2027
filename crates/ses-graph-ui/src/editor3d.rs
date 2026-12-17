//! The 3D graph editor screen (ADR 0114): the window, and a panel that
//! says where you stand and where you can go. Editing (ADR 0116): the
//! link tool, taking a link away, undo and redo, each through the suite
//! that owns the link.
//!
//! It asks the server for the graph itself (`POST .../model`, ADR 0111)
//! and hands it to `start_graph3d` in the wasm package, which lays it out
//! (ADR 0113) and draws it (ADR 0112). Asked again on every save, so an
//! edit elsewhere shows here; where you stand and your trail survive it.

use dioxus::document;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use ses_graphview::draw::Cut;
use ses_graphview::views::{Look3d, SavedView};
use ses_graphview::{DrawnLink, LinkDecl, SceneRequest};
use ses_ports::{EdgeId, NodeRef};
use ses_ui::{ApiClient as Api, EngineerInput, use_api, use_doc_store};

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
.g3-flat { position: absolute; inset: 12px; background: #fff; color: #222; border-radius: 6px; display: flex; flex-direction: column; z-index: 5; }
.g3-flat .bar { display: flex; gap: 6px; padding: 6px; border-bottom: 1px solid #ddd; }
.g3-flat .sheet { flex: 1; overflow: auto; padding: 8px; }
.g3-flat .sheet svg { width: 100%; height: auto; }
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
    #[serde(default)]
    link_tool: bool,
    link_from: Option<String>,
}

/// What the window asks for (see `send_asks` in ses-wgpu-web).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum AskSaid {
    Link { from: String, to: String },
    Unlink { kind: String, ends: Vec<String> },
    Undo(serde::de::IgnoredAny),
    Redo(serde::de::IgnoredAny),
}

#[derive(Serialize)]
struct Ends {
    from: NodeRef,
    to: NodeRef,
}

#[derive(Serialize)]
struct Unlink {
    edge: EdgeId,
}

/// One change, to undo or redo: a link drawn or taken away.
#[derive(Clone, Debug, PartialEq)]
enum Op {
    Linked { kind: String, from: NodeRef, to: NodeRef },
    Unlinked { kind: String, from: NodeRef, to: NodeRef },
}

impl Op {
    fn inverse(&self) -> Op {
        match self.clone() {
            Op::Linked { kind, from, to } => Op::Unlinked { kind, from, to },
            Op::Unlinked { kind, from, to } => Op::Linked { kind, from, to },
        }
    }
}

/// The edge of the link `kind` from `from` to `to` in a model (JSON).
fn edge_in(model: &serde_json::Value, kind: &str, from: NodeRef, to: NodeRef) -> Option<EdgeId> {
    let (f, t) = (from.to_string(), to.to_string());
    model["links"].as_array()?.iter().find_map(|l| {
        let ends: Vec<&str> = l["ends"].as_array()?.iter().filter_map(|e| e["key"].as_str()).collect();
        (l["kind"] == kind && ends.first() == Some(&f.as_str()) && ends.get(1) == Some(&t.as_str()))
            .then(|| u128::from_str_radix(l["key"].as_str()?, 16).ok().map(EdgeId))
            .flatten()
    })
}

/// Make the change `op` through the owning suite.
async fn apply(api: &Api, project: NodeRef, model: Option<serde_json::Value>, op: &Op) -> Result<(), String> {
    match op {
        Op::Linked { kind, from, to } => api
            .post_unit(&paths::links(project), &DrawnLink { kind: kind.clone(), from: *from, to: *to })
            .await
            .map_err(|e| e.to_string()),
        Op::Unlinked { kind, from, to } => {
            let edge = model
                .as_ref()
                .and_then(|m| edge_in(m, kind, *from, *to))
                .ok_or_else(|| "that link is no longer there".to_string())?;
            api.post_unit(&paths::unlink(project), &Unlink { edge }).await.map_err(|e| e.to_string())
        }
    }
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
    link: u32,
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

/// Print the flat cut alone, in a frame of its own.
const PRINT_JS: &str = r#"(function(){
  var el = document.getElementById("ses-graph3d-flat"); if (!el) return;
  var f = document.createElement("iframe");
  f.style.cssText = "position:fixed;right:0;bottom:0;width:0;height:0;border:0";
  document.body.appendChild(f);
  var d = f.contentWindow.document;
  d.open(); d.write("<!doctype html><style>@page{size:landscape;margin:10mm}svg{width:100%;height:auto}</style>" + el.innerHTML); d.close();
  setTimeout(function(){ f.contentWindow.focus(); f.contentWindow.print(); setTimeout(function(){ f.remove(); }, 1000); }, 50);
})();"#;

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
  g.on_ask(function (json) {{ dioxus.send("ask:" + json); }});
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
/// a calculation's page) or at everything.
#[component]
pub fn Graph3dEditor(project: NodeRef, scope: Option<NodeRef>) -> Element {
    let api = use_api();
    let api_base = api.base_url();
    let store = use_doc_store();
    let mut status = use_signal(|| Status::Loading);
    let mut started = use_signal(|| false);
    let mut fitted = use_signal(|| false);
    let mut said = use_signal(Said::default);
    let mut query = use_signal(String::new);
    let mut found = use_signal(Vec::<Found>::new);
    // Said to the person about a change: what was linked, or why not.
    let mut note = use_signal(String::new);
    // A link with more than one kind it could be: (from, to, kinds).
    let mut choices = use_signal(Vec::<(NodeRef, NodeRef, LinkDecl)>::new);
    let mut undo = use_signal(Vec::<Op>::new);
    let mut redo = use_signal(Vec::<Op>::new);
    let mut scope_now = use_signal(move || scope);
    // Saved views (ADR 0117): the name being typed, a look waiting for its
    // scope's model, and the flat cut being shown.
    let mut view_name = use_signal(String::new);
    let mut pending_look = use_signal(|| None::<String>);
    let mut flat = use_signal(|| None::<String>);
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
            if let Some(look) = pending_look.write().take() {
                let lit = serde_json::to_string(&look).unwrap_or_default();
                document::eval(&call(&format!("set_look({lit})")));
            }
        }
    });
    use_drop(|| {
        document::eval("if (window.sesGraph3d) { window.sesGraph3d.destroy(); delete window.sesGraph3d; }");
    });

    // Run a change, then remember it for undo.
    let run = {
        let api = api.clone();
        move |op: Op, record: bool| {
            let api = api.clone();
            spawn(async move {
                let m = model.peek().as_ref().and_then(|r| r.as_ref().ok().cloned());
                match apply(&api, project, m, &op).await {
                    Ok(()) => {
                        if record {
                            undo.write().push(op.clone());
                            redo.write().clear();
                        }
                        note.set(match &op {
                            Op::Linked { kind, .. } => format!("Linked ({kind})."),
                            Op::Unlinked { kind, .. } => format!("Link taken away ({kind})."),
                        });
                    }
                    Err(e) => note.set(e),
                }
            });
        }
    };
    let ask = {
        let api = api.clone();
        let run = run.clone();
        move |a: AskSaid| {
            let api = api.clone();
            let run = run.clone();
            match a {
                AskSaid::Link { from, to } => {
                    let (Ok(from), Ok(to)) = (from.parse::<NodeRef>(), to.parse::<NodeRef>()) else {
                        note.set("Those two are not nodes a suite can link.".into());
                        return;
                    };
                    spawn(async move {
                        // Either way round: the suites say what fits.
                        let mut found = Vec::new();
                        for (x, y) in [(from, to), (to, from)] {
                            if let Ok(list) = api.post::<_, Vec<LinkDecl>>(&paths::offers(project), &Ends { from: x, to: y }).await {
                                found.extend(list.into_iter().map(|d| (x, y, d)));
                            }
                        }
                        match found.len() {
                            0 => note.set("No suite declares a link between those two.".into()),
                            1 => {
                                let (x, y, d) = found.remove(0);
                                run(Op::Linked { kind: d.kind, from: x, to: y }, true);
                            }
                            _ => {
                                note.set("Pick the link:".into());
                                choices.set(found);
                            }
                        }
                    });
                }
                AskSaid::Unlink { kind, ends, .. } => {
                    let (Some(Ok(from)), Some(Ok(to))) = (ends.first().map(|e| e.parse::<NodeRef>()), ends.get(1).map(|e| e.parse::<NodeRef>())) else {
                        note.set("Only a link with two ends can be taken away here.".into());
                        return;
                    };
                    run(Op::Unlinked { kind, from, to }, true);
                }
                AskSaid::Undo(_) => {
                    let Some(op) = undo.write().pop() else {
                        note.set("Nothing to undo.".into());
                        return;
                    };
                    redo.write().push(op.clone());
                    run(op.inverse(), false);
                }
                AskSaid::Redo(_) => {
                    let Some(op) = redo.write().pop() else {
                        note.set("Nothing to redo.".into());
                        return;
                    };
                    undo.write().push(op.clone());
                    run(op, false);
                }
            }
        }
    };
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

    let mut views = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<SavedView>>(&paths::views(project)).await }
        })
    };
    let save_view = {
        let api = api.clone();
        move |_| {
            let name = view_name.peek().trim().to_string();
            if name.is_empty() {
                note.set("Name the view first.".into());
                return;
            }
            let api = api.clone();
            let existing = match &*views.peek() {
                Some(Ok(list)) => list.iter().find(|v| v.name.eq_ignore_ascii_case(&name)).cloned(),
                _ => None,
            };
            spawn(async move {
                let mut ev = document::eval(
                    "dioxus.send(window.sesGraph3d ? window.sesGraph3d.look() : '');",
                );
                let look = ev
                    .recv::<String>()
                    .await
                    .ok()
                    .and_then(|j| serde_json::from_str::<Look3d>(&j).ok());
                let view = SavedView {
                    id: existing.as_ref().and_then(|v| v.id),
                    name: name.clone(),
                    request: SceneRequest { scope: *scope_now.peek(), ..SceneRequest::default() },
                    cut: Cut::Stacked { tilt: 1.0 },
                    version: existing.map_or(0, |v| v.version),
                    look,
                };
                match api.post::<_, SavedView>(&paths::views(project), &view).await {
                    Ok(_) => note.set(format!("View \u{201c}{name}\u{201d} saved.")),
                    Err(e) => note.set(e.to_string()),
                }
                views.restart();
            });
        }
    };
    let mut apply_view = move |v: SavedView| {
        view_name.set(v.name.clone());
        let Some(look) = v.look.as_ref().and_then(|l| serde_json::to_string(l).ok()) else {
            note.set("This view was saved by the old 2D editor: it keeps no 3D look.".into());
            return;
        };
        if v.request.scope != *scope_now.peek() {
            // The model for that scope comes first; the look follows it.
            pending_look.set(Some(look));
            fitted.set(true);
            scope_now.set(v.request.scope);
        } else {
            let lit = serde_json::to_string(&look).unwrap_or_default();
            document::eval(&call(&format!("set_look({lit})")));
        }
    };
    let delete_view = {
        let api = api.clone();
        move |id: NodeRef| {
            let api = api.clone();
            spawn(async move {
                if let Err(e) = api.delete(&paths::view(project, id)).await {
                    note.set(e.to_string());
                }
                views.restart();
            });
        }
    };
    let saved: Vec<SavedView> = match &*views.read() {
        Some(Ok(list)) => list.clone(),
        _ => Vec::new(),
    };
    let show_flat = move |_| {
        spawn(async move {
            let title = view_name.peek().trim().to_string();
            let title = if title.is_empty() { "Graph (flat cut)".to_string() } else { title };
            let lit = serde_json::to_string(&title).unwrap_or_default();
            let mut ev = document::eval(&format!(
                "dioxus.send(window.sesGraph3d ? window.sesGraph3d.flat_svg({lit}) : '');"
            ));
            if let Ok(svg) = ev.recv::<String>().await
                && !svg.is_empty()
            {
                flat.set(Some(svg));
            }
        });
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
                        let mut ask = ask.clone();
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
                                } else if let Some(json) = m.strip_prefix("ask:")
                                    && let Ok(a) = serde_json::from_str::<AskSaid>(json)
                                {
                                    ask(a);
                                }
                            }
                        });
                    },
                }
                div { id: LABELS, class: "g3-labels" }
                if let Some(svg) = flat() {
                    div { class: "g3-flat",
                        div { class: "bar",
                            button { class: "dw-chip", onclick: move |_| { document::eval(PRINT_JS); }, "Print" }
                            button { class: "dw-chip", onclick: move |_| flat.set(None), "Close" }
                            span { style: "align-self:center;color:#666", "What is shown now, from above. Drags and folds print as they are." }
                        }
                        div { id: "ses-graph3d-flat", class: "sheet", dangerous_inner_html: "{svg}" }
                    }
                }
                div { class: "g3-keys",
                    "click: stand on it · 1–9: step · Backspace: back · U: what it depends on · D: what depends on it · Shift-click a second, P: the way between, N: next · O: fold or open this pod · L: link tool · Ctrl+Z: undo · zoom out: pods fold, links bundle · drag: orbit · right-drag: pan · wheel: zoom · F: fit · Esc: let go"
                }
                match status() {
                    Status::Loading => rsx! { div { class: "g3-msg", "Starting the 3D graph editor…" } },
                    Status::Failed(m) => rsx! { div { class: "g3-msg", "The 3D graph editor could not start: {m}" } },
                    Status::Running => rsx! {},
                }
            }
            div { class: "g3-panel",
                div { class: "g3-row",
                    button { class: "dw-chip", onclick: move |_| key("f"), "Fit" }
                    span { style: "color:#8a93a6;align-self:center", "{s.nodes} nodes · {s.links} links" }
                    button { class: "dw-chip", title: "The layout from above, for paper", onclick: show_flat, "Flat cut (print)" }
                }
                h3 { "Views" }
                div { class: "g3-row",
                    EngineerInput {
                        text: view_name(),
                        placeholder: "Name this view",
                        on_text: move |t: String| view_name.set(t),
                    }
                    button { class: "dw-chip", title: "Keep drags, folds and the camera under this name", onclick: save_view, "Save" }
                }
                for v in saved.into_iter() {
                    div { key: "{v.name}", class: "g3-row",
                        button {
                            class: "dw-chip",
                            style: "flex:1;text-align:left",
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
                if let Some(e) = error {
                    div { class: "ge-msg", "{e}" }
                }
                div { class: "g3-row",
                    button {
                        class: if s.link_tool { "dw-chip on" } else { "dw-chip" },
                        title: "Draw a link: drag from one node to another, or click each (L). The suites say which links fit.",
                        onclick: move |_| key("l"),
                        if s.link_tool { "Linking… (Esc)" } else { "Link" }
                    }
                    button { class: "dw-chip", disabled: undo().is_empty(), title: "Ctrl+Z", onclick: move |_| key("undo"), "Undo" }
                    button { class: "dw-chip", disabled: redo().is_empty(), title: "Ctrl+Shift+Z", onclick: move |_| key("redo"), "Redo" }
                }
                if let Some(f) = s.link_from.clone() {
                    div { style: "color:#ffd75e", "From {f}: click the other end." }
                }
                if !note().is_empty() {
                    div { style: "color:#c8cfdb", "{note}" }
                }
                for (k, (x, y, d)) in choices().into_iter().enumerate() {
                    button {
                        key: "{k}",
                        class: "g3-step",
                        onclick: {
                            let run = run.clone();
                            move |_| {
                                choices.set(Vec::new());
                                run(Op::Linked { kind: d.kind.clone(), from: x, to: y }, true);
                            }
                        },
                        "{d.label}"
                        div { class: "w", "{d.suite} · {d.kind}" }
                    }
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
                            div { key: "{st.n}", style: "display:flex;gap:4px;align-items:stretch",
                                button {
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
                                if !st.hub {
                                    button {
                                        class: "dw-chip",
                                        title: "Take this link away (the suite that owns it decides)",
                                        onclick: move |_| { document::eval(&call(&format!("unlink({})", st.link))); },
                                        "✕"
                                    }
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
