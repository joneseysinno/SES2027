//! Analysis › Textbook: the commentary behind each calculator, and where
//! an engineer ticks each point off (ADR 0069).
//!
//! Everything shown is read from the graph: the book's topics, what each
//! cites (code provisions and the office's textbooks), and the newest mark
//! from each engineer on every point; two must agree (ADR 0132). A tick
//! records an "agrees" mark with who and when; unticking records "cleared";
//! "Does not agree" needs a note. Marks are never edited or deleted, so the
//! history stays in the ledger. A sheet's Audit view shows the same book
//! around its own numbers.

use dioxus::prelude::*;
use ses_report::math::{MATH_CSS, expr_html};
use ses_report::textbook::prose_html;
use ses_ui::{
    Badge, Banner, Button, ClickableRow, EmptyState, Page, Pod, Ribbon, RibbonGroup, RibbonLink,
    Stage, Suite, Table, TextInput, Tone, reload, show, use_action, use_api, use_get, use_get_when,
    use_principal,
};
use suite_analysis::client;
use ses_calc::work::WorkStep;
use ses_report::Slice;
use ses_report::slice::Kind;
use ses_report::textbook::step_matches;
use suite_analysis::dto::{AUDITORS, BookCheck, BookSummary, CheckState, BookView, MarkInput, TopicView};

use super::report::SheetDoc;
use super::result_views::StepCard;

const BASE: &str = "/analysis/textbook";

#[component]
fn BookFrame(children: Element) -> Element {
    rsx! {
        Suite { drawn: true,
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
                super::audit::PickedSheets {}
                {show(list, |list| rsx! {
                    if list.is_empty() {
                        EmptyState { message: "No textbook is written yet." }
                    } else {
                        Table {
                            head: rsx! { tr { th { "Calculator" } th { "Method" } th { class: "num", "Topics" } th { class: "num", "Two engineers" } th { class: "num", "One engineer" } th { class: "num", "Disputed" } th { class: "num", "Check again" } th { "" } } },
                            body: rsx! {
                                for b in list.iter() {
                                    ClickableRow { key: "{b.method}", to: format!("{BASE}/{}", b.method),
                                        td { "{b.title}" }
                                        td { "{b.method}" }
                                        td { class: "num", "{b.topics}" }
                                        td { class: "num", "{b.verified} of {b.points}" }
                                        td { class: "num", "{b.once}" }
                                        td { class: "num",
                                            if b.disputed > 0 { Badge { text: b.disputed.to_string(), tone: Tone::Bad } } else { "0" }
                                        }
                                        td { class: "num",
                                            if b.stale > 0 { Badge { text: b.stale.to_string(), tone: Tone::Warn } } else { "0" }
                                        }
                                        td {
                                            if b.proven.is_some() { Badge { text: "proven".to_string(), tone: Tone::Ok } }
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
                let progress = b.progress();
                rsx! {
                    Page {
                        title: b.title.clone(),
                        subtitle: format!("{} · {progress}", b.method),
                        status: rsx! {
                            if b.proven.is_some() { Badge { text: "proven".to_string(), tone: Tone::Ok } }
                            else if b.audited() { Badge { text: "audited".to_string(), tone: Tone::Ok } }
                            else { Badge { text: format!("{} to check", b.points - b.verified), tone: Tone::Warn } }
                        },
                        {action.error()}
                        if !can_mark {
                            Banner { tone: Tone::Info, message: "Only engineers can verify the textbook. You can read everything here.".to_string() }
                        }
                        Pod { collapsible: true, stack: true, title: "About this book",
                            div { class: "bookp", dangerous_inner_html: prose_html(&b.intro) }
                            p { class: "muted", "Tick a point only after reading the cited source yourself. A point is checked when two engineers agree. Each tick keeps who and when, and the text it was made against: if the topic is rewritten, the point asks to be checked again. A sheet's Audit view shows this book with that sheet's own numbers as worked examples." }
                            if can_mark {
                                TextInput { label: "Note (needed for \"Does not agree\"; kept with any mark)", value: note, placeholder: "e.g. Breyer 7th, p. 6.12; checked against NDS 2024 printed".to_string() }
                            }
                        }
                        super::audit::ProvenPod { book: b.clone(), can_mark, on_done: move |_| reload(view) }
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
    /// The open sheet's own steps this topic explains, with their place in
    /// the sheet's step list. Empty on the textbook page.
    #[props(default)]
    on_sheet: Vec<SheetStep>,
    /// Beside a sheet: tick and untick only ("Does not agree" needs a note,
    /// made on the textbook page).
    #[props(default)]
    beside: bool,
) -> Element {
    let done = topic.checks.iter().filter(|c| c.state() == CheckState::Verified).count();
    let title = format!("{n}. {} ({done}/{})", topic.title, topic.checks.len());
    let eqs: String = topic.eqs.iter().map(|e| format!("<div>{}</div>", expr_html(e))).collect();
    let example = format!(
        "Worked example: the sheet's steps \u{201c}{}\u{201d} show under this topic in a sheet's Audit view, with that sheet's numbers.",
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
            if !on_sheet.is_empty() {
                h4 { class: "bookh", "On this sheet" }
                div { class: "rs-steps",
                    for st in on_sheet.iter() {
                        SheetStepCard { key: "{st.index}", step: st.clone() }
                    }
                }
            } else if !topic.steps.is_empty() {
                p { class: "muted", "{example}" }
            }
            h4 { class: "bookh", "Verify" }
            for c in topic.checks.iter() {
                CheckRow { key: "{c.point}", check: c.clone(), topic: topic.clone(), can_mark, busy, on_mark, beside }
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
    #[props(default)] beside: bool,
) -> Element {
    let me = use_principal().person;
    let agrees = check.marks.iter().any(|m| m.person == Some(me) && m.agrees());
    let state = check.state();
    let (tone, standing) = match state {
        CheckState::Verified => ("", format!("{} engineers agree", check.agreed())),
        CheckState::Once => ("stale", format!("1 of {AUDITORS} engineers")),
        CheckState::Disputed => ("bad", "disputed".to_string()),
        CheckState::Stale => ("stale", "the text changed: check again".to_string()),
        CheckState::Open => ("", String::new()),
    };
    let marks: Vec<String> = check
        .marks
        .iter()
        .map(|m| {
            let when = ses_ui::stamp((m.at as i64) * 1000);
            let what = match (m.stale, m.state.as_str()) {
                (true, _) => "checked older text",
                (_, "disagrees") => "does not agree",
                _ => "agrees",
            };
            let note = if m.note.is_empty() { String::new() } else { format!(": {}", m.note) };
            format!("{} {what} · {when}{note}", m.by)
        })
        .collect();
    let point = check.point.clone();
    let point2 = check.point.clone();
    let topic2 = topic.clone();
    let link = check.provision.map(|p| format!("/analysis/codes/{}/{p}", edition_key(&check.label)));
    rsx! {
        div { class: "vrow {tone}",
            input {
                r#type: "checkbox",
                title: "I read this and agree",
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
                if !standing.is_empty() { div { class: "vstat", b { "{standing}" } } }
                for m in marks { div { key: "{m}", class: "vstat", "{m}" } }
            }
            if can_mark && !beside {
                Button { small: true, busy, onclick: move |_| on_mark.call((topic2.clone(), point2.clone(), "disagrees")), "Does not agree" }
            }
        }
    }
}

/// One of the open sheet's own steps, with the pictures it is worked from.
#[derive(Clone, PartialEq)]
struct SheetStep {
    index: usize,
    step: WorkStep,
    pictures: Vec<String>,
}

#[component]
fn SheetStepCard(step: SheetStep) -> Element {
    rsx! {
        StepCard { index: step.index, step: step.step.clone(), head: None }
        for (k , p) in step.pictures.iter().enumerate() {
            div { key: "{k}", class: "bookfig", dangerous_inner_html: p.clone() }
        }
    }
}

/// The audit on screen: the same book as Analysis › Textbook, with the
/// open sheet's own steps and pictures worked under the topic that explains
/// them, what the sheet read and answered, and the same boxes to tick.
/// Offline it shows the built-in text without marks.
#[component]
pub fn SheetTextbook(doc: SheetDoc) -> Element {
    let me = use_principal();
    let api = use_api();
    let action = use_action();
    let method = doc.method.clone();
    // A sheet keeps its method, but follow it anyway (rule 15).
    let mut current = use_signal(|| method.clone());
    if *current.peek() != method {
        current.set(method.clone());
    }
    let mut book = use_signal(|| None::<Option<BookView>>);
    let mut saved = use_signal(|| None::<String>);
    let fetch_api = api.clone();
    use_effect(use_reactive!(|method| {
        let api = fetch_api.clone();
        spawn(async move { book.set(Some(super::result_views::fetch_book(&api, &method).await)) });
    }));
    let can_mark = me.can_run_analysis();
    let send = move |(topic, point, state): (TopicView, String, &'static str)| {
        let api = api.clone();
        let method = current.peek().clone();
        let Some(node) = topic.node else { return };
        action.run(async move {
            let body = MarkInput { topic: node, point, state: state.into(), note: String::new() };
            let b = client::mark_book(&api, &method, &body).await?;
            book.set(Some(Some(b)));
            Ok(())
        });
    };
    let Some(b) = book() else {
        return rsx! { p { class: "muted", "Loading the textbook…" } };
    };
    let steps: Vec<SheetStep> = doc
        .work
        .steps
        .iter()
        .enumerate()
        .map(|(index, step)| SheetStep {
            index,
            step: step.clone(),
            pictures: doc.work.figures_for(&step.number(index)).into_iter().map(ses_report::svg::view_html).collect(),
        })
        .collect();
    let topics = b.as_ref().map(|b| b.topics.clone()).unwrap_or_default();
    // A step no topic explains still has to be checked by hand.
    let alone: Vec<SheetStep> = steps.iter().filter(|s| !topics.iter().any(|t| step_matches(&s.step, &t.steps))).cloned().collect();
    let read = Slice {
        name: "Inputs and results".into(),
        show: [Kind::Verdict, Kind::Checks, Kind::Key, Kind::Schedules, Kind::Inputs].into(),
        ..Slice::audit()
    };
    let electronic = Slice { name: "Electronic audit".into(), show: [Kind::Electronic].into(), ..Slice::audit() };
    let save_file = {
        let (doc, b) = (doc.clone(), b.clone());
        move |_| {
            let name = format!("{} audit.json", if doc.title.is_empty() { &doc.method } else { &doc.title });
            saved.set(Some(match ses_ui::files::save_and_open("SES Sheets", &name, doc.audit_file(b.as_ref()).as_bytes()) {
                Ok(path) => format!("Saved {}", path.display()),
                Err(message) => message,
            }));
        }
    };
    rsx! {
        style { {MATH_CSS} {BOOK_PAGE_CSS} }
        {action.error()}
        Pod { collapsible: true, stack: true, title: "Electronic audit",
            note: "SES works the sheet again each time it opens and lists what it could not settle.".to_string(),
            commands: rsx! {
                Button { small: true, onclick: save_file, "Save audit file" }
            },
            if let Some(m) = saved() {
                p { class: "muted", "{m}" }
            }
            super::result_views::SliceView { doc: doc.clone(), slice: electronic }
        }
        if let Some(b) = &b {
            Pod { collapsible: true, stack: true, title: format!("About this audit ({})", b.progress()),
                div { class: "bookp", dangerous_inner_html: prose_html(&b.intro) }
                p { class: "muted",
                    "Two engineers check this calculator once, for every sheet that uses it. Each topic below explains part of the sheet; under \u{201c}On this sheet\u{201d} are its own steps with the numbers you have now, as worked examples. Tick a source only after reading it yourself; a \u{201c}Does not agree\u{201d} with a note, and marking the calculator proven, are on "
                    Link { to: format!("{BASE}/{}", b.method), "the full textbook page" }
                    "."
                }
            }
        }
        Pod { collapsible: true, stack: true, closed: true, title: "This sheet's inputs and results",
            super::result_views::SliceView { doc: doc.clone(), slice: read }
        }
        for (n , t) in topics.iter().enumerate() {
            TopicPod {
                key: "{t.key}",
                n: n + 1,
                topic: t.clone(),
                can_mark,
                busy: action.busy(),
                on_mark: send.clone(),
                beside: true,
                on_sheet: steps.iter().filter(|s| step_matches(&s.step, &t.steps)).cloned().collect::<Vec<_>>(),
            }
        }
        if !alone.is_empty() {
            Pod { collapsible: true, stack: true, title: format!("Steps no topic explains yet ({})", alone.len()),
                p { class: "muted", "Check these by hand against the source each one names." }
                div { class: "rs-steps",
                    for st in alone {
                        SheetStepCard { key: "{st.index}", step: st }
                    }
                }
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
.bookfig figure{margin:6px 0}
.bookfig svg{max-width:100%;height:auto;background:#fff;color:#1b1f24;border-radius:6px}
.bookfig figcaption{font-size:12px;color:var(--muted,#666)}
.keyeq{border:1px solid var(--line,#ccc);padding:6px 10px;margin:4px 0;border-radius:4px}
.keyeq div{margin:2px 0}
h4.bookh{margin:10px 0 2px;font-size:12px}
.vrow{display:flex;gap:8px;align-items:flex-start;padding:4px 0;border-top:1px solid var(--line,#e3e3e3)}
.vrow input{margin-top:3px}
.vrow .vtext{flex:1}
.vrow .vl{color:var(--warn);font-size:11px}
.vrow .vstat{font-size:11px;color:var(--ok)}
.vrow.stale .vstat{color:var(--warn)}
.vrow.bad .vstat{color:var(--bad)}
"#;
