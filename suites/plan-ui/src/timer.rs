//! The person's timer on screen: one shared state for the whole app, a clock
//! that ticks every second, the bar in the sidebar, and the start/pause/stop
//! buttons on cards and steps.
//!
//! The server keeps the timer (start and stop instants), so this side only
//! shows it. Elapsed time is the server's figure plus the time since that
//! answer arrived, measured on this computer's clock, so a computer whose
//! clock is a few minutes off still shows the right running time.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use dioxus::prelude::*;
use rust_decimal::Decimal;
use ses_ports::auth::PayRate;
use ses_ports::client::{ApiClient, ApiError};
use ses_ports::fmt::{clock, local_date};
use ses_ports::focus::{
    BREAK_NUDGE_MS, LONGEST_PAID_BREAK_MS, MINUTE_MS, WorkFacts, suggest_block,
};
use ses_ports::{
    EditTimer, NodeRef, StartTimer, StopTimer, TimerDto, TimerOutcome, WorkTag, line_amount, now_ms,
};
use ses_ui::{Button, EngineerInput, fmt_money, hours_minutes, parse_duration, parse_money, use_api, use_get};
use suite_plan::dto::{LeftOff, MyWorkItem};
use suite_plan::{client, next};

use crate::widgets::short_date;

/// The project suite owns timers; these are its routes.
const TIMER: &str = "/api/project/timer";
/// The invoice suite owns the list of types of work (names only).
pub(crate) const RATE_CLASSES: &str = "/api/invoice/rate-classes";

/// What the caller is paid an hour. Theirs alone (ADR 0142).
const PAY_RATE: &str = "/api/me/pay-rate";
/// The person's own time, from the project suite.
const MY_TIME: &str = "/api/project/time/mine";

/// A timer left running longer than this asks for the real time on stop.
pub(crate) const LONG_MS: i64 = 10 * 3_600_000;

#[derive(Clone, PartialEq, Default)]
pub struct TimerState {
    pub timer: Option<TimerDto>,
    /// This computer's clock when `timer` arrived.
    pub fetched_at: i64,
    /// Bumped whenever time is saved, so pages showing totals reload.
    pub version: u32,
    /// A short note about the last save ("Saved 1h 25m ...").
    pub notice: Option<String>,
    /// The task just stopped, while its "where did you leave off" is unanswered.
    pub leaving: Option<(NodeRef, String)>,
    pub error: Option<String>,
    pub busy: bool,
    /// The last of [`CHANGES`] this window has acted on.
    heard: u64,
}

impl TimerState {
    /// Milliseconds since the server's answer, on this computer's clock.
    pub(crate) fn since(&self) -> i64 {
        now_ms() - self.fetched_at
    }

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

/// Moves each time this app changes a timer or a note, in any of its
/// windows. Windows cannot reach each other's state, so each one watches
/// this and asks the server again.
static CHANGES: AtomicU64 = AtomicU64::new(0);

/// The task a timer here last stopped on, and when, for the guess at what a
/// person is on (`suite_plan::next::guesses`).
static STOPPED: Mutex<Option<(NodeRef, i64)>> = Mutex::new(None);

pub(crate) fn last_stopped() -> Option<(NodeRef, i64)> {
    *STOPPED.lock().ok()?
}

/// Tell the other windows, without this one hearing itself.
fn say_changed(s: &mut TimerState) {
    let before = CHANGES.fetch_add(1, Ordering::SeqCst);
    if s.heard == before {
        s.heard = before + 1;
    }
}

/// Call once per window, above every screen that shows a timer.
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
                let now = CHANGES.load(Ordering::SeqCst);
                let from_another_window = state.peek().heard != now;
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
                if from_another_window {
                    let mut s = state.write();
                    s.heard = now;
                    s.version += 1;
                }
                for _ in 0..240 {
                    tokio_sleep(Duration::from_millis(250)).await;
                    if state.peek().heard != CHANGES.load(Ordering::SeqCst) {
                        break;
                    }
                }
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
                && a.block == b.block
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

pub(crate) async fn tokio_sleep(d: Duration) {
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
        let old = state.peek().timer.as_ref().map(|t| (t.task, t.task_name.clone()));
        state.write().busy = true;
        // Not tied to the button's component: a list that closes on the
        // press would take the request with it and leave the timer busy.
        dioxus::core::spawn_forever(async move {
            let result = work.await;
            let mut s = state.write();
            s.busy = false;
            match result {
                Ok(out) => {
                    let total: u32 = out.saved.iter().map(|x| x.minutes).sum();
                    if total > 0 {
                        s.version += 1;
                        s.notice = Some(describe(total, old.as_ref().map(|o| o.1.as_str()).unwrap_or("the task")));
                        // Stopped, or gone to other work: a good time to
                        // say where this stands.
                        let now_on = out.timer.as_ref().map(|t| t.task);
                        s.leaving = old.filter(|o| Some(o.0) != now_on);
                        if let (Some((task, _)), Ok(mut last)) = (&s.leaving, STOPPED.lock()) {
                            *last = Some((*task, now_ms()));
                        }
                    } else if s.timer.is_some() && out.timer.is_none() {
                        s.notice = None;
                    }
                    s.timer = out.timer;
                    s.fetched_at = now_ms();
                    s.error = None;
                    say_changed(&mut s);
                }
                Err(e) => s.error = Some(e.to_string()),
            }
        });
    }

    /// Start on a card (whole card when `tag.item` is empty). Any other
    /// timer is stopped and saved first.
    ///
    /// `facts` choose how long a stretch to go for, so starting is one click.
    pub fn start(&self, task: NodeRef, tag: WorkTag, billable: bool, facts: WorkFacts) {
        let api = self.api.clone();
        let body = StartTimer {
            task,
            tag,
            billable,
            note: String::new(),
            offset_minutes: local_offset_minutes(),
            block_minutes: Some(suggest_block(facts).minutes),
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

    /// Begin a new stretch from now; 0 leaves just the clock.
    pub fn block(&self, minutes: u32) {
        self.edit(EditTimer { block_minutes: Some(minutes), ..Default::default() });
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

/// Two soft notes. Quietly does nothing where the window may not play sound.
fn ring() {
    let _ = document::eval(
        "try { const c = new (window.AudioContext || window.webkitAudioContext)(); \
         [[660, 0], [880, .22]].forEach(([f, t]) => { const o = c.createOscillator(), g = c.createGain(); \
         o.frequency.value = f; o.connect(g); g.connect(c.destination); const s = c.currentTime + t; \
         g.gain.setValueAtTime(.0001, s); g.gain.exponentialRampToValueAtTime(.18, s + .03); \
         g.gain.exponentialRampToValueAtTime(.0001, s + .6); o.start(s); o.stop(s + .65); }); \
         setTimeout(() => c.close(), 1500); } catch (e) {}",
    );
}

/// A moment worth a sound, named so each rings once: a stretch that is up,
/// or a break that has had its five minutes. Only just after it happens:
/// opening the app an hour later does not ring.
fn due_to_ring(s: &TimerState) -> Option<(NodeRef, usize, i64)> {
    const JUST_NOW_MS: i64 = 30_000;
    let t = s.timer.as_ref()?;
    let since = s.since();
    if t.running {
        let left = t.block_left(since)?;
        (-JUST_NOW_MS..=0)
            .contains(&left)
            .then(|| (t.id, t.segments.len(), t.block.map(|b| b.from_ms).unwrap_or(0)))
    } else {
        let over = t.away_for(since)? - BREAK_NUDGE_MS;
        (0..=JUST_NOW_MS).contains(&over).then_some((t.id, t.segments.len(), -1))
    }
}

/// The last moment that rang, so two windows do not both ring for it.
static RANG: Mutex<Option<(NodeRef, usize, i64)>> = Mutex::new(None);

/// Draws the caller again each second while a timer is on, and rings when a
/// stretch or a break is up.
pub(crate) fn use_ticks() {
    let state = use_timer();
    let mut tick = use_signal(|| 0u64);
    use_future(move || async move {
        loop {
            tokio_sleep(Duration::from_secs(1)).await;
            if state.peek().timer.is_none() {
                continue;
            }
            tick += 1;
            let due = due_to_ring(&state.peek());
            if let (Some(_), Ok(mut rang)) = (due, RANG.lock())
                && *rang != due
            {
                *rang = due;
                ring();
            }
        }
    });
    let _ = tick();
}

/// Whole minutes in `ms`, any part of one counting.
pub(crate) fn minutes_up(ms: i64) -> i64 {
    (ms.max(0) + MINUTE_MS - 1) / MINUTE_MS
}

/// What a break is doing to the bill, in one line.
pub(crate) fn break_line(t: &TimerDto, since: i64) -> String {
    let away = t.away_for(since).unwrap_or(0);
    if !t.billable {
        "This work is not billed".into()
    } else if t.break_is_paid(since) {
        let left = LONGEST_PAID_BREAK_MS.min(t.break_left_ms) - away;
        format!("Billed if you are back within {} min", minutes_up(left))
    } else if away <= LONGEST_PAID_BREAK_MS && t.break_left_ms >= MINUTE_MS {
        format!("{} min of it is billed", t.break_left_ms / MINUTE_MS)
    } else if away > LONGEST_PAID_BREAK_MS {
        "Over 20 min: not billed".into()
    } else {
        "Not billed: today's break time is used".into()
    }
}

/// A day's own time entry, as much of it as an amount needs.
#[derive(serde::Deserialize, Clone, PartialEq)]
pub(crate) struct Mine {
    pub(crate) task: NodeRef,
    date: String,
    minutes: u32,
    billable: bool,
}

/// The person's time saved today, reloaded when a timer saves some.
pub(crate) fn use_today() -> Resource<Vec<Mine>> {
    let api = use_api();
    let version = use_timer_version();
    use_resource(move || {
        let api = api.clone();
        let _ = version();
        async move {
            let today = local_date(now_ms(), local_offset_minutes());
            let mut all = api.get::<Vec<Mine>>(MY_TIME).await.unwrap_or_default();
            all.retain(|e| e.date == today);
            all
        }
    })
}

/// Change where the person left off on `task`, then reload what shows it.
fn save_left_off(api: ApiClient, mut state: Signal<TimerState>, task: NodeRef, note: String, mut busy: Signal<bool>, mut error: Signal<Option<String>>, done: EventHandler<()>) {
    if *busy.peek() {
        return;
    }
    busy.set(true);
    spawn(async move {
        let saved = client::set_left_off(&api, task, note).await;
        busy.set(false);
        match saved {
            Ok(_) => {
                error.set(None);
                done.call(());
                let mut s = state.write();
                s.version += 1;
                say_changed(&mut s);
            }
            Err(e) => error.set(Some(e.to_string())),
        }
    });
}

/// One line on where the person left off. Enter saves it.
#[component]
fn LeftOffBox(task: NodeRef, was: String, on_done: EventHandler<()>, #[props(default = "Cancel".to_string())] cancel: String) -> Element {
    let api = use_api();
    let mut text = use_signal(|| was);
    let busy = use_signal(|| false);
    let error = use_signal(|| None::<String>);
    let state = use_timer();
    let save = use_callback(move |_: ()| save_left_off(api.clone(), state, task, text.peek().clone(), busy, error, on_done));
    rsx! {
        div { class: "timer-note", onkeyup: move |e| if e.key() == Key::Enter { save.call(()) },
            EngineerInput { compact: true, placeholder: "Next: check the bearing", text: text(),
                on_text: move |t: String| text.set(t) }
            div { class: "timer-row",
                Button { small: true, primary: true, busy: busy(), onclick: move |_| save.call(()), "Save" }
                Button { small: true, busy: busy(), onclick: move |_| on_done.call(()), "{cancel}" }
                span { class: "timer-sub", "Only you see it" }
            }
            if let Some(e) = error() {
                div { class: "timer-sub bad-text", "{e}" }
            }
        }
    }
}

/// The question after a stop. It opens on the last note, so a line that
/// still holds needs no typing.
#[component]
pub(crate) fn LeftOffAsk(task: NodeRef, on_done: EventHandler<()>) -> Element {
    let was = use_get::<LeftOff>(move || client::left_off(task));
    match &*was.read() {
        None => rsx! {},
        Some(was) => rsx! {
            LeftOffBox { task, was: was.as_ref().map(|l| l.note.clone()).unwrap_or_default(), cancel: "Skip", on_done }
        },
    }
}

/// What the person wrote when they last left this task; a click changes it.
/// With nothing written it offers a line only when `offer` says so.
#[component]
pub(crate) fn LeftOffLine(task: NodeRef, #[props(default)] offer: bool) -> Element {
    let api = use_api();
    let version = use_timer_version();
    let mut open = use_signal(|| false);
    let left = use_resource(use_reactive!(|task| {
        let api = api.clone();
        let _ = version();
        async move { api.get::<LeftOff>(&client::left_off(task)).await.unwrap_or_default() }
    }));
    use_effect(use_reactive!(|task| {
        let _ = task;
        open.set(false);
    }));
    let now = left.read().clone().unwrap_or_default();
    if open() {
        return rsx! { LeftOffBox { task, was: now.note, on_done: move |_| open.set(false) } };
    }
    if now.note.is_empty() {
        return rsx! {
            if offer {
                button { class: "timer-len", onclick: move |_| open.set(true), "Note where I am" }
            }
        };
    }
    rsx! {
        button { class: "timer-left-off", title: "Your note from last time. Only you see it. Click to change it.",
            onclick: move |_| open.set(true),
            b { "Left off" if let Some(at) = now.at { " {short_date(&local_date(at, local_offset_minutes()))}" } ": " }
            "{now.note}"
        }
    }
}

/// The person's own pay rate: what it is, and a line to set or change it.
/// Zero or an empty box takes it away.
#[component]
fn PayRateLine(mut pay: Signal<Option<Decimal>>, shown: bool) -> Element {
    let api = use_api();
    let mut open = use_signal(|| false);
    let mut text = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let save = move |_| {
        let typed = text.peek().trim().to_string();
        let hourly = parse_money(&typed);
        if hourly.is_none() && !typed.is_empty() {
            error.set(Some("Enter an amount such as 85 or 85.50.".into()));
            return;
        }
        let api = api.clone();
        busy.set(true);
        spawn(async move {
            match api.put::<_, PayRate>(PAY_RATE, &PayRate { hourly }).await {
                Ok(saved) => {
                    pay.set(saved.hourly);
                    error.set(None);
                    open.set(false);
                }
                Err(e) => error.set(Some(e.to_string())),
            }
            busy.set(false);
        });
    };
    let label = match pay() {
        None => "Set my pay rate".to_string(),
        Some(r) if shown => format!("At {} an hour", fmt_money(r)),
        Some(_) => "Change my pay rate".to_string(),
    };
    rsx! {
        button { class: "timer-len", title: "Your own pay rate. Other people's screens never show it.",
            onclick: move |_| {
                let v = *open.peek();
                let current: Option<Decimal> = pay();
                text.set(current.map(|r| r.to_string()).unwrap_or_default());
                error.set(None);
                open.set(!v);
            },
            "{label}" }
        if open() {
            div { class: "timer-sub", "What you are paid an hour. Only you see it." }
            div { class: "timer-row",
                EngineerInput { compact: true, placeholder: "e.g. 85", text: text(),
                    on_text: move |t: String| text.set(t) }
                Button { small: true, primary: true, busy: busy(), onclick: save, "Save" }
            }
            if let Some(e) = error() {
                div { class: "timer-sub bad-text", "{e}" }
            }
        }
    }
}

/// The person's next card, when no timer is on. Looked up again now and then
/// and whenever a timer stops.
fn use_next() -> Resource<Option<MyWorkItem>> {
    let api = use_api();
    let state = use_timer();
    let idle = use_memo(move || state.read().timer.is_none());
    let version = use_timer_version();
    let mut look = use_signal(|| 0u32);
    use_future(move || async move {
        loop {
            tokio_sleep(Duration::from_secs(120)).await;
            if *idle.peek() {
                look += 1;
            }
        }
    });
    use_resource(move || {
        let api = api.clone();
        let idle = idle();
        let _ = (look(), version());
        async move {
            if !idle {
                return None;
            }
            let items: Vec<MyWorkItem> = api.get(&client::my_work()).await.ok()?;
            next::pick(&items).cloned()
        }
    })
}

/// The timer in the sidebar, on every screen. With nothing running it offers
/// the person's next step, one click to start. Running, it shows the clock,
/// what it earns them, and the time left in the stretch; when that is up it asks,
/// and keeps counting until answered. On a break it says whether the break
/// is still on the bill.
#[component]
pub fn TimerBar(on_open: EventHandler<NodeRef>) -> Element {
    let state = use_timer();
    let controls = use_timer_controls();
    let mut fixing = use_signal(|| false);
    let mut real = use_signal(String::new);
    let mut choosing = use_signal(|| false);
    let mut money = use_signal(|| true);
    let today = use_today();
    let mut pay = use_signal(|| None::<Decimal>);
    let api = use_api();
    use_future(move || {
        let api = api.clone();
        async move {
            if let Ok(p) = api.get::<PayRate>(PAY_RATE).await {
                pay.set(p.hourly);
            }
        }
    });
    let next = use_next();
    use_ticks();
    let s = state();

    // Time today: what is saved, plus what is on the clock. Money is the
    // person's own rate on the billable part.
    let on_clock = (s.elapsed_now() / MINUTE_MS) as u32;
    let clock_pays = s.timer.as_ref().is_some_and(|t| t.billable);
    let mut day_minutes = if s.timer.is_some() { on_clock } else { 0 };
    let mut day_billable = if clock_pays { on_clock } else { 0 };
    for e in today.read().iter().flatten() {
        day_minutes += e.minutes;
        if e.billable {
            day_billable += e.minutes;
        }
    }
    let day_money = pay().map(|r| line_amount(day_billable, r));
    let amount = pay().filter(|_| clock_pays).map(|r| line_amount(on_clock, r));
    let day = rsx! {
        if day_minutes > 0 || s.timer.is_some() {
            div { class: "timer-day",
                span { "Today {hours_minutes(day_minutes)}" }
                if let Some(m) = day_money {
                    button { class: "timer-money", title: if money() { "What today's billable time pays you, before approval. Click to hide amounts." } else { "Show amounts" },
                        onclick: move |_| { let v = *money.peek(); money.set(!v); },
                        if money() { "{fmt_money(m)}" } else { "$ ···" }
                    }
                }
            }
            PayRateLine { pay, shown: money() }
        }
    };

    // Asked once, after the time is safely saved, so it can be ignored.
    let mut asking = state;
    let leaving = rsx! {
        for (task, name) in s.leaving.clone() {
            div { key: "{task}", class: "timer-bar",
                div { class: "timer-ask", "Where did you leave off?" }
                div { class: "timer-sub", if let Some(n) = s.notice.clone() { "✓ {n}" } else { "{name}" } }
                LeftOffAsk { task, on_done: move |_| {
                    let mut s = asking.write();
                    s.leaving = None;
                    s.notice = None;
                } }
            }
        }
    };

    let Some(t) = s.timer.clone() else {
        // One thing at a time: while it asks, the next step waits.
        let asks = s.leaving.is_some();
        let offer = next.read().clone().flatten().filter(|_| !asks);
        return rsx! {
            if let Some(e) = s.error.clone() {
                div { class: "timer-bar bad", "{e}" }
            }
            if let Some(n) = s.notice.clone().filter(|_| !asks) {
                div { class: "timer-bar quiet", "✓ {n}" }
            }
            {leaving.clone()}
            if offer.is_some() || day_minutes > 0 {
                div { class: "timer-bar",
                    if let Some(m) = offer {
                        {
                            let tag = next::tag(&m.task);
                            let facts = next::facts(&m.task, &tag.item);
                            let go = suggest_block(facts);
                            let (task, billable, project) = (m.task.id, m.task.billable, m.project.id);
                            let label = tag.item_label.clone();
                            let c = controls.clone();
                            rsx! {
                                div { class: "timer-what", onclick: move |_| on_open.call(project), title: "Open the project's plan",
                                    div { class: "timer-sub", "Next up · {m.project.code}" }
                                    div { class: "timer-task", if label.is_empty() { "{m.task.name}" } else { "{label}" } }
                                    if !label.is_empty() { div { class: "timer-sub", "{m.task.name}" } }
                                }
                                LeftOffLine { task }
                                div { class: "timer-row",
                                    Button { small: true, primary: true, busy: s.busy,
                                        onclick: move |_| c.start(task, tag.clone(), billable, facts),
                                        "▶ Start {go.minutes} min" }
                                }
                                div { class: "timer-sub", "{go.why}" }
                            }
                        }
                    }
                    {day}
                }
            }
        };
    };

    let since = s.since();
    let left = t.block_left(since);
    let up = t.running && left.is_some_and(|l| l <= 0);
    let block = t.block.map(|b| b.minutes).unwrap_or(0);
    let done_share = left
        .map(|l| 100 - (l.max(0) * 100 / (i64::from(block.max(1)) * MINUTE_MS)).min(100))
        .unwrap_or(0);
    let rested = t.away_for(since).is_some_and(|a| a >= BREAK_NUDGE_MS);
    let c = || controls.clone();
    let (c1, c2, c3, c4, c5, c6, c7) = (c(), c(), c(), c(), c(), c(), c());
    let long = s.elapsed_now() > LONG_MS;
    let project = t.project;
    let class = match (t.running, up) {
        (true, true) => "timer-bar on up",
        (true, false) => "timer-bar on",
        _ => "timer-bar paused",
    };
    rsx! {
        {leaving}
        div { class: "{class}",
            div { class: "timer-what", onclick: move |_| on_open.call(project), title: "Open the project's plan",
                div { class: "timer-task", if t.tag.item_label.is_empty() { "{t.task_name}" } else { "{t.tag.item_label}" } }
                div { class: "timer-sub",
                    "{t.project_code}"
                    if !t.tag.item_label.is_empty() { " · {t.task_name}" }
                    if !t.billable { " · non-billable" }
                }
            }
            LeftOffLine { task: t.task, offer: !t.running }
            div { class: "timer-row",
                TimerClock {}
                if let Some(a) = amount.filter(|_| money()) {
                    span { class: "timer-amount", title: "What this pays you so far, before approval", "{fmt_money(a)}" }
                }
            }
            if t.running {
                if let Some(l) = left {
                    if up {
                        div { class: "timer-ask", "{block} min done. Still going?" }
                    } else {
                        div { class: "timer-left", div { style: "width:{done_share}%" } }
                        button { class: "timer-len", title: "Change the length",
                            onclick: move |_| { let v = *choosing.peek(); choosing.set(!v); },
                            "{minutes_up(l)} min left" }
                    }
                } else {
                    button { class: "timer-len", onclick: move |_| { let v = *choosing.peek(); choosing.set(!v); }, "Set a length" }
                }
                if choosing() && !up {
                    div { class: "timer-row",
                        for (n, label) in [(10, "10"), (25, "25"), (50, "50"), (0, "Just a clock")] {
                            {
                                let c = c4.clone();
                                rsx! {
                                    button { key: "{n}", class: if n == block { "tbtn on" } else { "tbtn" }, disabled: s.busy,
                                        onclick: move |_| { c.block(n); choosing.set(false); }, "{label}" }
                                }
                            }
                        }
                    }
                }
                div { class: "timer-row",
                    if up {
                        Button { small: true, primary: true, busy: s.busy, onclick: move |_| c6.block(block), "Yes" }
                    }
                    Button { small: true, busy: s.busy, onclick: move |_| c1.pause(), "Break" }
                    Button { small: true, busy: s.busy,
                        onclick: move |_| if long { fixing.set(true) } else { c3.stop(None) },
                        "Stop"
                    }
                }
            } else {
                div { class: "timer-ask",
                    if rested { "Ready to go back? " } else { "On a break " }
                    "{clock(t.away_for(since).unwrap_or(0))}"
                }
                div { class: "timer-sub", "{break_line(&t, since)}" }
                div { class: "timer-row",
                    Button { small: true, primary: true, busy: s.busy, onclick: move |_| c2.resume(), "I'm back" }
                    Button { small: true, busy: s.busy,
                        onclick: move |_| if long { fixing.set(true) } else { c3.stop(None) },
                        "Stop"
                    }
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
                                    c7.stop(Some(m));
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
            {day}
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
    /// What the plan knows about it; picks the length of the stretch.
    #[props(default)]
    facts: WorkFacts,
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
    let stretch = suggest_block(facts).minutes;
    let what = if tag.item_label.is_empty() {
        String::new()
    } else {
        format!(" on \"{}\"", tag.item_label)
    };
    let title = if elsewhere {
        format!("Start {stretch} min{what} (your other timer is stopped and saved)")
    } else {
        format!("Start {stretch} min{what}")
    };
    match here {
        Some(t) => rsx! {
            span { class: "timer-buttons", onclick: move |e| e.stop_propagation(),
                TimerClock {}
                if t.running {
                    button { class: "tbtn", title: "Take a break: up to 20 minutes stays on the bill once you are back", disabled: s.busy, onclick: move |_| c1.pause(), "‖" }
                } else {
                    button { class: "tbtn", title: "Back to work", disabled: s.busy, onclick: move |_| c2.resume(), "▶" }
                }
                button { class: "tbtn stop", title: "Stop and save", disabled: s.busy, onclick: move |_| c3.stop(None), "■" }
            }
        },
        None => rsx! {
            span { class: "timer-buttons", onclick: move |e| e.stop_propagation(),
                button { class: if compact { "tbtn" } else { "tbtn start" }, title: "{title}", disabled: s.busy || disabled,
                    onclick: move |_| c4.start(task, tag.clone(), billable, facts),
                    if compact { "▶" } else { "▶ Start timer" }
                }
            }
        },
    }
}
