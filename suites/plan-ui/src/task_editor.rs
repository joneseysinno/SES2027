//! The panel that opens when you pick a task on a plan. Every change is sent
//! as you make it, so there is no Save button to forget.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{Action, Button, Commands, ConfirmButton, Field, Fields, Pod, use_api};
use suite_plan::client;
use suite_plan::dto::{CheckItem, EditPlanTask, PlanDto, PlanTaskDto, Stage};

use crate::widgets::{DepartmentInput, PersonPicker};

#[component]
pub(crate) fn TaskEditor(
    plan: PlanDto,
    task: PlanTaskDto,
    action: Action,
    on_plan: EventHandler<PlanDto>,
    on_close: EventHandler<()>,
) -> Element {
    let api = use_api();
    let id = task.id;
    let can_work = plan.access.work;
    let mut new_item = use_signal(String::new);

    // Send one change; the server answers with the whole plan.
    let send = {
        let api = api.clone();
        move |edit: EditPlanTask| {
            let api = api.clone();
            action.run(async move {
                let plan = client::edit_task(&api, id, &edit).await?;
                on_plan.call(plan);
                Ok(())
            });
        }
    };
    let remove = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            action.run(async move {
                let plan = client::remove_task(&api, id).await?;
                on_close.call(());
                on_plan.call(plan);
                Ok(())
            });
        }
    };

    let others: Vec<(NodeRef, String)> = plan
        .tasks
        .iter()
        .filter(|t| t.id != id && !task.depends_on.contains(&t.id))
        .map(|t| (t.id, t.name.clone()))
        .collect();
    let checked = task.checklist.iter().filter(|c| c.done).count();

    let s1 = send.clone();
    let s2 = send.clone();
    let s3 = send.clone();
    let s4 = send.clone();
    let s5 = send.clone();
    let s6 = send.clone();
    let s7 = send.clone();
    let s8 = send.clone();
    let s9 = send.clone();
    let s10 = send.clone();
    let s11 = send.clone();
    let s12 = send.clone();
    let deps = task.depends_on.clone();
    let deps2 = task.depends_on.clone();
    let list = task.checklist.clone();
    let list2 = task.checklist.clone();
    let list3 = task.checklist.clone();

    rsx! {
        Pod {
            title: task.name.clone(),
            commands: rsx! {
                Commands {
                    Button { small: true, onclick: move |_| on_close.call(()), "Close" }
                }
            },
            {action.error()}
            div { class: "stage-picker",
                for st in Stage::ALL {
                    button {
                        key: "{st.id()}",
                        class: if st == task.stage { "chip active" } else { "chip" },
                        disabled: !can_work,
                        onclick: {
                            let s = s1.clone();
                            move |_| s(EditPlanTask { stage: Some(st), ..Default::default() })
                        },
                        "{st.label()}"
                    }
                }
            }
            Fields {
                Field { label: "Task",
                    input { value: "{task.name}", disabled: !can_work,
                        onchange: move |e| s2(EditPlanTask { name: Some(e.value()), ..Default::default() }) }
                }
                Field { label: "Assigned to",
                    PersonPicker { value: task.assignee, department: task.department.clone(), disabled: !can_work,
                        on_pick: move |p| s3(EditPlanTask { assignee: Some(p), ..Default::default() }) }
                }
                Field { label: "Department",
                    DepartmentInput { value: task.department.clone(), disabled: !can_work,
                        on_change: move |v: String| s4(EditPlanTask { department: Some(v), ..Default::default() }) }
                }
            }
            Fields {
                Field { label: "Phase",
                    select { value: "{task.phase}", disabled: !can_work,
                        onchange: move |e: FormEvent| s5(EditPlanTask { phase: Some(e.value()), ..Default::default() }),
                        option { value: "", selected: task.phase.is_empty(), "Other" }
                        for ph in plan.phases.iter() {
                            option { key: "{ph.key}", value: "{ph.key}", selected: ph.key == task.phase, "{ph.name}" }
                        }
                    }
                }
                Field { label: "Start",
                    input { r#type: "date", value: task.start.clone().unwrap_or_default(), disabled: !can_work,
                        onchange: move |e: FormEvent| {
                            let v = e.value();
                            s6(EditPlanTask { start: Some((!v.is_empty()).then_some(v)), ..Default::default() })
                        } }
                }
                Field { label: "Due",
                    input { r#type: "date", value: task.due.clone().unwrap_or_default(), disabled: !can_work,
                        onchange: move |e: FormEvent| {
                            let v = e.value();
                            s7(EditPlanTask { due: Some((!v.is_empty()).then_some(v)), ..Default::default() })
                        } }
                }
                Field { label: "Estimate (h)", style: "max-width:120px",
                    input { inputmode: "numeric", value: "{task.hours}", disabled: !can_work,
                        onchange: move |e: FormEvent| {
                            let h = e.value().trim().parse::<u32>().unwrap_or(0);
                            s8(EditPlanTask { hours: Some(h), ..Default::default() })
                        } }
                }
            }
            Field { label: "Waits on",
                div { class: "chips",
                    if task.depends_on.is_empty() { span { class: "muted", "Nothing" } }
                    for d in task.depends_on.iter() {
                        {
                            let name = plan.task(*d).map(|t| t.name.clone()).unwrap_or_else(|| "(removed)".into());
                            let finished = plan.task(*d).is_some_and(|t| t.done());
                            let d = *d;
                            let s = s9.clone();
                            let deps = deps.clone();
                            rsx! {
                                span { key: "{d}", class: if finished { "chip done" } else { "chip" },
                                    if finished { "✓ " }
                                    "{name}"
                                    if can_work {
                                        button { class: "chip-x",
                                            onclick: move |_| s(EditPlanTask {
                                                depends_on: Some(deps.iter().copied().filter(|x| *x != d).collect()),
                                                ..Default::default()
                                            }),
                                            "×"
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if can_work && !others.is_empty() {
                        select { class: "chip-add", value: "",
                            onchange: move |e: FormEvent| {
                                if let Ok(d) = e.value().parse::<NodeRef>() {
                                    let mut all = deps2.clone();
                                    all.push(d);
                                    s10(EditPlanTask { depends_on: Some(all), ..Default::default() });
                                }
                            },
                            option { value: "", "+ waits on…" }
                            for (oid, n) in others.iter() {
                                option { key: "{oid}", value: "{oid}", "{n}" }
                            }
                        }
                    }
                }
            }
            Field { label: format!("Checklist ({checked}/{})", task.checklist.len()),
                div { class: "checklist",
                    for (i, item) in list.iter().enumerate() {
                        {
                            let s = s11.clone();
                            let all = list2.clone();
                            rsx! {
                                label { key: "{i}", class: "inline-check",
                                    input { r#type: "checkbox", checked: item.done, disabled: !can_work,
                                        onchange: move |e: FormEvent| {
                                            let mut all = all.clone();
                                            all[i].done = e.checked();
                                            s(EditPlanTask { checklist: Some(all), ..Default::default() })
                                        } }
                                    span { class: if item.done { "muted struck" } else { "" }, "{item.text}" }
                                }
                            }
                        }
                    }
                    if can_work {
                        Commands {
                            input { class: "inline-input", value: "{new_item}", placeholder: "Add a step",
                                oninput: move |e| new_item.set(e.value()) }
                            Button { small: true,
                                onclick: move |_| {
                                    let text = new_item().trim().to_string();
                                    if text.is_empty() { return; }
                                    let mut all = list3.clone();
                                    all.push(CheckItem { text, done: false });
                                    new_item.set(String::new());
                                    s12(EditPlanTask { checklist: Some(all), ..Default::default() });
                                },
                                "Add"
                            }
                        }
                    }
                }
            }
            Field { label: "Notes",
                textarea { value: "{task.description}", disabled: !can_work,
                    onchange: {
                        let s = send.clone();
                        move |e: FormEvent| s(EditPlanTask { description: Some(e.value()), ..Default::default() })
                    } }
            }
            if can_work {
                Commands {
                    ConfirmButton {
                        label: "Remove task",
                        confirm_label: "Remove",
                        prompt: "Tasks with logged time cannot be removed; mark them done.".to_string(),
                        danger: true,
                        small: true,
                        busy: action.busy(),
                        on_confirm: remove,
                    }
                }
            }
        }
    }
}
