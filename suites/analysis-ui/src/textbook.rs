//! Analysis › Textbook: the commentary behind each calculator, and where
//! an engineer ticks each point off (ADR 0066).
//!
//! Everything shown is read from the graph: the book's topics, what each
//! cites (code provisions and the office's textbooks), and the newest mark
//! on every point. A tick records an "agrees" mark with who and when;
//! unticking records "cleared"; "Does not agree" needs a note. Marks are
//! never edited or deleted, so the history stays in the ledger. A sheet's
//! "Audit textbook" button prints the same book around its own numbers.

use dioxus::prelude::*;
use ses_report::math::{MATH_CSS, expr_html};
use ses_report::textbook::prose_html;
use ses_ui::{
    Badge, Banner, Button, ClickableRow, EmptyState, Page, Pod, Ribbon, RibbonGroup, RibbonLink,
    Stage, Suite, Table, TextInput, Tone, reload, show, use_action, use_api, use_get, use_get_when,
    use_principal,
};
use suite_analysis::client;
use suite_analysis::dto::{BookCheck, BookSummary, BookView, MarkInput, TopicView};

const BASE: &str = "/analysis/textbook";

#[component]
fn BookFrame(children: Element) -> Element {
    rsx! {
        Suite {
            ribbon: rsx! {
                Ribbon {
                    RibbonGroup { label: "Textbook",
                        RibbonLink { to: BASE.to_string(), label: "All books", active: false }
                        RibbonLink { to: "/analysis/codes".to_string(), label: "Code library", active: false }
                        RibbonLink { to: "/analysis".to_string(), label: "Back to analysis", active: false }
                    }
                }
            },
            Stage { {children} }
        }
    }
}

/// `/analysis/textbook`: every calculator that has a book, and how much of
/// it is verified.
#[component]
pub fn TextbookListPage() -> Element {
    let list = use_get::<Vec<BookSummary>>(client::books);
    rsx! {
        BookFrame {
            Page {
                title: "Audit textbook",
                subtitle: "The theory, derivations and sources behind each calculator. Open one to verify it point by point.".to_string(),
                {show(list, |list| rsx! {
                    if list.is_empty() {
                        EmptyState { message: "No textbook is written yet." }
                    } else {
                        Table {
                            head: rsx! { tr { th { "Calculator" } th { "Method" } th { class: "num", "Topics" } th { class: "num", "Verified" } th { class: "num", "Stale" } } },
                            body: rsx! {
                                for b in list.iter() {
                                    ClickableRow { key: "{b.method}", to: format!("{BASE}/{}", b.method),
                                        td { "{b.title}" }
                                        td { "{b.method}" }
                                        td { class: "num", "{b.topics}" }
                                        td { class: "num", "{b.verified} of {b.points}" }
                                        td { class: "num",
                                            if b.stale > 0 { Badge { text: b.stale.to_string(), tone: Tone::Warn } } else { "0" }
                                        }
                                    }
                                }
                            },
                        }
                    }
                })}
            }
        }
    }
}

/// `/analysis/textbook/:method`: one book, every topic, a box per point.
#[component]
pub fn TextbookPage(method: String) -> Element {
    let me = use_principal();
    let api = use_api();
    let action = use_action();
    let note = use_signal(String::new);
    // The route value can change under the same component (rule 15).
    let mut current = use_signal(|| method.clone());
    if *current.peek() != method {
        current.set(method.clone());
    }
    let view = use_get_when::<BookView>(move || Some(client::book(&current())));
    let can_mark = me.can_run_analysis();

    let send = move |(topic, point, state): (TopicView, String, &'static str)| {
        let api = api.clone();
        let method = current.peek().clone();
        let Some(node) = topic.node else { return };
        let text = note.peek().trim().to_string();
        action.run(async move {
            let body = MarkInput { topic: node, point, state: state.into(), note: text };
            client::mark_book(&api, &method, &body).await?;
            reload(view);
            Ok(())
        });
    };

    rsx! {
        BookFrame {
            style { {MATH_CSS} {BOOK_PAGE_CSS} }
            {show(view, move |maybe| {
                let Some(b) = maybe.clone() else {
                    return rsx! { Page { title: "Audit textbook", EmptyState { message: "No textbook for this calculator yet." } } };
                };
                let progress = format!(
                    "{} of {} points verified{}{}",
                    b.verified, b.points,
                    if b.disputed > 0 { format!(", {} disputed", b.disputed) } else { String::new() },
                    if b.stale > 0 { format!(", {} stale", b.stale) } else { String::new() },
                );
                rsx! {
                    Page {
                        title: b.title.clone(),
                        subtitle: format!("{} · {progress}", b.method),
                        status: rsx! {
                            if b.points > 0 && b.verified == b.points { Badge { text: "verified".to_string(), tone: Tone::Ok } }
                            else { Badge { text: format!("{} to check", b.points - b.verified), tone: Tone::Warn } }
                        },
                        {action.error()}
                        if !can_mark {
                            Banner { tone: Tone::Info, message: "Only engineers can verify the textbook. You can read everything here.".to_string() }
                        }
                        Pod { collapsible: true, stack: true, title: "About this book",
                            div { class: "bookp", dangerous_inner_html: prose_html(&b.intro) }
                            p { class: "muted", "Tick a point only after reading the cited source yourself. Each tick keeps who and when, and the text it was made against: if the topic is rewritten, the tick shows as stale. A sheet's \"Audit textbook\" button prints this book with that sheet's own numbers as worked examples." }
                            if can_mark {
                                TextInput { label: "Note (needed for \"Does not agree\"; kept with any mark)", value: note, placeholder: "e.g. Breyer 7th, p. 6.12; checked against NDS 2024 printed".to_string() }
                            }
                        }
                        for (n, t) in b.topics.iter().enumerate() {
                            TopicPod { key: "{t.key}", n: n + 1, topic: t.clone(), can_mark, busy: action.busy(), on_mark: send.clone() }
                        }
                        if !b.sources.is_empty() {
                            Pod { collapsible: true, stack: true, title: "Textbooks cited",
                                ul {
                                    for s in b.sources.iter() {
                                        li { key: "{s.key}", b { "{s.title}" } ", {s.by}. {s.note}" }
                                    }
                                }
                            }
                        }
                    }
                }
            })}
        }
    }
}

#[component]
fn TopicPod(
    n: usize,
    topic: TopicView,
    can_mark: bool,
    busy: bool,
    on_mark: EventHandler<(TopicView, String, &'static str)>,
) -> Element {
    let done = topic.checks.iter().filter(|c| c.last.as_ref().is_some_and(|m| m.agrees())).count();
    let title = format!("{n}. {} ({done}/{})", topic.title, topic.checks.len());
    let eqs: String = topic.eqs.iter().map(|e| format!("<div>{}</div>", expr_html(e))).collect();
    let example = format!(
        "Worked example: the sheet's steps \u{201c}{}\u{201d} print under this topic in the audit textbook, with that sheet's numbers.",
        topic.steps.join("\u{201d}, \u{201c}")
    );
    rsx! {
        Pod { collapsible: true, stack: true, title,
            if !eqs.is_empty() {
                div { class: "mx keyeq", dangerous_inner_html: eqs }
            }
            for p in topic.parts.iter() {
                h4 { class: "bookh", {ses_book::parse::heading(&p.kind)} }
                div { class: "bookp", dangerous_inner_html: prose_html(&p.text) }
            }
            if !topic.steps.is_empty() {
                p { class: "muted", "{example}" }
            }
            h4 { class: "bookh", "Verify" }
            for c in topic.checks.iter() {
                CheckRow { key: "{c.point}", check: c.clone(), topic: topic.clone(), can_mark, busy, on_mark }
            }
        }
    }
}

#[component]
fn CheckRow(
    check: BookCheck,
    topic: TopicView,
    can_mark: bool,
    busy: bool,
    on_mark: EventHandler<(TopicView, String, &'static str)>,
) -> Element {
    let agrees = check.last.as_ref().is_some_and(|m| m.agrees());
    let status = match &check.last {
        Some(m) if m.state == "cleared" => String::new(),
        Some(m) if m.stale => format!("ticked by {} on {} against older text: check again", m.by, ses_ui::stamp((m.at as i64) * 1000)),
        Some(m) if m.state == "agrees" => format!("{} · {}{}", m.by, ses_ui::stamp((m.at as i64) * 1000), if m.note.is_empty() { String::new() } else { format!(" · {}", m.note) }),
        Some(m) => format!("does not agree ({}, {}): {}", m.by, ses_ui::stamp((m.at as i64) * 1000), m.note),
        None => String::new(),
    };
    let tone = match &check.last {
        Some(m) if m.stale && m.state != "cleared" => "stale",
        Some(m) if m.state == "disagrees" => "bad",
        _ => "",
    };
    let point = check.point.clone();
    let point2 = check.point.clone();
    let topic2 = topic.clone();
    let link = check.provision.map(|p| format!("/analysis/codes/{}/{p}", edition_key(&check.label)));
    rsx! {
        div { class: "vrow {tone}",
            input {
                r#type: "checkbox",
                checked: agrees,
                disabled: !can_mark || busy,
                onchange: move |e| on_mark.call((topic.clone(), point.clone(), if e.checked() { "agrees" } else { "cleared" })),
            }
            div { class: "vtext",
                div {
                    b { "{check.label}" }
                    if check.verify_loc { span { class: "vl", " verify location" } }
                    if let Some(to) = link {
                        " "
                        Link { to, "open in code library" }
                    }
                }
                div { class: "muted", "{check.claim}" }
                if !status.is_empty() { div { class: "vstat", "{status}" } }
            }
            if can_mark {
                Button { small: true, busy, onclick: move |_| on_mark.call((topic2.clone(), point2.clone(), "disagrees")), "Does not agree" }
            }
        }
    }
}

/// The code library's edition route key from a label ("NDS 2024 3.3, …").
fn edition_key(label: &str) -> String {
    let mut words = label.split_whitespace();
    let a = words.next().unwrap_or_default();
    let b = words.next().unwrap_or_default();
    format!("{}-{}", a, b).to_lowercase()
}

const BOOK_PAGE_CSS: &str = r#"
.bookp p{margin:4px 0;line-height:1.45}
.bookp ul{margin:4px 0;padding-left:18px}
.bookp .deq{margin:4px 0 4px 18px}
.bookp .deq .gap{display:inline-block;width:1.6em}
.keyeq{border:1px solid var(--line,#ccc);padding:6px 10px;margin:4px 0;border-radius:4px}
.keyeq div{margin:2px 0}
h4.bookh{margin:10px 0 2px;font-size:12px}
.vrow{display:flex;gap:8px;align-items:flex-start;padding:4px 0;border-top:1px solid var(--line,#e3e3e3)}
.vrow input{margin-top:3px}
.vrow .vtext{flex:1}
.vrow .vl{color:#9a6700;font-size:11px}
.vrow .vstat{font-size:11px;color:#1d6b35}
.vrow.stale .vstat{color:#9a6700}
.vrow.bad .vstat{color:#a11818}
"#;
