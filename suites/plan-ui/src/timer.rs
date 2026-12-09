//! The person's timer on screen: one shared state for the whole app, a clock
//! that ticks every second, the bar in the sidebar, and the start/pause/stop
//! buttons on cards and steps.
//!
//! The server keeps the timer (start and stop instants), so this side only
//! shows it. Elapsed time is the server's figure plus the time since that
//! answer arrived, measured on this computer's clock, so a computer whose
//! clock is a few minutes off still shows the right running time.

use std::time::Duration;

use dioxus::prelude::*;
use ses_ports::client::{ApiClient, ApiError};
use ses_ports::fmt::clock;
use ses_ports::{
    EditTimer, NodeRef, StartTimer, StopTimer, TimerDto, TimerOutcome, WorkTag, now_ms,
};
use ses_ui::{Button, EngineerInput, hours_minutes, parse_duration, use_api};

/// The project suite owns timers; these are its routes.
const TIMER: &str = "/api/project/timer";
/// The invoice suite owns the list of types of work (names only).
pub(crate) const RATE_CLASSES: &str = "/api/invoice/rate-classes";

/// A timer left running longer than this asks for the real time on stop.
const LONG_MS: i64 = 10 * 3_600_000;

#[derive(Clone, PartialEq, Default)]
pub struct TimerState {
    pub timer: Option<TimerDto>,
    /// This computer's clock when `timer` arrived.
    pub fetched_at: i64,
    /// Bumped whenever time is saved, so pages showing totals reload.
    pub version: u32,
    /// A short note about the last save ("Saved 1h 25m ...").
    pub notice: Option<String>,
    pub error: Option<String>,
    pub busy: bool,
}

impl TimerState {
    pub fn elapsed_now(&self) -> i64 {
        self.timer
            .as_ref()
            .map(|t| t.elapsed_after(now_ms() - self.fetched_at))
            .unwrap_or(0)
    }

    /// The caller's timer, if it is on this task (and step, when given).
    pub fn on(&self, task: NodeRef, item: Option<&str>) -> Option<&TimerDto> {
        self.timer
            .as_ref()
            .filter(|t| t.task == task && item.is_none_or(|i| t.tag.item == i))
    }
}

/// Call once, above every screen that shows a timer.
pub fn provide_timer() {
    let state = use_context_provider(|| Signal::new(TimerState::default()));
    let api = use_api();
    // Load on start, then check now and then in case the timer was changed
    // from another computer.
    use_future(move || {
        let api = api.clone();
        let mut state = state;
        async move {
            loop {
                if let Ok(t) = api.get::<Option<TimerDto>>(TIMER).await {
                    // Only a real change (another computer paused it, say)
                    // is worth re-rendering for; the clock is extrapolated.
                    let changed = !same_timer(state.peek().timer.as_ref(), t.as_ref());
                    if changed {
                        let mut s = state.write();
                        s.timer = t;
                        s.fetched_at = now_ms();
                    }
                }
                tokio_sleep(Duration::from_secs(60)).await;
            }
        }
    });
}

/// Same timer in the same state, ignoring the clock readings.
fn same_timer(a: Option<&TimerDto>, b: Option<&TimerDto>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.id == b.id
                && a.segments == b.segments
                && a.tag == b.tag
                && a.billable == b.billable
                && a.note == b.note
        }
        _ => false,
    }
}

/// Changes only when time is saved; read it to reload totals.
pub fn use_timer_version() -> Memo<u32> {
    let state = use_timer();
    use_memo(move || state.read().version)
}

pub fn use_timer() -> Signal<TimerState> {
    use_context::<Signal<TimerState>>()
}

/// This computer's offset from UTC, in minutes, so days split where the
/// person's days split. Falls back to UTC if the system will not say.
pub fn local_offset_minutes() -> i32 {
    time::UtcOffset::current_local_offset()
        .map(|o| i32::from(o.whole_hours()) * 60 + i32::from(o.minutes_past_hour()))
        .unwrap_or(0)
}

async fn tokio_sleep(d: Duration) {
    tokio::time::sleep(d).await;
}

fn describe(saved_minutes: u32, task: &str) -> String {
    format!(
        "Saved {} on \"{task}\" to My time as a draft.",
        hours_minutes(saved_minutes)
    )
}

/// What the timer buttons do. Each call updates the shared state.
#[derive(Clone)]
pub struct TimerControls {
    api: ApiClient,
    state: Signal<TimerState>,
}

pub fn use_timer_controls() -> TimerControls {
    TimerControls {
        api: use_api(),
        state: use_timer(),
    }
}

impl TimerControls {
    fn run<F>(&self, work: F)
    where
        F: std::future::Future<Output = Result<TimerOutcome, ApiError>> + 'static,
    {
        let mut state = self.state;
        if state.peek().busy {
            return;
        }
        let old_task = state.peek().timer.as_ref().map(|t| t.task_name.clone());
        state.write().busy = true;
        spawn(async move {
            let result = work.await;
            let mut s = state.write();
            s.busy = false;
            match result {
                Ok(out) => {
                    let total: u32 = out.saved.iter().map(|x| x.minutes).sum();
                    if total > 0 {
                        s.version += 1;
                        s.notice = Some(describe(total, old_task.as_deref().unwrap_or("the task")));
                    } else if s.timer.is_some() && out.timer.is_none() {
                        s.notice = None;
                    }
                    s.timer = out.timer;
                    s.fetched_at = now_ms();
                    s.error = None;
                }
                Err(e) => s.error = Some(e.to_string()),
            }
        });
    }

    /// Start on a card (whole card when `tag.item` is empty). Any other
    /// timer is stopped and saved first.
    pub fn start(&self, task: NodeRef, tag: WorkTag, billable: bool) {
        let api = self.api.clone();
        let body = StartTimer {
            task,
            tag,
            billable,
            note: String::new(),
            offset_minutes: local_offset_minutes(),
        };
        self.run(async move { api.post(&format!("{TIMER}/start"), &body).await });
    }

    pub fn pause(&self) {
        let api = self.api.clone();
        self.run(async move { api.post_empty(&format!("{TIMER}/pause")).await });
    }

    pub fn resume(&self) {
        let api = self.api.clone();
        self.run(async move { api.post_empty(&format!("{TIMER}/resume")).await });
    }

    pub fn edit(&self, edit: EditTimer) {
        let api = self.api.clone();
        self.run(async move { api.patch(TIMER, &edit).await });
    }

    /// Stop and save; `minutes` replaces the clock (for a forgotten timer).
    pub fn stop(&self, minutes: Option<u32>) {
        let api = self.api.clone();
        let body = StopTimer {
            offset_minutes: local_offset_minutes(),
            minutes,
            note: None,
        };
        self.run(async move { api.post(&format!("{TIMER}/stop"), &body).await });
    }

    pub fn discard(&self) {
        let api = self.api.clone();
        self.run(async move { api.post_empty(&format!("{TIMER}/discard")).await });
    }
}

/// A clock that re-renders once a second while the timer runs.
#[component]
pub fn TimerClock(#[props(default)] class: String) -> Element {
    let state = use_timer();
    let mut tick = use_signal(|| 0u64);
    use_future(move || async move {
        loop {
            tokio_sleep(Duration::from_secs(1)).await;
            if state.peek().timer.as_ref().is_some_and(|t| t.running) {
                tick += 1;
            }
        }
    });
    let _ = tick();
    let s = state();
    let ms = s.elapsed_now();
    let running = s.timer.as_ref().is_some_and(|t| t.running);
    rsx! {
        span { class: if running { "timer-clock running {class}" } else { "timer-clock {class}" }, "{clock(ms)}" }
    }
}

/// The running timer in the sidebar, on every screen: what it is on, the
/// clock, pause or resume, and stop.
#[component]
pub fn TimerBar(on_open: EventHandler<NodeRef>) -> Element {
    let state = use_timer();
    let controls = use_timer_controls();
    let mut fixing = use_signal(|| false);
    let mut real = use_signal(String::new);
    let s = state();
    let Some(t) = s.timer.clone() else {
        // A saved note stays until the next action.
        return rsx! {
            if let Some(n) = s.notice.clone() {
                div { class: "timer-bar quiet", "✓ {n}" }
            }
            if let Some(e) = s.error.clone() {
                div { class: "timer-bar bad", "{e}" }
            }
        };
    };
    let (c1, c2, c3, c4, c5) = (
        controls.clone(),
        controls.clone(),
        controls.clone(),
        controls.clone(),
        controls.clone(),
    );
    let long = s.elapsed_now() > LONG_MS;
    let project = t.project;
    rsx! {
        div { class: if t.running { "timer-bar on" } else { "timer-bar paused" },
            div { class: "timer-what", onclick: move |_| on_open.call(project), title: "Open the project's plan",
                div { class: "timer-task", "{t.task_name}" }
                div { class: "timer-sub",
                    "{t.project_code}"
                    if !t.tag.item_label.is_empty() { " · {t.tag.item_label}" }
                    if !t.billable { " · non-billable" }
                }
            }
            div { class: "timer-row",
                TimerClock {}
                if t.running {
                    Button { small: true, busy: s.busy, onclick: move |_| c1.pause(), "Pause" }
                } else {
                    Button { small: true, busy: s.busy, onclick: move |_| c2.resume(), "Resume" }
                }
                Button { small: true, primary: true, busy: s.busy,
                    onclick: move |_| if long { fixing.set(true) } else { c3.stop(None) },
                    "Stop"
                }
            }
            if fixing() || long {
                div { class: "timer-fix",
                    div { class: "timer-sub", "Left running? Enter the time you really worked." }
                    div { class: "timer-row",
                        EngineerInput { compact: true, placeholder: "e.g. 2:30 or 2.5h", text: real(),
                            on_text: move |t: String| real.set(t) }
                        Button { small: true, primary: true, busy: s.busy,
                            onclick: move |_| {
                                if let Some(m) = parse_duration(&real()) {
                                    c4.stop(Some(m));
                                    real.set(String::new());
                                    fixing.set(false);
                                }
                            },
                            "Save"
                        }
                        Button { small: true, danger: true, busy: s.busy, onclick: move |_| { c5.discard(); fixing.set(false); }, "Discard" }
                    }
                }
            }
            if let Some(e) = s.error.clone() {
                div { class: "timer-sub bad-text", "{e}" }
            }
        }
    }
}

/// ▶ / ⏸ / ■ for one card or step. Shows the live clock when this is where
/// the person's timer is.
#[component]
pub fn TimerButtons(
    task: NodeRef,
    tag: WorkTag,
    billable: bool,
    #[props(default)] compact: bool,
    #[props(default)] disabled: bool,
    /// Count a timer on any step of the task as "here" (for card faces).
    #[props(default)]
    any_step: bool,
) -> Element {
    let state = use_timer();
    let controls = use_timer_controls();
    let s = state();
    let item = tag.item.clone();
    let here = s
        .on(task, if any_step { None } else { Some(&item) })
        .cloned();
    let (c1, c2, c3, c4) = (
        controls.clone(),
        controls.clone(),
        controls.clone(),
        controls.clone(),
    );
    let elsewhere = s.timer.is_some() && here.is_none();
    let title = if elsewhere {
        "Start here (your other timer is stopped and saved)"
    } else {
        "Start a timer"
    };
    match here {
        Some(t) => rsx! {
            span { class: "timer-buttons", onclick: move |e| e.stop_propagation(),
                TimerClock {}
                if t.running {
                    button { class: "tbtn", title: "Pause", disabled: s.busy, onclick: move |_| c1.pause(), "‖" }
                } else {
                    button { class: "tbtn", title: "Resume", disabled: s.busy, onclick: move |_| c2.resume(), "▶" }
                }
                button { class: "tbtn stop", title: "Stop and save", disabled: s.busy, onclick: move |_| c3.stop(None), "■" }
            }
        },
        None => rsx! {
            span { class: "timer-buttons", onclick: move |e| e.stop_propagation(),
                button { class: if compact { "tbtn" } else { "tbtn start" }, title: "{title}", disabled: s.busy || disabled,
                    onclick: move |_| c4.start(task, tag.clone(), billable),
                    if compact { "▶" } else { "▶ Start timer" }
                }
            }
        },
    }
}
