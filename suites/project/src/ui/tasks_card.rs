use dioxus::prelude::*;
use ses_ports::auth::PersonDto;
use ses_ports::NodeRef;
use ses_ui::{act, person_name, use_api};

use crate::dto::*;

const BASE: &str = "/api/project";

type Directory = Resource<Result<Vec<PersonDto>, ses_ui::ApiError>>;

#[component]
pub(super) fn TasksCard(
    detail: ProjectDetail,
    directory: Directory,
    error: Signal<Option<String>>,
    on_change: EventHandler<()>,
) -> Element {
    let api = use_api();
    let mut name = use_signal(String::new);
    let closed = detail.project.status == ProjectStatus::Closed;
    let project = detail.project.id;
    let member_ids: Vec<NodeRef> = detail.members.iter().map(|m| m.person).collect();

    let add = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let task_name = name();
            act(error, async move {
                let _: TaskDto = api
                    .post(
                        &format!("{BASE}/projects/{project}/tasks"),
                        &NewTask {
                            name: task_name,
                            description: String::new(),
                            assignee: None,
                        },
                    )
                    .await?;
                name.set(String::new());
                on_change.call(());
                Ok(())
            });
        }
    };

    rsx! {
        div { class: "card",
            h2 { "Tasks" }
            if detail.tasks.is_empty() {
                div { class: "empty", "No tasks yet." }
            }
            table {
                tbody {
                    for t in detail.tasks.iter() {
                        {
                            let done = t.status == TaskStatus::Done;
                            let tid = t.id;
                            let assigned = t.assignee.map(|a| a.to_string()).unwrap_or_default();
                            rsx! {
                                tr { key: "{t.id}",
                                    td { style: "width:28px",
                                        input { r#type: "checkbox", checked: done, disabled: !detail.can_work,
                                            onchange: {
                                                let api = api.clone();
                                                move |e: FormEvent| {
                                                    let api = api.clone();
                                                    let status = if e.checked() { TaskStatus::Done } else { TaskStatus::Open };
                                                    act(error, async move {
                                                        let _: TaskDto = api
                                                            .post(&format!("{BASE}/tasks/{tid}/status"), &SetTaskStatus { status })
                                                            .await?;
                                                        on_change.call(());
                                                        Ok(())
                                                    });
                                                }
                                            } }
                                    }
                                    td { class: if done { "muted" } else { "" },
                                        if done { s { "{t.name}" } } else { "{t.name}" }
                                    }
                                    td { style: "width:170px",
                                        select { value: "{assigned}", disabled: !detail.can_work,
                                            onchange: {
                                                let api = api.clone();
                                                move |e: FormEvent| {
                                                    let api = api.clone();
                                                    let assignee = e.value().parse::<NodeRef>().ok();
                                                    act(error, async move {
                                                        let _: TaskDto = api
                                                            .post(&format!("{BASE}/tasks/{tid}/assign"), &AssignTask { assignee })
                                                            .await?;
                                                        on_change.call(());
                                                        Ok(())
                                                    });
                                                }
                                            },
                                            option { value: "", "Unassigned" }
                                            for m in member_ids.iter() {
                                                option { key: "{m}", value: "{m}", "{person_name(&directory, m)}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if detail.can_work && !closed {
                div { class: "actions", style: "margin-top:10px",
                    input { value: "{name}", placeholder: "New task name", oninput: move |e| name.set(e.value()) }
                    button { class: "btn", onclick: add, "Add" }
                }
            }
        }
    }
}
