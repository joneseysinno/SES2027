//! A card's time log: every entry on the card, with the ones you logged
//! open to correction by hand, and time typed in without a timer.
//!
//! The project suite owns time entries (invoices bill them). This screen
//! goes through the planning suite's `/api/plan/time` routes, which go
//! through the project suite's rules: you change only your own time, and
//! only while it is a draft or was sent back. A correction keeps the same
//! entry node, so the graph's history of that node is the entry's history;
//! "History" reads it back.

use dioxus::prelude::*;
use ses_ports::fmt::local_date;
use ses_ports::{
    CorrectTime, LogTime, NodeRef, TaskTime, TimeRevision, TimeSource, WorkTag, now_ms,
};
use ses_ui::{
    Action, Button, Commands, ConfirmButton, EngineerInput, hours_minutes, parse_duration,
    person_name, use_api, use_directory, use_principal,
};
use suite_plan::client;
use suite_plan::dto::{PlanDto, PlanTaskDto};

use crate::timer::local_offset_minutes;
use crate::widgets::short_date;

const BAD_TIME: &str = "Enter a time like 1:30, 1.5h or 90m (1 minute to 24 hours).";

/// The step tag for `key` on `task` (empty key = the card as a whole).
fn tag_for(task: &PlanTaskDto, key: &str) -> WorkTag {
    let step = task.checklist.iter().find(|s| s.key == key);
    WorkTag {
        item: key.to_string(),
        item_label: step.map(|s| s.text.clone()).unwrap_or_default(),
        rate_class: step
            .filter(|s| !s.rate_class.is_empty())
            .map(|s| s.rate_class.clone())
            .unwrap_or_else(|| task.rate_class.clone()),
    }
}

/// What a step key reads as on this card now.
fn step_name(task: &PlanTaskDto, e: &TaskTime) -> String {
    if e.tag.item.is_empty() {
        return "Whole card".into();
    }
    task.checklist
        .iter()
        .find(|s| s.key == e.tag.item)
        .map(|s| s.text.clone())
        .unwrap_or_else(|| e.tag.item_label.clone())
}

fn how(e: &TaskTime) -> String {
    match (e.source, e.changes) {
        (TimeSource::Corrected, n) if n > 1 => format!("corrected ×{n}"),
        (s, _) => s.label().to_string(),
    }
}

#[component]
pub(crate) fn TimeLog(
    plan: PlanDto,
    task: PlanTaskDto,
    action: Action,
    on_plan: EventHandler<PlanDto>,
) -> Element {
    let api = use_api();
    let me = use_principal();
    let directory = use_directory();
    let can_work = plan.access.work;
    let id = task.id;

    // Which entry is open for a correction, and the history being shown.
    let mut editing = use_signal(|| None::<NodeRef>);
    let mut history = use_signal(|| None::<(NodeRef, Vec<TimeRevision>)>);
    let mut adding = use_signal(|| false);
    let mut note = use_signal(|| None::<String>);
    // The form's boxes (one form open at a time).
    let mut dur = use_signal(String::new);
    let mut day = use_signal(String::new);
    let mut step = use_signal(String::new);
    let mut why = use_signal(String::new);

    let today = local_date(now_ms(), local_offset_minutes());
    let log = task.time.log.clone();
    let steps = task.checklist.clone();

    let open_add = {
        let today = today.clone();
        move |_| {
            dur.set(String::new());
            day.set(today.clone());
            step.set(String::new());
            note.set(None);
            editing.set(None);
            adding.set(true);
        }
    };
    let save_add = {
        let api = api.clone();
        let task = task.clone();
        move |_| {
            let Some(minutes) = parse_duration(&dur()).filter(|m| (1..=24 * 60).contains(m)) else {
                note.set(Some(BAD_TIME.into()));
                return;
            };
            let body = LogTime {
                date: day(),
                minutes,
                billable: task.billable,
                note: String::new(),
                tag: tag_for(&task, &step()),
            };
            let api = api.clone();
            action.run(async move {
                let p = client::log_time(&api, id, &body).await?;
                adding.set(false);
                note.set(None);
                on_plan.call(p);
                Ok(())
            });
        }
    };

    rsx! {
        div { class: "time-log",
            div { class: "time-log-head",
                span { class: "small-label muted", "Time log" }
                if can_work && !adding() {
                    button { class: "tbtn", title: "Record time you worked without the timer", onclick: open_add, "+ Add time by hand" }
                }
            }
            if adding() {
                div { class: "time-log-form",
                    EngineerInput { compact: true, placeholder: "1:30 or 1.5h", text: dur(), autofocus: true,
                        on_text: move |t: String| dur.set(t), style: "width:110px" }
                    EngineerInput { compact: true, kind: "date", text: day(), on_text: move |t: String| day.set(t) }
                    select { class: "rate-pick small", title: "Which step this time is for",
                        onchange: move |e: FormEvent| step.set(e.value()),
                        option { value: "", selected: step().is_empty(), "Whole card" }
                        for s in steps.iter() {
                            option { key: "{s.key}", value: "{s.key}", selected: s.key == step(), "{s.text}" }
                        }
                    }
                    Commands {
                        Button { small: true, primary: true, busy: action.busy(), onclick: save_add, "Save" }
                        Button { small: true, onclick: move |_| { adding.set(false); note.set(None); }, "Cancel" }
                    }
                }
            }
            if let Some(n) = note() {
                div { class: "late-text small", "{n}" }
            }
            if log.is_empty() {
                if !adding() {
                    div { class: "muted small", "No time on this card yet." }
                }
            } else {
                table { class: "compact time-log-table",
                    thead { tr {
                        th { "Day" } th { "Who" } th { "Step" } th { class: "num", "Time" } th { "How" } th {}
                    } }
                    tbody {
                        for e in log.iter() {
                            {
                                let e = e.clone();
                                let entry = e.entry;
                                let mine = e.person == me.person;
                                let can_fix = can_work && mine && e.open;
                                let open_here = editing() == Some(entry);
                                let showing = history().filter(|(h, _)| *h == entry).map(|(_, r)| r);
                                let start_edit = {
                                    let e = e.clone();
                                    move |_| {
                                        dur.set(hours_minutes(e.minutes));
                                        day.set(e.date.clone());
                                        step.set(e.tag.item.clone());
                                        why.set(String::new());
                                        note.set(None);
                                        adding.set(false);
                                        editing.set(Some(entry));
                                    }
                                };
                                let toggle_history = {
                                    let api = api.clone();
                                    move |_| {
                                        if history().is_some_and(|(h, _)| h == entry) {
                                            history.set(None);
                                            return;
                                        }
                                        let api = api.clone();
                                        action.run(async move {
                                            let list: Vec<TimeRevision> = api.get(&client::time_history(entry)).await?;
                                            history.set(Some((entry, list)));
                                            Ok(())
                                        });
                                    }
                                };
                                let save_fix = {
                                    let api = api.clone();
                                    let task = task.clone();
                                    let e = e.clone();
                                    move |_| {
                                        let Some(minutes) = parse_duration(&dur()).filter(|m| (1..=24 * 60).contains(m)) else {
                                            note.set(Some(BAD_TIME.into()));
                                            return;
                                        };
                                        let body = CorrectTime {
                                            minutes: (minutes != e.minutes).then_some(minutes),
                                            date: (day() != e.date).then(|| day()),
                                            tag: (step() != e.tag.item).then(|| tag_for(&task, &step())),
                                            why: why(),
                                        };
                                        let api = api.clone();
                                        action.run(async move {
                                            let p = client::correct_time(&api, entry, &body).await?;
                                            editing.set(None);
                                            note.set(None);
                                            // A shown history is now one figure short.
                                            if history.peek().as_ref().is_some_and(|(h, _)| *h == entry) {
                                                history.set(None);
                                            }
                                            on_plan.call(p);
                                            Ok(())
                                        });
                                    }
                                };
                                let remove = {
                                    let api = api.clone();
                                    move |_| {
                                        let api = api.clone();
                                        action.run(async move {
                                            let p = client::remove_time(&api, entry).await?;
                                            editing.set(None);
                                            on_plan.call(p);
                                            Ok(())
                                        });
                                    }
                                };
                                let steps = steps.clone();
                                rsx! {
                                    tr { key: "{entry}", class: if open_here { "editing" } else { "" },
                                        td { "{short_date(&e.date)}" }
                                        td { "{person_name(&directory, &e.person)}" }
                                        td { class: if e.tag.item.is_empty() { "muted" } else { "" }, "{step_name(&task, &e)}" }
                                        td { class: "num", b { "{hours_minutes(e.minutes)}" }
                                            if !e.billable { span { class: "muted", title: "Not billable", " NB" } } }
                                        td {
                                            if e.changes > 0 {
                                                button { class: "link-btn", title: "Every figure this entry has had", onclick: toggle_history,
                                                    "{how(&e)}" }
                                            } else {
                                                span { class: "muted", "{how(&e)}" }
                                            }
                                        }
                                        td { class: "num",
                                            if can_fix && !open_here {
                                                button { class: "tbtn", title: "Correct this time", onclick: start_edit, "✎ Edit" }
                                            } else if mine && !e.open {
                                                span { class: "muted", title: "Submitted, approved or billed time is locked. Ask for it to be sent back to change it.", "🔒" }
                                            }
                                        }
                                    }
                                    if open_here {
                                        tr { key: "{entry}-edit", class: "editing",
                                            td { colspan: "6",
                                                div { class: "time-log-form",
                                                    EngineerInput { compact: true, placeholder: "1:30 or 1.5h", text: dur(), autofocus: true,
                                                        on_text: move |t: String| dur.set(t), style: "width:110px" }
                                                    EngineerInput { compact: true, kind: "date", text: day(), on_text: move |t: String| day.set(t) }
                                                    select { class: "rate-pick small", title: "Which step this time is for",
                                                        onchange: move |ev: FormEvent| step.set(ev.value()),
                                                        option { value: "", selected: step().is_empty(), "Whole card" }
                                                        for s in steps.iter() {
                                                            option { key: "{s.key}", value: "{s.key}", selected: s.key == step(), "{s.text}" }
                                                        }
                                                    }
                                                    EngineerInput { compact: true, placeholder: "Why (kept in the history)", text: why(),
                                                        on_text: move |t: String| why.set(t), style: "flex:1;min-width:160px" }
                                                    Commands {
                                                        Button { small: true, primary: true, busy: action.busy(), onclick: save_fix, "Save" }
                                                        Button { small: true, onclick: move |_| { editing.set(None); note.set(None); }, "Cancel" }
                                                        ConfirmButton { label: "Remove", confirm_label: "Remove", danger: true, small: true,
                                                            prompt: "Remove this time entry?".to_string(), busy: action.busy(), on_confirm: remove }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if let Some(revs) = showing {
                                        tr { key: "{entry}-history", class: "history",
                                            td { colspan: "6",
                                                ol { class: "time-history",
                                                    for (i, r) in revs.iter().enumerate() {
                                                        li { key: "{i}",
                                                            b { "{hours_minutes(r.minutes)}" }
                                                            " on {short_date(&r.date)}"
                                                            if !r.item_label.is_empty() { " · {r.item_label}" }
                                                            span { class: "muted", " · {r.source.label()}, saved {local_date(r.at, local_offset_minutes())}" }
                                                            if !r.why.is_empty() { span { " · “{r.why}”" } }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
