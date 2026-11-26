use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{act, hours_minutes, person_name, reload, show, show_error, use_api, use_directory, PageHeader};

use crate::dto::*;

const BASE: &str = "/api/project";

#[component]
pub fn ApprovalsPage() -> Element {
    let api = use_api();
    let directory = use_directory();
    let error = use_signal(|| None::<String>);
    let mut rejecting = use_signal(|| None::<NodeRef>);
    let mut reason = use_signal(String::new);

    let pending = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<TimeEntryDto>>(&format!("{BASE}/time/pending")).await }
        })
    };

    rsx! {
        PageHeader { title: "Approvals", subtitle: "Submitted time from the projects you manage" }
        {show_error(error)}
        div { class: "card",
            {show(pending, |list| {
                if list.is_empty() {
                    return rsx! { div { class: "empty", "Nothing is waiting for approval." } };
                }
                rsx! {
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
                                    let open = rejecting() == Some(id);
                                    rsx! {
                                        tr { key: "{e.id}",
                                            td { "{person_name(&directory, &e.person)}" }
                                            td { "{e.date}" }
                                            td { span { class: "mono", "{e.project_code}" } " {e.project_name}" }
                                            td { "{e.task_name}" }
                                            td { class: "num", "{hours_minutes(e.minutes)}" }
                                            td { "{e.note}" }
                                            td { class: "right",
                                                if open {
                                                    div { class: "actions",
                                                        input { value: "{reason}", placeholder: "Reason", oninput: move |ev| reason.set(ev.value()) }
                                                        button { class: "btn small danger",
                                                            onclick: move |_| {
                                                                let api = api_r.clone();
                                                                let why = reason();
                                                                act(error, async move {
                                                                    let _: TimeEntryDto = api
                                                                        .post(&format!("{BASE}/time/{id}/reject"), &RejectTime { reason: why })
                                                                        .await?;
                                                                    rejecting.set(None);
                                                                    reason.set(String::new());
                                                                    reload(pending);
                                                                    Ok(())
                                                                });
                                                            },
                                                            "Reject"
                                                        }
                                                        button { class: "btn small", onclick: move |_| rejecting.set(None), "Cancel" }
                                                    }
                                                } else {
                                                    div { class: "actions",
                                                        button { class: "btn small primary",
                                                            onclick: move |_| {
                                                                let api = api_a.clone();
                                                                act(error, async move {
                                                                    let _: TimeEntryDto = api.post_empty(&format!("{BASE}/time/{id}/approve")).await?;
                                                                    reload(pending);
                                                                    Ok(())
                                                                });
                                                            },
                                                            "Approve"
                                                        }
                                                        button { class: "btn small", onclick: move |_| rejecting.set(Some(id)), "Reject…" }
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
            })}
        }
    }
}
