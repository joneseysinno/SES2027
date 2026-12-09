use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    Action, Button, Commands, EmptyState, EngineerInput, Pod, person_name, use_api, use_directory,
};

use suite_project::client;
use suite_project::dto::*;

#[component]
pub(super) fn TasksCard(
    detail: ProjectDetail,
    action: Action,
    on_change: EventHandler<()>,
) -> Element {
    let api = use_api();
    let directory = use_directory();
    let mut name = use_signal(String::new);
    let closed = detail.project.status == ProjectStatus::Closed;
    let project = detail.project.id;
    let member_ids: Vec<NodeRef> = detail.members.iter().map(|m| m.person).collect();

    let add = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let task_name = name();
            if task_name.trim().is_empty() {
                return action.fail("Give the task a name.");
            }
            action.run(async move {
                client::create_task(
                    &api,
                    project,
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
        Pod { title: "Tasks",
            if detail.tasks.is_empty() {
                EmptyState { message: "No tasks yet." }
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
                                                    action.run(async move {
                                                        client::set_task_status(&api, tid, status).await?;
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
                                                    action.run(async move {
                                                        client::assign_task(&api, tid, &AssignTask { assignee }).await?;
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
                Commands {
                    EngineerInput { compact: true, text: name(), placeholder: "New task name", on_text: move |t: String| name.set(t), on_enter: move |_| {} }
                    Button { busy: action.busy(), onclick: add, "Add" }
                }
            }
        }
    }
}
