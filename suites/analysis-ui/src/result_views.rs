//! Shared results-page chrome and result blocks, so every analysis sheet
//! reads the same: header slots, view switcher, print and audit commands,
//! the verdict, result tables and the worked steps.

use dioxus::prelude::*;
use ses_calc::work::WorkStep;
use ses_report::math::{MATH_CSS, equations_html, text_html};
use ses_report::verify::recheck;
use ses_ui::{Button, Commands, ConfirmButton, ProjectSelect};

use super::page_save::PageSave;
use super::ratios::RatioChip;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResultView {
    OnePage,
    DetailSummary,
    DetailResults,
}

impl ResultView {
    pub fn label(self) -> &'static str {
        match self {
            ResultView::OnePage => "One-page summary",
            ResultView::DetailSummary => "Detail summary",
            ResultView::DetailResults => "Detail results",
        }
    }
}

/// Title field on the left of the analysis header.
#[component]
pub fn AnalysisTitle(save: PageSave) -> Element {
    let mut title = save.title;
    rsx! {
        ses_ui::EngineerInput {
            compact: true,
            class: "page-header-title",
            text: title(),
            placeholder: "Page title",
            on_text: move |t: String| title.set(t),
        }
    }
}

/// Ratio chips for the analysis header center.
#[component]
pub fn RatioChips(chips: Vec<RatioChip>) -> Element {
    if chips.is_empty() {
        return rsx! { span { class: "muted", "—" } };
    }
    rsx! {
        for (i, chip) in chips.iter().enumerate() {
            div {
                key: "{i}",
                class: if chip.bad() { "ratio-chip bad" } else { "ratio-chip" },
                span { class: "label", "{chip.label}" }
                span { class: "value", "{chip.percent()}" }
            }
        }
    }
}

/// New / Duplicate / Delete and save status for the analysis header.
#[component]
pub fn AnalysisCommands(
    save: PageSave,
    on_duplicate: EventHandler<()>,
    #[props(default)] show_project_picker: bool,
) -> Element {
    let no_run = (save.run_id)().is_none();
    let busy = save.action().busy();
    let save_new = save.clone();
    let save_del = save.clone();
    rsx! {
        Commands {
            if show_project_picker {
                ProjectSelect { value: save.picked, active_only: true, style: "max-width:180px".to_string() }
            }
            Button { small: true, onclick: move |_| save_new.new_page(), "New" }
            Button {
                small: true,
                disabled: no_run,
                onclick: move |_| on_duplicate.call(()),
                "Duplicate"
            }
            ConfirmButton {
                label: "Delete".to_string(),
                confirm_label: "Delete page".to_string(),
                prompt: Some("Delete this page?".to_string()),
                danger: true,
                small: true,
                busy,
                on_confirm: move |_| save_del.delete_page(),
            }
            {save.status_bar()}
        }
    }
}

/// Three view buttons for the results header center.
#[component]
pub fn ResultViewTabs(view: Signal<ResultView>) -> Element {
    let mut view = view;
    rsx! {
        div { class: "view-tabs",
            for v in [ResultView::OnePage, ResultView::DetailSummary, ResultView::DetailResults] {
                button {
                    key: "{v.label()}",
                    class: if view() == v { "on" } else { "" },
                    onclick: move |_| view.set(v),
                    "{v.label()}"
                }
            }
        }
    }
}

/// Print commands for the results header. "Audit textbook" fetches the
/// method's book (with everyone's verification marks) and prints it around
/// this sheet's own steps (ADR 0066).
#[component]
pub fn PrintCommand(
    on_print: EventHandler<()>,
    /// The sheet's document. Omit on a sheet with nothing to audit.
    #[props(default)]
    audit: Option<super::report::SheetDoc>,
) -> Element {
    let api = ses_ui::use_api();
    let mut busy = use_signal(|| false);
    rsx! {
        Commands {
            Button { primary: true, small: true, onclick: move |_| on_print.call(()), "Print report" }
            if let Some(doc) = audit {
                Button {
                    small: true,
                    busy: busy(),
                    onclick: move |_| {
                        let doc = doc.clone();
                        let api = api.clone();
                        busy.set(true);
                        spawn(async move {
                            // From the graph, with everyone's marks. Offline: the
                            // built-in text without marks. No book: steps only.
                            let book: Option<suite_analysis::dto::BookView> =
                                match api.get(&suite_analysis::client::book(&doc.method)).await {
                                    Ok(b) => Some(b),
                                    Err(_) => ses_book::preview(&doc.method),
                                };
                            super::print::print_html(&doc.textbook(book.as_ref()));
                            busy.set(false);
                        });
                    },
                    "Audit textbook"
                }
            }
        }
    }
}

/// PASSES / FAILS and what it is about.
#[component]
pub fn Verdict(passes: Option<bool>, #[props(default)] subject: String) -> Element {
    let (cls, word) = match passes {
        Some(true) => ("result-pass", "PASSES"),
        Some(false) => ("result-fail", "FAILS"),
        None => ("muted", "No verdict"),
    };
    rsx! {
        div { class: "verdict",
            span { class: cls, "{word}" }
            if !subject.is_empty() {
                span { " {subject}" }
            }
        }
    }
}

/// A result table: first column left, the rest right-aligned numbers. A
/// cell ending in "%" over 100 is marked; `strong` marks the governing row.
#[component]
pub fn ResultTable(head: Vec<String>, rows: Vec<Vec<String>>, #[props(default)] strong: Option<usize>) -> Element {
    let over = |c: &str| {
        c.strip_suffix('%')
            .and_then(|n| n.trim().parse::<f64>().ok())
            .map(|n| if n > 100.0 { "bad" } else { "ok" })
            .unwrap_or("")
    };
    rsx! {
        table { class: "rs-table",
            thead { tr { for h in head.iter() { th { "{h}" } } } }
            tbody {
                for (k , r) in rows.iter().enumerate() {
                    tr { key: "{k}", class: if Some(k) == strong { "gov" } else { "" },
                        for (j , c) in r.iter().enumerate() {
                            td { key: "{j}", class: over(c), "{c}" }
                        }
                    }
                }
            }
        }
    }
}

/// The worked steps, typeset like the printed report, each with SES's
/// re-check of its printed arithmetic.
#[component]
pub fn StepList(steps: Vec<WorkStep>) -> Element {
    let mut group = String::new();
    let items: Vec<(Option<String>, usize, WorkStep)> = steps
        .iter()
        .enumerate()
        .map(|(k, s)| {
            let head = (!s.group.is_empty() && s.group != group).then(|| s.group.clone());
            if let Some(g) = &head {
                group = g.clone();
            }
            (head, k, s.clone())
        })
        .collect();
    rsx! {
        style { {MATH_CSS} }
        div { class: "rs-steps",
            for (head , k , s) in items {
                StepCard { key: "{k}", index: k, step: s, head }
            }
        }
    }
}

#[component]
fn StepCard(index: usize, step: WorkStep, head: Option<String>) -> Element {
    let s = step;
    let eq = equations_html(&s.formula, &s.subst, &s.result);
    let rc = recheck(&s.subst, &s.result);
    let differ = rc.iter().filter(|x| !x.agrees).count();
    let check = s.check.clone();
    rsx! {
        if let Some(g) = head {
            div { class: "rs-group", "{g}" }
        }
        div { class: "rs-step",
            h4 { span { class: "num", "{s.number(index)}" } "{s.title}" }
            if !s.refs.is_empty() {
                div { class: "refs",
                    for (j , r) in s.refs.iter().enumerate() { span { key: "{j}", "{r}" } }
                }
            }
            div { dangerous_inner_html: "{eq}" }
            if let Some(c) = check {
                div {
                    class: if c.ok { "check ok" } else { "check bad" },
                    dangerous_inner_html: format!(
                        "{}{} — {}",
                        text_html(&c.text),
                        c.ratio.filter(|r| r.is_finite()).map(|r| format!(" ({:.0}%)", r * 100.0)).unwrap_or_default(),
                        if c.ok { "OK" } else { "NG" }
                    ),
                }
            }
            if !s.note.trim().is_empty() {
                div { class: "note", "{s.note}" }
            }
            if !rc.is_empty() {
                div {
                    class: if differ == 0 { "verify agree" } else { "verify differ" },
                    title: rc.iter().map(|x| format!("{}{} → {:.4} (printed {})", if x.lhs.is_empty() { String::new() } else { format!("{} = ", x.lhs) }, x.expr, x.computed, x.printed)).collect::<Vec<_>>().join("\n"),
                    if differ == 0 {
                        "SES re-check: {rc.len()} of {rc.len()} equations agree"
                    } else {
                        "SES re-check: {differ} of {rc.len()} equations do not follow from the printed numbers"
                    }
                }
            }
        }
    }
}
