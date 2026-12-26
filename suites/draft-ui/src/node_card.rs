//! The right-click card in the drafting window: one node, and everything
//! it is related to (aj 2026-12-14: "right click on a node and see its
//! relationships: analysis sheet, material, etc.").
//!
//! The window says which node was clicked and the chain of nodes it sits
//! in (a joist, its joist bay, the floor, the building), each with what
//! the drawing knows about it (facts) and the graph node it stands for.
//! The card asks the graph about that node
//! (`GET /api/graph/projects/{id}/around/{node}`): every suite's links to
//! it, read from its side ("this bears on the footing", "the beam check
//! checks this"). A related node that is in the window is a click away
//! (the window flies to it); one with its own screen (an analysis sheet)
//! opens there.
//!
//! Nothing here knows what a wall or a beam is: the words are the
//! suites' declarations and the things' own properties.

use dioxus::prelude::*;
use serde::Deserialize;
use ses_ports::describe::{Around, NearLink, Tone};

/// One step of the chain the window sends.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ChainLink {
    pub key: String,
    pub label: String,
    pub level: String,
    #[serde(default)]
    pub node: Option<String>,
    #[serde(default)]
    pub facts: Vec<(String, String)>,
}

/// A right click: where (CSS px over the canvas) and the chain, clicked
/// node first.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Context {
    pub x: f64,
    pub y: f64,
    pub chain: Vec<ChainLink>,
}

pub(crate) const CARD_CSS: &str = r#"
.dw3-labels { position: absolute; inset: 0; pointer-events: none; overflow: hidden; }
.dw3-labels span { position: absolute; white-space: nowrap; font-size: 11px; line-height: 1; padding: 2px 5px; border-radius: 4px; background: rgba(10,12,16,0.62); color: #dce6f5; }
.dw3-labels span.tie { transform: translate(-50%, -50%); font: 600 12px/1 ui-monospace, SFMono-Regular, Menlo, monospace; padding: 4px 7px; border-radius: 999px; }
.dw3-labels span.tie.near { background: #73d9ff; color: #0c1a22; }
.dw3-labels span.tie.far { background: rgba(10,12,16,0.7); color: #9fdcf5; font-weight: 400; font-size: 11px; }
.dw3-labels span.tie.caught { background: #ffd147; color: #2a2003; animation: dw3-pop 180ms ease-out; box-shadow: 0 0 0 3px rgba(255,209,71,0.28); }
@keyframes dw3-pop { from { transform: translate(-50%, -50%) scale(1.45); } to { transform: translate(-50%, -50%) scale(1); } }
.dw3-labels span.lv-System { color: #c9d6ff; font-weight: 600; }
.dw3-labels span.lv-Assembly { color: #8fd6ff; }
.dw3-labels span.lv-Element { color: #f6c86a; }
.nc { position: absolute; z-index: 5; width: 340px; max-height: calc(100% - 16px); overflow: auto; background: var(--dock); color: var(--text); border: 1px solid var(--edge); border-radius: 8px; box-shadow: 0 10px 30px rgba(0,0,0,0.45); font-size: 12px; }
.nc-head { position: sticky; top: 0; background: var(--panel); padding: 8px 10px 6px; border-bottom: 1px solid var(--line-soft); }
.nc-title { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; font-size: 14px; font-weight: 600; }
.nc-title button { background: none; border: none; color: var(--muted); cursor: pointer; font-size: 14px; }
.nc-sub { color: var(--muted); margin-top: 2px; }
.nc-crumbs { display: flex; flex-wrap: wrap; gap: 2px 4px; margin-top: 6px; color: var(--muted); }
.nc-crumbs button { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font-size: 11px; }
.nc-crumbs button + button::before { content: "› "; color: var(--muted); font-weight: 400; }
.nc-crumbs button.on { color: var(--accent); font-weight: 600; }
.nc-sec { padding: 6px 10px; border-bottom: 1px solid var(--line-soft); }
.nc-sec h5 { margin: 2px 0 4px; font-size: 10px; letter-spacing: 0.06em; text-transform: uppercase; color: var(--muted); }
.nc-facts { display: grid; grid-template-columns: 90px minmax(0,1fr); gap: 2px 8px; }
.nc-facts span:nth-child(odd) { color: var(--muted); }
.nc-row { display: flex; align-items: center; gap: 6px; width: 100%; text-align: left; background: none; border: none; color: inherit; padding: 3px 4px; margin: 0 -4px; border-radius: 4px; cursor: pointer; font-size: 12px; }
.nc-row:hover { background: var(--raise); }
.nc-row:disabled { cursor: default; opacity: 0.75; }
.nc-row:disabled:hover { background: none; }
.nc-row .w { color: var(--accent); }
.nc-row .go { margin-left: auto; color: var(--muted); font-size: 11px; }
.nc-badge { font-size: 10px; padding: 1px 5px; border-radius: 8px; background: var(--neutral-bg); color: var(--neutral-text); }
.nc-badge.good { background: var(--ok-bg); color: var(--ok); } .nc-badge.bad { background: var(--bad-bg); color: var(--bad); } .nc-badge.warn { background: var(--warn-bg); color: var(--warn); } .nc-badge.busy { background: var(--info-bg); color: var(--info-text); }
.nc-note { color: var(--muted); padding: 6px 10px; }
.nc-actions { display: flex; gap: 6px; padding: 8px 10px; }
.nc-actions button { font-size: 12px; padding: 3px 9px; border-radius: 5px; border: 1px solid var(--raise-line); background: var(--btn-hover); color: var(--text); cursor: pointer; }
"#;

fn tone_class(t: Tone) -> &'static str {
    match t {
        Tone::Good => "nc-badge good",
        Tone::Bad => "nc-badge bad",
        Tone::Warn => "nc-badge warn",
        Tone::Busy => "nc-badge busy",
        Tone::Neutral => "nc-badge",
    }
}

/// A fact's label as a person reads it: `wall_t` reads "wall t".
fn words(k: &str) -> String {
    k.replace(['_', '.'], " ")
}

fn title_of(l: &NearLink) -> String {
    l.other
        .info
        .as_ref()
        .map(|i| i.title.clone())
        .unwrap_or_else(|| l.other.node.to_string())
}

/// One relationship, read from the clicked node's side, without making up
/// an inverse word: "this bears on Foundation" or "Roof bears on this".
fn sentence(l: &NearLink) -> (String, String, String) {
    let verb = l.label.to_lowercase();
    if l.outgoing {
        ("This".into(), verb, title_of(l))
    } else {
        (title_of(l), verb, "this".into())
    }
}

#[component]
pub fn NodeCard(
    ctx: Context,
    project: String,
    /// Fly the window to a node, by scene key or graph node id. Answers
    /// whether the window has it.
    on_focus: EventHandler<String>,
    on_close: EventHandler<()>,
) -> Element {
    let mut sel = use_signal(|| 0usize);
    let chain = ctx.chain.clone();
    let at = sel().min(chain.len().saturating_sub(1));
    // The graph node to ask about: the selected step, or the nearest one
    // above it that stands for a graph node.
    let asked: Option<String> = chain[at..].iter().find_map(|c| c.node.clone());
    let mut wanted = use_signal(|| None::<(String, String)>);
    let want = asked.clone().map(|n| (project.clone(), n));
    if *wanted.peek() != want {
        wanted.set(want);
    }
    let api = ses_ui::use_api();
    let around = use_resource(move || {
        let api = api.clone();
        async move {
            let (p, n) = wanted()?;
            Some(
                api.get::<Around>(&ses_graph_ui::paths::around(&p, &n))
                    .await
                    .map_err(|e| e.to_string()),
            )
        }
    });

    let Some(here) = chain.get(at).cloned() else {
        return rsx! {};
    };
    let left = format!("left: min({:.0}px, calc(100% - 350px));", ctx.x + 12.0);
    let top = format!(
        "top: max(8px, min({:.0}px, calc(100% - 420px)));",
        ctx.y - 10.0
    );
    let mut crumbs: Vec<(usize, ChainLink)> = chain.iter().cloned().enumerate().collect();
    crumbs.reverse();
    let res = around.read().clone();
    let (info, links, holds, err) = match &res {
        Some(Some(Ok(a))) => (a.info.clone(), a.links.clone(), a.holds.clone(), None),
        Some(Some(Err(e))) => (None, vec![], vec![], Some(e.clone())),
        _ => (None, vec![], vec![], None),
    };
    let loading = res.is_none() && asked.is_some();
    // Facts: what the drawing knows, then what the graph adds.
    let mut facts = here.facts.clone();
    if let Some(i) = &info {
        for (k, v) in &i.facts {
            if !facts.iter().any(|(a, _)| a == k) {
                facts.push((k.clone(), v.clone()));
            }
        }
    }
    let asked_is_here = asked.is_some() && here.node == asked;
    let suite = info.as_ref().map(|i| i.suite.clone()).unwrap_or_default();
    let same: Vec<NearLink> = links
        .iter()
        .filter(|l| l.other.info.as_ref().is_none_or(|i| i.suite == suite))
        .cloned()
        .collect();
    let mut others: Vec<(String, Vec<NearLink>)> = Vec::new();
    for l in links.iter().filter(|l| !same.contains(l)) {
        let s = l
            .other
            .info
            .as_ref()
            .map(|i| i.suite.clone())
            .unwrap_or_default();
        match others.iter_mut().find(|(k, _)| *k == s) {
            Some((_, v)) => v.push(l.clone()),
            None => others.push((s, vec![l.clone()])),
        }
    }
    let heading = |s: &str| -> String {
        match s {
            "analysis" => "Analysis sheets".into(),
            "planning" => "Tasks".into(),
            "" => "Other".into(),
            s => {
                let mut c = s.chars();
                c.next()
                    .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                    .unwrap_or_default()
            }
        }
    };
    let sub = info
        .as_ref()
        .map(|i| i.subtitle.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| here.level.to_lowercase());
    let nav = navigator();

    rsx! {
        div { class: "nc", style: "{left}{top}",
            oncontextmenu: move |e| e.prevent_default(),
            onpointerdown: move |e| e.stop_propagation(),
            div { class: "nc-head",
                div { class: "nc-title",
                    span { "{here.label}" }
                    button { title: "Close", onclick: move |_| on_close.call(()), "✕" }
                }
                div { class: "nc-sub", "{sub}" }
                div { class: "nc-crumbs",
                    for (i, c) in crumbs {
                        button {
                            key: "{c.key}",
                            class: if i == at { "on" } else { "" },
                            title: "{c.level}",
                            onclick: move |_| sel.set(i),
                            "{c.label}"
                        }
                    }
                }
            }
            if !facts.is_empty() {
                div { class: "nc-sec",
                    h5 { "What it is" }
                    div { class: "nc-facts",
                        for (k, v) in facts {
                            span { "{words(&k)}" }
                            span { "{v}" }
                        }
                    }
                }
            }
            if loading {
                div { class: "nc-note", "Asking the graph…" }
            }
            if let Some(e) = err {
                div { class: "nc-note", "The graph did not answer: {e}" }
            }
            if !asked_is_here && asked.is_some() {
                div { class: "nc-note",
                    "This copy is not its own node in the graph; below are the relationships of the node it belongs to."
                }
            }
            if !same.is_empty() {
                div { class: "nc-sec",
                    h5 { "Relationships" }
                    for l in same {
                        {
                            let (a, w, b) = sentence(&l);
                            let other = l.other.node.to_string();
                            rsx! {
                                button { key: "{l.edge.0}", class: "nc-row",
                                    title: "Show it in the window",
                                    onclick: move |_| on_focus.call(other.clone()),
                                    span { "{a} " span { class: "w", "{w}" } " {b}" }
                                    span { class: "go", "show" }
                                }
                            }
                        }
                    }
                }
            }
            for (s, ls) in others {
                div { class: "nc-sec", key: "{s}",
                    h5 { "{heading(&s)}" }
                    for l in ls {
                        {
                            let (a, w, b) = sentence(&l);
                            let open = l.other.info.as_ref().and_then(|i| i.open.clone());
                            let badge = l.other.info.as_ref().and_then(|i| i.badge.clone());
                            rsx! {
                                button { key: "{l.edge.0}", class: "nc-row",
                                    disabled: open.is_none(),
                                    title: if open.is_some() { "Open it" } else { "" },
                                    onclick: move |_| {
                                        if let Some(p) = open.clone() {
                                            nav.push(p);
                                        }
                                    },
                                    span { "{a} " span { class: "w", "{w}" } " {b}" }
                                    if let Some(bd) = badge {
                                        span { class: tone_class(bd.tone), "{bd.text}" }
                                    }
                                    if l.other.info.as_ref().is_some_and(|i| i.open.is_some()) {
                                        span { class: "go", "open" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !holds.is_empty() {
                div { class: "nc-sec",
                    h5 { "Holds" }
                    for n in holds.iter().take(14).cloned() {
                        {
                            let id = n.node.to_string();
                            let t = n.info.as_ref().map(|i| i.title.clone()).unwrap_or_else(|| id.clone());
                            rsx! {
                                button { key: "{id}", class: "nc-row",
                                    onclick: move |_| on_focus.call(id.clone()),
                                    span { "{t}" }
                                    span { class: "go", "show" }
                                }
                            }
                        }
                    }
                    if holds.len() > 14 {
                        div { class: "nc-note", "and {holds.len() - 14} more" }
                    }
                }
            }
            if !loading && res.is_some() && asked.is_some() && links.is_empty() && info.is_none() {
                div { class: "nc-note",
                    "No suite describes this node yet, so the graph has no relationships to show for it. "
                    "Elements from the framing tree join the system core in a later step; until then the card shows what the drawing knows."
                }
            } else if !loading && res.is_some() && links.is_empty() {
                div { class: "nc-note", "Nothing is linked to it yet: no analysis sheet checks it and no relationship names it." }
            }
            if asked.is_none() {
                div { class: "nc-note", "This is not a node in the graph (a view-only piece)." }
            }
            div { class: "nc-actions",
                button { onclick: move |_| on_focus.call(here.key.clone()), "Zoom to it" }
            }
        }
    }
}
