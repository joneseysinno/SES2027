//! Seeing the others at work (ADR 0204): who has the set open, where they
//! point, what they are drawing, and following one of them.

use std::time::Duration;

use dioxus::prelude::*;
use ses_ports::{NodeRef, now_ms};
use ses_ui::{Button, person_name, sleep, use_api, use_directory};
use suite_library::client;
use suite_library::live::{Doing, Live, Seat, Taken, take_in};

/// The shortest time between two messages, each way.
const BEAT: Duration = Duration::from_millis(35);
/// Said this often with nothing new, so the others know this window is open.
const STILL_HERE_MS: i64 = 3000;
const RETRY: Duration = Duration::from_secs(3);

const COLORS: [&str; 8] = ["#7c3aed", "#0e7490", "#be185d", "#15803d", "#c2410c", "#1d4ed8", "#a16207", "#475569"];

pub(super) fn color_of(person: &NodeRef) -> &'static str {
    COLORS[(person.id % COLORS.len() as u128) as usize]
}

/// Someone else's window, without what moves many times a second.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Other {
    pub person: NodeRef,
    pub seat: u32,
    pub page: u32,
    pub calling: bool,
}

impl Other {
    fn key(&self) -> String {
        format!("{}:{}", self.person, self.seat)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Together {
    seat: u32,
    page: Signal<u32>,
    pub others: Signal<Vec<Other>>,
    /// Whose screen this one follows.
    pub following: Signal<Option<(NodeRef, u32)>>,
    calling: Signal<bool>,
    mine: CopyValue<Seat>,
    /// Counts what `mine` has been.
    news: CopyValue<u64>,
}

impl Together {
    /// What `sheet.js` says this window shows and does.
    pub fn say(&mut self, now: Seat) {
        let mut mine = self.mine.write_unchecked();
        // The drawing sends every point once and in order.
        if take_in(&mut mine, now) {
            *self.news.write_unchecked() += 1;
        }
    }

    pub fn stop_following(&mut self) {
        if self.following.peek().is_some() {
            self.following.set(None);
        }
    }

    fn follow(&mut self, who: &Other) {
        self.calling.set(false);
        self.following.set(Some((who.person, who.seat)));
    }

    /// This window as the others should see it.
    fn seat(&self) -> Seat {
        let mut now = self.mine.peek().clone();
        let page = *self.page.peek();
        if now.page != page {
            now = Seat { page, ..Default::default() };
        }
        now.seat = self.seat;
        now.calling = *self.calling.peek();
        if self.following.peek().is_some() {
            // Two people who follow each other would zoom out without end.
            now.view = None;
        }
        now
    }
}

/// Run a drawing call and wait for it, so the next one comes after it.
async fn js_in_turn(call: &str, args: serde_json::Value) {
    let _ = document::eval(&format!("window.sesSheet && window.sesSheet.{call}({args});")).await;
}

pub(super) fn use_together(filing: NodeRef, edition: NodeRef, page: Signal<u32>, ready: Signal<bool>) -> Together {
    let api = use_api();
    let directory = use_directory();
    let me = Together {
        seat: use_hook(rand::random),
        page,
        others: use_signal(Vec::new),
        following: use_signal(|| None),
        calling: use_signal(|| false),
        mine: use_hook(|| CopyValue::new(Seat::default())),
        news: use_hook(|| CopyValue::new(0)),
    };

    let speak = api.clone();
    use_future(move || {
        let api = speak.clone();
        async move {
            let path = client::live(filing, edition);
            // What was last said, and the stroke the server has.
            let (mut said, mut at, mut has) = (None, 0, (0u32, 0usize));
            loop {
                sleep(BEAT).await;
                let state = (*me.news.peek(), *me.page.peek(), *me.calling.peek(), *me.following.peek());
                // Alone, a pointer has nobody to go to.
                let new = match &said {
                    None => true,
                    Some((news, rest)) => *rest != (state.1, state.2, state.3) || (*news != state.0 && !me.others.peek().is_empty()),
                };
                if !new && now_ms() - at < STILL_HERE_MS {
                    continue;
                }
                let mut now = me.seat();
                let mut held = (0, 0);
                if let Some(Doing::Draw(s)) = &mut now.doing {
                    held = (s.n, s.points.len());
                    *s = s.unsent(has.0, has.1);
                }
                match api.post::<_, Taken>(&path, &now).await {
                    Ok(taken) => {
                        has = if taken.whole { (0, 0) } else { held };
                        said = (!taken.whole).then_some((state.0, (state.1, state.2, state.3)));
                        at = now_ms();
                    }
                    Err(_) => {
                        has = (0, 0);
                        sleep(RETRY).await;
                    }
                }
            }
        }
    });

    let hear = api.clone();
    use_future(move || {
        let (api, directory, mut others) = (hear.clone(), directory.clone(), me.others);
        async move {
            while !*ready.peek() {
                sleep(BEAT).await;
            }
            let mut after = 0;
            loop {
                let live = api.get::<Live>(&client::hear_live(filing, edition, me.seat, after)).await;
                let failed = live.is_err();
                // Out of reach: nobody is shown rather than someone frozen.
                let live = live.unwrap_or(Live { turn: 0, here: Vec::new() });
                after = live.turn;
                let mut now = Vec::new();
                let mut shown = Vec::new();
                for h in live.here {
                    let who = Other { person: h.person, seat: h.now.seat, page: h.now.page, calling: h.now.calling };
                    shown.push(serde_json::json!({ "key": who.key(), "name": person_name(&directory, &h.person), "color": color_of(&h.person), "now": h.now }));
                    now.push(who);
                }
                if *others.peek() != now {
                    others.set(now);
                }
                js_in_turn("live", shown.into()).await;
                sleep(if failed { RETRY } else { BEAT }).await;
            }
        }
    });

    // Go where the one followed goes; they may also have left.
    use_effect(move || {
        let (mut me, mut page) = (me, page);
        let Some(who) = *me.following.read() else { return };
        match me.others.read().iter().find(|o| (o.person, o.seat) == who) {
            Some(o) if o.page != *page.peek() => page.set(o.page),
            Some(_) => {}
            None => me.following.set(None),
        }
    });

    use_drop(move || {
        let seat = me.seat;
        dioxus::core::spawn_forever(async move {
            let _ = api.delete(&client::leave_live(filing, edition, seat)).await;
        });
    });
    me
}

/// Everyone else on the set, and following.
#[component]
pub(super) fn OthersBar(together: Together) -> Element {
    let directory = use_directory();
    let mut me = together;
    let others = me.others.read().clone();
    // Always one line high: the sheet must not move when someone comes.
    if others.is_empty() {
        return rsx! { div { class: "sh-here", span { class: "muted", "Nobody else has this set open." } } };
    }
    let (page, following, calling) = (*me.page.read(), *me.following.read(), *me.calling.read());
    let asking = others.iter().find(|o| o.calling && following.is_none() && !calling).cloned();
    rsx! {
        div { class: "sh-here",
            span { class: "muted", "Also here:" }
            for o in others {
                button { key: "{o.key()}", r#type: "button", class: if following == Some((o.person, o.seat)) { "sh-who-chip on" } else { "sh-who-chip" },
                    title: "Follow what they look at",
                    onclick: { let o = o.clone(); move |_| if following == Some((o.person, o.seat)) { me.stop_following() } else { me.follow(&o) } },
                    i { style: "background:{color_of(&o.person)}" }
                    {person_name(&directory, &o.person)}
                    span { class: "muted", if following == Some((o.person, o.seat)) { "following" } else if o.page == page { "this sheet" } else { "sheet {o.page}" } }
                }
            }
            if let Some(o) = asking {
                Button { small: true, primary: true, onclick: { let o = o.clone(); move |_| me.follow(&o) }, "{person_name(&directory, &o.person)} is showing the set. Follow" }
            }
            span { class: "grow" }
            if following.is_some() {
                Button { small: true, onclick: move |_| me.stop_following(), "Stop following" }
            } else {
                Button { small: true, primary: calling, onclick: move |_| me.calling.toggle(), if calling { "Stop showing" } else { "Ask everyone to follow me" } }
            }
        }
    }
}

impl PartialEq for Together {
    fn eq(&self, other: &Self) -> bool {
        self.seat == other.seat
    }
}
