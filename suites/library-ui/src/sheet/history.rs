//! What happened to a mark: every version, whose it was, and the way back.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{Button, PersonName, person_name, show, stamp, use_directory, use_get};
use suite_library::client;
use suite_library::markup::{MarkDto, MarkEdit, MarkVersion};
use suite_library::symbol::Symbols;

#[component]
pub(super) fn History(mark: MarkDto, known: Symbols, filing: NodeRef, page: u32, can_change: bool, on_edit: EventHandler<MarkEdit>) -> Element {
    let mut open = use_signal(|| false);
    rsx! {
        if mark.changed_ms != mark.made_ms {
            p { class: "muted", "Last changed by " PersonName { id: mark.changed_by } " · {stamp(mark.changed_ms)}" }
        }
        Button { small: true, onclick: move |_| open.toggle(), if open() { "Hide history" } else { "History" } }
        if open() {
            // A new version is a new list.
            Versions { key: "{mark.changed_ms}", mark, known, filing, page, can_change, on_edit }
        }
    }
}

#[component]
fn Versions(mark: MarkDto, known: Symbols, filing: NodeRef, page: u32, can_change: bool, on_edit: EventHandler<MarkEdit>) -> Element {
    let id = mark.id;
    let directory = use_directory();
    let versions = use_get::<Vec<MarkVersion>>(move || client::mark_history(filing, page, id));
    show(versions, |all| {
        rsx! {
            for (i, v) in all.iter().enumerate().rev() {
                div { key: "{i}", class: "sh-was",
                    p { PersonName { id: v.by } " " {v.did(i.checked_sub(1).map(|b| &all[b]), &known, &|p| person_name(&directory, p))} }
                    p { class: "muted", "{stamp(v.at_ms)}" if let Some(on) = &v.on { " · on {on}" } }
                    // A place on an earlier issue may be another one here.
                    if can_change && v.on.is_none() && !v.removed && v.shape != mark.shape {
                        Button { small: true,
                            onclick: { let s = v.shape.clone(); move |_| on_edit.call(s.as_edit()) },
                            "Go back to this" }
                    }
                }
            }
        }
    })
}

/// Marks taken off the sheet, to put back.
#[component]
pub(super) fn Removed(marks: Vec<MarkDto>, known: Symbols, can_work: bool, on_restore: EventHandler<NodeRef>) -> Element {
    if marks.is_empty() {
        return rsx! {};
    }
    rsx! {
        details { class: "sh-gone",
            summary { "Removed ({marks.len()})" }
            for m in marks.into_iter().rev() {
                div { key: "{m.id}", class: "sh-was",
                    p { "{m.shape.title(&known)} {m.shape.text}" }
                    p { class: "muted", "Removed by " PersonName { id: m.changed_by } " · {stamp(m.changed_ms)}" }
                    if can_work {
                        Button { small: true, onclick: move |_| on_restore.call(m.id), "Put back" }
                    }
                }
            }
        }
    }
}
