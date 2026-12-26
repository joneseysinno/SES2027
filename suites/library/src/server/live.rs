//! The room for each open set (ADR 0204): in memory, never in the ledger.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ses_ports::{NodeRef, Principal, SesError, SesResult, now_ms};
use tokio::sync::Notify;
use tokio::time::Instant;

use super::LibraryService;
use super::markup::{MAX_POINTS, is_color, on_sheet};
use crate::live::{Doing, Here, Live, Seat, Taken, take_in};

/// A window that has said nothing for this long has gone.
const GONE: Duration = Duration::from_secs(10);
/// How long a request is held when nothing moves.
const HOLD: Duration = Duration::from_secs(5);

struct Window {
    now: Seat,
    /// How many points the stroke had before each turn that added to it.
    grew: Vec<(u64, usize)>,
    heard: Instant,
}

struct Room {
    turn: u64,
    windows: BTreeMap<(NodeRef, u32), Window>,
    wake: Arc<Notify>,
}

impl Room {
    fn new() -> Self {
        // From the clock, so a turn from before a restart is always older.
        Self { turn: now_ms().unsigned_abs() * 1000, windows: BTreeMap::new(), wake: Arc::default() }
    }

    fn sweep(&mut self) {
        let before = self.windows.len();
        self.windows.retain(|_, w| w.heard.elapsed() < GONE);
        if self.windows.len() != before {
            self.moved();
        }
    }

    fn moved(&mut self) {
        self.turn += 1;
        self.wake.notify_waiters();
    }

    fn since(&self, me: (NodeRef, u32), after: u64) -> Live {
        // A turn this room never gave: start over.
        let after = if after > self.turn { 0 } else { after };
        let others = self.windows.iter().filter(|(who, _)| **who != me);
        let here = others.map(|((person, _), w)| {
            let mut now = w.now.clone();
            if let Some(Doing::Draw(s)) = &mut now.doing {
                let from = w.grew.iter().filter(|(turn, _)| *turn > after).map(|(_, from)| *from).min().unwrap_or(s.points.len());
                *s = s.tail(from);
            }
            Here { person: *person, now }
        });
        Live { turn: self.turn, here: here.collect() }
    }
}

/// A filing and the edition open: another edition has other sheets.
type Set = (NodeRef, NodeRef);

#[derive(Default)]
pub(super) struct Rooms(Mutex<HashMap<Set, Room>>);

impl Rooms {
    fn with<T>(&self, set: Set, f: impl FnOnce(&mut Room) -> T) -> T {
        let mut rooms = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        rooms.retain(|id, r| {
            r.sweep();
            // Someone may still be listening to an empty room.
            *id == set || !r.windows.is_empty() || Arc::strong_count(&r.wake) > 1
        });
        f(rooms.entry(set).or_insert_with(Room::new))
    }

    fn say(&self, set: Set, person: NodeRef, next: Seat) -> Taken {
        self.with(set, |room| {
            let turn = room.turn + 1;
            let w = room.windows.entry((person, next.seat)).or_insert_with(|| Window { now: Seat::default(), grew: Vec::new(), heard: Instant::now() });
            w.heard = Instant::now();
            let from = if let Some(Doing::Draw(s)) = &next.doing { Some(s.from) } else { None };
            let whole = !take_in(&mut w.now, next);
            match from {
                Some(from) if from > 0 && !whole => w.grew.push((turn, from)),
                Some(0) => w.grew = vec![(turn, 0)],
                _ => w.grew.clear(),
            }
            room.moved();
            Taken { whole }
        })
    }

    fn leave(&self, set: Set, who: (NodeRef, u32)) {
        self.with(set, |room| {
            if room.windows.remove(&who).is_some() {
                room.moved();
            }
        });
    }

    async fn wait(&self, set: Set, me: (NodeRef, u32), after: u64) -> Live {
        let deadline = Instant::now() + HOLD;
        let wake = self.with(set, |room| room.wake.clone());
        loop {
            // Register before reading, so a move in between still wakes us.
            let woken = wake.notified();
            let live = self.with(set, |room| room.since(me, after));
            if live.turn != after || Instant::now() >= deadline {
                return live;
            }
            tokio::select! {
                () = woken => {}
                () = tokio::time::sleep_until(deadline) => {}
            }
        }
    }
}

impl LibraryService {
    /// What one window shows and does now.
    pub fn say_live(&self, p: &Principal, filing: NodeRef, edition: NodeRef, mut next: Seat) -> SesResult<Taken> {
        let can_work = self.may_draw(p, filing, next.page)?;
        self.edition_on(filing, edition)?;
        if !can_work {
            next.doing = None;
        }
        let points: &[[f64; 2]] = match &next.doing {
            Some(Doing::Draw(s)) if !is_color(&s.color) || s.from + s.points.len() > MAX_POINTS || !(0.1..=100.0).contains(&s.width) => {
                return Err(SesError::Invalid("That stroke cannot be shown".into()));
            }
            Some(Doing::Draw(s)) => &s.points,
            Some(Doing::Move { by, .. }) => std::slice::from_ref(by),
            Some(Doing::Stretch { points, .. }) => points,
            None => &[],
        };
        let edges = next.view.map(|[l, t, r, b]| [[l, t], [r, b]]).unwrap_or_default();
        if points.len() > MAX_POINTS || ![points, &edges, next.at.as_slice()].into_iter().all(on_sheet) {
            return Err(SesError::Invalid("That is off the sheet".into()));
        }
        Ok(self.rooms.say((filing, edition), p.person, next))
    }

    pub fn leave_live(&self, p: &Principal, filing: NodeRef, edition: NodeRef, seat: u32) {
        self.rooms.leave((filing, edition), (p.person, seat));
    }

    /// Whether `p` may hear who is on a set.
    pub fn may_hear(&self, p: &Principal, filing: NodeRef, edition: NodeRef) -> SesResult<()> {
        self.may_draw(p, filing, 1)?;
        self.edition_on(filing, edition).map(|_| ())
    }

    /// Everyone else on the set, as soon as something moved after `after`.
    /// Check [`Self::may_hear`] first.
    pub async fn hear_live(&self, p: &Principal, filing: NodeRef, edition: NodeRef, seat: u32, after: u64) -> Live {
        self.rooms.wait((filing, edition), (p.person, seat), after).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::Stroke;
    use crate::markup::MarkKind;

    const SET: Set = (NodeRef::new(57, 1), NodeRef::new(89, 1));
    const ADA: NodeRef = NodeRef::new(1, 1);
    const BEA: NodeRef = NodeRef::new(1, 2);

    fn pen(from: usize, points: usize) -> Seat {
        let points = (from..from + points).map(|i| [i as f64, 0.0]).collect();
        Seat { seat: 1, page: 1, doing: Some(Doing::Draw(Stroke { n: 1, kind: MarkKind::Pen, color: "#d32f2f".into(), width: 1.5, from, points })), ..Default::default() }
    }

    fn drawn(live: &Live) -> (usize, usize) {
        let Some(Doing::Draw(s)) = &live.here[0].now.doing else { panic!("no stroke: {live:?}") };
        (s.from, s.points.len())
    }

    #[tokio::test(start_paused = true)]
    async fn a_stroke_reaches_the_others_a_piece_at_a_time() {
        let rooms = Rooms::default();
        rooms.say(SET, ADA, pen(0, 3));
        let first = rooms.wait(SET, (BEA, 1), 0).await;
        assert_eq!(drawn(&first), (0, 3));

        // Bea waits until Ada draws on; two pieces come as one.
        let (next, ()) = tokio::join!(rooms.wait(SET, (BEA, 1), first.turn), async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            rooms.say(SET, ADA, pen(3, 2));
            rooms.say(SET, ADA, pen(5, 1));
        });
        assert_eq!(drawn(&next), (3, 3));
        // A late arrival has the whole stroke.
        assert_eq!(drawn(&rooms.wait(SET, (NodeRef::new(1, 3), 1), 0).await), (0, 6));
        // After a restart the server does not have the start.
        assert!(Rooms::default().say(SET, ADA, pen(6, 1)).whole);
    }

    #[tokio::test(start_paused = true)]
    async fn a_window_that_goes_quiet_is_gone() {
        let rooms = Rooms::default();
        rooms.say(SET, ADA, pen(0, 2));
        let there = rooms.wait(SET, (BEA, 1), 0).await;
        tokio::time::sleep(GONE).await;
        let gone = rooms.wait(SET, (BEA, 1), there.turn).await;
        assert!(gone.here.is_empty() && gone.turn > there.turn);
        rooms.say(SET, ADA, pen(0, 2));
        rooms.leave(SET, (ADA, 1));
        assert!(rooms.wait(SET, (BEA, 1), 0).await.here.is_empty());
    }
}
