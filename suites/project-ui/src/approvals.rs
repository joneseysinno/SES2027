use dioxus::prelude::*;
use ses_ui::{
    Button, Commands, InputButton, Page, PersonName, Pod, ProjectLabel, Table, hours_minutes,
    reload, show, use_action, use_api, use_get,
};

use suite_project::client;
use suite_project::dto::*;

#[component]
pub fn ApprovalsPage() -> Element {
    let api = use_api();
    let action = use_action();
    let pending = use_get::<Vec<TimeEntryDto>>(client::pending_time);

    rsx! {
        Page {
            title: "Approvals",
            subtitle: "Submitted time from the projects you manage".to_string(),
            notices: rsx! { {action.error()} },
            Pod {
                {show(pending, |list| rsx! {
                    Table {
                        empty: list.is_empty(),
                        empty_message: "Nothing is waiting for approval.".to_string(),
                        head: rsx! {
                            tr {
                                th { "Who" } th { "Date" } th { "Project" } th { "Task" }
                                th { class: "num", "Hours" } th { "Note" } th { "" }
                            }
                        },
                        body: rsx! {
                            for e in list.iter() {
                                {
                                    let id = e.id;
                                    let api_a = api.clone();
                                    let api_r = api.clone();
                                    rsx! {
                                        tr { key: "{e.id}",
                                            td { PersonName { id: e.person } }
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
                                            td { "{e.note}" }
                                            td { class: "right",
                                                Commands {
                                                    Button { primary: true, small: true, busy: action.busy(),
                                                        onclick: move |_| {
                                                            let api = api_a.clone();
                                                            action.run(async move {
                                                                client::approve_time(&api, id).await?;
                                                                reload(pending);
                                                                Ok(())
                                                            });
                                                        },
                                                        "Approve"
                                                    }
                                                    InputButton {
                                                        label: "Reject…",
                                                        confirm_label: "Reject",
                                                        placeholder: "Reason",
                                                        danger: true,
                                                        small: true,
                                                        busy: action.busy(),
                                                        on_submit: move |reason: String| {
                                                            let api = api_r.clone();
                                                            action.run(async move {
                                                                client::reject_time(&api, id, reason).await?;
                                                                reload(pending);
                                                                Ok(())
                                                            });
                                                        },
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        },
                    }
                })}
            }
        }
    }
}
