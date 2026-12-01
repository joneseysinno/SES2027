//! A project's plan: board (one column per phase), list, people (who has
//! what) and timeline views over the same tasks, plus the panel that edits
//! the picked task.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    Action, Banner, Button, Commands, EmptyState, Field, Fields, InputButton, Page, Pod, Stat,
    Stats, Tone, person_name, show, today, use_action, use_api, use_directory, use_get,
    use_principal,
};
use suite_plan::client;
use suite_plan::dto::{
    ApplyTemplate, EditPlanTask, NewPlanTask, Phase, PlanDto, PlanTaskDto, SaveAsTemplate, Stage,
    TemplateDto, department_rank,
};
use suite_plan::schedule::{parse_date, workdays_between};

use crate::task_editor::TaskEditor;
use crate::widgets::{DeptPill, PersonPicker, plural, short_date, stage_badge};

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Board,
    List,
    People,
    Timeline,
}

impl View {
    const ALL: [View; 4] = [View::Board, View::List, View::People, View::Timeline];
    fn label(self) -> &'static str {
        match self {
            View::Board => "Board",
            View::List => "List",
            View::People => "People",
            View::Timeline => "Timeline",
        }
    }
}

#[component]
pub fn ProjectPlanPage(id: ReadSignal<String>) -> Element {
    let loaded = use_get::<PlanDto>(move || client::plan(id()));
    // Every change answers with the whole plan; keep the newest one here so
    // the page updates without another round trip.
    let mut fresh = use_signal(|| None::<PlanDto>);
    use_effect(move || {
        if let Some(Ok(p)) = &*loaded.read() {
            fresh.set(Some(p.clone()));
        }
    });
    let current = fresh().filter(|p| p.project.id.to_string() == id());
    match current {
        Some(plan) => rsx! { PlanScreen { plan, on_plan: move |p| fresh.set(Some(p)) } },
        None => show(loaded, |_| rsx! {}),
    }
}

#[component]
fn PlanScreen(plan: PlanDto, on_plan: EventHandler<PlanDto>) -> Element {
    let me = use_principal();
    let api = use_api();
    let action = use_action();
    let nav = navigator();
    let directory = use_directory();
    let mut view = use_signal(|| View::Board);
    let mut selected = use_signal(|| None::<NodeRef>);
    let mut department = use_signal(String::new);
    let mut only_mine = use_signal(|| false);
    let mut adding = use_signal(|| false);
    let mut applying = use_signal(|| false);
    let mut phases_open = use_signal(|| false);

    let manage = plan.access.manage;
    let work = plan.access.work;
    let (done, total) = plan.progress();
    let late = plan.tasks.iter().filter(|t| t.late).count();
    let finish = plan.tasks.iter().filter_map(|t| t.due.clone()).max();
    let open_hours: u32 = plan.tasks.iter().filter(|t| !t.done()).map(|t| t.hours).sum();
    let pct = (done * 100).checked_div(total).unwrap_or(0);
    let mut departments: Vec<String> = plan.tasks.iter().map(|t| t.department.clone()).filter(|d| !d.is_empty()).collect();
    departments.sort_by_key(|d| department_rank(d));
    departments.dedup();

    let shown: Vec<PlanTaskDto> = plan
        .tasks
        .iter()
        .filter(|t| department().is_empty() || t.department == department())
        .filter(|t| !only_mine() || t.assignee == Some(me.person))
        .cloned()
        .collect();
    let picked = selected().and_then(|id| plan.task(id).cloned());
    let empty_plan = plan.tasks.is_empty() && plan.phases.is_empty();
    let pid = plan.project.id;

    let reschedule = {
        let api = api.clone();
        move |date: String| {
            let api = api.clone();
            action.run(async move {
                let p = client::reschedule(&api, pid, date).await?;
                on_plan.call(p);
                Ok(())
            });
        }
    };
    let save_template = {
        let api = api.clone();
        let category = String::new();
        move |name: String| {
            let api = api.clone();
            let category = category.clone();
            action.run(async move {
                let t = client::save_as_template(
                    &api,
                    pid,
                    &SaveAsTemplate { name, description: String::new(), category },
                )
                .await?;
                nav.push(format!("/planning/templates/{}", t.id));
                Ok(())
            });
        }
    };

    rsx! {
        Page {
            title: "Plan",
            subtitle: if plan.templates.is_empty() {
                format!("{} · {}", plan.project.code, plan.project.name)
            } else {
                format!("{} · {} · from {}", plan.project.code, plan.project.name, plan.templates.join(" + "))
            },
            commands: rsx! {
                Commands {
                    if work {
                        Button { primary: true, onclick: move |_| adding.toggle(), if adding() { "Cancel" } else { "Add task" } }
                    }
                    if manage {
                        Button { onclick: move |_| applying.toggle(), if empty_plan { "Use a template" } else { "Add a template" } }
                        Button { onclick: move |_| phases_open.toggle(), "Phases" }
                        InputButton { label: "Reschedule", confirm_label: "Move plan", input_type: "date",
                            placeholder: "New start".to_string(), busy: action.busy(), on_submit: reschedule }
                    }
                    if me.can_create_projects() && !plan.tasks.is_empty() {
                        InputButton { label: "Save as template", confirm_label: "Save",
                            placeholder: "Template name".to_string(), busy: action.busy(), on_submit: save_template }
                    }
                }
            },
            notices: rsx! {
                {action.error()}
                if late > 0 {
                    Banner { tone: Tone::Warn, message: format!("{} past due.", plural(late, "task is", "tasks are")) }
                }
            },
            if !empty_plan {
                Stats {
                    Stat { label: "Progress", value: format!("{pct}%  ({done}/{total})") }
                    Stat { label: "Started", value: plan.start.as_deref().map(short_date).unwrap_or_else(|| "—".into()), small: true }
                    Stat { label: "Finishes", value: finish.as_deref().map(short_date).unwrap_or_else(|| "—".into()), small: true }
                    Stat { label: "Open hours (est.)", value: format!("{open_hours} h"), small: true }
                }
                div { class: "progress", div { class: "progress-bar", style: "width:{pct}%" } }
            }
            if applying() || (empty_plan && manage) {
                ApplyTemplatePod { plan: plan.clone(), action, on_plan: move |p| { applying.set(false); on_plan.call(p); } }
            }
            if empty_plan && !manage {
                Pod { EmptyState { message: "No plan yet. A project manager can lay one out from a template." } }
            }
            if phases_open() {
                PhasesPod { plan: plan.clone(), action, on_plan, on_close: move |_| phases_open.set(false) }
            }
            if adding() {
                AddTaskPod { plan: plan.clone(), action, on_plan: move |p| { adding.set(false); on_plan.call(p); } }
            }
            if let Some(task) = picked {
                TaskEditor { key: "{task.id}", plan: plan.clone(), task, action, on_plan, on_close: move |_| selected.set(None) }
            }
            if !plan.tasks.is_empty() {
                div { class: "plan-toolbar",
                    div { class: "chips",
                        for v in View::ALL {
                            button { key: "{v.label()}", class: if view() == v { "chip active" } else { "chip" },
                                onclick: move |_| view.set(v), "{v.label()}" }
                        }
                    }
                    div { class: "chips",
                        button { class: if department().is_empty() { "chip active" } else { "chip" },
                            onclick: move |_| department.set(String::new()), "All departments" }
                        for d in departments.iter() {
                            {
                                let d2 = d.clone();
                                rsx! {
                                    button { key: "{d}", class: if department() == *d { "chip active" } else { "chip" },
                                        onclick: move |_| department.set(d2.clone()), "{d}" }
                                }
                            }
                        }
                        label { class: "inline-check",
                            input { r#type: "checkbox", checked: only_mine(), onchange: move |e| only_mine.set(e.checked()) }
                            "Only mine"
                        }
                    }
                }
                match view() {
                    View::Board => rsx! { Board { plan: plan.clone(), tasks: shown.clone(), selected: selected(), on_pick: move |id| selected.set(Some(id)) } },
                    View::List => rsx! { ListView { plan: plan.clone(), tasks: shown.clone(), action, on_plan, on_pick: move |id| selected.set(Some(id)) } },
                    View::People => rsx! { PeopleView { tasks: shown.clone(), directory_ready: directory.read().is_some(), on_pick: move |id| selected.set(Some(id)) } },
                    View::Timeline => rsx! { Timeline { plan: plan.clone(), tasks: shown.clone(), on_pick: move |id| selected.set(Some(id)) } },
                }
            }
        }
    }
}

/// Phases in board order, with "Other" last when some task has no phase.
fn columns(plan: &PlanDto, tasks: &[PlanTaskDto]) -> Vec<(String, String)> {
    let mut cols: Vec<(String, String)> = plan.phases.iter().map(|p| (p.key.clone(), p.name.clone())).collect();
    if tasks.iter().any(|t| !plan.phases.iter().any(|p| p.key == t.phase)) {
        cols.push((String::new(), "Other".into()));
    }
    cols
}

fn in_column(plan: &PlanDto, t: &PlanTaskDto, key: &str) -> bool {
    if key.is_empty() {
        !plan.phases.iter().any(|p| p.key == t.phase)
    } else {
        t.phase == key
    }
}

#[component]
fn Board(plan: PlanDto, tasks: Vec<PlanTaskDto>, selected: Option<NodeRef>, on_pick: EventHandler<NodeRef>) -> Element {
    let directory = use_directory();
    let cols = columns(&plan, &tasks);
    rsx! {
        div { class: "board",
            for (key, name) in cols.iter() {
                {
                    let here: Vec<&PlanTaskDto> = tasks.iter().filter(|t| in_column(&plan, t, key)).collect();
                    let finished = here.iter().filter(|t| t.done()).count();
                    rsx! {
                        div { key: "{key}-{name}", class: "board-col",
                            div { class: "board-col-head",
                                span { "{name}" }
                                span { class: "muted", "{finished}/{here.len()}" }
                            }
                            for t in here.iter() {
                                {
                                    let id = t.id;
                                    let mut class = String::from("card");
                                    if t.done() { class.push_str(" done"); }
                                    if t.late { class.push_str(" late"); }
                                    if selected == Some(id) { class.push_str(" picked"); }
                                    let ticks = t.checklist.iter().filter(|c| c.done).count();
                                    rsx! {
                                        div { key: "{id}", class: "{class}", onclick: move |_| on_pick.call(id),
                                            div { class: "card-title", "{t.name}" }
                                            div { class: "card-meta",
                                                DeptPill { name: t.department.clone() }
                                                {stage_badge(t.stage)}
                                            }
                                            div { class: "card-meta muted",
                                                span { match t.assignee { Some(a) => person_name(&directory, &a), None => "Unassigned".into() } }
                                                if let Some(d) = &t.due { span { class: if t.late { "late-text" } else { "" }, "due {short_date(d)}" } }
                                            }
                                            if !t.checklist.is_empty() || !t.waiting_on.is_empty() {
                                                div { class: "card-meta muted",
                                                    if !t.checklist.is_empty() { span { "☑ {ticks}/{t.checklist.len()}" } }
                                                    if !t.waiting_on.is_empty() && !t.done() { span { title: "Waiting on unfinished tasks", "⏳ waiting on {t.waiting_on.len()}" } }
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
        }
    }
}

#[component]
fn ListView(plan: PlanDto, tasks: Vec<PlanTaskDto>, action: Action, on_plan: EventHandler<PlanDto>, on_pick: EventHandler<NodeRef>) -> Element {
    let api = use_api();
    let work = plan.access.work;
    let cols = columns(&plan, &tasks);
    let send = move |id: NodeRef, edit: EditPlanTask| {
        let api = api.clone();
        action.run(async move {
            let p = client::edit_task(&api, id, &edit).await?;
            on_plan.call(p);
            Ok(())
        });
    };
    rsx! {
        Pod {
            div { class: "table-scroll",
                table { class: "plan-list",
                    thead {
                        tr { th { "" } th { "Task" } th { "Department" } th { "Assigned to" } th { "Stage" } th { "Start" } th { "Due" } th { class: "num", "Hours" } }
                    }
                    tbody {
                        for (key, name) in cols.iter() {
                            tr { key: "h-{key}-{name}", class: "phase-row", td { colspan: "8", "{name}" } }
                            for t in tasks.iter().filter(|t| in_column(&plan, t, key)) {
                                {
                                    let id = t.id;
                                    let (s1, s2, s3, s4) = (send.clone(), send.clone(), send.clone(), send.clone());
                                    rsx! {
                                        tr { key: "{id}", class: if t.late { "late" } else { "" },
                                            td { style: "width:28px",
                                                input { r#type: "checkbox", checked: t.done(), disabled: !work,
                                                    onchange: move |e: FormEvent| s1(id, EditPlanTask { stage: Some(if e.checked() { Stage::Done } else { Stage::Todo }), ..Default::default() }) }
                                            }
                                            td { class: "clickable-cell", onclick: move |_| on_pick.call(id),
                                                if t.done() { s { "{t.name}" } } else { "{t.name}" }
                                                if !t.waiting_on.is_empty() && !t.done() { span { class: "muted", " ⏳" } }
                                            }
                                            td { DeptPill { name: t.department.clone() } }
                                            td { style: "min-width:170px",
                                                PersonPicker { value: t.assignee, department: t.department.clone(), disabled: !work,
                                                    on_pick: move |p| s2(id, EditPlanTask { assignee: Some(p), ..Default::default() }) }
                                            }
                                            td {
                                                select { value: "{t.stage.id()}", disabled: !work,
                                                    onchange: move |e: FormEvent| if let Some(st) = Stage::from_id(&e.value()) { s3(id, EditPlanTask { stage: Some(st), ..Default::default() }) },
                                                    for st in Stage::ALL {
                                                        option { key: "{st.id()}", value: "{st.id()}", selected: st == t.stage, "{st.label()}" }
                                                    }
                                                }
                                            }
                                            td { class: "nowrap muted", if let Some(d) = &t.start { "{short_date(d)}" } }
                                            td { class: "nowrap",
                                                input { r#type: "date", class: if t.late { "late-text" } else { "" }, value: t.due.clone().unwrap_or_default(), disabled: !work,
                                                    onchange: move |e: FormEvent| { let v = e.value(); s4(id, EditPlanTask { due: Some((!v.is_empty()).then_some(v)), ..Default::default() }) } }
                                            }
                                            td { class: "num", if t.hours > 0 { "{t.hours}" } }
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
}

/// Who has what: open work and estimated hours per person.
#[component]
fn PeopleView(tasks: Vec<PlanTaskDto>, directory_ready: bool, on_pick: EventHandler<NodeRef>) -> Element {
    let _ = directory_ready;
    let directory = use_directory();
    let mut by: BTreeMap<String, (Option<NodeRef>, Vec<PlanTaskDto>)> = BTreeMap::new();
    for t in tasks.iter() {
        let name = match t.assignee {
            Some(a) => person_name(&directory, &a),
            None => "~ Unassigned".to_string(),
        };
        by.entry(name).or_insert((t.assignee, Vec::new())).1.push(t.clone());
    }
    rsx! {
        div { class: "people-grid",
            for (name, (_, list)) in by.iter() {
                {
                    let open: Vec<&PlanTaskDto> = list.iter().filter(|t| !t.done()).collect();
                    let hours: u32 = open.iter().map(|t| t.hours).sum();
                    let late = open.iter().filter(|t| t.late).count();
                    rsx! {
                        Pod { key: "{name}", title: name.trim_start_matches("~ ").to_string(),
                            note: format!("{} open · {hours} h estimated{}", open.len(), if late > 0 { format!(" · {late} late") } else { String::new() }),
                            if open.is_empty() { EmptyState { message: "All done." } }
                            for t in open.iter() {
                                {
                                    let id = t.id;
                                    rsx! {
                                        div { key: "{id}", class: if t.late { "person-task late" } else { "person-task" }, onclick: move |_| on_pick.call(id),
                                            span { "{t.name}" }
                                            DeptPill { name: t.department.clone() }
                                            if let Some(d) = &t.due { span { class: "muted nowrap", "{short_date(d)}" } }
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
}

/// A simple Gantt: one bar per task across the plan's working days.
#[component]
fn Timeline(plan: PlanDto, tasks: Vec<PlanTaskDto>, on_pick: EventHandler<NodeRef>) -> Element {
    let dated: Vec<&PlanTaskDto> = tasks.iter().filter(|t| t.start.is_some() && t.due.is_some()).collect();
    let first = dated.iter().filter_map(|t| t.start.as_deref().and_then(parse_date)).min();
    let last = dated.iter().filter_map(|t| t.due.as_deref().and_then(parse_date)).max();
    let (Some(first), Some(last)) = (first, last) else {
        return rsx! { Pod { EmptyState { message: "No dated tasks to draw." } } };
    };
    let span = (workdays_between(first, last) + 1).max(1) as f64;
    let pos = |d: &str| parse_date(d).map(|d| workdays_between(first, d) as f64 / span * 100.0).unwrap_or(0.0);
    let today_at = parse_date(&today()).filter(|t| *t >= first && *t <= last).map(|t| workdays_between(first, t) as f64 / span * 100.0);
    let cols = columns(&plan, &tasks);
    rsx! {
        Pod { note: format!("{} to {} · {} working days", short_date(&suite_plan::schedule::fmt_date(first)), short_date(&suite_plan::schedule::fmt_date(last)), span as i64),
            div { class: "timeline",
                for (key, name) in cols.iter() {
                    div { key: "h-{key}-{name}", class: "timeline-phase", "{name}" }
                    for t in dated.iter().filter(|t| in_column(&plan, t, key)) {
                        {
                            let id = t.id;
                            let left = pos(t.start.as_deref().unwrap_or_default());
                            let width = (pos(t.due.as_deref().unwrap_or_default()) - left + 100.0 / span).max(0.8);
                            let mut class = format!("timeline-bar dept-bg {}", crate::widgets::dept_class(&t.department));
                            if t.done() { class.push_str(" done"); }
                            if t.late { class.push_str(" late"); }
                            rsx! {
                                div { key: "{id}", class: "timeline-row", onclick: move |_| on_pick.call(id),
                                    div { class: "timeline-label", title: "{t.name}", "{t.name}" }
                                    div { class: "timeline-track",
                                        if let Some(at) = today_at { div { class: "timeline-today", style: "left:{at:.2}%" } }
                                        div { class: "{class}", style: "left:{left:.2}%;width:{width:.2}%",
                                            title: format!("{} – {}", short_date(t.start.as_deref().unwrap_or_default()), short_date(t.due.as_deref().unwrap_or_default())) }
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

#[component]
fn ApplyTemplatePod(plan: PlanDto, action: Action, on_plan: EventHandler<PlanDto>) -> Element {
    let api = use_api();
    let templates = use_get::<Vec<TemplateDto>>(|| client::templates(false));
    let mut picked = use_signal(String::new);
    let start_default = plan.start.clone().unwrap_or_else(today);
    let mut start = use_signal(move || start_default.clone());
    let pid = plan.project.id;
    let apply = move |_| {
        let api = api.clone();
        let Ok(template) = picked().parse::<NodeRef>() else {
            return action.fail("Pick a template.");
        };
        let start = start();
        action.run(async move {
            let p = client::apply_template(&api, pid, &ApplyTemplate { template, start: Some(start), leads: vec![] }).await?;
            on_plan.call(p);
            Ok(())
        });
    };
    rsx! {
        Pod { title: if plan.tasks.is_empty() { "Lay out this project from a template" } else { "Add a template's tasks" },
            note: "Phases with the same name are shared. Assign people afterwards in the List or People view.".to_string(),
            Fields {
                Field { label: "Template",
                    select { value: "{picked}", onchange: move |e| picked.set(e.value()),
                        option { value: "", "Select a template…" }
                        if let Some(Ok(list)) = &*templates.read() {
                            for t in list.iter() {
                                option { key: "{t.id}", value: "{t.id}", "{t.body.name} ({t.body.tasks.len()} tasks)" }
                            }
                        }
                    }
                }
                Field { label: "Start", style: "max-width:200px",
                    input { r#type: "date", value: "{start}", oninput: move |e| start.set(e.value()) }
                }
            }
            Commands { Button { primary: true, busy: action.busy(), onclick: apply, "Add tasks" } }
        }
    }
}

#[component]
fn AddTaskPod(plan: PlanDto, action: Action, on_plan: EventHandler<PlanDto>) -> Element {
    let api = use_api();
    let mut name = use_signal(String::new);
    let first_phase = plan.phases.first().map(|p| p.key.clone()).unwrap_or_default();
    let mut phase = use_signal(move || first_phase.clone());
    let mut department = use_signal(|| "Engineering".to_string());
    let mut assignee = use_signal(|| None::<NodeRef>);
    let mut due = use_signal(String::new);
    let pid = plan.project.id;
    let add = move |_| {
        let api = api.clone();
        let body = NewPlanTask {
            name: name(),
            phase: phase(),
            department: department(),
            assignee: assignee(),
            due: Some(due()).filter(|d| !d.is_empty()),
            start: Some(due()).filter(|d| !d.is_empty()),
            ..Default::default()
        };
        if body.name.trim().is_empty() {
            return action.fail("Give the task a name.");
        }
        action.run(async move {
            let p = client::add_task(&api, pid, &body).await?;
            name.set(String::new());
            on_plan.call(p);
            Ok(())
        });
    };
    rsx! {
        Pod { title: "Add a task",
            Fields {
                Field { label: "Task", input { value: "{name}", oninput: move |e| name.set(e.value()) } }
                Field { label: "Phase",
                    select { value: "{phase}", onchange: move |e| phase.set(e.value()),
                        option { value: "", "Other" }
                        for ph in plan.phases.iter() { option { key: "{ph.key}", value: "{ph.key}", selected: ph.key == phase(), "{ph.name}" } }
                    }
                }
                Field { label: "Department",
                    crate::widgets::DepartmentInput { value: department(), on_change: move |v| department.set(v) }
                }
                Field { label: "Assigned to",
                    PersonPicker { value: assignee(), department: department(), on_pick: move |p| assignee.set(p) }
                }
                Field { label: "Due", style: "max-width:180px",
                    input { r#type: "date", value: "{due}", oninput: move |e| due.set(e.value()) }
                }
            }
            Commands { Button { primary: true, busy: action.busy(), onclick: add, "Add" } }
        }
    }
}

#[component]
fn PhasesPod(plan: PlanDto, action: Action, on_plan: EventHandler<PlanDto>, on_close: EventHandler<()>) -> Element {
    let api = use_api();
    let initial = plan.phases.clone();
    let mut phases = use_signal(move || initial.clone());
    let pid = plan.project.id;
    let save = move |_| {
        let api = api.clone();
        let list = phases();
        action.run(async move {
            let p = client::set_phases(&api, pid, list).await?;
            on_plan.call(p);
            on_close.call(());
            Ok(())
        });
    };
    let list = phases();
    let last = list.len().saturating_sub(1);
    rsx! {
        Pod { title: "Phases", note: "Rename, reorder or add the board's columns. A phase must be empty to remove it.".to_string(),
            table { tbody {
                for (i, ph) in list.iter().enumerate() {
                    {
                        let used = plan.tasks.iter().filter(|t| t.phase == ph.key && !ph.key.is_empty()).count();
                        rsx! {
                            tr { key: "{i}-{ph.key}",
                                td { input { value: "{ph.name}", oninput: move |e| phases.with_mut(|p| p[i].name = e.value()) } }
                                td { class: "muted nowrap", "{used} tasks" }
                                td { class: "nowrap right",
                                    Button { small: true, disabled: i == 0, onclick: move |_| phases.with_mut(|p| p.swap(i, i - 1)), "▲" }
                                    Button { small: true, disabled: i == last, onclick: move |_| phases.with_mut(|p| p.swap(i, i + 1)), "▼" }
                                    Button { small: true, danger: true, disabled: used > 0, onclick: move |_| phases.with_mut(|p| { p.remove(i); }), "Remove" }
                                }
                            }
                        }
                    }
                }
            } }
            Commands {
                Button { onclick: move |_| phases.with_mut(|p| p.push(Phase::new("", "New phase"))), "Add phase" }
                Button { primary: true, busy: action.busy(), onclick: save, "Save phases" }
                Button { onclick: move |_| on_close.call(()), "Cancel" }
            }
        }
    }
}
