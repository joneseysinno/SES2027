//! The timer in a small window of its own, on top of other programs (ADR
//! 0161). With nothing timed it says which task it thinks the person is on
//! and why, one press to start, one to choose another. It never starts by
//! itself: the time can be billed.
//!
//! The desktop owns the window (`ses-desktop`'s `corner.rs`); this is what
//! is in it. Pay is left out on purpose: the window sits over screens that
//! get shared.

use std::sync::Mutex;
use std::time::Duration;

use dioxus::prelude::*;
use ses_ports::fmt::clock;
use ses_ports::focus::suggest_block;
use ses_ports::{NodeRef, now_ms};
use ses_ui::{Button, EngineerInput, use_api};
use suite_plan::dto::{MyWorkItem, PlanDto};
use suite_plan::next::{self, Guess, Place, Signs};
use suite_plan::client;

use crate::timer::{
    LONG_MS, LeftOffAsk, LeftOffLine, TimerClock, break_line, last_stopped, minutes_up, tokio_sleep,
    use_ticks, use_timer, use_timer_controls, use_timer_version, use_today,
};

/// The project page last opened in the main window.
static PLACE: Mutex<Option<Place>> = Mutex::new(None);

/// The main window says which project page it shows.
pub fn now_on(project: NodeRef, path: &str) {
    if let Ok(mut p) = PLACE.lock()
        && p.as_ref().is_none_or(|p| p.path != path)
    {
        *p = Some(Place { project, path: path.to_string(), at: now_ms() });
    }
}

/// Follows [`now_on`] from another window.
fn use_place() -> Signal<Option<Place>> {
    let mut place = use_signal(|| None::<Place>);
    use_future(move || async move {
        loop {
            let now = PLACE.lock().ok().and_then(|p| p.clone());
            if *place.peek() != now {
                place.set(now);
            }
            tokio_sleep(Duration::from_millis(500)).await;
        }
    });
    place
}

/// The person's open tasks everywhere, and those of nobody on the project
/// they have open. Read again when time is saved, and now and then.
fn use_tasks(place: Signal<Option<Place>>) -> Resource<Result<Vec<MyWorkItem>, String>> {
    let api = use_api();
    let version = use_timer_version();
    let project = use_memo(move || place.read().as_ref().map(|p| p.project));
    let mut look = use_signal(|| 0u32);
    use_future(move || async move {
        loop {
            tokio_sleep(Duration::from_secs(60)).await;
            look += 1;
        }
    });
    use_resource(move || {
        let api = api.clone();
        let project = project();
        let _ = (version(), look());
        async move {
            let mut items: Vec<MyWorkItem> = api.get(&client::my_work()).await.map_err(|e| e.to_string())?;
            if let Some(project) = project
                && let Ok(plan) = api.get::<PlanDto>(&client::plan(project)).await
                && plan.access.work
                && plan.project.is_active()
            {
                items.extend(plan.tasks.into_iter().filter(|t| t.assignee.is_none()).map(|task| MyWorkItem {
                    project: plan.project.clone(),
                    phase: String::new(),
                    task,
                    left_off: Default::default(),
                }));
            }
            Ok(items)
        }
    })
}

/// What to call a guess: its open step, or the task when it has none.
fn title(g: &Guess) -> String {
    let step = next::tag(&g.item.task).item_label;
    if step.is_empty() { g.item.task.name.clone() } else { step }
}

fn matches(g: &Guess, typed: &str) -> bool {
    let all = format!("{} {} {} {}", g.item.project.code, g.item.project.name, g.item.task.name, title(g)).to_lowercase();
    typed.to_lowercase().split_whitespace().all(|w| all.contains(w))
}

/// `on_height` hears how tall the content is, so the window can fit it.
#[component]
pub fn Corner(on_height: EventHandler<f64>, on_drag: EventHandler<()>, on_main: EventHandler<()>, on_close: EventHandler<()>) -> Element {
    let mut state = use_timer();
    let place = use_place();
    let today = use_today();
    let tasks = use_tasks(place);
    let mut choosing = use_signal(|| false);
    use_ticks();
    let s = state();

    let loaded = tasks.read().clone();
    let problem = s.error.clone().or_else(|| loaded.as_ref().and_then(|t| t.as_ref().err().cloned()));
    let waiting = loaded.is_none();
    let signs = Signs {
        place: place(),
        stopped: last_stopped(),
        today: today.read().iter().flatten().map(|e| e.task).collect(),
    };
    let mut list = next::guesses(&loaded.and_then(Result::ok).unwrap_or_default(), &signs);
    // Timing one project with another in front of them, opened since: they
    // may have moved on and forgotten the timer.
    let mut moved = None;
    if let Some(t) = &s.timer {
        list.retain(|g| g.item.task.id != t.task);
        let began = t.segments.last().map(|s| s.start).unwrap_or(0);
        if signs.place.as_ref().is_some_and(|p| p.project != t.project && p.at > began) {
            moved = list.first().filter(|g| signs.place.as_ref().is_some_and(|p| p.project == g.item.project.id)).cloned();
        }
    }
    let class = match &s.timer {
        Some(t) if t.running => "corner on",
        Some(_) => "corner paused",
        None => "corner",
    };

    rsx! {
        div { class: "{class}", onresize: move |e| if let Ok(size) = e.get_border_box_size() { on_height.call(size.height) },
            div { class: "corner-top", onmousedown: move |_| on_drag.call(()),
                span { class: "corner-name", "SES timer" }
                button { title: "Open SES", onmousedown: move |e| e.stop_propagation(), onclick: move |_| on_main.call(()), "↗" }
                button { title: "Hide this timer", onmousedown: move |e| e.stop_propagation(), onclick: move |_| on_close.call(()), "✕" }
            }
            div { class: "corner-body timer-bar",
                if let Some(e) = problem { div { class: "timer-sub bad-text", "{e}" } }
                if s.timer.is_some() {
                    Running { on_main }
                }
                for (task, name) in s.leaving.clone() {
                    div { key: "{task}", class: "timer-note",
                        div { class: "timer-ask", "Where did you leave off?" }
                        div { class: "timer-sub", if let Some(n) = s.notice.clone() { "✓ {n}" } else { "{name}" } }
                        LeftOffAsk { task, on_done: move |_| {
                            let mut s = state.write();
                            s.leaving = None;
                            s.notice = None;
                        } }
                    }
                }
                if choosing() {
                    Choose { list, on_done: move |_| choosing.set(false) }
                } else if s.timer.is_some() {
                    if let Some(g) = moved {
                        Prompt { ask: "Moved on to this?", guess: g, on_other: move |_| choosing.set(true) }
                    } else if s.leaving.is_none() {
                        button { class: "timer-len", onclick: move |_| choosing.set(true), "Switch to another task" }
                    }
                } else if s.leaving.is_none() {
                    if let Some(g) = list.first().cloned() {
                        Prompt { ask: "Working on this?", guess: g, on_other: move |_| choosing.set(true) }
                    } else if waiting {
                        div { class: "timer-sub", "Looking at your tasks…" }
                    } else {
                        div { class: "timer-sub", "No task of yours can start now. Open a project in SES to see its unassigned ones here." }
                    }
                }
            }
        }
    }
}

/// The guess, why, and one press to start it.
#[component]
fn Prompt(ask: String, guess: Guess, on_other: EventHandler<()>) -> Element {
    let state = use_timer();
    let controls = use_timer_controls();
    let t = &guess.item.task;
    let tag = next::tag(t);
    let facts = next::facts(t, &tag.item);
    let (task, billable, minutes) = (t.id, t.billable, suggest_block(facts).minutes);
    let name = title(&guess);
    rsx! {
        div { class: "timer-sub", "{ask}" }
        div { class: "timer-what",
            div { class: "timer-task", title: "{name}", "{name}" }
            div { class: "timer-sub",
                "{guess.item.project.code}"
                if name != t.name { " · {t.name}" }
                if !billable { " · non-billable" }
            }
            div { class: "corner-why", "{guess.why}" }
        }
        if state.read().timer.is_none() { LeftOffLine { task } }
        div { class: "timer-row",
            Button { small: true, primary: true, busy: state.read().busy,
                onclick: move |_| controls.start(task, tag.clone(), billable, facts), "▶ Start {minutes} min" }
            Button { small: true, onclick: move |_| on_other.call(()), "Something else" }
        }
    }
}

/// Every task that can start, likeliest first; a press starts it.
#[component]
fn Choose(list: Vec<Guess>, on_done: EventHandler<()>) -> Element {
    let controls = use_timer_controls();
    let mut typed = use_signal(String::new);
    let shown: Vec<Guess> = list.into_iter().filter(|g| matches(g, &typed.read())).collect();
    rsx! {
        div { class: "timer-note",
            EngineerInput { compact: true, placeholder: "Find a task or project", text: typed(), autofocus: true,
                on_text: move |t: String| typed.set(t) }
            div { class: "corner-list",
                if shown.is_empty() { div { class: "timer-sub", "No task that can start matches." } }
                for g in shown {
                    {
                        let t = &g.item.task;
                        let tag = next::tag(t);
                        let facts = next::facts(t, &tag.item);
                        let (task, billable) = (t.id, t.billable);
                        let name = title(&g);
                        let c = controls.clone();
                        rsx! {
                            button { key: "{task}", title: "Start timing",
                                onclick: move |_| { c.start(task, tag.clone(), billable, facts); on_done.call(()); },
                                div { class: "timer-task", "{name}" }
                                div { class: "timer-sub",
                                    "{g.item.project.code}"
                                    if name != t.name { " · {t.name}" }
                                    if t.assignee.is_none() { " · nobody's yet" }
                                }
                            }
                        }
                    }
                }
            }
            button { class: "timer-len", onclick: move |_| on_done.call(()), "Back" }
        }
    }
}

#[component]
fn Running(on_main: EventHandler<()>) -> Element {
    let state = use_timer();
    let controls = use_timer_controls();
    use_ticks();
    let s = state();
    let Some(t) = s.timer.clone() else { return rsx! {} };
    let since = s.since();
    let left = t.block_left(since);
    let up = t.running && left.is_some_and(|l| l <= 0);
    let block = t.block.map(|b| b.minutes).unwrap_or(0);
    let long = s.elapsed_now() > LONG_MS;
    let (c1, c2, c3, c4) = (controls.clone(), controls.clone(), controls.clone(), controls);
    rsx! {
        div { class: "timer-what",
            div { class: "timer-task", if t.tag.item_label.is_empty() { "{t.task_name}" } else { "{t.tag.item_label}" } }
            div { class: "timer-sub",
                "{t.project_code}"
                if !t.tag.item_label.is_empty() { " · {t.task_name}" }
                if !t.billable { " · non-billable" }
            }
        }
        div { class: "timer-row",
            TimerClock {}
            if t.running && !up && let Some(l) = left { span { class: "timer-sub", "{minutes_up(l)} min left" } }
        }
        if up { div { class: "timer-ask", "{block} min done. Still going?" } }
        if !t.running {
            div { class: "timer-ask", "On a break {clock(t.away_for(since).unwrap_or(0))}" }
            div { class: "timer-sub", "{break_line(&t, since)}" }
        }
        if long {
            // A forgotten timer: the real time is typed in the main window.
            div { class: "timer-ask", "Left running? Enter the time you really worked in SES." }
            div { class: "timer-row", Button { small: true, primary: true, onclick: move |_| on_main.call(()), "Open SES" } }
        } else {
            div { class: "timer-row",
                if up { Button { small: true, primary: true, busy: s.busy, onclick: move |_| c1.block(block), "Yes" } }
                if t.running {
                    Button { small: true, busy: s.busy, onclick: move |_| c2.pause(), "Break" }
                } else {
                    Button { small: true, primary: true, busy: s.busy, onclick: move |_| c3.resume(), "I'm back" }
                }
                Button { small: true, busy: s.busy, onclick: move |_| c4.stop(None), "Stop" }
            }
        }
    }
}
