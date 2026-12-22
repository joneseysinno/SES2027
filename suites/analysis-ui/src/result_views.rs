//! Shared results-page chrome and result blocks, so every analysis sheet
//! reads the same: header slots, view switcher, print and audit commands,
//! the verdict, result tables and the worked steps.

use dioxus::prelude::*;
use ses_calc::work::WorkStep;
use ses_report::math::{MATH_CSS, equations_html, text_html};
use ses_report::verify::recheck;
use ses_ui::{Button, Commands, ConfirmButton, ProjectSelect, UnreadInputs};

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
    // Ratios of a sheet that is stopped are from an old value.
    let unread = use_hook(try_consume_context::<UnreadInputs>);
    if stopped(unread).is_some() {
        return rsx! { div { class: "ratio-chip bad", span { class: "value", "Not run" } } };
    }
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

/// The results page of a sheet, with a switch in its header between the
/// sheet's results and its audit textbook (ADR 0075). The textbook shows
/// each topic with this sheet's own steps worked under it, so the code and
/// the math behind a number are one click away while working. It is the
/// same page, not a third page beside inputs and results (rule 12).
#[component]
pub fn ResultsPage(
    /// The method's id: the textbook's key.
    method: String,
    /// The sheet's worked steps, shown under the topic that explains each.
    #[props(default)]
    steps: Vec<WorkStep>,
    #[props(default)] title: Option<String>,
    #[props(default)] subtitle: Option<String>,
    #[props(default)] center: Option<Element>,
    #[props(default)] status: Option<Element>,
    #[props(default)] commands: Option<Element>,
    #[props(default)] notices: Option<Element>,
    children: Element,
) -> Element {
    let mut book = use_signal(|| false);
    let unread = ses_ui::use_unread_above();
    let stop = stopped(unread);
    // Nothing to print from a stopped sheet either.
    let commands = commands.filter(|_| stop.is_none());
    let switch = rsx! {
        div { class: "view-tabs",
            button { class: if !book() { "on" } else { "" }, onclick: move |_| book.set(false), "Results" }
            button {
                class: if book() { "on" } else { "" },
                title: "The code, theory and math behind this sheet, with this sheet's numbers",
                onclick: move |_| book.set(true),
                "Textbook"
            }
        }
    };
    let center = match center {
        Some(c) => rsx! { {switch} {c} },
        None => switch,
    };
    rsx! {
        ses_ui::Page {
            title: Some(title.unwrap_or_else(|| "Results".to_string())),
            subtitle,
            center,
            status,
            commands,
            notices,
            if let Some(stop) = stop {
                // An entry cannot be read or its expression worked: the
                // sheet stops instead of showing results from an old value
                // (aj, 2026-12-21).
                div { class: "banner bad sheet-invalid",
                    strong { "The sheet is not run. " }
                    "{stop.why}"
                    button {
                        class: "link",
                        onclick: move |_| jump_to(&stop.first),
                        "Show the input"
                    }
                }
            } else if book() {
                super::textbook::SheetTextbook { method, steps }
            } else {
                {children}
            }
        }
    }
}

/// Why a sheet is stopped, and the element of the first input to fix.
struct Stop {
    why: String,
    first: String,
}

/// The sheet's inputs that cannot be read or worked, if any.
fn stopped(unread: Option<UnreadInputs>) -> Option<Stop> {
    let problems = try_consume_context::<ses_calc_ui::ExprStore>().map(|x| (x.problems)()).unwrap_or_default();
    let entries = unread.map(|u| u.list()).unwrap_or_default();
    let first = entries
        .first()
        .map(|(id, _)| id.clone())
        .or_else(|| problems.first().map(|p| ses_ui::input_id(&p.path)))?;
    let lines = ses_ui::unread_lines(&entries)
        .into_iter()
        .chain(problems.iter().map(|p| format!("{} ({})", p.label, p.why)))
        .collect::<Vec<_>>();
    Some(Stop { why: ses_calc::exprs::stop_line(&lines), first })
}

/// Bring the element `id` into view and put the cursor in its box. An
/// input's row goes by its path ([`ses_ui::input_id`]); a table cell has no
/// place of its own there, so its table is shown.
fn jump_to(id: &str) {
    let js = format!(
        "let id = {0}; let r = document.getElementById(id); while (!r && id.includes('-')) {{ id = id.slice(0, id.lastIndexOf('-')); r = document.getElementById(id); }} if (r) {{ r.scrollIntoView({{block: 'center'}}); const b = r.matches('input') ? r : r.querySelector('input'); if (b) b.focus(); }}",
        serde_json::to_string(id).unwrap_or_default()
    );
    spawn(async move {
        let _ = document::eval(&js).await;
    });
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

/// Print commands for the results header, one per result level (ADR 0078):
/// "Summary" (one page), "Report" (the intermediate summary, the sheet's
/// own tables) and "Detailed" (every step with its pictures). "Audit
/// textbook" fetches the
/// method's book (with everyone's verification marks) and prints it around
/// this sheet's own steps (ADR 0069).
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
            if let Some(doc) = audit.clone() {
                Button {
                    small: true,
                    onclick: move |_| super::print::print_html(&doc.summary()),
                    "Summary"
                }
            }
            Button { primary: true, small: true, onclick: move |_| on_print.call(()), "Report" }
            if let Some(doc) = audit.clone() {
                Button {
                    small: true,
                    onclick: move |_| super::print::print_html(&doc.detailed()),
                    "Detailed"
                }
            }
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
pub(crate) fn StepCard(index: usize, step: WorkStep, head: Option<String>) -> Element {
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
