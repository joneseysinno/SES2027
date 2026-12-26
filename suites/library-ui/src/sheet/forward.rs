//! Offers the open marks of earlier issues of a set on the one being
//! looked at (ADR 0231).

use std::collections::BTreeMap;

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{Button, Choice, ChoiceEntry, use_action, use_api, use_doc_store, use_get};
use suite_library::client;
use suite_library::markup::{Behind, CarriedMarks, Carry, SheetBehind};

use super::review::Filter;

fn many(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

fn missing(s: &SheetBehind, plain: bool) -> String {
    let number = s.number.as_ref().map(|n| format!(" ({n})")).unwrap_or_default();
    let marks = many(s.open + if plain { s.plain } else { 0 }, "mark");
    format!("Sheet {}{number} of {} is not found here ({marks}):", s.page, s.issue)
}

/// `fresh`: this issue has no marks at all, so its beam tags and other
/// marks with no status are offered too.
#[component]
pub(super) fn ForwardBar(filing: NodeRef, edition: NodeRef, pages: u32, fresh: bool, can_work: bool, filter: Signal<Filter>, on_page: EventHandler<u32>) -> Element {
    let mut filter = filter;
    let api = use_api();
    let action = use_action();
    let store = use_doc_store();
    // Asked again after each save while there are some, as someone else may
    // have carried them.
    let mut some = use_signal(|| true);
    let mut asked = use_signal(|| 0u32);
    let found = use_get::<Behind>(move || {
        let _ = asked();
        if some() {
            let _ = store.changes();
        }
        client::forward(filing, edition)
    });
    use_effect(move || {
        if let Some(Ok(f)) = &*found.read() {
            let now = !f.sheets.is_empty();
            if *some.peek() != now {
                some.set(now);
            }
        }
    });
    let mut plain = use_signal(|| false);
    let mut to = use_signal(BTreeMap::<(NodeRef, u32), u32>::new);
    let mut done = use_signal(|| None::<CarriedMarks>);
    let mut told = use_signal(|| false);
    let now = found.read().as_ref().and_then(|r| r.as_ref().ok()).cloned().unwrap_or_default();
    let (open, tags) = now.count(true);
    let (open_lost, tags_lost) = now.count(false);
    if told() || !can_work {
        return rsx! {};
    }
    if let Some(d) = done() {
        let (marks, places) = (many(d.marks, "mark"), many(d.look, "place"));
        return rsx! {
            div { class: "sh-in-pdf",
                span {
                    "Carried {marks} forward, with replies, status and who each is for. "
                    if d.look > 0 { "{places} to check: the drawing changed there, or SES could not tell." }
                    else if d.marks > 0 { "The drawing is the same at each of them." }
                }
                if d.look > 0 {
                    Button { small: true, primary: true, onclick: move |_| { filter.set(Filter::misfits()); done.set(None); told.set(true); }, "Show them" }
                }
                Button { small: true, onclick: move |_| told.set(true), "Close" }
            }
        };
    }
    if open + open_lost == 0 && !(fresh && tags + tags_lost > 0) {
        return rsx! {};
    }
    let mut issues: Vec<String> = now.sheets.iter().map(|s| s.issue.clone()).collect();
    issues.dedup();
    let from = issues.join(" and ");
    let (opens, plains) = (many(open + open_lost, "open mark"), many(tags + tags_lost, "mark"));
    let are = if open + open_lost == 1 { "is" } else { "are" };
    let lost: Vec<SheetBehind> = now.sheets.iter().filter(|s| s.to.is_none() && (s.open > 0 || plain())).cloned().collect();
    let chosen = lost.iter().filter(|s| to.read().contains_key(&(s.edition, s.page))).map(|s| s.open + if plain() { s.plain } else { 0 }).sum::<usize>();
    let goes = open + chosen + if plain() { tags } else { 0 };
    rsx! {
        {action.error()}
        div { class: "sh-in-pdf", style: "align-items: flex-start",
            span {
                if open + open_lost > 0 { "{opens} on {from} {are} not on this issue. " }
                else { "{from} has {plains} with no status. " }
                "SES can put them on the same sheets here, where their part of the drawing is now. {from} keeps its own."
                if now.in_pdf > 0 { " This PDF has more of them in it already ({now.in_pdf}): bring those in from it." }
                if tags + tags_lost > 0 {
                    label { style: "display: block; margin-top: 4px",
                        input { r#type: "checkbox", checked: plain(), onchange: move |e| plain.set(e.checked()) }
                        " Also {plains} with no status, such as beam tags"
                    }
                }
                for s in lost {
                    div { key: "{s.edition}/{s.page}", style: "display: flex; gap: 8px; align-items: center; margin-top: 4px",
                        {missing(&s, plain())}
                        div { style: "width: 190px",
                            ChoiceEntry { compact: true,
                                choice: to.read().get(&(s.edition, s.page)).map(u32::to_string).unwrap_or_default(),
                                choices: std::iter::once(Choice::new("", "Leave them there")).chain((1..=pages).map(|n| Choice::new(n.to_string(), format!("Put them on sheet {n}")))).collect::<Vec<_>>(),
                                on_choice: move |id: String| match id.parse() {
                                    Ok(n) => { to.write().insert((s.edition, s.page), n); }
                                    Err(_) => { to.write().remove(&(s.edition, s.page)); }
                                } }
                        }
                    }
                }
            }
            Button { small: true, primary: true, disabled: action.busy() || goes == 0,
                onclick: move |_| {
                    let api = api.clone();
                    let body = Carry { plain: plain(), to: to.peek().iter().map(|((e, p), n)| (*e, *p, *n)).collect() };
                    action.run(async move {
                        let did: CarriedMarks = api.post(&client::forward(filing, edition), &body).await?;
                        if let Some(p) = did.first {
                            on_page.call(p);
                        }
                        done.set(Some(did));
                        asked += 1;
                        Ok(())
                    });
                },
                if action.busy() { "Carrying…" } else { "Carry {goes} forward" } }
            Button { small: true, disabled: action.busy(), onclick: move |_| told.set(true), "Not now" }
        }
    }
}
