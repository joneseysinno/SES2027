//! Focus blocks and paid breaks: the rules, with no storage and no screen.
//!
//! A person starts a task and gets a stretch of time suited to it
//! ([`suggest_block`]). When the stretch is up the app asks; the clock never
//! stops by itself. Short breaks stay on the bill up to an allowance
//! ([`paid_breaks`]). The server applies these when it saves time; the
//! screens use the same functions, so the clock and the saved entry agree.
//! ADR 0135.

use serde::{Deserialize, Serialize};

use crate::Segment;
use crate::node::NodeRef;

pub const MINUTE_MS: i64 = 60_000;

/// A break longer than this is not a break: none of it is billed.
pub const LONGEST_PAID_BREAK_MS: i64 = 20 * MINUTE_MS;
/// Break time that may be billed for every [`WORK_PER_ALLOWANCE_MS`] begun.
pub const BREAK_ALLOWANCE_MS: i64 = 15 * MINUTE_MS;
pub const WORK_PER_ALLOWANCE_MS: i64 = 120 * MINUTE_MS;
/// When to say "ready to go back?".
pub const BREAK_NUDGE_MS: i64 = 5 * MINUTE_MS;

/// What a person already has on a day, outside the timer being looked at.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DaySoFar {
    /// Work, without breaks.
    pub work_ms: i64,
    /// Breaks already billed.
    pub break_ms: i64,
}

/// Break time a day with this much on it can still bill. The first 15
/// minutes are there from the start, so an early five-minute break counts.
pub fn break_left(day: DaySoFar) -> i64 {
    let blocks = day.work_ms.max(0) / WORK_PER_ALLOWANCE_MS + 1;
    (blocks * BREAK_ALLOWANCE_MS - day.break_ms).max(0)
}

/// The part of each gap between runs that is billed, as runs of their own,
/// oldest first. `day` answers which day an instant is on and what that day
/// already holds. The gap after the last run is still open and is never
/// counted: a break is paid once work goes on.
pub fn paid_breaks<D: Ord + Clone>(
    segments: &[Segment],
    now: i64,
    day: impl Fn(i64) -> (D, DaySoFar),
) -> Vec<Segment> {
    let mut days = std::collections::BTreeMap::<D, DaySoFar>::new();
    let mut out = Vec::new();
    for (i, run) in segments.iter().enumerate() {
        let end = run.end.unwrap_or(now);
        // Work is put on the day it ended: only the allowance reads it.
        let (date, before) = day(end);
        let sum = days.entry(date).or_insert(before);
        sum.work_ms += (end - run.start).max(0);
        let Some(next) = segments.get(i + 1) else { break };
        let gap = next.start - end;
        if gap <= 0 || gap > LONGEST_PAID_BREAK_MS {
            continue;
        }
        let paid = gap.min(break_left(*sum));
        if paid > 0 {
            sum.break_ms += paid;
            out.push(Segment {
                start: end,
                end: Some(end + paid),
            });
        }
    }
    out
}

/// A stretch of work, measured in time worked (breaks do not use it up).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct FocusBlock {
    #[n(0)]
    pub minutes: u32,
    /// Time worked on the timer when the block began.
    #[n(1)]
    pub from_ms: i64,
}

impl FocusBlock {
    /// Time left after `work_ms` on the timer; below zero once it is up.
    pub fn left(&self, work_ms: i64) -> i64 {
        i64::from(self.minutes) * MINUTE_MS - (work_ms - self.from_ms)
    }
}

/// What is known about a piece of work when its timer starts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorkFacts {
    /// Its estimate; 0 when nobody gave one.
    pub estimate_minutes: u32,
    /// Already logged on it.
    pub logged_minutes: u32,
}

/// A block length and the reason for it, in words a person reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Suggestion {
    pub minutes: u32,
    pub why: &'static str,
}

/// How long to go for, from the task alone, so nobody has to choose.
pub fn suggest_block(f: WorkFacts) -> Suggestion {
    if f.logged_minutes == 0 {
        return Suggestion {
            minutes: 10,
            why: "Just ten minutes to get it going",
        };
    }
    let left = f.estimate_minutes.saturating_sub(f.logged_minutes);
    if (1..=35).contains(&left) {
        return Suggestion {
            minutes: left.div_ceil(5).max(2) * 5,
            why: "About what is left on the estimate",
        };
    }
    if left >= 180 {
        return Suggestion {
            minutes: 50,
            why: "Under way with hours left: a longer stretch",
        };
    }
    Suggestion {
        minutes: 25,
        why: "A usual stretch",
    }
}

/// Asks what an hour of one type of work is billed at on a project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RateAsk {
    pub project: NodeRef,
    #[serde(default)]
    pub class: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: i64 = MINUTE_MS;

    /// Runs from `(start, end)` in minutes.
    fn runs(list: &[(i64, i64)]) -> Vec<Segment> {
        list.iter()
            .map(|(a, b)| Segment { start: a * M, end: Some(b * M) })
            .collect()
    }

    fn paid(list: &[(i64, i64)], before: DaySoFar) -> Vec<i64> {
        paid_breaks(&runs(list), 0, |_| ((), before))
            .iter()
            .map(|s| (s.end.unwrap() - s.start) / M)
            .collect()
    }

    #[test]
    fn a_five_minute_break_stays_on_the_bill() {
        assert_eq!(paid(&[(0, 25), (30, 55)], DaySoFar::default()), [5]);
    }

    #[test]
    fn twenty_minutes_is_a_break_and_a_minute_more_is_not() {
        let day = DaySoFar { work_ms: 240 * M, break_ms: 0 };
        assert_eq!(paid(&[(0, 60), (80, 90)], day), [20]);
        assert!(paid(&[(0, 60), (81, 90)], day).is_empty());
    }

    #[test]
    fn fifteen_minutes_for_every_two_hours_begun() {
        // Pomodoro all morning: three breaks use up the first two hours'
        // allowance, the fourth is not paid, the fifth is in the next two.
        let list = [(0, 25), (30, 55), (60, 85), (90, 115), (120, 145), (150, 175)];
        assert_eq!(paid(&list, DaySoFar::default()), [5, 5, 5, 5]);
        let starts: Vec<i64> = paid_breaks(&runs(&list), 0, |_| ((), DaySoFar::default()))
            .iter()
            .map(|s| s.start / M)
            .collect();
        assert_eq!(starts, [25, 55, 85, 145]);
    }

    #[test]
    fn a_break_past_the_allowance_is_paid_in_part() {
        let day = DaySoFar { work_ms: 60 * M, break_ms: 8 * M };
        assert_eq!(paid(&[(0, 20), (30, 40)], day), [7]);
    }

    #[test]
    fn the_break_you_are_on_waits_until_you_are_back() {
        assert!(paid(&[(0, 25)], DaySoFar::default()).is_empty());
    }

    #[test]
    fn each_day_has_its_own_allowance() {
        // The day turns at minute 100.
        let list = runs(&[(0, 60), (75, 90), (95, 110), (120, 130)]);
        let got: Vec<i64> = paid_breaks(&list, 0, |at| (at / M >= 100, DaySoFar::default()))
            .iter()
            .map(|s| (s.end.unwrap() - s.start) / M)
            .collect();
        assert_eq!(got, [15, 10]);
    }

    #[test]
    fn the_block_fits_the_task() {
        let f = |estimate_minutes, logged_minutes| {
            suggest_block(WorkFacts { estimate_minutes, logged_minutes }).minutes
        };
        assert_eq!(f(480, 0), 10);
        assert_eq!(f(480, 30), 50);
        assert_eq!(f(120, 60), 25);
        assert_eq!(f(120, 98), 25);
        assert_eq!(f(120, 103), 20);
        assert_eq!(f(120, 119), 10);
        // Over the estimate, or none given.
        assert_eq!(f(60, 90), 25);
        assert_eq!(f(0, 90), 25);
    }

    #[test]
    fn a_block_counts_work_only() {
        let b = FocusBlock { minutes: 25, from_ms: 10 * M };
        assert_eq!(b.left(20 * M), 15 * M);
        assert_eq!(b.left(40 * M), -5 * M);
    }
}
