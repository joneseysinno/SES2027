//! One template: view it, or edit phases and tasks with a live preview of
//! the dates it would produce.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use ses_ui::{
    Badge, Banner, Button, Commands, ConfirmButton, EmptyState, Field, Fields, Page, Pod, Tone,
    show, today, use_action, use_api, use_get,
};
use suite_plan::client;
use suite_plan::dto::{Phase, TemplateBody, TemplateDto, TemplateTask};
use suite_plan::schedule::{self, make_key, parse_date, problems, schedule_template, template_span};

use crate::widgets::{DepartmentInput, DeptPill, short_date};

#[component]
pub fn TemplatePage(id: ReadSignal<String>) -> Element {
    let template = use_get::<TemplateDto>(move || client::template(id()));
    rsx! {
        {show(template, |t| rsx! { TemplateEditor { key: "{t.id}-{t.updated_at}", template: t.clone() } })}
    }
}

/// Edits a working copy; nothing is stored until Save.
#[component]
fn TemplateEditor(template: TemplateDto) -> Element {
    let api = use_api();
    let action = use_action();
    let nav = navigator();
    let id = template.id;
    let can_edit = template.can_edit;
    let mut body = use_signal(|| template.body.clone());
    let mut saved = use_signal(|| template.body.clone());
    let open = use_signal(|| None::<String>);
    let preview_start = use_signal(today);
    let mut new_phase = use_signal(String::new);
    let mut notice = use_signal(|| None::<String>);

    let current = body();
    let dirty = current != saved();
    let wrong = problems(&current);
    let dates = parse_date(&preview_start())
        .and_then(|d| schedule_template(&current, d).ok())
        .unwrap_or_default();
    let span = template_span(&current);
    let task_names: Vec<(String, String)> = current
        .tasks
        .iter()
        .map(|t| (t.key.clone(), t.name.clone()))
        .collect();

    let save = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let b = body();
            action.run(async move {
                let stored = client::update_template(&api, id, &b).await?;
                body.set(stored.body.clone());
                saved.set(stored.body);
                notice.set(Some("Saved. New projects use this version; existing plans keep theirs.".into()));
                Ok(())
            });
        }
    };
    let duplicate = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            action.run(async move {
                let copy = client::duplicate_template(&api, id, None).await?;
                nav.push(format!("/planning/templates/{}", copy.id));
                Ok(())
            });
        }
    };
    let delete = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            action.run(async move {
                client::delete_template(&api, id).await?;
                nav.push("/planning");
                Ok(())
            });
        }
    };
    let add_phase = move |_| {
        let name = new_phase().trim().to_string();
        if name.is_empty() {
            return;
        }
        body.with_mut(|b| {
            let taken: BTreeSet<String> = b.phases.iter().map(|p| p.key.clone()).collect();
            let key = make_key(&name, &taken);
            b.phases.push(Phase::new(key, name));
        });
        new_phase.set(String::new());
    };

    rsx! {
        Page {
            title: current.name.clone(),
            subtitle: format!(
                "{} phases · {} tasks · about {span} working days",
                current.phases.len(),
                current.tasks.len()
            ),
            status: rsx! {
                if template.starter.is_some() { Badge { text: "Starter", tone: Tone::Info } }
                if template.archived { Badge { text: "Archived", tone: Tone::Warn } }
            },
            commands: rsx! {
                Commands {
                    if can_edit {
                        Button { primary: true, busy: action.busy(), disabled: !dirty || !wrong.is_empty(), onclick: save,
                            if dirty { "Save changes" } else { "Saved" }
                        }
                        if dirty {
                            Button { onclick: move |_| body.set(saved()), "Discard changes" }
                        }
                        Button { busy: action.busy(), onclick: duplicate, "Duplicate" }
                    }
                    if !template.archived {
                        Button { onclick: move |_| { nav.push(format!("/planning/new/{id}")); }, "Start a project" }
                    }
                    if can_edit && template.starter.is_none() {
                        ConfirmButton {
                            label: "Delete",
                            confirm_label: "Delete template",
                            prompt: "Plans started from it keep their tasks.".to_string(),
                            danger: true,
                            busy: action.busy(),
                            on_confirm: delete,
                        }
                    }
                }
            },
            notices: rsx! {
                {action.error()}
                if let Some(n) = notice() { Banner { tone: Tone::Ok, message: n } }
                if can_edit && !wrong.is_empty() {
                    Banner { tone: Tone::Warn, message: wrong.join(" ") }
                }
                if !can_edit {
                    Banner { tone: Tone::Info, message: "Only admins and engineers change templates. You can still start a project from it." }
                }
            },
            Pod { title: "About this template",
                Fields {
                    Field { label: "Name",
                        input { value: "{current.name}", disabled: !can_edit,
                            oninput: move |e| body.with_mut(|b| b.name = e.value()) }
                    }
                    Field { label: "Project type", style: "max-width:220px",
                        input { value: "{current.category}", disabled: !can_edit, placeholder: "house, ICF, lift plan…",
                            oninput: move |e| body.with_mut(|b| b.category = e.value()) }
                    }
                    Field { label: "Preview dates from", style: "max-width:180px",
                        input { r#type: "date", value: "{preview_start}",
                            oninput: { let mut p = preview_start; move |e: FormEvent| p.set(e.value()) } }
                    }
                }
                Field { label: "Description",
                    textarea { value: "{current.description}", disabled: !can_edit,
                        oninput: move |e| body.with_mut(|b| b.description = e.value()) }
                }
            }
            Pod { title: "Phases",
                note: "The columns of a project's board, in order. Tasks belong to one phase.".to_string(),
                table {
                    tbody {
                        for (i, ph) in current.phases.iter().enumerate() {
                            {
                                let key = ph.key.clone();
                                let used = current.tasks.iter().filter(|t| t.phase == key).count();
                                let last = current.phases.len() - 1;
                                rsx! {
                                    tr { key: "{key}",
                                        td { input { value: "{ph.name}", disabled: !can_edit,
                                            oninput: move |e| body.with_mut(|b| b.phases[i].name = e.value()) } }
                                        td { class: "muted nowrap", "{used} tasks" }
                                        if can_edit {
                                            td { class: "nowrap right",
                                                Button { small: true, disabled: i == 0, onclick: move |_| body.with_mut(|b| b.phases.swap(i, i - 1)), "▲" }
                                                Button { small: true, disabled: i == last, onclick: move |_| body.with_mut(|b| b.phases.swap(i, i + 1)), "▼" }
                                                Button { small: true, danger: true, disabled: used > 0,
                                                    onclick: move |_| body.with_mut(|b| { b.phases.remove(i); }),
                                                    "Remove"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if can_edit {
                    Commands {
                        input { class: "inline-input", value: "{new_phase}", placeholder: "New phase name",
                            oninput: move |e| new_phase.set(e.value()) }
                        Button { onclick: add_phase, "Add phase" }
                    }
                }
            }
            for ph in current.phases.iter() {
                PhaseTasks {
                    key: "{ph.key}",
                    phase: ph.clone(),
                    body,
                    open,
                    can_edit,
                    dates: dates
                        .iter()
                        .map(|(k, (s, d))| (k.clone(), (schedule::fmt_date(*s), schedule::fmt_date(*d))))
                        .collect::<Vec<_>>(),
                    task_names: task_names.clone(),
                }
            }
        }
    }
}

/// The tasks of one phase, as an editable table.
#[component]
fn PhaseTasks(
    phase: Phase,
    body: Signal<TemplateBody>,
    open: Signal<Option<String>>,
    can_edit: bool,
    dates: Vec<(String, (String, String))>,
    task_names: Vec<(String, String)>,
) -> Element {
    let mut body = body;
    let mut new_task = use_signal(String::new);
    let current = body();
    let tasks: Vec<TemplateTask> = current
        .tasks
        .iter()
        .filter(|t| t.phase == phase.key)
        .cloned()
        .collect();
    let phase_key = phase.key.clone();
    let add = move |_| {
        let name = new_task().trim().to_string();
        if name.is_empty() {
            return;
        }
        let pk = phase_key.clone();
        body.with_mut(|b| {
            let taken: BTreeSet<String> = b.tasks.iter().map(|t| t.key.clone()).collect();
            // Inherit the department of the phase's last task: phases are
            // usually one department's work.
            let department = b
                .tasks
                .iter()
                .rev()
                .find(|t| t.phase == pk)
                .map(|t| t.department.clone())
                .unwrap_or_else(|| "Engineering".into());
            let after: Vec<String> = b
                .tasks
                .iter()
                .rev()
                .find(|t| t.phase == pk)
                .map(|t| vec![t.key.clone()])
                .unwrap_or_default();
            let task = TemplateTask {
                key: make_key(&name, &taken),
                name,
                description: String::new(),
                phase: pk.clone(),
                department,
                offset: 0,
                days: 1,
                hours: 0,
                depends_on: after,
                checklist: Vec::new(),
                rate_class: String::new(),
                billable: true,
            };
            // Keep phase order in storage too: after the phase's last task.
            let at = b
                .tasks
                .iter()
                .rposition(|t| t.phase == pk)
                .map(|i| i + 1)
                .unwrap_or(b.tasks.len());
            b.tasks.insert(at, task);
        });
        new_task.set(String::new());
    };

    rsx! {
        Pod { title: phase.name.clone(),
            if tasks.is_empty() {
                EmptyState { message: "No tasks in this phase yet." }
            } else {
                div { class: "table-scroll",
                    table { class: "template-tasks",
                        thead {
                            tr {
                                th { "Task" }
                                th { "Department" }
                                th { class: "num", title: "Earliest start, working days after the job starts", "Start ≥ day" }
                                th { class: "num", "Days" }
                                th { class: "num", "Hours" }
                                th { "Waits on" }
                                th { "Preview" }
                                th { "" }
                            }
                        }
                        tbody {
                            for t in tasks.iter() {
                                TaskRow {
                                    key: "{t.key}",
                                    task: t.clone(),
                                    body,
                                    open,
                                    can_edit,
                                    dates: dates.iter().find(|(k, _)| *k == t.key).map(|(_, d)| d.clone()),
                                    task_names: task_names.clone(),
                                }
                            }
                        }
                    }
                }
            }
            if can_edit {
                Commands {
                    input { class: "inline-input", value: "{new_task}", placeholder: "New task in {phase.name}",
                        oninput: move |e| new_task.set(e.value()),
                    }
                    Button { onclick: add, "Add task" }
                }
            }
        }
    }
}

#[component]
fn TaskRow(
    task: TemplateTask,
    body: Signal<TemplateBody>,
    open: Signal<Option<String>>,
    can_edit: bool,
    dates: Option<(String, String)>,
    task_names: Vec<(String, String)>,
) -> Element {
    let mut body = body;
    let mut open = open;
    let key = task.key.clone();
    let is_open = open().as_deref() == Some(key.as_str());
    let name_of = |k: &str| {
        task_names
            .iter()
            .find(|(x, _)| x == k)
            .map(|(_, n)| n.clone())
            .unwrap_or_else(|| k.to_string())
    };
    // Change this task in the working copy.
    let edit = {
        let key = key.clone();
        move |f: Box<dyn FnOnce(&mut TemplateTask)>| {
            let mut body = body;
            body.with_mut(|b| {
                if let Some(t) = b.tasks.iter_mut().find(|t| t.key == key) {
                    f(t);
                }
            })
        }
    };
    let num = |s: String| s.trim().parse::<u32>().unwrap_or(0);
    let phases = body().phases.clone();
    let candidates: Vec<(String, String)> = task_names
        .iter()
        .filter(|(k, _)| *k != key && !task.depends_on.contains(k))
        .cloned()
        .collect();

    let e1 = edit.clone();
    let e2 = edit.clone();
    let e3 = edit.clone();
    let e4 = edit.clone();
    let e5 = edit.clone();
    let e6 = edit.clone();
    let e7 = edit.clone();
    let e8 = edit.clone();
    let e9 = edit.clone();
    let e10 = edit.clone();
    let k_up = key.clone();
    let k_del = key.clone();
    let k_open = key.clone();

    rsx! {
        tr {
            td { style: "min-width:240px",
                input { value: "{task.name}", disabled: !can_edit,
                    oninput: move |e| e1(Box::new(move |t| t.name = e.value())) }
            }
            td { style: "min-width:170px",
                if can_edit {
                    DepartmentInput { value: task.department.clone(), on_change: move |v: String| e2(Box::new(move |t| t.department = v)) }
                } else {
                    DeptPill { name: task.department.clone() }
                }
            }
            td { class: "num", style: "width:80px",
                input { class: "num", inputmode: "numeric", value: "{task.offset}", disabled: !can_edit,
                    onchange: move |e| { let v = num(e.value()); e3(Box::new(move |t| t.offset = v)) } }
            }
            td { class: "num", style: "width:70px",
                input { class: "num", inputmode: "numeric", value: "{task.days}", disabled: !can_edit,
                    onchange: move |e| { let v = num(e.value()); e4(Box::new(move |t| t.days = v)) } }
            }
            td { class: "num", style: "width:70px",
                input { class: "num", inputmode: "numeric", value: "{task.hours}", disabled: !can_edit,
                    onchange: move |e| { let v = num(e.value()); e5(Box::new(move |t| t.hours = v)) } }
            }
            td { style: "min-width:200px",
                div { class: "chips",
                    for d in task.depends_on.iter() {
                        {
                            let d2 = d.clone();
                            let e = e6.clone();
                            rsx! {
                                span { key: "{d}", class: "chip",
                                    "{name_of(d)}"
                                    if can_edit {
                                        button { class: "chip-x", title: "Stop waiting on this",
                                            onclick: move |_| { let d3 = d2.clone(); e(Box::new(move |t| t.depends_on.retain(|x| *x != d3))) },
                                            "×"
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if can_edit && !candidates.is_empty() {
                        select { class: "chip-add", value: "",
                            onchange: move |e: FormEvent| {
                                let v = e.value();
                                if !v.is_empty() { e7(Box::new(move |t| t.depends_on.push(v))) }
                            },
                            option { value: "", "+ waits on…" }
                            for (k, n) in candidates.iter() {
                                option { key: "{k}", value: "{k}", "{n}" }
                            }
                        }
                    }
                }
            }
            td { class: "nowrap muted",
                if let Some((s, d)) = &dates {
                    if s == d { "{short_date(s)}" } else { "{short_date(s)} – {short_date(d)}" }
                }
            }
            td { class: "nowrap right",
                Button { small: true, onclick: move |_| open.set(if is_open { None } else { Some(k_open.clone()) }),
                    if is_open { "Close" } else if task.checklist.is_empty() { "Details" } else { "Details ({task.checklist.len()})" }
                }
                if can_edit {
                    Button { small: true,
                        onclick: move |_| body.with_mut(|b| {
                            if let Some(i) = b.tasks.iter().position(|t| t.key == k_up) {
                                let phase = b.tasks[i].phase.clone();
                                if let Some(j) = b.tasks[..i].iter().rposition(|t| t.phase == phase) {
                                    b.tasks.swap(i, j);
                                }
                            }
                        }),
                        "▲"
                    }
                    Button { small: true, danger: true,
                        onclick: move |_| body.with_mut(|b| {
                            b.tasks.retain(|t| t.key != k_del);
                            for t in b.tasks.iter_mut() { t.depends_on.retain(|d| *d != k_del); }
                        }),
                        "✕"
                    }
                }
            }
        }
        if is_open {
            tr { class: "task-details",
                td { colspan: "8",
                    Fields {
                        Field { label: "Phase", style: "max-width:240px",
                            select { value: "{task.phase}", disabled: !can_edit,
                                onchange: move |e: FormEvent| { let v = e.value(); e8(Box::new(move |t| t.phase = v)) },
                                for ph in phases.iter() {
                                    option { key: "{ph.key}", value: "{ph.key}", selected: ph.key == task.phase, "{ph.name}" }
                                }
                            }
                        }
                    }
                    Field { label: "Description",
                        textarea { value: "{task.description}", disabled: !can_edit,
                            oninput: move |e| { let v = e.value(); e9(Box::new(move |t| t.description = v)) } }
                    }
                    Field { label: "Checklist (one step per line)",
                        textarea { class: "checklist-box", value: "{task.checklist.join(\"\\n\")}", disabled: !can_edit,
                            onchange: move |e| {
                                let lines: Vec<String> = e.value().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
                                e10(Box::new(move |t| t.checklist = lines))
                            } }
                    }
                }
            }
        }
    }
}
