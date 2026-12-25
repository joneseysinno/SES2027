//! Marks on their way to the server (ADR 0199).
//!
//! A change is on this computer's disk before the screen says it is made,
//! and stays there until the server answers. The server takes the same
//! change twice without harm, so after a lost answer it is just sent again.
//! The outbox sits above the router: leaving a sheet stops nothing, and
//! what the last session could not send goes when SES starts.

use dioxus::prelude::*;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use ses_ports::{NodeRef, now_ms};
use ses_ui::kept::Kept;
use ses_ui::{ApiClient, use_api, use_principal};
use std::time::Duration;
use suite_library::client;
use suite_library::markup::{Change, Changed, MarkDto, lay_over};

const RETRY: Duration = Duration::from_secs(3);
/// The most sent at once (the server takes 500).
const BATCH: usize = 200;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Item {
    filing: NodeRef,
    /// The edition drawn on. Not in one kept by an older SES: the server
    /// takes the one the project is at.
    #[serde(default)]
    edition: Option<NodeRef>,
    page: u32,
    change: Change,
}

impl Item {
    fn on(&self, sheet: &Sheet) -> bool {
        (self.filing, self.edition, self.page) == (sheet.filing, Some(sheet.edition), sheet.page)
    }
}

/// One page of one edition of a filing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sheet {
    pub filing: NodeRef,
    pub edition: NodeRef,
    pub page: u32,
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Waiting,
    /// Stored; the page has it from this revision on. Drawn from here until
    /// the page is read again, so a mark never blinks.
    Landed(u64),
    Refused(String),
}

#[derive(Clone, Debug, PartialEq)]
struct Sending {
    name: String,
    item: Item,
    state: State,
}

/// What the sheet says about saving.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Standing {
    Saved,
    Sending(usize),
    /// The server cannot be reached; this many are kept here.
    Offline(usize),
    Refused(usize, String),
}

#[derive(Clone, Copy)]
pub(crate) struct Outbox {
    items: Signal<Vec<Sending>>,
    offline: Signal<bool>,
    /// Why the last change is only in memory.
    unkept: Signal<Option<String>>,
    kept: CopyValue<Option<Kept>>,
    me: CopyValue<NodeRef>,
    last: CopyValue<i64>,
    wake: Coroutine<()>,
}

/// Provide the outbox. Call once, above the router, for the signed-in person.
pub fn provide_outbox() {
    let api = use_api();
    let me = use_principal().person;
    let kept = use_hook(|| CopyValue::new(Kept::open(&["unsent", &api.base_url(), &me.to_string()])));
    let mut items = use_signal(|| left_over(kept.peek().as_ref()));
    let offline = use_signal(|| false);
    let unkept = use_signal(|| None);
    let last = use_hook(|| CopyValue::new(0));
    let me = use_hook(|| CopyValue::new(me));
    let wake = use_coroutine(move |mut woken: UnboundedReceiver<()>| {
        let api = api.clone();
        async move {
            loop {
                while send_some(&api, &mut items, offline, kept).await {}
                if woken.next().await.is_none() {
                    return;
                }
            }
        }
    });
    use_context_provider(|| Outbox { items, offline, unkept, kept, me, last, wake });
}

pub(crate) fn use_outbox() -> Outbox {
    use_context()
}

fn left_over(kept: Option<&Kept>) -> Vec<Sending> {
    let all = kept.map(Kept::all).unwrap_or_default();
    all.into_iter()
        .filter_map(|(name, bytes)| Some(Sending { name, item: serde_json::from_slice(&bytes).ok()?, state: State::Waiting }))
        .collect()
}

/// The oldest waiting change and those behind it for the same page.
fn next_batch(items: &[Sending]) -> Vec<Sending> {
    let mut waiting = items.iter().filter(|s| s.state == State::Waiting);
    let Some(first) = waiting.next() else { return vec![] };
    let same = |s: &&Sending| (s.item.filing, s.item.edition, s.item.page) == (first.item.filing, first.item.edition, first.item.page);
    std::iter::once(first).chain(waiting.filter(same)).take(BATCH).cloned().collect()
}

/// `false` when nothing waits.
async fn send_some(api: &ApiClient, items: &mut Signal<Vec<Sending>>, mut offline: Signal<bool>, kept: CopyValue<Option<Kept>>) -> bool {
    let batch = next_batch(&items.peek());
    let Some(first) = batch.first() else { return false };
    let path = client::marks(first.item.filing, first.item.edition, first.item.page);
    let changes: Vec<&Change> = batch.iter().map(|s| &s.item.change).collect();
    let states: Vec<State> = match api.post::<_, Changed>(&path, &changes).await {
        Ok(done) => {
            let mut why = done.refused.into_iter();
            batch.iter().map(|_| why.next().flatten().map_or(State::Landed(done.revision), State::Refused)).collect()
        }
        // No server, one that is failing, or a sign-in that ran out: the
        // change is not at fault, so it waits.
        Err(e) if e.status == 0 || e.status == 401 || e.status >= 500 => {
            offline.set(true);
            ses_ui::sleep(RETRY).await;
            return true;
        }
        Err(e) => vec![State::Refused(e.message); batch.len()],
    };
    if *offline.peek() {
        offline.set(false);
    }
    items.with_mut(|all| {
        for (sent, state) in batch.iter().zip(states) {
            if let (State::Landed(_), Some(k)) = (&state, kept.peek().as_ref()) {
                k.remove(&sent.name);
            }
            if let Some(s) = all.iter_mut().find(|s| s.name == sent.name) {
                s.state = state;
            }
        }
    });
    true
}

impl Outbox {
    /// Keep a change on this computer and send it.
    pub fn send(&self, sheet: Sheet, change: Change) {
        // Names sort in the order the changes were made.
        let mut last = self.last;
        let at = (now_ms() * 1000).max(*last.peek() + 1);
        last.set(at);
        let sending = Sending { name: format!("{at:020}-{:08x}", rand::random::<u32>()), item: Item { filing: sheet.filing, edition: Some(sheet.edition), page: sheet.page, change }, state: State::Waiting };
        let written = match (self.kept.peek().as_ref(), serde_json::to_vec(&sending.item)) {
            (Some(k), Ok(bytes)) => k.put(&sending.name, &bytes).map_err(|e| e.to_string()),
            (None, _) => Err("there is no folder for it".into()),
            (_, Err(e)) => Err(e.to_string()),
        };
        let mut unkept = self.unkept;
        let failed = written.err();
        if *unkept.peek() != failed {
            unkept.set(failed);
        }
        let mut items = self.items;
        items.write().push(sending);
        self.wake.send(());
    }

    /// The page as this person should see it now.
    pub fn over(&self, sheet: Sheet, stored: &[MarkDto], revision: u64) -> Vec<MarkDto> {
        let items = self.items.read();
        let waiting = items
            .iter()
            .filter(|s| s.item.on(&sheet) && !matches!(s.state, State::Landed(r) if r <= revision))
            .map(|s| &s.item.change);
        lay_over(stored, waiting, *self.me.peek(), now_ms())
    }

    /// The page was read at `revision`: forget what it already has.
    pub fn settle(&self, sheet: Sheet, revision: u64) {
        let old = |s: &Sending| s.item.on(&sheet) && matches!(s.state, State::Landed(r) if r <= revision);
        if self.items.peek().iter().any(old) {
            let mut items = self.items;
            items.with_mut(|all| all.retain(|s| !old(s)));
        }
    }

    pub fn standing(&self) -> Standing {
        let items = self.items.read();
        let refused = items.iter().filter_map(|s| if let State::Refused(why) = &s.state { Some(why) } else { None });
        let (refused, why) = refused.fold((0, None), |(n, first), why| (n + 1, first.or(Some(why))));
        let waiting = items.iter().filter(|s| s.state == State::Waiting).count();
        match why {
            _ if waiting > 0 && *self.offline.read() => Standing::Offline(waiting),
            Some(why) => Standing::Refused(refused, why.clone()),
            None if waiting > 0 => Standing::Sending(waiting),
            None => Standing::Saved,
        }
    }

    pub fn unkept(&self) -> Option<String> {
        self.unkept.read().clone()
    }

    pub fn try_again(&self) {
        let mut items = self.items;
        items.with_mut(|all| {
            for s in all.iter_mut().filter(|s| matches!(s.state, State::Refused(_))) {
                s.state = State::Waiting;
            }
        });
        self.wake.send(());
    }

    /// Let go of what the server refused.
    pub fn drop_refused(&self) {
        let mut items = self.items;
        items.with_mut(|all| {
            all.retain(|s| {
                let refused = matches!(s.state, State::Refused(_));
                if let (true, Some(k)) = (refused, self.kept.peek().as_ref()) {
                    k.remove(&s.name);
                }
                !refused
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use suite_library::markup::What;

    #[test]
    fn a_batch_is_one_page_in_the_order_drawn() {
        let s = |name: &str, page, state| Sending {
            name: name.into(),
            item: Item { filing: NodeRef::new(57, 1), edition: None, page, change: Change { mark: NodeRef::new(90, 1), what: What::Remove } },
            state,
        };
        let items = [s("a", 1, State::Landed(3)), s("b", 2, State::Waiting), s("c", 1, State::Waiting), s("d", 2, State::Refused("no".into())), s("e", 2, State::Waiting)];
        let names: Vec<String> = next_batch(&items).into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["b", "e"]);
        assert!(next_batch(&items[..1]).is_empty());
    }
}
