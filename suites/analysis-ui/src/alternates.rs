//! Alternates (ADR 0079): other choices a sheet offers beside its own, for
//! the contractor, and the project schedule that lists them by mark.
//!
//! The offer is a document of its own (`calc/alternates/{run}`), saved
//! through `ses_ui::Doc` like every other edit. The server keeps it as
//! graph edges to shared option nodes and checks each option again with
//! the sheet's inputs whenever it is read.

use dioxus::prelude::*;
use serde_json::Value;
use ses_calc_store::client as calc;
use ses_calc_store::dto::*;
use ses_ui::{
    Badge, Banner, Button, Doc, DocSpec, EmptyState, Page, Pod, Stored, Tone, Wide, show, use_doc,
    use_get, use_project_scope,
};

use crate::run_path;

/// The page id under Engineering (`/projects/:id/engineering/schedule`).
pub const ID: &str = "schedule";

fn spec(run: String) -> DocSpec<AlternatesState> {
    let r2 = run.clone();
    DocSpec::new(
        move |api| {
            let run = run.clone();
            async move {
                let s: AlternatesState = api.get(&calc::alternates(&run)).await?;
                let revision = s.revision;
                Ok(Stored { doc: s, revision })
            }
        },
        move |api, draft: AlternatesState, revision| {
            let run = r2.clone();
            async move {
                let body = SetAlternates { alternates: draft.alternates.iter().map(|a| a.choice.clone()).collect() };
                let s = calc::set_alternates(&api, &run, revision, &body).await?;
                let revision = s.revision;
                Ok(Stored { doc: s, revision })
            }
        },
    )
}

/// The offer of the saved run `run` (None until the sheet is saved).
pub fn use_alternates(run: Option<String>) -> Option<Doc<AlternatesState>> {
    let key = run.as_ref().map(ses_calc_store::keys::alternates);
    use_doc(key, move || spec(run.unwrap_or_default()))
}

/// Add `choice` to the offer (labelled `label` until the server answers),
/// or take it off.
pub fn toggle(doc: &Doc<AlternatesState>, choice: Value, label: String, on: bool) {
    doc.edit(|s| {
        s.alternates.retain(|a| a.choice != choice);
        if on {
            s.alternates.push(AlternateDto {
                option: None,
                choice,
                label,
                ratio: f64::NAN,
                passes: true,
                governing: Vec::new(),
                error: None,
            });
        }
    });
}

/// Is `choice` offered?
pub fn offered(doc: Option<&Doc<AlternatesState>>, choice: &Value) -> bool {
    doc.and_then(|d| d.get()).is_some_and(|s| s.alternates.iter().any(|a| &a.choice == choice))
}

fn pct(r: f64) -> String {
    if r.is_finite() { format!("{:.0}%", r * 100.0) } else { "—".into() }
}

/// What the sheet offers, each checked now, with a button to take it off.
#[component]
pub fn AlternatesList(doc: Doc<AlternatesState>, own: Value) -> Element {
    let Some(state) = doc.get() else {
        return rsx! { EmptyState { message: "Loading the options…" } };
    };
    let shown: Vec<AlternateDto> = state.alternates.iter().filter(|a| a.choice != own).cloned().collect();
    rsx! {
        {doc.status_bar()}
        if shown.is_empty() {
            p { class: "muted", "No alternates yet. Tick Offer on any passing row of the sizing table to give the contractor that section too." }
        } else {
            table { class: "rs-table",
                thead { tr { th { "" } th { class: "l", "Alternate" } th { "Ratio" } th { "" } th { "" } } }
                tbody {
                    for (k, a) in shown.iter().enumerate() {
                        tr { key: "{k}",
                            td { "or" }
                            td { class: "l", "{a.label}" }
                            td { class: if a.passes { "ok" } else { "bad" }, {pct(a.ratio)} }
                            td {
                                if let Some(e) = &a.error {
                                    Badge { tone: Tone::Bad, text: e.clone() }
                                } else if !a.passes {
                                    Badge { tone: Tone::Bad, text: "no longer works".to_string() }
                                }
                            }
                            td {
                                Button {
                                    small: true,
                                    onclick: {
                                        let doc = doc.clone();
                                        let choice = a.choice.clone();
                                        move |_| toggle(&doc, choice.clone(), String::new(), false)
                                    },
                                    "Remove"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The project's schedules: every sheet that names a member choice, by
/// mark, with what it offers the contractor.
#[component]
pub fn ScheduleWorkbench() -> Element {
    let Some(scope) = use_project_scope() else {
        return rsx! {
            Page { title: "Schedules",
                EmptyState { message: "Open a project to see its member schedules." }
            }
        };
    };
    let project = scope();
    rsx! { Schedules { key: "{project}", project } }
}

#[component]
fn Schedules(project: String) -> Element {
    let scope = use_project_scope();
    let store = try_use_context::<ses_ui::DocStore>();
    let p = project.clone();
    // Any save (a sheet, an offer) re-reads the schedule.
    let sched = use_get::<ScheduleDto>(move || {
        if let Some(s) = &store {
            let _ = s.changes();
        }
        calc::schedule(&p)
    });
    rsx! {
        Page {
            title: "Schedules",
            subtitle: "Each sheet's member by mark, with the alternates offered to the contractor. Alternates are checked again with the sheet's current loads every time this page is read.".to_string(),
            {show(sched, move |s: &ScheduleDto| rsx! {
                if s.groups.is_empty() {
                    EmptyState { message: "No sheet in this project names a member yet (a wood beam / header sheet does)." }
                }
                for g in s.groups.iter() {
                    Pod { key: "{g.method}", title: format!("{} schedule", g.name), collapsible: true, stack: true,
                        Wide { ScheduleTable { group: g.clone(), scope } }
                    }
                }
            })}
        }
    }
}

#[component]
fn ScheduleTable(group: ScheduleGroupDto, scope: Option<ReadSignal<String>>) -> Element {
    let failing = group.rows.iter().flat_map(|r| r.alternates.iter()).filter(|a| !a.passes).count();
    rsx! {
        if failing > 0 {
            Banner { tone: Tone::Warn, message: format!("{failing} alternate(s) no longer work with their sheet's current loads.") }
        }
        table { class: "rs-table",
            thead { tr { th { class: "l", "Mark" } th { class: "l", "Member" } th { class: "l", "Alternates (contractor options)" } th { "Ratio" } th { "" } } }
            tbody {
                for r in group.rows.iter() {
                    tr { key: "{r.calc}",
                        td { class: "l", if r.marks.is_empty() { "{r.title}" } else { "{r.marks.join(\", \")}" } }
                        td { class: "l", "{r.chosen}" }
                        td { class: "l",
                            if r.alternates.is_empty() {
                                span { class: "muted", "—" }
                            }
                            for (k, a) in r.alternates.iter().enumerate() {
                                div { key: "{k}", class: if a.passes { "" } else { "bad" },
                                    "or {a.label} ({pct(a.ratio)})"
                                }
                            }
                        }
                        td { class: if r.passes == Some(false) { "bad" } else { "ok" }, {pct(r.ratio)}
                            if r.stale { " (stale)" }
                        }
                        td { Link { to: run_path(scope, &r.calc.to_string()), "Open sheet" } }
                    }
                }
            }
        }
    }
}
