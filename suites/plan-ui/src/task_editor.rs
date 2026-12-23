//! The panel that opens when you pick a task on a plan. Every change is sent
//! as you make it, so there is no Save button to forget.

use dioxus::prelude::*;
use ses_ports::fmt::local_date;
use ses_ports::{EditTimer, NodeRef, WorkTag};
use ses_ui::{
    Action, Banner, Button, Commands, ConfirmButton, EngineerInput, Field, Fields, Pod, Tone, hours_minutes,
    person_name, use_api, use_directory, use_get, use_principal,
};
use suite_plan::client;
use suite_plan::dto::{CheckItem, DEPARTMENTS, EditPlanTask, PlanDto, PlanTaskDto, Stage};
use suite_plan::schedule::{parse_date, workdays_between};

use crate::time_log::TimeLog;
use crate::timer::{
    RATE_CLASSES, TimerButtons, local_offset_minutes, use_timer, use_timer_controls,
};
use crate::widgets::{DepartmentInput, PersonPicker, short_date};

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
    let revision = task.revision;
    let can_work = plan.access.work;
    let mut new_item = use_signal(String::new);

    // Send one change; the server answers with the whole plan.
    let send = {
        let api = api.clone();
        move |edit: EditPlanTask| {
            let api = api.clone();
            // A list goes back whole, so it must be the list we were shown.
            let whole_list = edit.checklist.is_some() || edit.depends_on.is_some();
            action.queue(async move {
                let plan = if whole_list {
                    client::edit_task_at(&api, id, revision, &edit).await?
                } else {
                    client::edit_task(&api, id, &edit).await?
                };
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
    let classes = rate_classes(&task.rate_class);
    let timer = use_timer();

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
            crate::flow::StepPanel { plan: plan.clone(), task: task.clone(), action, on_plan }
            CardTimePanel { plan: plan.clone(), task: task.clone(), action, on_plan }
            div { class: "stage-picker",
                for st in Stage::ALL {
                    button {
                        key: "{st.id()}",
                        class: if st == task.stage { "chip active" } else { "chip" },
                        // An approval is given above, not by moving the card.
                        disabled: !can_work || (st == Stage::Done && task.flow.needed && task.flow.rule.gate.is_some()),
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
                    EngineerInput { compact: true, text: task.name.clone(), disabled: !can_work, live: false,
                        on_text: move |t: String| s2(EditPlanTask { name: Some(t), ..Default::default() }) }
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
                    EngineerInput { compact: true, kind: "date", text: task.start.clone().unwrap_or_default(), disabled: !can_work, live: false,
                        on_text: move |v: String| {
                            s6(EditPlanTask { start: Some((!v.is_empty()).then_some(v)), ..Default::default() })
                        } }
                }
                Field { label: "Due",
                    EngineerInput { compact: true, kind: "date", text: task.due.clone().unwrap_or_default(), disabled: !can_work, live: false,
                        on_text: move |v: String| {
                            s7(EditPlanTask { due: Some((!v.is_empty()).then_some(v)), ..Default::default() })
                        } }
                }
                Field { label: "Estimate (h)", style: "max-width:120px",
                    EngineerInput { compact: true, unit: "h", integer: true, value: Some(task.hours as f64), disabled: !can_work, live: false,
                        on_value: move |v: Option<f64>| {
                            // Whole hours (the plan stores u32): `2.5` is refused with a
                            // red note instead of quietly becoming 0.
                            let h = v.unwrap_or(0.0).max(0.0) as u32;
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
            if !task.about.is_empty() {
                Field { label: "About",
                    div { class: "chips",
                        for a in task.about.iter() {
                            {
                                let api = api.clone();
                                let key = a.key.clone();
                                let gone = a.node.is_none();
                                rsx! {
                                    span { key: "{a.key}", class: if gone { "chip late-text" } else { "chip" },
                                        title: if gone { "This item was deleted. Clear the link once you have dealt with it." } else { "Drawn in the node editor" },
                                        "{a.name}"
                                        if gone { " (deleted)" }
                                        if can_work {
                                            button { class: "chip-x",
                                                onclick: move |_| {
                                                    let (api, key) = (api.clone(), key.clone());
                                                    action.run(async move {
                                                        on_plan.call(client::unlink_about(&api, id, &key).await?);
                                                        Ok(())
                                                    });
                                                },
                                                "×"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(why) = task.done_early() {
                Banner { tone: Tone::Warn, message: format!("Marked done early: {why}.") }
            }
            Field { label: format!("Checklist ({checked}/{})", task.checklist.len()),
                div { class: "checklist",
                    for (i, item) in list.iter().enumerate() {
                        {
                            let s = s11.clone();
                            let s_rate = s11.clone();
                            let all = list2.clone();
                            let all_r = list2.clone();
                            let spent = task.time.step(&item.key).map(|t| t.minutes).unwrap_or(0);
                            let rate = if item.rate_class.is_empty() { task.rate_class.clone() } else { item.rate_class.clone() };
                            let tag = WorkTag { item: item.key.clone(), item_label: item.text.clone(), rate_class: rate.clone() };
                            // The step's timer sits right after its text, and a
                            // dotted leader runs to the rate on the far side, so
                            // on a wide screen each clock is plainly its row's.
                            let timing = timer().on(id, Some(&item.key)).is_some();
                            rsx! {
                                div { key: "{item.key}", class: if timing { "check-row timing" } else { "check-row" },
                                    label { class: "inline-check",
                                        input { r#type: "checkbox", checked: item.done, disabled: !can_work,
                                            onchange: move |e: FormEvent| {
                                                let mut all = all.clone();
                                                all[i].done = e.checked();
                                                s(EditPlanTask { checklist: Some(all), ..Default::default() })
                                            } }
                                        span { class: if item.done { "muted struck" } else { "" }, "{item.text}" }
                                    }
                                    if can_work {
                                        TimerButtons { task: id, tag, billable: task.billable, compact: true, facts: suite_plan::next::facts(&task, &item.key) }
                                    }
                                    span { class: "check-time muted", title: "Logged on this step", if spent > 0 { "{hours_minutes(spent)}" } }
                                    span { class: "check-lead" }
                                    RatePicker { value: item.rate_class.clone(), inherit: Some(task.rate_class.clone()), classes: classes.clone(), disabled: !can_work, small: true,
                                        on_pick: move |v: String| {
                                            let mut all = all_r.clone();
                                            all[i].rate_class = v;
                                            s_rate(EditPlanTask { checklist: Some(all), ..Default::default() })
                                        } }
                                }
                            }
                        }
                    }
                    if can_work {
                        Commands {
                            EngineerInput { compact: true, text: new_item(), placeholder: "Add a step",
                                on_text: move |t: String| new_item.set(t) }
                            Button { small: true,
                                onclick: move |_| {
                                    let text = new_item().trim().to_string();
                                    if text.is_empty() { return; }
                                    let mut all = list3.clone();
                                    all.push(CheckItem::new(text));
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
                EngineerInput { compact: true, multiline: true, text: task.description.clone(), disabled: !can_work, live: false,
                    on_text: {
                        let s = send.clone();
                        move |t: String| s(EditPlanTask { description: Some(t), ..Default::default() })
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

/// Types of work to bill at: the office's list, the standard departments,
/// and whatever this card already uses.
pub(crate) fn use_rate_classes() -> Vec<String> {
    let loaded = use_get::<Vec<String>>(|| RATE_CLASSES.to_string());
    let mut out: Vec<String> = match &*loaded.read() {
        Some(Ok(list)) => list.clone(),
        _ => Vec::new(),
    };
    for d in DEPARTMENTS {
        if !out.iter().any(|c| c.eq_ignore_ascii_case(d)) {
            out.push((*d).to_string());
        }
    }
    out
}

fn rate_classes(current: &str) -> Vec<String> {
    let mut out = use_rate_classes();
    if !current.is_empty() && !out.iter().any(|c| c.eq_ignore_ascii_case(current)) {
        out.push(current.to_string());
    }
    out
}

/// A type-of-work picker. With `inherit`, the first choice is "same as the
/// card" (an empty value).
#[component]
pub(crate) fn RatePicker(
    value: String,
    inherit: Option<String>,
    classes: Vec<String>,
    #[props(default)] disabled: bool,
    #[props(default)] small: bool,
    on_pick: EventHandler<String>,
) -> Element {
    let mut options = classes.clone();
    if !value.is_empty() && !options.iter().any(|c| c.eq_ignore_ascii_case(&value)) {
        options.push(value.clone());
    }
    rsx! {
        select { class: if small { "rate-pick small" } else { "rate-pick" }, value: "{value}", disabled,
            title: "Which rate bills this time",
            onchange: move |e: FormEvent| on_pick.call(e.value()),
            if let Some(card) = &inherit {
                option { value: "", selected: value.is_empty(), "Card rate ({card})" }
            }
            for c in options.iter() {
                option { key: "{c}", value: "{c}", selected: c.eq_ignore_ascii_case(&value), "{c}" }
            }
        }
    }
}

/// The card's clock and its record: start the timer, what has been spent
/// (by step, by person, billable or not), against the estimate, and how
/// long the card took from first work to done.
#[component]
fn CardTimePanel(
    plan: PlanDto,
    task: PlanTaskDto,
    action: Action,
    on_plan: EventHandler<PlanDto>,
) -> Element {
    let api = use_api();
    let me = use_principal();
    let directory = use_directory();
    let timer = use_timer();
    let controls = use_timer_controls();
    let id = task.id;
    let can_work = plan.access.work;
    let classes = rate_classes(&task.rate_class);
    let send = move |edit: EditPlanTask| {
        let api = api.clone();
        action.queue(async move {
            let p = client::edit_task(&api, id, &edit).await?;
            on_plan.call(p);
            Ok(())
        });
    };
    let (send1, send2) = (send.clone(), send.clone());

    let t = &task.time;
    let pct = (t.minutes * 100 / 60).checked_div(task.hours).unwrap_or(0);
    let offset = local_offset_minutes();
    let started = task
        .started_at
        .map(|ms| local_date(ms, offset))
        .into_iter()
        .chain(t.first_day.clone())
        .min();
    let finished = task.done_at.map(|ms| local_date(ms, offset)).or_else(|| {
        if task.done() {
            t.last_day.clone()
        } else {
            None
        }
    });
    let took = match (
        started.as_deref().and_then(parse_date),
        finished.as_deref().and_then(parse_date),
    ) {
        (Some(a), Some(b)) if b >= a => Some(workdays_between(a, b) + 1),
        _ => None,
    };

    // My timer, if it is on this card: let me move it to another step.
    let mine = timer().on(id, None).cloned();
    let others: Vec<String> = task
        .timers
        .iter()
        .filter(|x| x.person != me.person)
        .map(|x| person_name(&directory, &x.person))
        .collect();
    let whole = WorkTag {
        item: String::new(),
        item_label: String::new(),
        rate_class: task.rate_class.clone(),
    };
    let steps = task.checklist.clone();
    let card_rate = task.rate_class.clone();

    rsx! {
        div { class: "card-time",
            div { class: "card-time-head",
                div { class: "card-time-clock",
                    if can_work {
                        TimerButtons { task: id, tag: whole, billable: task.billable, any_step: true, facts: suite_plan::next::facts(&task, "") }
                    }
                    if let Some(m) = &mine {
                        select { class: "rate-pick small", value: "{m.tag.item}", title: "Which step this time is for",
                            onchange: move |e: FormEvent| {
                                let key = e.value();
                                let step = steps.iter().find(|s| s.key == key);
                                controls.edit(EditTimer {
                                    tag: Some(WorkTag {
                                        item: key.clone(),
                                        item_label: step.map(|s| s.text.clone()).unwrap_or_default(),
                                        rate_class: step.filter(|s| !s.rate_class.is_empty()).map(|s| s.rate_class.clone()).unwrap_or(card_rate.clone()),
                                    }),
                                    ..Default::default()
                                });
                            },
                            option { value: "", "Whole card" }
                            for s in task.checklist.iter() {
                                option { key: "{s.key}", value: "{s.key}", selected: s.key == m.tag.item, "{s.text}" }
                            }
                        }
                    }
                    if !others.is_empty() {
                        span { class: "live-dot", title: "Timing this card now", "● {others.join(\", \")}" }
                    }
                }
                div { class: "card-time-billing",
                    label { class: "muted small-label", "Bill as" }
                    RatePicker { value: task.rate_class.clone(), inherit: None, classes, disabled: !can_work,
                        on_pick: move |v: String| send1(EditPlanTask { rate_class: Some(v), ..Default::default() }) }
                    label { class: "inline-check",
                        input { r#type: "checkbox", checked: task.billable, disabled: !can_work,
                            onchange: move |e: FormEvent| send2(EditPlanTask { billable: Some(e.checked()), ..Default::default() }) }
                        "Billable"
                    }
                }
            }
            div { class: "card-time-stats",
                span { b { "{hours_minutes(t.minutes)}" } " logged" }
                if t.minutes != t.billable_minutes {
                    span { "{hours_minutes(t.billable_minutes)} billable · {hours_minutes(t.minutes - t.billable_minutes)} not" }
                }
                if task.hours > 0 {
                    span { class: if pct > 100 { "late-text" } else { "" }, "{pct}% of {task.hours} h estimate" }
                }
                if let Some(s) = &started { span { "started {short_date(s)}" } }
                if let (Some(f), Some(n)) = (&finished, took) {
                    span { "done {short_date(f)} · took {n} working day" if n != 1 { "s" } }
                }
            }
            if task.hours > 0 && t.minutes > 0 {
                div { class: "progress thin", div { class: if pct > 100 { "progress-bar over" } else { "progress-bar" }, style: "width:{pct.min(100)}%" } }
            }
            if t.minutes > 0 {
                div { class: "card-time-split",
                    table { class: "compact",
                        thead { tr { th { "Spent on" } th { class: "num", "Time" } th { class: "num", "Billable" } th { class: "num", "Share" } } }
                        tbody {
                            for st in t.by_step.iter() {
                                tr { key: "{st.key}",
                                    td { if st.key.is_empty() { span { class: "muted", "Whole card" } } else { "{st.label}" } }
                                    td { class: "num", "{hours_minutes(st.minutes)}" }
                                    td { class: "num", "{hours_minutes(st.billable_minutes)}" }
                                    td { class: "num muted", "{st.minutes * 100 / t.minutes.max(1)}%" }
                                }
                            }
                        }
                    }
                    div { class: "card-time-people",
                        for (p, m) in t.by_person.iter() {
                            span { key: "{p}", class: "chip", "{person_name(&directory, p)} · {hours_minutes(*m)}" }
                        }
                        for (r, m) in t.by_rate.iter() {
                            span { key: "r-{r}", class: "chip quiet", if r.is_empty() { "Default rate" } else { "{r}" } " · {hours_minutes(*m)}" }
                        }
                    }
                }
            }
            TimeLog { plan: plan.clone(), task: task.clone(), action, on_plan }
        }
    }
}
