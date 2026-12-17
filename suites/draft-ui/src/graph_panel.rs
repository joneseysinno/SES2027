//! A system's graph in the window (ADR 0102): the bigraph of a prototype
//! of the project's library, or of a drawn thing, as boxes inside boxes
//! (the place graph) with each node's links listed under it (the link
//! graph), and the open names it binds outside. Values and pattern fields
//! are edited in place, on the project's own copy; on a drawn thing one
//! member of a pattern can be split out with a size of its own.

use dioxus::prelude::*;
use ses_bigraph::{Bigraph, COUNT, MEMBER, PATTERN};
use ses_ports::NodeRef;
use ses_system::bigraph::{Edit, controls};
use ses_ui::{use_action, use_api};
use suite_draft::client;
use suite_draft::dto::{ProtoEditRequest, SetValuesRequest, SplitRequest};

/// What the graph is of.
#[derive(Clone, Debug, PartialEq)]
pub enum GraphOf {
    /// A prototype of the project's library, by plain id.
    Proto(String),
    /// A drawn thing, by id, at the model's revision.
    Thing {
        id: String,
        proto: String,
        revision: u64,
    },
}

/// Pattern fields a person may change here.
const PATTERN_FIELDS: &[&str] = &["rule", "size", "at", "length", "section", "runs"];

#[component]
pub fn GraphPanel(
    project: String,
    of: GraphOf,
    on_changed: EventHandler<()>,
    on_close: EventHandler<()>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let mut bump = use_signal(|| 0u32);
    let graph = {
        let api = api.clone();
        let (project, of) = (project.clone(), of.clone());
        use_resource(use_reactive!(|(project, of)| {
            let api = api.clone();
            let _ = bump();
            async move {
                let path = match &of {
                    GraphOf::Proto(id) => client::proto_graph(&project, id),
                    GraphOf::Thing { id, .. } => client::thing_graph(&project, id),
                };
                api.get::<Bigraph>(&path).await.map_err(|e| e.to_string())
            }
        }))
    };
    let g: Option<Bigraph> = match &*graph.read() {
        Some(Ok(g)) => Some(g.clone()),
        Some(Err(e)) => return rsx! { div { class: "dw3-note", "Could not read its graph: {e}" } },
        None => None,
    };
    let Some(g) = g else {
        return rsx! { div { class: "dw3-note", "Reading its graph…" } };
    };
    let pid: Option<NodeRef> = project.parse().ok();
    let proto_id = match &of {
        GraphOf::Proto(id) => id.clone(),
        GraphOf::Thing { proto, .. } => proto.clone(),
    };
    let thing = match &of {
        GraphOf::Thing { id, revision, .. } => Some((id.clone(), *revision)),
        GraphOf::Proto(_) => None,
    };
    // One edit on the project's own copy, then everything reloads.
    let edit = {
        let api = api.clone();
        let proto_id = proto_id.clone();
        move |e: Edit| {
            let Some(pid) = pid else { return };
            let api = api.clone();
            let body = ProtoEditRequest {
                proto: proto_id.clone(),
                edit: e,
            };
            action.run(async move {
                client::edit_proto(&api, pid, &body).await?;
                bump += 1;
                on_changed.call(());
                Ok(())
            });
        }
    };
    let set_thing_value = {
        let api = api.clone();
        let thing = thing.clone();
        move |name: String, text: String| {
            let (Some(pid), Some((id, revision))) = (pid, thing.clone()) else {
                return;
            };
            let api = api.clone();
            action.run(async move {
                let set = vec![(
                    name,
                    (!text.trim().is_empty()).then(|| text.trim().to_string()),
                )];
                client::set_thing_values(&api, pid, &id, &SetValuesRequest { revision, set })
                    .await?;
                bump += 1;
                on_changed.call(());
                Ok(())
            });
        }
    };
    let split = {
        let api = api.clone();
        let thing = thing.clone();
        move |pattern: String, index: usize, size: String| {
            let (Some(pid), Some((id, revision))) = (pid, thing.clone()) else {
                return;
            };
            let api = api.clone();
            action.run(async move {
                client::split_member(
                    &api,
                    pid,
                    &id,
                    &SplitRequest {
                        revision,
                        pattern,
                        index,
                        size,
                    },
                )
                .await?;
                bump += 1;
                on_changed.call(());
                Ok(())
            });
        }
    };
    let opens = g.open_names();
    let roots = g.roots();
    let title = g.nodes.first().map(|n| n.label.clone()).unwrap_or_default();
    rsx! {
        div { class: "dw3-part picked",
            div { class: "dw3-head",
                strong { "Graph: {title}" }
                button { class: "dw-chip", onclick: move |_| on_close.call(()), "Close" }
            }
            p { class: "dw3-note",
                if thing.is_some() {
                    "Boxes are what is inside what; under each, what it is joined to. Values set here are this thing's own. Pattern fields change this project's {proto_id} (every thing made from it). Split a member to give one of a row its own size."
                } else {
                    "Boxes are what is inside what; under each, what it is joined to. Changes go into this project's own copy of {proto_id}, never the office's."
                }
            }
            if !opens.is_empty() {
                div { class: "dw3-note", "Binds outside: {opens.join(\", \")}" }
            }
            for r in roots {
                GraphNode { g: g.clone(), at: r, is_thing: thing.is_some(),
                    on_value: {
                        let edit = edit.clone();
                        let set_thing_value = set_thing_value.clone();
                        let is_thing = thing.is_some();
                        move |(name, text): (String, String)| {
                            if is_thing { set_thing_value(name, text) } else { edit(Edit::SetValue { name, text }) }
                        }
                    },
                    on_pattern: {
                        let edit = edit.clone();
                        move |(name, field, text): (String, String, String)| edit(Edit::SetPattern { name, field, text })
                    },
                    on_copy: {
                        let edit = edit.clone();
                        move |name: String| edit(Edit::CopyPattern { new_name: format!("{name}_2"), name })
                    },
                    on_remove: {
                        let edit = edit.clone();
                        move |name: String| edit(Edit::RemovePattern { name })
                    },
                    on_split: {
                        let split = split.clone();
                        move |(pattern, index, size): (String, usize, String)| split(pattern, index, size)
                    },
                }
            }
            {action.error()}
        }
    }
}

#[component]
fn GraphNode(
    g: Bigraph,
    at: usize,
    is_thing: bool,
    on_value: EventHandler<(String, String)>,
    on_pattern: EventHandler<(String, String, String)>,
    on_copy: EventHandler<String>,
    on_remove: EventHandler<String>,
    on_split: EventHandler<(String, usize, String)>,
) -> Element {
    let n = g.nodes[at].clone();
    let kids = g.children(at);
    let mut split_at = use_signal(String::new);
    let mut split_size = use_signal(String::new);
    // What it is joined to, by link kind.
    let joined: Vec<String> = g
        .links_at(at)
        .into_iter()
        .map(|l| {
            let link = &g.links[l];
            let others: Vec<String> = link
                .nodes()
                .into_iter()
                .filter(|x| *x != at)
                .map(|x| g.nodes[x].label.clone())
                .collect();
            match (&link.name, others.is_empty()) {
                (Some(name), _) => format!("{} {name}", link.kind),
                (None, false) => format!("{} {}", link.kind, others.join(", ")),
                (None, true) => link.kind.clone(),
            }
        })
        .collect();
    let class = match n.control.as_str() {
        controls::PROTOTYPE | controls::HOLDS => "dw3-part",
        _ => "dw3-row-box",
    };
    let label = n.label.clone();
    let count = n.fields.get(COUNT).cloned();
    rsx! {
        div { class: "{class}", style: "margin: 4px 0 4px 8px; border-left: 2px solid #8884; padding-left: 6px;",
            div { class: "dw3-head",
                span { span { class: "dw3-note", "{n.control} " } strong { "{n.label}" } }
                if !n.sort.is_empty() { span { class: "dw3-note", "{n.sort}" } }
            }
            if n.control == controls::VALUE {
                {
                    let text = n.fields.get("text").cloned().unwrap_or_default();
                    let by = n.fields.get("by").cloned().unwrap_or_default();
                    let name = label.clone();
                    rsx! {
                        div { class: "dw3-row",
                            span { class: if by == "here" { "dw3-changed" } else { "" }, "from {by}" }
                            ses_ui::EngineerInput { compact: true, text: text.clone(), placeholder: "{text}",
                                on_text: move |t: String| { if t.trim() != text.trim() { on_value.call((name.clone(), t)); } } }
                        }
                    }
                }
            }
            if n.control == PATTERN {
                if let Some(c) = count.clone() { div { class: "dw3-note", "{c} members laid out" } }
                for f in PATTERN_FIELDS.iter() {
                    {
                        let field = f.to_string();
                        let text = n.fields.get(*f).cloned().unwrap_or_default();
                        let name = label.clone();
                        rsx! {
                            div { class: "dw3-row", key: "{f}",
                                span { "{f}" }
                                ses_ui::EngineerInput { compact: true, text: text.clone(), placeholder: "{text}",
                                    on_text: move |t: String| { if t.trim() != text.trim() { on_pattern.call((name.clone(), field.clone(), t)); } } }
                            }
                        }
                    }
                }
                div { class: "dw3-row",
                    button { class: "dw-chip", title: "A second row like this one, to change", onclick: { let l = label.clone(); move |_| on_copy.call(l.clone()) }, "Copy pattern" }
                    button { class: "dw-chip", title: "Take out a row this prototype itself says", onclick: { let l = label.clone(); move |_| on_remove.call(l.clone()) }, "Remove" }
                }
                if is_thing {
                    div { class: "dw3-row",
                        span { "Split member" }
                        ses_ui::EngineerInput { compact: true, placeholder: "number, 1 = first", text: split_at(), on_text: move |t: String| split_at.set(t) }
                        ses_ui::EngineerInput { compact: true, placeholder: "its size, e.g. 2x8 DF-L No. 2", text: split_size(), on_text: move |t: String| split_size.set(t) }
                        button { class: "dw-chip",
                            onclick: { let l = label.clone(); move |_| {
                                if let Ok(k) = split_at.peek().trim().parse::<usize>() && k >= 1 {
                                    on_split.call((l.clone(), k - 1, split_size.peek().trim().to_string()));
                                }
                            } },
                            "Split out" }
                    }
                }
            }
            if n.control == MEMBER {
                {
                    let index: usize = n.fields.get("index").and_then(|i| i.parse().ok()).unwrap_or(0);
                    let size = n.fields.get("size").cloned().unwrap_or_default();
                    let pattern = n.id.trim_start_matches("pattern:").rsplit_once('#').map(|(p, _)| p.to_string()).unwrap_or_default();
                    rsx! {
                        div { class: "dw3-row",
                            span { class: "dw3-changed", "own size {size}" }
                            button { class: "dw-chip", title: "Put it back with the rest of its row",
                                onclick: move |_| on_split.call((pattern.clone(), index, String::new())), "Put back" }
                        }
                    }
                }
            }
            for (k, v) in n.fields.iter().filter(|(k, v)| n.control != PATTERN && n.control != controls::VALUE && n.control != MEMBER && !v.is_empty() && k.as_str() != "chain") {
                div { class: "dw3-note", key: "{k}", "{k}: {v}" }
            }
            for j in joined.iter() {
                div { class: "dw3-note", "↔ {j}" }
            }
            for k in kids {
                GraphNode { g: g.clone(), at: k, is_thing, on_value, on_pattern, on_copy, on_remove, on_split }
            }
        }
    }
}
