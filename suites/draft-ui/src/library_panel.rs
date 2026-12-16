//! The prototype library as a family tree (ADR 0093): each prototype under
//! the one it varies, what it changes from its parent, and a form to make
//! a new variation by typing only the values that differ.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use ses_ui::{use_action, use_api};
use suite_draft::client;
use suite_draft::dto::{NewVariation, ProtoDto};

#[component]
pub fn LibraryPanel(protos: Vec<ProtoDto>, on_changed: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let mut open: Signal<Option<String>> = use_signal(|| None);
    let mut typed: Signal<BTreeMap<String, String>> = use_signal(BTreeMap::new);
    let mut new_id = use_signal(String::new);
    let mut new_name = use_signal(String::new);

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
    add(&protos, None, 0, &mut rows);

    rsx! {
        h4 { "Library" }
        p { class: "dw3-note", "Each prototype sits under the one it varies, and shows only what it changes. Open one to make a variation." }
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
                                    let id = new_id.peek().trim().to_string();
                                    let body = NewVariation {
                                        of: of.clone(),
                                        id: if id.is_empty() { format!("{of}-v") } else { id },
                                        name: new_name.peek().trim().to_string(),
                                        set: typed.peek().iter().filter(|(_, v)| !v.trim().is_empty()).map(|(k, v)| (k.clone(), v.clone())).collect(),
                                    };
                                    action.run(async move {
                                        client::new_variation(&api, &body).await?;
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
                        }
                    }
                }
            }
        }
        {action.error()}
    }
}
