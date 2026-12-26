//! A project's plan: board (one column per phase), list, people (who has
//! what) and timeline views over the same tasks, plus the panel that edits
//! the picked task.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    Action, Banner, Button, Commands, EmptyState, EngineerInput, Field, Fields, InputButton, Page,
    Pod, Stat, Stats, Tone, hours_minutes, person_name, show, today, use_action, use_api,
    use_directory, use_get, use_principal,
};
use suite_plan::client;
use suite_plan::dto::{
    ApplyTemplate, EditPlanTask, NewPlanTask, Phase, PlanDto, PlanTaskDto, SaveAsTemplate, Stage,
    TemplateDto, department_rank,
};
use suite_plan::schedule::{parse_date, workdays_between};

use crate::task_editor::TaskEditor;
use crate::timer::{TimerButtons, use_timer, use_timer_controls, use_timer_version};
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
    // Reload when the timer saves time, so card totals catch up.
    let version = use_timer_version();
    let loaded = use_get::<PlanDto>(move || {
        let _ = version();
        client::plan(id())
    });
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
    ses_ui::use_picked(selected());
    let mut department = use_signal(String::new);
    let mut only_mine = use_signal(|| false);
    let mut adding = use_signal(|| false);
    // The phase the "Add a task" form starts on (set from a column's menu).
    let mut add_phase = use_signal(|| None::<String>);
    let mut applying = use_signal(|| false);
    let mut phases_open = use_signal(|| false);
    let mut leads_open = use_signal(|| false);
    let mut updating = use_signal(|| None::<u32>);

    let manage = plan.access.manage;
    let work = plan.access.work;
    let (done, total) = plan.progress();
    let late = plan.tasks.iter().filter(|t| t.late).count();
    let early = plan.tasks.iter().filter(|t| t.done_early().is_some()).count();
    let lost: usize = plan.tasks.iter().map(|t| t.lost_links().count()).sum();
    let changed = plan.tasks.iter().filter(|t| !t.flow.changed.is_empty()).count();
    let finish = plan.tasks.iter().filter_map(|t| t.due.clone()).max();
    let open_hours: u32 = plan
        .tasks
        .iter()
        .filter(|t| !t.done())
        .map(|t| t.hours)
        .sum();
    let pct = (done * 100).checked_div(total).unwrap_or(0);
    let mut departments: Vec<String> = plan
        .tasks
        .iter()
        .map(|t| t.department.clone())
        .filter(|d| !d.is_empty())
        .collect();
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
    let revision = plan.revision;

    let reschedule = {
        let api = api.clone();
        move |date: String| {
            let api = api.clone();
            action.run(async move {
                let p = client::reschedule(&api, pid, revision, date).await?;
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
                    &SaveAsTemplate {
                        name,
                        description: String::new(),
                        category,
                        ..Default::default()
                    },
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
                        Button { primary: true, icon: if adding() { "close" } else { "plus" }, onclick: move |_| adding.toggle(), if adding() { "Cancel" } else { "Add task" } }
                    }
                    if manage {
                        Button { icon: "template", onclick: move |_| applying.toggle(), if empty_plan { "Use a template" } else { "Add a template" } }
                        Button { icon: "calendar", onclick: move |_| phases_open.toggle(), "Phases" }
                        if !empty_plan { Button { icon: "person", onclick: move |_| leads_open.toggle(), "Leads" } }
                        InputButton { label: "Reschedule", icon: "clock", confirm_label: "Move plan", input_type: "date",
                            placeholder: "New start".to_string(), busy: action.busy(), on_submit: reschedule }
                    }
                    if me.can_create_projects() && !plan.tasks.is_empty() {
                        InputButton { label: "Save as template", icon: "copy", confirm_label: "Save",
                            placeholder: "Template name".to_string(), busy: action.busy(), on_submit: save_template }
                    }
                }
            },
            notices: rsx! {
                {action.error()}
                for r in plan.runs.iter().filter(|r| r.newer.is_some()) {
                    {
                        let run = r.run;
                        let newer = r.newer.unwrap_or_default();
                        rsx! {
                            div { key: "{run}", class: "flow-notice",
                                Banner { tone: if r.required { Tone::Warn } else { Tone::Info },
                                    message: if r.required {
                                        format!("The company asks jobs to move to the newest \"{}\" (version {newer}; this job is on {}).", r.name, r.version)
                                    } else {
                                        format!("\"{}\" has a newer version ({newer}; this job is on {}).", r.name, r.version)
                                    } }
                                if manage { Button { small: true, onclick: move |_| updating.set(Some(run)), "See what changes" } }
                            }
                        }
                    }
                }
                if changed > 0 {
                    Banner { tone: Tone::Warn, message: format!("{} finished on something that has changed since. Look for “changed since” on the board.", plural(changed, "step was", "steps were")) }
                }
                if early > 0 {
                    Banner { tone: Tone::Warn, message: format!("{} marked done before the work it waits on. Look for “early” on the board.", plural(early, "task was", "tasks were")) }
                }
                if lost > 0 {
                    Banner { tone: Tone::Warn, message: format!("{} deleted in another suite. Open the marked cards to see which.", plural(lost, "linked item was", "linked items were")) }
                }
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
            if let Some(run) = updating() {
                crate::flow::RunUpdatePod { key: "{run}", plan: plan.clone(), run, action, on_plan, on_close: move |_| updating.set(None) }
            }
            if leads_open() {
                crate::flow::LeadsPod { plan: plan.clone(), action, on_plan, on_close: move |_| leads_open.set(false) }
            }
            if phases_open() {
                PhasesPod { plan: plan.clone(), action, on_plan, on_close: move |_| phases_open.set(false) }
            }
            if adding() {
                AddTaskPod { key: "{add_phase():?}", plan: plan.clone(), phase: add_phase(), action, on_plan: move |p| { adding.set(false); add_phase.set(None); on_plan.call(p); } }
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
                crate::flow::Offers { plan: plan.clone(), action, on_plan }
                match view() {
                    View::Board => rsx! { Board { plan: plan.clone(), tasks: shown.clone(), selected: selected(), action, on_plan,
                        on_pick: move |id| selected.set(Some(id)),
                        on_details: move |phase: String| { add_phase.set(Some(phase)); adding.set(true); } } },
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
    let mut cols: Vec<(String, String)> = plan
        .phases
        .iter()
        .map(|p| (p.key.clone(), p.name.clone()))
        .collect();
    if tasks
        .iter()
        .any(|t| !plan.phases.iter().any(|p| p.key == t.phase))
    {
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

/// What a right-click opened, and where.
#[derive(Clone, PartialEq)]
enum MenuFor {
    Column { key: String, name: String },
    Card(NodeRef),
}

#[derive(Clone, PartialEq)]
struct Menu {
    x: f64,
    y: f64,
    target: MenuFor,
}

/// The department most cards in a column belong to, for a quick-added card.
fn usual_department(tasks: &[&PlanTaskDto]) -> String {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for t in tasks {
        if !t.department.is_empty() {
            *count.entry(t.department.as_str()).or_default() += 1;
        }
    }
    count
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(d, _)| d.to_string())
        .unwrap_or_else(|| "Engineering".into())
}

#[component]
fn Board(
    plan: PlanDto,
    tasks: Vec<PlanTaskDto>,
    selected: Option<NodeRef>,
    action: Action,
    on_plan: EventHandler<PlanDto>,
    on_pick: EventHandler<NodeRef>,
    on_details: EventHandler<String>,
) -> Element {
    let directory = use_directory();
    let me = use_principal();
    let api = use_api();
    let timer = use_timer();
    let controls = use_timer_controls();
    let cols = columns(&plan, &tasks);
    let work = plan.access.work;
    let manage = plan.access.manage;
    let pid = plan.project.id;
    // The column whose quick-add box is open, its text, and the open menu.
    let mut adding_to = use_signal(|| None::<String>);
    let mut draft = use_signal(String::new);
    let mut menu = use_signal(|| None::<Menu>);
    let mut renaming = use_signal(|| None::<String>);
    let mut new_name = use_signal(String::new);

    let add_card = {
        let api = api.clone();
        move |phase: String, department: String| {
            let name = draft().trim().to_string();
            if name.is_empty() {
                return;
            }
            let api = api.clone();
            action.run(async move {
                let p = client::add_task(
                    &api,
                    pid,
                    &NewPlanTask {
                        name,
                        phase,
                        department,
                        ..Default::default()
                    },
                )
                .await?;
                draft.set(String::new());
                on_plan.call(p);
                Ok(())
            });
        }
    };
    let phases_now = plan.phases.clone();
    let revision = plan.revision;
    let save_phases = {
        let api = api.clone();
        move |list: Vec<Phase>, then_rename_new: bool| {
            let api = api.clone();
            let before: Vec<String> = phases_now.iter().map(|p| p.key.clone()).collect();
            action.run(async move {
                let p = client::set_phases(&api, pid, revision, list).await?;
                if then_rename_new
                    && let Some(fresh) = p.phases.iter().find(|ph| !before.contains(&ph.key))
                {
                    new_name.set(fresh.name.clone());
                    renaming.set(Some(fresh.key.clone()));
                } else {
                    renaming.set(None);
                }
                on_plan.call(p);
                Ok(())
            });
        }
    };
    let send_edit = {
        let api = api.clone();
        move |id: NodeRef, edit: EditPlanTask| {
            let api = api.clone();
            action.queue(async move {
                let p = client::edit_task(&api, id, &edit).await?;
                on_plan.call(p);
                Ok(())
            });
        }
    };

    let menu_now = menu();
    let menu_el = match &menu_now {
        None => rsx! {},
        Some(m) => {
            // Keep the menu on screen near the window's right and bottom edges.
            let style = format!(
                "left:min({}px, calc(100vw - 240px)); top:min({}px, calc(100vh - 240px))",
                m.x, m.y
            );
            match &m.target {
                MenuFor::Column { key, name } => {
                    let (k1, k2, k3, k4) = (key.clone(), key.clone(), key.clone(), key.clone());
                    let name = name.clone();
                    let phases = plan.phases.clone();
                    let sp = save_phases.clone();
                    let is_phase = !key.is_empty();
                    rsx! {
                        div { class: "ctx-menu", style: "{style}",
                            div { class: "ctx-title", "{name}" }
                            if work {
                                button { onclick: move |_| { draft.set(String::new()); adding_to.set(Some(k1.clone())); menu.set(None); }, "Add card" }
                                button { onclick: move |_| { on_details.call(k2.clone()); menu.set(None); }, "Add card with details…" }
                            }
                            if manage && is_phase {
                                div { class: "ctx-sep" }
                                button { onclick: move |_| { new_name.set(name.clone()); renaming.set(Some(k3.clone())); menu.set(None); }, "Rename phase" }
                                button {
                                    onclick: move |_| {
                                        let mut list = phases.clone();
                                        let at = list.iter().position(|p| p.key == k4).map(|i| i + 1).unwrap_or(list.len());
                                        list.insert(at, Phase::new("", "New phase"));
                                        sp(list, true);
                                        menu.set(None);
                                    },
                                    "Add a phase after this one"
                                }
                            }
                            if !work {
                                div { class: "ctx-note muted", "Only project members can add cards." }
                            }
                        }
                    }
                }
                MenuFor::Card(id) => {
                    let id = *id;
                    match plan.task(id).cloned() {
                        None => rsx! {},
                        Some(t) => {
                            let mine = timer().on(id, None).cloned();
                            let (c1, c2, c3) =
                                (controls.clone(), controls.clone(), controls.clone());
                            let (e1, e2) = (send_edit.clone(), send_edit.clone());
                            let next = match t.stage {
                                Stage::Todo => Some(Stage::Doing),
                                Stage::Doing => Some(Stage::Review),
                                Stage::Review => Some(Stage::Done),
                                Stage::Done => None,
                            };
                            let tag = suite_plan::next::tag(&t);
                            let facts = suite_plan::next::facts(&t, &tag.item);
                            let billable = t.billable;
                            let me_id = me.person;
                            rsx! {
                                div { class: "ctx-menu", style: "{style}",
                                    div { class: "ctx-title", "{t.name}" }
                                    button { onclick: move |_| { on_pick.call(id); menu.set(None); }, "Open" }
                                    if work {
                                        match &mine {
                                            Some(m) if m.running => rsx! {
                                                button { onclick: move |_| { c1.pause(); menu.set(None); }, "Take a break" }
                                                button { onclick: move |_| { c2.stop(None); menu.set(None); }, "Stop timer and save" }
                                            },
                                            Some(_) => rsx! {
                                                button { onclick: move |_| { c1.resume(); menu.set(None); }, "Back to work" }
                                                button { onclick: move |_| { c2.stop(None); menu.set(None); }, "Stop timer and save" }
                                            },
                                            None => rsx! {
                                                button { onclick: move |_| { c3.start(id, tag.clone(), billable, facts); menu.set(None); }, "Start timer" }
                                            },
                                        }
                                        div { class: "ctx-sep" }
                                        if let Some(n) = next {
                                            button { onclick: move |_| { e1(id, EditPlanTask { stage: Some(n), ..Default::default() }); menu.set(None); }, "Move to {n.label()}" }
                                        }
                                        if t.assignee != Some(me_id) {
                                            button { onclick: move |_| { e2(id, EditPlanTask { assignee: Some(Some(me_id)), ..Default::default() }); menu.set(None); }, "Assign to me" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    };

    rsx! {
        if menu_now.is_some() {
            div { class: "ctx-backdrop",
                onclick: move |_| menu.set(None),
                oncontextmenu: move |e: MouseEvent| { e.prevent_default(); menu.set(None); },
            }
            {menu_el}
        }
        div { class: "board",
            for (key, name) in cols.iter() {
                {
                    let here: Vec<&PlanTaskDto> = tasks.iter().filter(|t| in_column(&plan, t, key)).collect();
                    let needed = here.iter().filter(|t| t.flow.needed).count();
                    let finished = here.iter().filter(|t| t.flow.needed && t.done()).count();
                    let logged: u32 = here.iter().map(|t| t.time.minutes).sum();
                    let dept = usual_department(&here);
                    let (k_menu, n_menu) = (key.clone(), name.clone());
                    let k_plus = key.clone();
                    let open_here = adding_to() == Some(key.clone());
                    let is_renaming = renaming() == Some(key.clone()) && !key.is_empty();
                    let add = add_card.clone();
                    let add2 = add_card.clone();
                    let (k_add, d_add) = (key.clone(), dept.clone());
                    let (k_add2, d_add2) = (key.clone(), dept.clone());
                    let k_ren = key.clone();
                    let phases = plan.phases.clone();
                    let sp = save_phases.clone();
                    rsx! {
                        div { key: "{key}-{name}", class: "board-col",
                            oncontextmenu: move |e: MouseEvent| {
                                e.prevent_default();
                                let c = e.client_coordinates();
                                menu.set(Some(Menu { x: c.x, y: c.y, target: MenuFor::Column { key: k_menu.clone(), name: n_menu.clone() } }));
                            },
                            div { class: "board-col-head",
                                if is_renaming {
                                    EngineerInput { compact: true, text: new_name(), autofocus: true,
                                        on_text: move |t: String| new_name.set(t),
                                        on_enter: move |_| {
                                            let mut list = phases.clone();
                                            if let Some(p) = list.iter_mut().find(|p| p.key == k_ren) { p.name = new_name(); }
                                            sp(list, false);
                                        },
                                        on_escape: move |_| renaming.set(None) }
                                } else {
                                    span { class: "board-col-name", "{name}" }
                                }
                                span { class: "board-col-tools",
                                    if logged > 0 { span { class: "muted", title: "Time logged in this phase", "{hours_minutes(logged)}" } }
                                    span { class: "muted", "{finished}/{needed}" }
                                    if work {
                                        button { class: "tbtn plus", title: "Add a card to {name}",
                                            onclick: move |_| {
                                                if adding_to() == Some(k_plus.clone()) {
                                                    adding_to.set(None);
                                                } else {
                                                    draft.set(String::new());
                                                    adding_to.set(Some(k_plus.clone()));
                                                }
                                            },
                                            "+"
                                        }
                                    }
                                }
                            }
                            if open_here {
                                div { class: "quick-add",
                                    EngineerInput { compact: true, placeholder: "Card name, then Enter", text: draft(), autofocus: true,
                                        on_text: move |t: String| draft.set(t),
                                        on_enter: move |_| add(k_add.clone(), d_add.clone()),
                                        on_escape: move |_| adding_to.set(None) }
                                    div { class: "quick-add-row",
                                        span { class: "muted", "{dept}" }
                                        Button { small: true, primary: true, busy: action.busy(), onclick: move |_| add2(k_add2.clone(), d_add2.clone()), "Add" }
                                        Button { small: true, onclick: move |_| adding_to.set(None), "Done" }
                                    }
                                }
                            }
                            for t in here.iter() {
                                {
                                    let id = t.id;
                                    let mut class = String::from("card");
                                    if t.done() { class.push_str(" done"); }
                                    if t.late { class.push_str(" late"); }
                                    if !t.flow.needed || t.flow.retired { class.push_str(" aside"); }
                                    if selected == Some(id) { class.push_str(" picked"); }
                                    let mine = timer().on(id, None).is_some();
                                    if mine { class.push_str(" timing"); }
                                    let others: Vec<String> = t.timers.iter().filter(|x| x.person != me.person).map(|x| person_name(&directory, &x.person)).collect();
                                    let ticks = t.checklist.iter().filter(|c| c.done).count();
                                    // Starting from the board times the next open step.
                                    let tag = suite_plan::next::tag(t);
                                    let facts = suite_plan::next::facts(t, &tag.item);
                                    let over = t.hours > 0 && t.time.minutes > t.hours * 60;
                                    rsx! {
                                        div { key: "{id}", class: "{class}", onclick: move |_| on_pick.call(id),
                                            oncontextmenu: move |e: MouseEvent| {
                                                e.prevent_default();
                                                e.stop_propagation();
                                                let c = e.client_coordinates();
                                                menu.set(Some(Menu { x: c.x, y: c.y, target: MenuFor::Card(id) }));
                                            },
                                            div { class: "card-title", "{t.name}" }
                                            div { class: "card-meta",
                                                DeptPill { name: t.department.clone() }
                                                {stage_badge(t.stage)}
                                            }
                                            div { class: "card-meta muted",
                                                span { match t.assignee { Some(a) => person_name(&directory, &a), None => "Unassigned".into() } }
                                                if let Some(d) = &t.due { span { class: if t.late { "late-text" } else { "" }, "due {short_date(d)}" } }
                                            }
                                            if !t.about.is_empty() {
                                                div { class: "card-meta muted card-about", title: "What this task is about",
                                                    for a in t.about.iter() {
                                                        span { key: "{a.key}", class: if a.node.is_none() { "late-text" } else { "" },
                                                            if a.node.is_none() { "✕ {a.name} (deleted)" } else { "↗ {a.name}" } }
                                                    }
                                                }
                                            }
                                            crate::flow::FlowFace { task: (*t).clone() }
                                            if let Some(why) = t.done_early() {
                                                div { class: "card-meta late-text", title: "{why}", "early: {why}" }
                                            }
                                            if !t.checklist.is_empty() || !t.waiting_on.is_empty() {
                                                div { class: "card-meta muted",
                                                    if !t.checklist.is_empty() { span { "☑ {ticks}/{t.checklist.len()}" } }
                                                    if !t.waiting_on.is_empty() && !t.done() { span { title: "Waiting on unfinished tasks", "⏳ waiting on {t.waiting_on.len()}" } }
                                                }
                                            }
                                            div { class: "card-meta card-clock",
                                                span { class: if over { "muted late-text" } else { "muted" },
                                                    title: "Time logged / estimate",
                                                    if t.time.minutes > 0 {
                                                        "⏱ {hours_minutes(t.time.minutes)}"
                                                        if t.hours > 0 { " / {t.hours}h" }
                                                    } else if t.hours > 0 {
                                                        "{t.hours}h est."
                                                    }
                                                    if !t.billable { span { class: "nb", title: "Non-billable by default", " · NB" } }
                                                }
                                                if !others.is_empty() { span { class: "live-dot", title: "Timing this card now", "● {others.join(\", \")}" } }
                                                if work && !t.done() {
                                                    TimerButtons { task: id, tag, billable: t.billable, compact: true, any_step: true, facts }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if work && !open_here {
                                {
                                    let k = key.clone();
                                    rsx! {
                                        button { class: "board-add", onclick: move |_| { draft.set(String::new()); adding_to.set(Some(k.clone())); }, "+ Add a card" }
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
fn ListView(
    plan: PlanDto,
    tasks: Vec<PlanTaskDto>,
    action: Action,
    on_plan: EventHandler<PlanDto>,
    on_pick: EventHandler<NodeRef>,
) -> Element {
    let api = use_api();
    let work = plan.access.work;
    let cols = columns(&plan, &tasks);
    let send = move |id: NodeRef, edit: EditPlanTask| {
        let api = api.clone();
        action.queue(async move {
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
                                                EngineerInput { compact: true, kind: "date", class: if t.late { "late-text" } else { "" }, text: t.due.clone().unwrap_or_default(), disabled: !work, live: false,
                                                    on_text: move |v: String| s4(id, EditPlanTask { due: Some((!v.is_empty()).then_some(v)), ..Default::default() }) }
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
fn PeopleView(
    tasks: Vec<PlanTaskDto>,
    directory_ready: bool,
    on_pick: EventHandler<NodeRef>,
) -> Element {
    let _ = directory_ready;
    let directory = use_directory();
    let mut by: BTreeMap<String, (Option<NodeRef>, Vec<PlanTaskDto>)> = BTreeMap::new();
    for t in tasks.iter() {
        let name = match t.assignee {
            Some(a) => person_name(&directory, &a),
            None => "~ Unassigned".to_string(),
        };
        by.entry(name)
            .or_insert((t.assignee, Vec::new()))
            .1
            .push(t.clone());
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
    let dated: Vec<&PlanTaskDto> = tasks
        .iter()
        .filter(|t| t.start.is_some() && t.due.is_some())
        .collect();
    let first = dated
        .iter()
        .filter_map(|t| t.start.as_deref().and_then(parse_date))
        .min();
    let last = dated
        .iter()
        .filter_map(|t| t.due.as_deref().and_then(parse_date))
        .max();
    let (Some(first), Some(last)) = (first, last) else {
        return rsx! { Pod { EmptyState { message: "No dated tasks to draw." } } };
    };
    let span = (workdays_between(first, last) + 1).max(1) as f64;
    let pos = |d: &str| {
        parse_date(d)
            .map(|d| workdays_between(first, d) as f64 / span * 100.0)
            .unwrap_or(0.0)
    };
    let today_at = parse_date(&today())
        .filter(|t| *t >= first && *t <= last)
        .map(|t| workdays_between(first, t) as f64 / span * 100.0);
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
            let p = client::apply_template(
                &api,
                pid,
                &ApplyTemplate {
                    template,
                    start: Some(start),
                    leads: vec![],
                },
            )
            .await?;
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
                    EngineerInput { compact: true, kind: "date", text: start(), on_text: move |t: String| start.set(t) }
                }
            }
            Commands { Button { primary: true, busy: action.busy(), onclick: apply, "Add tasks" } }
        }
    }
}

#[component]
fn AddTaskPod(
    plan: PlanDto,
    phase: Option<String>,
    action: Action,
    on_plan: EventHandler<PlanDto>,
) -> Element {
    let api = use_api();
    let mut name = use_signal(String::new);
    let first_phase = phase.unwrap_or_else(|| {
        plan.phases
            .first()
            .map(|p| p.key.clone())
            .unwrap_or_default()
    });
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
                Field { label: "Task", EngineerInput { compact: true, text: name(), on_text: move |t: String| name.set(t) } }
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
                    EngineerInput { compact: true, kind: "date", text: due(), on_text: move |t: String| due.set(t) }
                }
            }
            Commands { Button { primary: true, busy: action.busy(), onclick: add, "Add" } }
        }
    }
}

#[component]
fn PhasesPod(
    plan: PlanDto,
    action: Action,
    on_plan: EventHandler<PlanDto>,
    on_close: EventHandler<()>,
) -> Element {
    let api = use_api();
    let initial = plan.phases.clone();
    let mut phases = use_signal(move || initial.clone());
    let pid = plan.project.id;
    // The version these names were read at, not whatever the plan is at now.
    let read_at = plan.revision;
    let revision = use_signal(move || read_at);
    let save = move |_| {
        let api = api.clone();
        let list = phases();
        action.run(async move {
            let p = client::set_phases(&api, pid, revision(), list).await?;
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
                                td { EngineerInput { compact: true, text: ph.name.clone(), on_text: move |t: String| phases.with_mut(|p| p[i].name = t) } }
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
