use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    Action, Badge, Button, Checkbox, Commands, Field, Fields, Page, Pod, ProjectLabel,
    ProjectSelect, Table, TextInput, Tone, hours_minutes, parse_duration, reload, show, today,
    use_action, use_api, use_get, use_get_when,
};

use crate::status_badge;
use suite_project::client;
use suite_project::dto::*;

#[component]
pub fn MyTimePage() -> Element {
    let api = use_api();
    let action = use_action();
    let entries = use_get::<Vec<TimeEntryDto>>(client::my_time);

    let submit_drafts = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let drafts: Vec<NodeRef> = match &*entries.read() {
                Some(Ok(list)) => list
                    .iter()
                    .filter(|e| {
                        matches!(e.status, TimeStatus::Draft | TimeStatus::Rejected) && !e.billed
                    })
                    .map(|e| e.id)
                    .collect(),
                _ => Vec::new(),
            };
            action.run(async move {
                for id in drafts {
                    client::submit_time(&api, id).await?;
                }
                reload(entries);
                Ok(())
            });
        }
    };

    rsx! {
        Page {
            title: "My time",
            subtitle: "Log work, then submit it for approval".to_string(),
            commands: rsx! {
                Commands {
                    Button { icon: "check", busy: action.busy(), onclick: submit_drafts, "Submit all drafts" }
                }
            },
            notices: rsx! { {action.error()} },
            TimeForm { on_saved: move |_| reload(entries), action }
            Pod {
                {show(entries, |list| {
                    let total: u32 = list.iter().map(|e| e.minutes).sum();
                    rsx! {
                        Table {
                            empty: list.is_empty(),
                            empty_message: "You have not logged any time.".to_string(),
                            total: Some(format!("Total {} h", hours_minutes(total))),
                            head: rsx! {
                                tr {
                                    th { "Date" } th { "Project" } th { "Task" } th { class: "num", "Hours" }
                                    th { "Note" } th { "Bill" } th { "Status" } th { "" }
                                }
                            },
                            body: rsx! {
                                for e in list.iter() {
                                    {
                                        let id = e.id;
                                        let editable = matches!(e.status, TimeStatus::Draft | TimeStatus::Rejected) && !e.billed;
                                        let api2 = api.clone();
                                        let api3 = api.clone();
                                        rsx! {
                                            tr { key: "{e.id}",
                                                td { "{e.date}" }
                                                td { ProjectLabel { code: e.project_code.clone(), name: e.project_name.clone() } }
                                                td { "{e.task_name}"
                                                    if !e.tag.item_label.is_empty() || !e.tag.rate_class.is_empty() {
                                                        div { class: "muted small",
                                                            "{e.tag.item_label}"
                                                            if !e.tag.item_label.is_empty() && !e.tag.rate_class.is_empty() { " · " }
                                                            "{e.tag.rate_class}"
                                                        }
                                                    }
                                                }
                                                td { class: "num", "{hours_minutes(e.minutes)}"
                                                    if e.breaks > 0 { div { class: "muted small", "{e.breaks}m of it breaks" } }
                                                }
                                                td { "{e.note}"
                                                    if let Some(reason) = &e.reject_reason {
                                                        div { class: "muted", "Rejected: {reason}" }
                                                    }
                                                }
                                                td { if e.billable { "Yes" } else { "No" } }
                                                td {
                                                    {status_badge(e.status)}
                                                    if e.billed { " " Badge { text: "Billed", tone: Tone::Ok } }
                                                }
                                                td { class: "right",
                                                    Commands {
                                                        if editable {
                                                            Button { small: true, busy: action.busy(),
                                                                onclick: move |_| {
                                                                    let api = api2.clone();
                                                                    action.run(async move {
                                                                        client::submit_time(&api, id).await?;
                                                                        reload(entries);
                                                                        Ok(())
                                                                    });
                                                                },
                                                                "Submit"
                                                            }
                                                            Button { danger: true, small: true, busy: action.busy(),
                                                                onclick: move |_| {
                                                                    let api = api3.clone();
                                                                    action.run(async move {
                                                                        client::delete_time(&api, id).await?;
                                                                        reload(entries);
                                                                        Ok(())
                                                                    });
                                                                },
                                                                "Delete"
                                                            }
                                                        }
                                                    }
                                                }
                                            }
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

#[component]
fn TimeForm(on_saved: EventHandler<()>, action: Action) -> Element {
    let api = use_api();
    let project = use_signal(String::new);
    let mut task = use_signal(String::new);
    let date = use_signal(today);
    let mut duration = use_signal(String::new);
    let mut note = use_signal(String::new);
    let billable = use_signal(|| true);

    let detail = use_get_when::<ProjectDetail>(move || {
        let picked = project();
        (!picked.is_empty()).then(|| client::project(picked))
    });

    let save = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let Ok(task_id) = task().parse::<NodeRef>() else {
                return action.fail("Choose a project and a task.");
            };
            let Some(minutes) = parse_duration(&duration()) else {
                return action.fail("Enter hours like 1.5, 1:30 or 90m.");
            };
            let entry = NewTimeEntry {
                task: task_id,
                date: date(),
                minutes,
                note: note(),
                billable: billable(),
                tag: Default::default(),
            };
            action.run(async move {
                client::create_time(&api, &entry).await?;
                duration.set(String::new());
                note.set(String::new());
                on_saved.call(());
                Ok(())
            });
        }
    };

    rsx! {
        Pod { title: "Log time",
            Fields {
                ProjectSelect { value: project, active_only: true, on_change: move |_| task.set(String::new()) }
                Field { label: "Task",
                    select { value: "{task}", onchange: move |e| task.set(e.value()),
                        option { value: "", "Select a task…" }
                        if let Some(Ok(Some(d))) = &*detail.read() {
                            for t in d.tasks.iter().filter(|t| t.status == TaskStatus::Open) {
                                option { key: "{t.id}", value: "{t.id}", "{t.name}" }
                            }
                        }
                    }
                }
                TextInput { label: "Date", value: date, kind: "date" }
                TextInput { label: "Hours", value: duration, placeholder: "1.5 or 1:30" }
            }
            TextInput { label: "Note", value: note, placeholder: "What did you work on?" }
            Commands {
                Checkbox { label: "Billable", checked: billable }
                Button { primary: true, busy: action.busy(), onclick: save, "Add entry" }
            }
        }
    }
}
