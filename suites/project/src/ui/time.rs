use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{act, hours_minutes, parse_duration, reload, show, show_error, today, use_api, Badge, PageHeader};

use super::status_tone;
use crate::dto::*;

const BASE: &str = "/api/project";

#[component]
pub fn MyTimePage() -> Element {
    let api = use_api();
    let error = use_signal(|| None::<String>);

    let entries = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<TimeEntryDto>>(&format!("{BASE}/time/mine")).await }
        })
    };

    let submit_drafts = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let drafts: Vec<NodeRef> = match &*entries.read() {
                Some(Ok(list)) => list
                    .iter()
                    .filter(|e| matches!(e.status, TimeStatus::Draft | TimeStatus::Rejected))
                    .map(|e| e.id)
                    .collect(),
                _ => Vec::new(),
            };
            act(error, async move {
                for id in drafts {
                    let _: TimeEntryDto = api.post_empty(&format!("{BASE}/time/{id}/submit")).await?;
                }
                reload(entries);
                Ok(())
            });
        }
    };

    rsx! {
        PageHeader { title: "My time", subtitle: "Log work, then submit it for approval",
            button { class: "btn", onclick: submit_drafts, "Submit all drafts" }
        }
        {show_error(error)}
        TimeForm { on_saved: move |_| reload(entries), error }
        div { class: "card",
            {show(entries, |list| {
                if list.is_empty() {
                    return rsx! { div { class: "empty", "You have not logged any time." } };
                }
                let total: u32 = list.iter().map(|e| e.minutes).sum();
                rsx! {
                    table {
                        thead { tr {
                            th { "Date" } th { "Project" } th { "Task" } th { class: "num", "Hours" }
                            th { "Note" } th { "Bill" } th { "Status" } th { "" }
                        } }
                        tbody {
                            for e in list.iter() {
                                {
                                    let id = e.id;
                                    let editable = matches!(e.status, TimeStatus::Draft | TimeStatus::Rejected) && !e.billed;
                                    let api2 = api.clone();
                                    let api3 = api.clone();
                                    rsx! {
                                        tr { key: "{e.id}",
                                            td { "{e.date}" }
                                            td { span { class: "mono", "{e.project_code}" } " {e.project_name}" }
                                            td { "{e.task_name}" }
                                            td { class: "num", "{hours_minutes(e.minutes)}" }
                                            td { "{e.note}"
                                                if let Some(reason) = &e.reject_reason {
                                                    div { class: "muted", "Rejected: {reason}" }
                                                }
                                            }
                                            td { if e.billable { "Yes" } else { "No" } }
                                            td {
                                                Badge { text: e.status.label(), tone: status_tone(e.status) }
                                                if e.billed { " " Badge { text: "Billed", tone: "ok" } }
                                            }
                                            td { class: "right",
                                                div { class: "actions",
                                                    if editable {
                                                        button { class: "btn small",
                                                            onclick: move |_| {
                                                                let api = api2.clone();
                                                                act(error, async move {
                                                                    let _: TimeEntryDto = api.post_empty(&format!("{BASE}/time/{id}/submit")).await?;
                                                                    reload(entries);
                                                                    Ok(())
                                                                });
                                                            },
                                                            "Submit"
                                                        }
                                                        button { class: "btn small danger",
                                                            onclick: move |_| {
                                                                let api = api3.clone();
                                                                act(error, async move {
                                                                    api.delete(&format!("{BASE}/time/{id}")).await?;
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
                        }
                    }
                    div { class: "muted right", "Total {hours_minutes(total)} h" }
                }
            })}
        }
    }
}

#[component]
fn TimeForm(on_saved: EventHandler<()>, error: Signal<Option<String>>) -> Element {
    let api = use_api();
    let mut project = use_signal(String::new);
    let mut task = use_signal(String::new);
    let mut date = use_signal(today);
    let mut duration = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut billable = use_signal(|| true);

    let projects = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<ProjectDto>>(&format!("{BASE}/projects")).await }
        })
    };
    let detail = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let picked = project();
            async move {
                if picked.is_empty() {
                    return Ok(None);
                }
                api.get::<ProjectDetail>(&format!("{BASE}/projects/{picked}")).await.map(Some)
            }
        })
    };

    let save = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let Ok(task_id) = task().parse::<NodeRef>() else {
                error.set(Some("Choose a project and a task.".into()));
                return;
            };
            let Some(minutes) = parse_duration(&duration()) else {
                error.set(Some("Enter hours like 1.5, 1:30 or 90m.".into()));
                return;
            };
            let entry = NewTimeEntry { task: task_id, date: date(), minutes, note: note(), billable: billable() };
            act(error, async move {
                let _: TimeEntryDto = api.post(&format!("{BASE}/time"), &entry).await?;
                duration.set(String::new());
                note.set(String::new());
                on_saved.call(());
                Ok(())
            });
        }
    };

    rsx! {
        div { class: "card",
            h2 { "Log time" }
            div { class: "form-row",
                label { class: "field", span { "Project" }
                    select { value: "{project}",
                        onchange: move |e| { project.set(e.value()); task.set(String::new()); },
                        option { value: "", "Select a project…" }
                        if let Some(Ok(list)) = &*projects.read() {
                            for p in list.iter().filter(|p| p.status == ProjectStatus::Active) {
                                option { key: "{p.id}", value: "{p.id}", "{p.code} · {p.name}" }
                            }
                        }
                    } }
                label { class: "field", span { "Task" }
                    select { value: "{task}", onchange: move |e| task.set(e.value()),
                        option { value: "", "Select a task…" }
                        if let Some(Ok(Some(d))) = &*detail.read() {
                            for t in d.tasks.iter().filter(|t| t.status == TaskStatus::Open) {
                                option { key: "{t.id}", value: "{t.id}", "{t.name}" }
                            }
                        }
                    } }
                label { class: "field", span { "Date" }
                    input { r#type: "date", value: "{date}", oninput: move |e| date.set(e.value()) } }
                label { class: "field", span { "Hours" }
                    input { value: "{duration}", placeholder: "1.5 or 1:30", oninput: move |e| duration.set(e.value()) } }
            }
            label { class: "field", span { "Note" }
                input { value: "{note}", placeholder: "What did you work on?", oninput: move |e| note.set(e.value()) } }
            div { class: "actions",
                label { class: "inline-check", style: "margin:0",
                    input { r#type: "checkbox", checked: billable(), onchange: move |e| billable.set(e.checked()) }
                    "Billable"
                }
                button { class: "btn primary", onclick: save, "Add entry" }
            }
        }
    }
}
