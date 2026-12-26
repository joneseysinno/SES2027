//! Shared results-page chrome and result blocks, so every analysis sheet
//! reads the same: header slots, the view picker, print, the verdict,
//! result tables and the worked steps.
//!
//! Every view but the working one is a slice of the sheet's result graph
//! (ADR 0132): one page, detailed, audit, and the views engineers make.

use dioxus::prelude::*;
use ses_calc::example::EXAMPLE_NOTE;
use ses_calc::work::WorkStep;
use ses_report::math::{MATH_CSS, equations_html, text_html};
use ses_report::verify::recheck;
use ses_calc_ui::{SliceEditor, SliceFrame};
use ses_ports::NodeRef;
use ses_ports::client::ApiClient;
use ses_report::Slice;
use ses_report::slice::Kind;
use ses_ui::{
    Badge, Banner, Button, Commands, ConfirmButton, DocSpec, Pod, ProjectSelect, Stored, Tone, UnreadInputs, reload, use_action, use_api, use_doc,
    use_doc_store, use_get, use_principal, use_project_scope, use_projects,
};
use suite_analysis::client;
use suite_analysis::dto::{BookView, ResultViewDto};

use super::page_save::PageSave;
use super::ratios::RatioChip;
use super::report::SheetDoc;

/// Title field on the left of the analysis header.
#[component]
pub fn AnalysisTitle(save: PageSave) -> Element {
    let mut title = save.title;
    let can_edit = use_principal().can_run_analysis();
    rsx! {
        ses_ui::EngineerInput {
            compact: true,
            class: "page-header-title",
            text: title(),
            placeholder: "Page title",
            on_text: move |t: String| title.set(t),
        }
        if save.is_example() {
            div { class: "example-mark",
                span { title: EXAMPLE_NOTE, Badge { text: "Example values".to_string(), tone: Tone::Warn } }
                if can_edit {
                    Button { small: true, onclick: move |_| save.use_values(), "Use these values" }
                }
            }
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

/// How a sheet is saved, for its header, and whose it is while no project
/// says so.
pub fn sheet_status(save: &PageSave) -> Element {
    rsx! {
        if save.needs_project() {
            ProjectSelect { value: save.picked, active_only: true, style: "max-width:180px".to_string() }
        }
        {save.status_bar()}
    }
}

/// New, Duplicate and Delete: a sheet's own commands.
#[component]
pub fn AnalysisCommands(
    save: PageSave,
    on_duplicate: EventHandler<()>,
) -> Element {
    let no_run = (save.run_id)().is_none();
    let busy = save.action().busy();
    let save_new = save.clone();
    let save_del = save.clone();
    rsx! {
        Commands {
            Button { icon: "plus", onclick: move |_| save_new.new_page(), "New" }
            Button {
                icon: "copy",
                disabled: no_run,
                onclick: move |_| on_duplicate.call(()),
                "Duplicate"
            }
            ConfirmButton {
                label: "Delete".to_string(),
                confirm_label: "Delete page".to_string(),
                prompt: Some("Delete this page?".to_string()),
                danger: true,
                icon: "trash",
                busy,
                on_confirm: move |_| save_del.delete_page(),
            }
        }
    }
}

/// Which view of the results is open.
#[derive(Clone, Copy, PartialEq)]
enum Open {
    /// The sheet's own working results.
    Working,
    OnePage,
    Detailed,
    Audit,
    /// A view an engineer made.
    Made(NodeRef),
}

impl Open {
    /// The slice of a view that ships with SES.
    fn built_in(self) -> Option<Slice> {
        match self {
            // Printing the working results prints the calc package's page.
            Open::Working | Open::OnePage => Some(Slice::one_page()),
            Open::Detailed => Some(Slice::detailed()),
            Open::Audit => Some(Slice::audit()),
            Open::Made(_) => None,
        }
    }
}

/// How a made view loads and saves (rule 1).
fn view_spec(id: NodeRef) -> DocSpec<Slice> {
    fn stored(v: ResultViewDto) -> Stored<Slice> {
        Stored { doc: v.slice, revision: v.version }
    }
    DocSpec::new(
        move |api| async move { api.get::<ResultViewDto>(&client::result_view(id)).await.map(stored) },
        move |api, draft: Slice, version| async move { client::save_result_view(&api, id, version, &draft).await.map(stored) },
    )
}

/// The results page of a sheet: the picker of views, the view that is open,
/// and one Print button that prints what is open.
#[component]
pub fn ResultsPage(
    /// The sheet's result graph; every view is cut from it.
    doc: SheetDoc,
    /// The saved sheet the audit is about: the run, or the project for a
    /// criteria sheet. `None` until it is saved.
    #[props(default)]
    sheet: Option<String>,
    #[props(default)] title: Option<String>,
    #[props(default)] subtitle: Option<String>,
    #[props(default)] center: Option<Element>,
    #[props(default)] status: Option<Element>,
    #[props(default)] commands: Option<Element>,
    #[props(default)] notices: Option<Element>,
    children: Element,
) -> Element {
    let mut open = use_signal(|| Open::Working);
    let api = use_api();
    let me = use_principal();
    let action = use_action();
    let store = use_doc_store();
    let views = {
        let store = store.clone();
        use_get::<Vec<ResultViewDto>>(move || {
            let _ = store.changes();
            client::result_views()
        })
    };
    let made: Vec<(NodeRef, String)> = match &*views.read() {
        Some(Ok(v)) => v.iter().map(|v| (v.id, v.slice.name.clone())).collect(),
        _ => Vec::new(),
    };
    let projects = use_projects();
    let scope = use_project_scope();
    let mut doc = doc;
    if let (Some(id), Some(Ok(list))) = (scope.map(|s| s()), &*projects.read())
        && let Some(p) = list.iter().find(|p| p.id.to_string() == id)
    {
        doc.project = format!("{} {}", p.code, p.name).trim().to_string();
    }
    let mut on_example = use_context_provider(|| OnExample(Signal::new(doc.example))).0;
    if *on_example.peek() != doc.example {
        on_example.set(doc.example);
    }
    let unread = ses_ui::use_unread_above();
    let stop = stopped(unread);

    let slice_now = {
        let store = store.clone();
        move || match open() {
            Open::Made(id) => store.open(&suite_analysis::keys::result_view(id), || view_spec(id)).get(),
            o => o.built_in(),
        }
    };
    let slice = slice_now();
    let print = {
        let (doc, api, slice) = (doc.clone(), api.clone(), slice.clone());
        move |_| {
            let Some(slice) = slice.clone() else { return };
            let (doc, api) = (doc.clone(), api.clone());
            action.run(async move {
                let book = if needs_book(&slice) { fetch_book(&api, &doc.method).await } else { None };
                super::print::print_html(&doc.page(&slice, book.as_ref()));
                Ok(())
            });
        }
    };
    let make = {
        let (api, slice) = (api.clone(), slice.clone());
        move |_| {
            let Some(mut copy) = slice.clone() else { return };
            copy.name = "My view".into();
            let api = api.clone();
            action.run(async move {
                let v = client::create_result_view(&api, &copy).await?;
                reload(views);
                open.set(Open::Made(v.id));
                Ok(())
            });
        }
    };
    let print_label = match (open(), &slice) {
        (Open::Working, _) => "Print one page".to_string(),
        (_, Some(s)) => format!("Print {}", s.name.to_lowercase()),
        _ => "Print".to_string(),
    };
    let can_edit = me.can_run_analysis();
    let tab = move |to: Open, label: String, about: &'static str| {
        rsx! {
            button {
                class: if open() == to { "on" } else { "" },
                title: about,
                onclick: move |_| open.set(to),
                "{label}"
            }
        }
    };

    rsx! {
        ses_ui::Page {
            title: Some(title.unwrap_or_else(|| "Results".to_string())),
            subtitle,
            center,
            status,
            // Nothing to print from a stopped sheet.
            commands: stop.is_none().then(|| rsx! {
                {commands}
                Commands {
                    Button { primary: true, icon: "print", busy: action.busy(), disabled: slice.is_none(), onclick: print, "{print_label}" }
                }
            }),
            notices: rsx! {
                if doc.example {
                    Banner { tone: Tone::Warn, message: format!("{EXAMPLE_NOTE} If they are right for this member, press \"Use these values\" beside its title.") }
                }
                {notices}
                {action.error()}
                if let Some(sheet) = sheet.clone() {
                    super::audit::AuditAsk { key: "{sheet}", method: doc.method.clone(), sheet }
                }
            },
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
            } else {
                div { class: "view-tabs", style: "margin-bottom:12px",
                    {tab(Open::Working, "Results".into(), "The working results, beside the inputs")}
                    {tab(Open::OnePage, "One page".into(), "The page for the calc package")}
                    {tab(Open::Detailed, "Detailed".into(), "All the work, for a reviewer who asks for it")}
                    {tab(Open::Audit, "Audit".into(), "The theory, sources and examples behind this sheet, for two engineers to check")}
                    for (id , name) in made {
                        {tab(Open::Made(id), name, "A view an engineer made, shared with the office")}
                    }
                    if can_edit {
                        button {
                            title: "Start your own view from the one that is open",
                            disabled: action.busy() || slice.is_none(),
                            onclick: make,
                            "+ New view"
                        }
                    }
                }
                if open() == Open::Working {
                    Cited { doc: doc.clone(), sheet: sheet.clone() }
                }
                match open() {
                    Open::Working => children,
                    Open::Audit => rsx! { super::textbook::SheetTextbook { doc: doc.clone() } },
                    Open::Made(id) => rsx! {
                        MadeView { key: "{id}", id, doc: doc.clone(), can_edit, on_gone: move |_| { open.set(Open::OnePage); reload(views); } }
                    },
                    o => rsx! {
                        if let Some(slice) = o.built_in() {
                            SliceView { doc: doc.clone(), slice }
                        }
                    },
                }
            }
        }
    }
}

/// The makers' pages the numbers are from, each a way to that page of the
/// PDF on this project (ADR 0227). Nothing outside a project.
#[component]
fn Cited(doc: SheetDoc, sheet: Option<String>) -> Element {
    let Some(project) = use_project_scope() else { return rsx! {} };
    let mut text = serde_json::to_string(&doc.work).unwrap_or_default().replace("\\n", " ");
    for said in &doc.warnings {
        text.push('\n');
        text.push_str(said);
    }
    let cites = ses_ports::cite::cites(&text);
    if cites.is_empty() {
        return rsx! {};
    }
    let sheet = sheet.unwrap_or_default();
    rsx! {
        p { class: "muted",
            "Numbers from "
            for (n, cite) in cites.iter().enumerate() {
                if n > 0 { ", " }
                Link { to: ses_ui::project_path(&project(), &format!("files/cited?code={}&page={}&sheet={sheet}", cite.code, cite.page)),
                    title: "Open this page of the maker's document",
                    "{cite.label()}"
                }
            }
        }
    }
}

/// Theory and sources come from the method's textbook.
fn needs_book(s: &Slice) -> bool {
    s.shows(Kind::Theory) || s.shows(Kind::Sources)
}

/// The method's book from the graph, with everyone's marks. Offline, the
/// built-in text without marks. `None`: no book.
pub(crate) async fn fetch_book(api: &ApiClient, method: &str) -> Option<BookView> {
    match api.get(&client::book(method)).await {
        Ok(b) => Some(b),
        Err(_) => ses_book::preview(method),
    }
}

/// A slice of the sheet, as it prints.
#[component]
pub(crate) fn SliceView(doc: SheetDoc, slice: Slice) -> Element {
    let api = use_api();
    let method = doc.method.clone();
    let wants = needs_book(&slice);
    let book = use_resource(use_reactive!(|(method, wants)| {
        let api = api.clone();
        async move { if wants { fetch_book(&api, &method).await } else { None } }
    }));
    let html = match &*book.read() {
        None if wants => return rsx! { p { class: "muted", "Loading the sources…" } },
        b => doc.page(&slice, b.as_ref().and_then(|b| b.as_ref())),
    };
    rsx! { SliceFrame { html, title: slice.name.clone() } }
}

/// A view an engineer made: what it shows, and the page.
#[component]
fn MadeView(id: NodeRef, doc: SheetDoc, can_edit: bool, on_gone: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let Some(view) = use_doc(Some(suite_analysis::keys::result_view(id)), || view_spec(id)) else {
        return rsx! {};
    };
    let Some(slice) = view.get() else {
        return rsx! { p { class: "muted", "Loading the view…" } };
    };
    let remove = move |_| {
        let api = api.clone();
        action.run(async move {
            api.delete(&client::result_view(id)).await?;
            on_gone.call(());
            Ok(())
        });
    };
    rsx! {
        if can_edit {
            Pod { collapsible: true, stack: true, title: "What this view shows",
                note: "The office shares this view, and it works on every sheet. Changes save on their own.".to_string(),
                commands: rsx! {
                    ConfirmButton {
                        label: "Delete view".to_string(),
                        confirm_label: "Delete view".to_string(),
                        prompt: Some("Delete this view for everyone?".to_string()),
                        danger: true,
                        small: true,
                        busy: action.busy(),
                        on_confirm: remove,
                    }
                    {view.status_bar()}
                },
                {action.error()}
                SliceEditor {
                    slice: slice.clone(),
                    parts: doc.parts(),
                    on_change: move |next: Slice| view.edit(|s| *s = next),
                }
            }
        }
        SliceView { doc, slice }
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

/// Set by the results page while its sheet holds the example values.
#[derive(Clone, Copy)]
struct OnExample(Signal<bool>);

/// PASSES / FAILS and what it is about, or the value it waits for; neither
/// on example values.
#[component]
pub fn Verdict(passes: Option<bool>, #[props(default)] subject: String, #[props(default)] missing: Option<String>) -> Element {
    let example = try_use_context::<OnExample>().is_some_and(|e| (e.0)());
    // A missing site value comes before any ratio: they were worked without it.
    if let Some(why) = missing.filter(|_| !example) {
        return rsx! {
            div { class: "verdict", span { class: "result-fail", "NO PASS" } span { " {why}" } }
        };
    }
    let (cls, word) = match passes {
        _ if example => ("muted", "EXAMPLE"),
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
    // Words wrap; numbers stay on one line.
    let class = |c: &str| if c.chars().count() > 28 { "words" } else { over(c) };
    rsx! {
        table { class: "rs-table",
            thead { tr { for h in head.iter() { th { "{h}" } } } }
            tbody {
                for (k , r) in rows.iter().enumerate() {
                    tr { key: "{k}", class: if Some(k) == strong { "gov" } else { "" },
                        for (j , c) in r.iter().enumerate() {
                            td { key: "{j}", class: class(c), "{c}" }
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
