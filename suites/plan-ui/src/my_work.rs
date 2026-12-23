//! Everything assigned to me, on every project, soonest due first.

use dioxus::prelude::*;
use ses_ui::{
    Button, EmptyState, Page, Pod, Stat, Stats, project_path, reload, show, today, use_action,
    use_api, use_get,
};
use suite_plan::client;
use suite_plan::dto::{EditPlanTask, MyWorkItem, Stage};
use suite_plan::schedule::{add_workdays, fmt_date, parse_date};

use crate::timer::{TimerButtons, use_timer_version};
use crate::widgets::{DeptPill, short_date};

#[component]
pub fn MyWorkPage() -> Element {
    // Read again when a timer saves time or a note.
    let version = use_timer_version();
    let items = use_get::<Vec<MyWorkItem>>(move || {
        let _ = version();
        client::my_work()
    });
    rsx! {
        {show(items, |list| rsx! { MyWork { items: list.clone(), on_change: move |_| reload(items) } })}
    }
}

#[component]
fn MyWork(items: Vec<MyWorkItem>, on_change: EventHandler<()>) -> Element {
    let today = today();
    // "This week" is the next five working days.
    let week_end = parse_date(&today).map(|d| fmt_date(add_workdays(d, 4))).unwrap_or_default();
    let late: Vec<&MyWorkItem> = items.iter().filter(|m| m.task.late).collect();
    let soon: Vec<&MyWorkItem> = items
        .iter()
        .filter(|m| !m.task.late && !m.task.done() && m.task.due.as_deref().is_some_and(|d| d <= week_end.as_str()))
        .collect();
    let later: Vec<&MyWorkItem> = items
        .iter()
        .filter(|m| !m.task.late && !m.task.done() && m.task.due.as_deref().is_some_and(|d| d > week_end.as_str()))
        .collect();
    let undated: Vec<&MyWorkItem> = items.iter().filter(|m| m.task.due.is_none() && !m.task.done()).collect();
    let hours: u32 = items.iter().filter(|m| !m.task.done()).map(|m| m.task.hours).sum();
    // Finished, and what it rested on is not as it was.
    let changed: Vec<&MyWorkItem> = items.iter().filter(|m| m.task.done()).collect();
    let groups = [
        ("Changed since it was finished", changed),
        ("Past due", late),
        ("Due in the next five working days", soon),
        ("Later", later),
        ("No due date", undated),
    ];
    rsx! {
        Page { title: "My work", subtitle: "Open tasks assigned to you on every active project".to_string(),
            Stats {
                Stat { label: "Open tasks", value: items.iter().filter(|m| !m.task.done()).count().to_string() }
                Stat { label: "Past due", value: groups[1].1.len().to_string() }
                Stat { label: "Estimated hours", value: format!("{hours} h") }
            }
            if items.is_empty() {
                Pod { EmptyState { message: "Nothing assigned to you. Enjoy it." } }
            }
            for (label, list) in groups.iter() {
                if !list.is_empty() {
                    Pod { key: "{label}", title: label.to_string(),
                        table { class: "work-table",
                            colgroup { col { style: "width: 90px" } col {} col { style: "width: 190px" } col { style: "width: 110px" } col { style: "width: 100px" } col { style: "width: 250px" } }
                            tbody {
                            for m in list.iter() {
                                WorkRow { key: "{m.task.id}", item: (*m).clone(), on_change }
                            }
                        } }
                    }
                }
            }
        }
    }
}

#[component]
fn WorkRow(item: MyWorkItem, on_change: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let nav = navigator();
    let id = item.task.id;
    let gate = item.task.flow.rule.gate.is_some();
    let open = if gate { crate::review::review_path(id) } else { project_path(&item.project.id.to_string(), "plan") };
    let to = project_path(&item.project.id.to_string(), "plan");
    // An approval, and work that waits for one, are handled on the plan.
    let held = !item.task.flow.held_by.is_empty() || gate;
    let next = match item.task.stage {
        _ if held => None,
        Stage::Todo => Some((Stage::Doing, "Start")),
        Stage::Doing => Some((Stage::Review, "Ready for review")),
        Stage::Review => Some((Stage::Done, "Done")),
        Stage::Done => None,
    };
    let advance = move |stage: Stage| {
        let api = api.clone();
        action.run(async move {
            client::edit_task(&api, id, &EditPlanTask { stage: Some(stage), ..Default::default() }).await?;
            on_change.call(());
            Ok(())
        });
    };
    rsx! {
        tr { class: if item.task.late { "late" } else { "" },
            td { class: "mono nowrap", "{item.project.code}" }
            td { class: "clickable-cell", onclick: move |_| { nav.push(to.clone()); },
                div { "{item.task.name}" }
                div { class: "muted", "{item.project.name} · {item.phase}" }
                if !item.left_off.note.is_empty() {
                    div { title: "Your note from last time. Only you see it.", "Left off: {item.left_off.note}" }
                }
                crate::flow::FlowFace { task: item.task.clone() }
                // The newest reminder, or a request a suite turned down.
                if let Some(e) = item.task.flow.log.first().filter(|e| e.kind == "reminder" || e.kind == "refused") {
                    div { class: if e.kind == "refused" { "late-text" } else { "muted" }, "{e.says}" }
                }
                if !item.task.about.is_empty() {
                    div { class: "muted",
                        for a in item.task.about.iter() {
                            span { key: "{a.key}", class: if a.node.is_none() { "late-text" } else { "" },
                                if a.node.is_none() { "✕ {a.name} (deleted) " } else { "↗ {a.name} " } }
                        }
                    }
                }
            }
            td { DeptPill { name: item.task.department.clone() } }
            td { {crate::widgets::stage_badge(item.task.stage)} }
            td { class: "nowrap", if let Some(d) = &item.task.due { span { class: if item.task.late { "late-text" } else { "" }, "{short_date(d)}" } } }
            td { class: "right nowrap",
                {action.error()}
                if suite_plan::next::can_start(&item.task) {
                    {
                        let tag = suite_plan::next::tag(&item.task);
                        let facts = suite_plan::next::facts(&item.task, &tag.item);
                        rsx! { TimerButtons { task: id, tag, billable: item.task.billable, compact: true, any_step: true, facts } " " }
                    }
                }
                if !item.task.waiting_on.is_empty() { span { class: "muted", title: "Waiting on unfinished tasks", "⏳ " } }
                if let Some((stage, label)) = next {
                    Button { small: true, busy: action.busy(), onclick: move |_| advance(stage), "{label}" }
                } else if held || item.task.done() {
                    Button { small: true, onclick: move |_| { nav.push(open.clone()); }, if gate { "Review" } else { "Open" } }
                }
            }
        }
    }
}
