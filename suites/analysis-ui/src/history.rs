//! Save-history tree shown beside the project tree.

use dioxus::prelude::*;
use ses_ui::{Icon, TreeEmpty, TreeGroup, use_get_when, use_route_path};
use suite_analysis::client;
use suite_analysis::dto::HistoryEntryDto;

/// Pending restore into the open sheet (does not write until the next edit).
#[derive(Clone, Copy)]
pub struct HistoryRestore(pub Signal<Option<HistoryEntryDto>>);

///
/// The signal is owned by the app root, not by the project layout that
/// provides it: a link or upgrade command (`calc_status`) writes it from the
/// document store's task, which lives above the project layout and can finish
/// after the layout is gone. A layout-owned signal would be dropped while
/// still in use (Dioxus warns "A Copy Value created in ProjectLayout ... used
/// in SignedIn"), and the write would be lost.
pub fn provide_history_restore() -> HistoryRestore {
    let signal = use_hook(|| Signal::new_in_scope(None::<HistoryEntryDto>, ScopeId::ROOT));
    use_context_provider(|| HistoryRestore(signal));
    HistoryRestore(signal)
}

/// Open / closed state for the history sidebar.
#[derive(Clone, Copy)]
pub struct HistoryOpen(pub Signal<bool>);

pub fn provide_history_open() -> HistoryOpen {
    let signal = use_signal(|| false);
    use_context_provider(|| HistoryOpen(signal));
    HistoryOpen(signal)
}

/// Low-opacity control on the right edge of the project sidebar.
#[component]
pub fn HistoryToggle() -> Element {
    let open = try_use_context::<HistoryOpen>();
    let Some(HistoryOpen(mut open)) = open else {
        return rsx! {};
    };
    let on = open();
    rsx! {
        button {
            r#type: "button",
            class: if on { "history-toggle on" } else { "history-toggle" },
            title: "Save history",
            onclick: move |_| {
                let next = !open();
                open.set(next);
            },
            Icon { name: "history", size: 16 }
        }
    }
}

/// Second tree listing prior saves of the open sheet.
#[component]
pub fn HistoryTree() -> Element {
    let open = try_use_context::<HistoryOpen>();
    let restore = try_use_context::<HistoryRestore>();
    let path = use_route_path();
    let Some(HistoryOpen(mut open)) = open else {
        return rsx! {};
    };
    if !open() {
        return rsx! {};
    }
    let Some(HistoryRestore(mut restore)) = restore else {
        return rsx! {};
    };

    let run_id = run_id_from_path(&path);
    let is_criteria = ses_criteria::CRITERIA_SHEET_IDS.iter().any(|id| {
        path.contains(&format!("/engineering/{id}")) || path.ends_with(&format!("/analysis/{id}"))
    }) || path.contains("/engineering/design_criteria")
        || path.ends_with("/analysis/design_criteria");
    let project_for_criteria = project_id_from_path(&path);
    let has_sheet = run_id.is_some() || is_criteria;

    // What the fetches below read, as signals: their closures are made once,
    // so values captured from the first render would keep listing the first
    // sheet's history after the route moves to another sheet.
    let mut fetch_for = use_signal(|| (run_id.clone(), is_criteria, project_for_criteria.clone()));
    let now = (run_id.clone(), is_criteria, project_for_criteria.clone());
    if *fetch_for.peek() != now {
        fetch_for.set(now);
    }
    let history = use_get_when::<Vec<HistoryEntryDto>>(move || {
        fetch_for.read().0.clone().map(client::run_history)
    });

    // Refetch the list whenever the shared criteria document saves a new revision.
    let criteria_doc = crate::criteria_save::use_criteria_doc(
        project_for_criteria.clone().filter(|_| is_criteria),
    );
    let mut criteria_rev = use_signal(|| 0u64);
    // `use_reactive` re-runs this when the open document changes (another
    // project); reading `revision()` re-runs it on every save.
    use_effect(use_reactive!(|criteria_doc| {
        let rev = criteria_doc.map(|d| d.revision()).unwrap_or(0);
        if *criteria_rev.peek() != rev {
            criteria_rev.set(rev);
        }
    }));
    let criteria = use_get_when::<suite_analysis::dto::CriteriaDto>(move || {
        let _ = criteria_rev();
        let (_, is_criteria, project) = fetch_for.read().clone();
        if !is_criteria {
            return None;
        }
        project.map(client::project_criteria)
    });

    let entries: Vec<HistoryEntryDto> = if is_criteria {
        match &*criteria.read() {
            Some(Ok(Some(dto))) => dto.history.clone(),
            _ => Vec::new(),
        }
    } else {
        match &*history.read() {
            Some(Ok(Some(list))) => list.clone(),
            _ => Vec::new(),
        }
    };

    rsx! {
        div { class: "history-tree",
            div { class: "history-tree-head",
                "History"
                // The narrow layout lays this over the page (ADR 0219).
                button { class: "history-close", r#type: "button", "aria-label": "Close history", onclick: move |_| open.set(false), "×" }
            }
            TreeGroup { label: "Saves".to_string() }
            if !has_sheet {
                TreeEmpty { message: "Open a sheet to see its saves" }
            } else if entries.is_empty() {
                match (&*history.read(), &*criteria.read()) {
                    (None, _) | (_, None) if has_sheet => {
                        rsx! { TreeEmpty { message: "Loading…" } }
                    }
                    (Some(Err(_)), _) | (_, Some(Err(_))) => {
                        rsx! { TreeEmpty { message: "Could not load history" } }
                    }
                    _ => rsx! { TreeEmpty { message: "No prior saves" } },
                }
            } else {
                for entry in entries.iter() {
                    {
                        let entry = entry.clone();
                        let label = format_entry(&entry);
                        rsx! {
                            button {
                                key: "{entry.id}-{entry.saved_at}",
                                r#type: "button",
                                class: "tree-row d1 history-row",
                                title: "{label}",
                                onclick: move |_| {
                                    restore.set(Some(entry.clone()));
                                },
                                "{label}"
                            }
                        }
                    }
                }
            }
        }
    }
}

fn run_id_from_path(path: &str) -> Option<String> {
    // /projects/:id/engineering/runs/:run or /analysis/runs/:id
    let markers = ["/engineering/runs/", "/analysis/runs/"];
    for marker in markers {
        if let Some(rest) = path.split(marker).nth(1) {
            let id = rest.split('/').next().unwrap_or("");
            if !id.is_empty() {
                return Some(id.to_string());
            }
        }
    }
    None
}

fn project_id_from_path(path: &str) -> Option<String> {
    let mut parts = path.trim_start_matches('/').split('/');
    if parts.next() == Some("projects") {
        parts.next().map(|s| s.to_string())
    } else {
        None
    }
}

fn format_entry(entry: &HistoryEntryDto) -> String {
    let when = format_time(entry.saved_at);
    if entry.title.is_empty() {
        when
    } else {
        format!("{when} · {}", entry.title)
    }
}

fn format_time(ms: i64) -> String {
    // Display as local-ish wall clock without pulling a chrono dep: HH:MM on epoch day.
    if ms <= 0 {
        return "—".into();
    }
    let secs = ms / 1000;
    let mins = (secs / 60) % 60;
    let hours = (secs / 3600) % 24;
    format!("{hours:02}:{mins:02}")
}
