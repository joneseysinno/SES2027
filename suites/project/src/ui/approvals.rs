use dioxus::prelude::*;
use ses_ui::{
    hours_minutes, reload, show_list, use_action, use_api, use_get, InputButton, PageHeader, PersonName,
    ProjectLabel,
};

use super::BASE;
use crate::dto::*;

#[component]
pub fn ApprovalsPage() -> Element {
    let api = use_api();
    let action = use_action();
    let pending = use_get::<Vec<TimeEntryDto>>(|| format!("{BASE}/time/pending"));

    rsx! {
        PageHeader { title: "Approvals", subtitle: "Submitted time from the projects you manage" }
        {action.error()}
        div { class: "card",
            {show_list(pending, "Nothing is waiting for approval.", |list| rsx! {
                table {
                    thead { tr {
                        th { "Who" } th { "Date" } th { "Project" } th { "Task" }
                        th { class: "num", "Hours" } th { "Note" } th { "" }
                    } }
                    tbody {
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
                                        td { "{e.task_name}" }
                                        td { class: "num", "{hours_minutes(e.minutes)}" }
                                        td { "{e.note}" }
                                        td { class: "right",
                                            div { class: "actions",
                                                button { class: "btn small primary", disabled: action.busy(),
                                                    onclick: move |_| {
                                                        let api = api_a.clone();
                                                        action.run(async move {
                                                            let _: TimeEntryDto = api.post_empty(&format!("{BASE}/time/{id}/approve")).await?;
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
                                                            let _: TimeEntryDto = api
                                                                .post(&format!("{BASE}/time/{id}/reject"), &RejectTime { reason })
                                                                .await?;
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
                    }
                }
            })}
        }
    }
}
