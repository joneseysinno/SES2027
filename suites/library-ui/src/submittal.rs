//! The submittal of a project: choose the products, and get one PDF of their
//! makers' pages (ADR 0228).

use std::collections::BTreeSet;

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ports::client::ApiError;
use ses_ui::{Badge, Banner, Button, Commands, EmptyState, Page, Table, Tone, project_path, show, use_action, use_api, use_get};
use suite_library::client;
use suite_library::dto::*;

/// The day it is here, as `2026-12-26`.
fn today() -> String {
    let offset = time::UtcOffset::current_local_offset().map_or(0, |o| i32::from(o.whole_minutes()));
    ses_ports::fmt::local_date(ses_ports::now_ms(), offset)
}

/// `7`, `7-9` or `3, 7-9`.
fn page_list(pages: &[u32]) -> String {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for n in pages {
        match runs.last_mut() {
            Some((_, to)) if *to + 1 == *n => *to = *n,
            _ => runs.push((*n, *n)),
        }
    }
    runs.iter().map(|(from, to)| if from == to { from.to_string() } else { format!("{from}-{to}") }).collect::<Vec<_>>().join(", ")
}

#[component]
pub fn SubmittalPage(id: ReadSignal<String>) -> Element {
    let api = use_api();
    let action = use_action();
    let mut all = use_signal(|| false);
    let mut left_out = use_signal(BTreeSet::<String>::new);
    let mut kept = use_signal(|| false);
    let list = use_get::<SubmittalDto>(move || client::submittal(id(), all()));
    let ask = move || SubmittalAsk {
        leave: left_out.peek().iter().cloned().collect::<Vec<_>>().join("\n"),
        all: *all.peek(),
        date: today(),
    };
    let open = use_callback({
        let api = api.clone();
        move |()| {
            let api = api.clone();
            action.run(async move {
                let ask = ask();
                let pdf = api.get_bytes(&client::submittal_pdf(id.peek(), &ask)).await?;
                let name = format!("Product submittal {}.pdf", ask.date);
                ses_ui::files::save_and_open("SES Files", &name, &pdf).map_err(|message| ApiError { status: 0, message })?;
                Ok(())
            });
        }
    });
    let keep = use_callback(move |()| {
        let api = api.clone();
        action.run(async move {
            let Ok(project) = id.peek().parse::<NodeRef>() else { return Ok(()) };
            client::keep_submittal(&api, project, &ask()).await?;
            kept.set(true);
            Ok(())
        });
    });
    let files = project_path(&id(), "files");
    rsx! {
        Page { title: "Submittal",
            subtitle: "One PDF of the makers' pages this project's calculations use, with a list in front.".to_string(),
            {action.error()}
            if kept() {
                Banner { tone: Tone::Info, message: "It is in this project's files, in the folder Submittals.".to_string() }
            }
            {show(list, move |found| {
                let (fine, missing): (Vec<SubmittalRow>, Vec<SubmittalRow>) = found.rows.iter().cloned().partition(|r| r.filing.is_some());
                let chosen = fine.iter().filter(|r| !left_out().contains(&r.key)).count();
                rsx! {
                    if fine.is_empty() && missing.is_empty() {
                        EmptyState { message: "No calculation on this project names a maker's document yet.".to_string() }
                    }
                    if !fine.is_empty() {
                        label { class: "field",
                            input { r#type: "checkbox", checked: all(), onchange: move |e| { all.set(e.checked()); kept.set(false); } }
                            " Every page a calculation names, not only the one with the product"
                        }
                        Table {
                            head: rsx! { tr { th {} th { "Product" } th { "Used in" } th { "Source" } th { "PDF pages" } } },
                            body: rsx! {
                                for row in fine {
                                    Row { key: "{row.key}", project: id(), checked: !left_out().contains(&row.key), row,
                                        on_check: move |(key, on): (String, bool)| {
                                            if on { left_out.write().remove(&key); } else { left_out.write().insert(key); }
                                            kept.set(false);
                                        } }
                                }
                            }
                        }
                        div { class: "page-dock",
                            Commands {
                                Button { icon: "print", primary: true, busy: action.busy(), disabled: chosen == 0, onclick: move |_| open.call(()), "Save and open the PDF" }
                                if found.can_work {
                                    Button { icon: "folder", disabled: chosen == 0 || action.busy(), onclick: move |_| keep.call(()), "Add it to this project's files" }
                                }
                            }
                        }
                    }
                    if !missing.is_empty() {
                        h3 { "Not in the submittal" }
                        Table {
                            head: rsx! { tr { th { "Product" } th { "Used in" } th { "Source" } th { "Why" } } },
                            body: rsx! {
                                for row in missing {
                                    tr { key: "{row.key}",
                                        td { "{row.product}" }
                                        td { "{row.used.join(\", \")}" }
                                        td { Link { to: cited(&id(), &row), "{row.cite.label()}" } }
                                        td { "{row.note}" }
                                    }
                                }
                            }
                        }
                    }
                }
            })}
            p { Link { to: files.clone(), "This project's files" } }
        }
    }
}

/// The page that opens a source, or says how to get it.
fn cited(project: &str, row: &SubmittalRow) -> String {
    project_path(project, &format!("files/cited?code={}&page={}&sheet={}", row.cite.code, row.cite.page, row.sheet))
}

#[component]
fn Row(project: String, row: SubmittalRow, checked: bool, on_check: EventHandler<(String, bool)>) -> Element {
    let key = row.key.clone();
    let first = row.pages.first().copied().unwrap_or(1);
    let open = row.filing.map(|f| crate::sheet::path(&project, f, first)).unwrap_or_default();
    rsx! {
        tr {
            td { input { r#type: "checkbox", checked, onchange: move |e| on_check.call((key.clone(), e.checked())) } }
            td { if row.product.is_empty() { span { class: "muted", "Not named" } } else { "{row.product}" } }
            td { "{row.used.join(\", \")}" }
            td { "{row.source}" if !row.cite.page.is_empty() { ", p. {row.cite.page}" } }
            td {
                Link { to: open, "{page_list(&row.pages)}" }
                if !row.note.is_empty() {
                    " "
                    Badge { text: "Check".to_string(), tone: Tone::Warn }
                    div { class: "muted", "{row.note}" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pages_that_follow_are_one_run() {
        assert_eq!(super::page_list(&[3, 7, 8, 9]), "3, 7-9");
        assert_eq!(super::page_list(&[]), "");
    }
}
