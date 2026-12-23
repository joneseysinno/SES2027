//! The project's library as a family tree (ADR 0093, 0101): each
//! prototype the project owns under the one it varies, what it changes
//! from its parent, where it was copied from, and a form to make a new
//! variation by typing only the values that differ. Below it, the office
//! library (copied in on first use or by Copy in) and copies from other
//! projects the person may open.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{use_action, use_api};
use suite_draft::client;
use suite_draft::dto::{NewVariation, ProtoAction, ProtoDto, ProtoSourceDto};

#[component]
pub fn LibraryPanel(
    project: String,
    protos: Vec<ProtoDto>,
    on_changed: EventHandler<()>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let pid: Option<NodeRef> = project.parse().ok();
    let project_now = use_signal(String::new);
    let mut project_sig = project_now;
    if *project_sig.peek() != project {
        project_sig.set(project.clone());
    }
    let sources = ses_ui::use_get::<Vec<ProtoSourceDto>>(move || {
        suite_draft::client::proto_sources(project_now())
    });
    let mut source = use_signal(String::new);
    let mut source_proto = use_signal(String::new);
    let office: Vec<ProtoDto> = protos.iter().filter(|p| !p.own).cloned().collect();
    let protos: Vec<ProtoDto> = protos.into_iter().filter(|p| p.own).collect();
    // A step on one prototype, then the lists reload. The project is read
    // from a signal: a hook closure is made once.
    let step_api = api.clone();
    let step = use_callback(move |(what, body): (&'static str, ProtoAction)| {
        let api = step_api.clone();
        let Ok(pid) = project_now.peek().parse::<NodeRef>() else {
            return;
        };
        action.run(async move {
            match what {
                "copy" => client::copy_proto(&api, pid, &body).await?,
                "take" => client::take_proto_update(&api, pid, &body).await?,
                _ => client::proto_to_office(&api, pid, &body).await?,
            };
            on_changed.call(());
            Ok(())
        });
    });
    let api = use_api();
    let mut open: Signal<Option<String>> = use_signal(|| None);
    let mut typed: Signal<BTreeMap<String, String>> = use_signal(BTreeMap::new);
    let mut new_id = use_signal(String::new);
    let mut new_name = use_signal(String::new);
    let mut graph_of: Signal<Option<String>> = use_signal(|| None);

    // Depth-first: roots, then each one's variations under it.
    let mut rows: Vec<(usize, ProtoDto)> = Vec::new();
    fn add(
        all: &[ProtoDto],
        parent: Option<&str>,
        depth: usize,
        rows: &mut Vec<(usize, ProtoDto)>,
    ) {
        for p in all.iter().filter(|p| p.from.as_deref() == parent) {
            rows.push((depth, p.clone()));
            add(all, Some(&p.id), depth + 1, rows);
        }
    }
    // Roots: those whose parent the project does not own.
    for root in protos.iter().filter(|p| {
        p.from
            .as_ref()
            .is_none_or(|f| !protos.iter().any(|q| &q.id == f))
    }) {
        rows.push((0, root.clone()));
        add(&protos, Some(&root.id), 1, &mut rows);
    }

    rsx! {
        h4 { "This project's library" }
        p { class: "dw3-note", "The project owns everything here; changes stay in this job. Each sits under the one it varies and shows only what it changes. Open one to make a variation." }
        if protos.is_empty() {
            p { class: "dw3-note", "Nothing yet: a member or an assembly is copied in from the office library the first time you draw with it." }
        }
        for (depth, p) in rows {
            {
                let id = p.id.clone();
                let is_open = open().as_deref() == Some(p.id.as_str());
                let own: Vec<_> = p.values.iter().filter(|v| v.from == p.id && p.from.is_some()).cloned().collect();
                let pad = format!("padding-left: {}px", 6 + depth * 14);
                let values = p.values.clone();
                let api = api.clone();
                let of = p.id.clone();
                rsx! {
                    div { key: "{p.id}", class: if is_open { "dw3-part picked" } else { "dw3-part" }, style: "{pad}",
                        div { class: "dw3-head",
                            onclick: move |_| {
                                typed.set(BTreeMap::new());
                                open.set(if is_open { None } else { Some(id.clone()) });
                            },
                            span { if depth > 0 { "└ " } strong { "{p.name}" } }
                            span { class: "dw3-note", if p.checked { "checked" } else { "unchecked" } }
                        }
                        div { class: "dw3-note", "{p.id}" }
                        if let Some(cf) = p.came_from.clone() {
                            div { class: "dw3-note", "Copied from {cf}" }
                        }
                        if p.office_changed {
                            {
                                let id = p.id.clone();
                                rsx! {
                                    div { class: "dw3-row",
                                        span { class: "dw3-changed", "Its source has changed" }
                                        button { class: "dw-chip", disabled: action.busy(), title: "Take the newer version over this project's copy. Things made from it then show Update, each on its own.",
                                            onclick: move |_| step.call(("take", ProtoAction { proto: id.clone(), ..Default::default() })), "Take update" }
                                    }
                                }
                            }
                        }
                        for v in own.iter() {
                            div { class: "dw3-row", key: "{v.name}", span { class: "dw3-changed", "{v.name}" } span { "{v.text}" } }
                        }
                        if is_open {
                            div { class: "dw3-note", "Type only what the variation changes:" }
                            for v in values.iter() {
                                {
                                    let name = v.name.clone();
                                    let cur = typed.read().get(&v.name).cloned().unwrap_or_default();
                                    rsx! {
                                        div { class: "dw3-row", key: "{v.name}",
                                            span { "{v.name}" }
                                            ses_ui::EngineerInput { compact: true, placeholder: "{v.text}", text: cur,
                                                on_text: move |t: String| { typed.write().insert(name.clone(), t); } }
                                        }
                                    }
                                }
                            }
                            div { class: "dw3-row", span { "Id" }
                                ses_ui::EngineerInput { compact: true, placeholder: "{of}-v", text: new_id(), on_text: move |t: String| new_id.set(t) } }
                            div { class: "dw3-row", span { "Name" }
                                ses_ui::EngineerInput { compact: true, placeholder: "{p.name}, variation", text: new_name(), on_text: move |t: String| new_name.set(t) } }
                            button { class: "dw-chip", disabled: action.busy(),
                                onclick: move |_| {
                                    let api = api.clone();
                                    let Some(pid) = pid else { return };
                                    let id = new_id.peek().trim().to_string();
                                    let body = NewVariation {
                                        of: of.clone(),
                                        id: if id.is_empty() { format!("{of}-v") } else { id },
                                        name: new_name.peek().trim().to_string(),
                                        set: typed.peek().iter().filter(|(_, v)| !v.trim().is_empty()).map(|(k, v)| (k.clone(), v.clone())).collect(),
                                    };
                                    action.run(async move {
                                        client::new_variation(&api, pid, &body).await?;
                                        typed.set(BTreeMap::new());
                                        new_id.set(String::new());
                                        new_name.set(String::new());
                                        open.set(Some(body.id.clone()));
                                        on_changed.call(());
                                        Ok(())
                                    });
                                },
                                "Make variation"
                            }
                            {
                                let id = of.clone();
                                rsx! {
                                    button { class: "dw-chip", title: "See and change its graph: what it holds, its patterns, values and ports",
                                        onclick: move |_| graph_of.set(Some(id.clone())), "Open graph" }
                                }
                            }
                            {
                                let id = of.clone();
                                rsx! {
                                    button { class: "dw-chip", disabled: action.busy(), title: "Save this project's version to the office library, for other jobs to copy in. Projects that copied it before are offered the update.",
                                        onclick: move |_| step.call(("office", ProtoAction { proto: id.clone(), ..Default::default() })), "Save to office library" }
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(id) = graph_of() {
            crate::graph_panel::GraphPanel {
                project: project.clone(),
                of: crate::graph_panel::GraphOf::Proto(id),
                on_changed: move |_| on_changed.call(()),
                on_close: move |_| graph_of.set(None),
            }
        }
        h4 { "Office library" }
        p { class: "dw3-note", "A source, not shared: Copy in (or drawing with one) gives this project its own copy. The office can't change it afterwards; it only offers updates." }
        for o in office.iter().filter(|o| !o.connection) {
            {
                let id = o.id.clone();
                rsx! {
                    div { key: "office-{o.id}", class: "dw3-part",
                        div { class: "dw3-head",
                            span { strong { "{o.name}" } }
                            button { class: "dw-chip", disabled: action.busy(), onclick: move |_| step.call(("copy", ProtoAction { proto: id.clone(), ..Default::default() })), "Copy in" }
                        }
                        div { class: "dw3-note", "{o.id}" }
                    }
                }
            }
        }
        if let Some(Ok(list)) = &*sources.read() {
            if !list.is_empty() {
                h4 { "Copy from another project" }
                div { class: "dw3-row",
                    span { "Project" }
                    ses_ui::EngineerInput { compact: true, choice: source(),
                        choices: list.iter().map(|s| ses_ui::Choice { id: s.project.clone(), label: format!("{} {}", s.code, s.name), about: format!("{} of its own", s.protos.len()), group: String::new() }).collect::<Vec<_>>(),
                        on_choice: move |c: String| { source.set(c); source_proto.set(String::new()); } }
                }
                if let Some(src) = list.iter().find(|s| s.project == source()) {
                    div { class: "dw3-row",
                        span { "Prototype" }
                        ses_ui::EngineerInput { compact: true, choice: source_proto(),
                            choices: src.protos.iter().map(|p| ses_ui::Choice { id: p.clone(), label: p.clone(), about: String::new(), group: String::new() }).collect::<Vec<_>>(),
                            on_choice: move |c: String| source_proto.set(c) }
                    }
                    button { class: "dw-chip", disabled: action.busy() || source_proto().is_empty(),
                        onclick: move |_| step.call(("copy", ProtoAction { proto: source_proto.peek().clone(), from_project: source.peek().clone() })),
                        "Copy into this project" }
                }
            }
        }
        {action.error()}
    }
}
