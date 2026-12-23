//! Auditing a calculator until it is proven (ADR 0132), on screen: the ask
//! on a sheet that was picked, the list of picked sheets, and marking the
//! calculator proven. The points two engineers check are in `textbook`.

use dioxus::prelude::*;
use ses_ui::{
    Badge, Button, Commands, Pod, Table, TextEntry, Tone, reload, use_action, use_api, use_doc_store, use_get, use_get_when,
    use_principal, use_projects,
};
use suite_analysis::client;
use suite_analysis::dto::{BookView, ONE_IN, PickedSheet, ProvenInput, SheetAudit, SheetCheckInput};

/// Shown on a sheet that was picked at random, until an engineer other than
/// its author has checked it.
#[component]
pub fn AuditAsk(method: String, sheet: String) -> Element {
    let me = use_principal();
    let api = use_api();
    let action = use_action();
    let store = use_doc_store();
    let mut note = use_signal(String::new);
    let audit = {
        let (method, sheet) = (method.clone(), sheet.clone());
        use_get_when::<SheetAudit>(move || {
            // A saved change to the sheet may ask again.
            let _ = store.changes();
            Some(client::sheet_audit(&method, &sheet))
        })
    };
    let Some(Ok(Some(a))) = audit.read().clone() else { return rsx! {} };
    if !a.picked || a.proven {
        return rsx! {};
    }
    let last = a.checks.iter().find(|c| !c.stale).cloned();
    if !a.wanted() {
        return rsx! {
            if let Some(c) = last {
                div { class: "banner ok", "Audit check: {c.by} agrees with this sheet · {ses_ui::stamp((c.at as i64) * 1000)}" }
            }
        };
    }
    let send = move |agrees: bool| {
        let (api, method, sheet) = (api.clone(), method.clone(), sheet.clone());
        let body = SheetCheckInput { agrees, note: note.peek().trim().to_string(), fingerprint: a.fingerprint.clone() };
        action.run(async move {
            client::check_sheet(&api, &method, &sheet, &body).await?;
            note.set(String::new());
            reload(audit);
            Ok(())
        });
    };
    let (agree, differ) = (send.clone(), send);
    rsx! {
        div { class: "banner warn",
            strong { "This sheet was picked for an audit check. " }
            "One sheet in {ONE_IN} is picked at random until its calculator is proven. "
            if let Some(c) = last.filter(|c| !c.agrees) {
                "{c.by} does not agree: {c.note} "
            }
            if a.own {
                "You wrote this sheet, so another engineer checks it."
            } else if me.can_run_analysis() {
                "Check it in the Audit view, then say whether the numbers are right."
                TextEntry { label: "Note", text: note(), on_text: move |t| note.set(t), placeholder: "Needed when you do not agree" }
                Commands {
                    Button { small: true, primary: true, busy: action.busy(), onclick: move |_| agree(true), "I checked it and agree" }
                    Button { small: true, busy: action.busy(), disabled: note().trim().is_empty(), onclick: move |_| differ(false), "Does not agree" }
                }
            }
            {action.error()}
        }
    }
}

/// Sheets picked at random that still need a check, over every project the
/// reader can open.
#[component]
pub fn PickedSheets() -> Element {
    let list = use_get::<Vec<PickedSheet>>(client::picked_sheets);
    let projects = use_projects();
    let rows: Vec<PickedSheet> = match &*list.read() {
        Some(Ok(l)) => l.clone(),
        _ => return rsx! {},
    };
    if rows.is_empty() {
        return rsx! { p { class: "muted", "No sheet is waiting for an audit check. One sheet in {ONE_IN} is picked at random until its calculator is proven." } };
    }
    let name = |p: ses_ports::NodeRef| match &*projects.read() {
        Some(Ok(l)) => l.iter().find(|x| x.id == p).map(|x| format!("{} {}", x.code, x.name)).unwrap_or_default(),
        _ => String::new(),
    };
    rsx! {
        Pod { collapsible: true, stack: true, title: format!("Sheets picked for an audit check ({})", rows.len()),
            Table {
                head: rsx! { tr { th { "Sheet" } th { "Calculator" } th { "Project" } th { "" } } },
                body: rsx! {
                    for s in rows.iter() {
                        tr { key: "{s.method}{s.sheet}",
                            td { Link { to: path(s), "{s.title}" } }
                            td { "{s.method_name}" }
                            td { {name(s.project)} }
                            td {
                                if s.disputed { Badge { text: "disputed".to_string(), tone: Tone::Bad } }
                                else if s.own { Badge { text: "yours: another engineer checks it".to_string(), tone: Tone::Info } }
                            }
                        }
                    }
                },
            }
        }
    }
}

fn path(s: &PickedSheet) -> String {
    if s.sheet == s.project {
        format!("/projects/{}/engineering/{}", s.project, s.method)
    } else {
        format!("/projects/{}/engineering/runs/{}", s.project, s.sheet)
    }
}

/// Mark the calculator proven, or take it back.
#[component]
pub fn ProvenPod(book: BookView, can_mark: bool, on_done: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let mut note = use_signal(String::new);
    let send = {
        let method = book.method.clone();
        move |on: bool| {
            let (api, method) = (api.clone(), method.clone());
            let body = ProvenInput { on, note: note.peek().trim().to_string() };
            action.run(async move {
                client::set_proven(&api, &method, &body).await?;
                note.set(String::new());
                on_done.call(());
                Ok(())
            });
        }
    };
    let (mark, take_back) = (send.clone(), send);
    let when = |at: u64| ses_ui::stamp((at as i64) * 1000);
    rsx! {
        Pod { collapsible: true, stack: true, title: "Proven",
            if let Some(p) = &book.proven {
                p { "Marked proven by {p.by} · {when(p.at)}. No more sheets are picked for a check." }
            } else {
                if let Some(p) = &book.was_proven {
                    p { "It was proven ({p.by}, {when(p.at)}) until the calculator or its textbook changed." }
                }
                p { class: "muted",
                    if book.audited() {
                        "Two engineers agree on every point. One sheet in {ONE_IN} is picked at random for a check until an engineer marks the calculator proven."
                    } else {
                        "It can be marked proven once two engineers agree on every point below. Until then, one sheet in {ONE_IN} is picked at random for a check."
                    }
                }
            }
            if can_mark {
                TextEntry { label: "Note", text: note(), on_text: move |t| note.set(t), placeholder: if book.proven.is_some() { "Why it is no longer proven" } else { "Optional" } }
                Commands {
                    if book.proven.is_some() {
                        Button { small: true, busy: action.busy(), disabled: note().trim().is_empty(), onclick: move |_| take_back(false), "No longer proven" }
                    } else {
                        Button { small: true, primary: true, busy: action.busy(), disabled: !book.audited(), onclick: move |_| mark(true), "Mark proven" }
                    }
                }
            }
            {action.error()}
        }
    }
}
