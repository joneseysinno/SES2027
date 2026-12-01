//! Timers: start a clock on a task (or one step of it), pause, resume, switch,
//! and stop. Stopping turns the clock into draft time entries, one per day it
//! ran on, which then go through the usual submit and approve steps.
//!
//! Why the server keeps the clock: a timer that lives only in the app is lost
//! when the app closes, crashes, or the person moves to another computer.
//! Here a timer is a record of start/stop instants, so it keeps "running"
//! with nothing open, and the elapsed time is always worked out from the
//! instants rather than counted up.
//!
//! Rules:
//! * One timer per person. Starting another stops and saves the first.
//! * Time is saved only when it is at least half a minute.
//! * Each day is checked against the 24-hour limit before anything is saved;
//!   if a day would go over (a timer left running overnight), nothing is
//!   saved and the person enters the real time instead.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_ports::fmt::{local_date, next_local_midnight};
use ses_ports::{
    EditTimer, Endpoint, GraphExt, NewEdge, NodeRef, Op, Principal, SavedTime, Segment, SesError,
    SesResult, StartTimer, StopTimer, TimerDto, TimerOutcome, WorkTag, now_ms, segments_elapsed,
    spaces,
};

use crate::dto::*;
use crate::kinds;

use super::service::{ProjectRec, ProjectService, TaskRec, TimeRec};

/// Offsets beyond these are not real time zones.
const MAX_OFFSET: i32 = 14 * 60;

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct TimerRec {
    /// Indexed: a person's timer is found by this.
    pub(super) person: NodeRef,
    pub(super) project: NodeRef,
    pub(super) task: NodeRef,
    #[serde(flatten, default)]
    pub(super) tag: WorkTag,
    pub(super) billable: bool,
    #[serde(default)]
    pub(super) note: String,
    #[serde(default)]
    pub(super) segments: Vec<Segment>,
    pub(super) updated_at: i64,
}

impl TimerRec {
    fn running(&self) -> bool {
        self.segments.last().is_some_and(|s| s.end.is_none())
    }
}

/// Milliseconds worked on each local day, in date order.
pub(super) fn split_by_day(segments: &[Segment], now: i64, offset: i32) -> BTreeMap<String, i64> {
    let mut out: BTreeMap<String, i64> = BTreeMap::new();
    for seg in segments {
        let end = seg.end.unwrap_or(now);
        let mut at = seg.start;
        while at < end {
            let cut = next_local_midnight(at, offset).min(end);
            *out.entry(local_date(at, offset)).or_default() += cut - at;
            at = cut;
        }
    }
    out
}

/// Whole minutes per day, rounded to the nearest minute. Time under half a
/// minute in total is not worth an entry; otherwise at least one minute is
/// kept even if every day rounds down.
pub(super) fn minutes_by_day(by_day: &BTreeMap<String, i64>) -> Vec<(String, u32)> {
    let total: i64 = by_day.values().sum();
    if total < 30_000 {
        return Vec::new();
    }
    let mut out: Vec<(String, u32)> = by_day
        .iter()
        .map(|(d, ms)| (d.clone(), ((ms + 30_000) / 60_000) as u32))
        .collect();
    if out.iter().all(|(_, m)| *m == 0) {
        let busiest = by_day
            .iter()
            .max_by_key(|(_, ms)| **ms)
            .map(|(d, _)| d.clone())
            .expect("total > 0");
        for (d, m) in out.iter_mut() {
            if *d == busiest {
                *m = 1;
            }
        }
    }
    out.retain(|(_, m)| *m > 0);
    out
}

impl ProjectService {
    fn find_timer(&self, person: NodeRef) -> SesResult<Option<(NodeRef, TimerRec)>> {
        for node in self
            .graph
            .find(spaces::TIMER, "person", &person.to_string())?
        {
            if let Some(rec) = self.graph.get_json::<TimerRec>(&node)?
                && rec.person == person
            {
                return Ok(Some((node, rec)));
            }
        }
        Ok(None)
    }

    fn timer_dto(&self, id: NodeRef, rec: &TimerRec, now: i64) -> SesResult<TimerDto> {
        let task_name = self
            .graph
            .get_json::<TaskRec>(&rec.task)?
            .map(|t| t.name)
            .unwrap_or_default();
        let (project_code, project_name) = self
            .graph
            .get_json::<ProjectRec>(&rec.project)?
            .map(|p| (p.code, p.name))
            .unwrap_or_default();
        Ok(TimerDto {
            id,
            person: rec.person,
            project: rec.project,
            project_code,
            project_name,
            task: rec.task,
            task_name,
            tag: rec.tag.clone(),
            billable: rec.billable,
            note: rec.note.clone(),
            segments: rec.segments.clone(),
            running: rec.running(),
            elapsed_ms: segments_elapsed(&rec.segments, now),
            as_of: now,
        })
    }

    /// The caller's timer, if they have one.
    pub fn my_timer(&self, p: &Principal) -> SesResult<Option<TimerDto>> {
        let now = now_ms();
        match self.find_timer(p.person)? {
            Some((id, rec)) => Ok(Some(self.timer_dto(id, &rec, now)?)),
            None => Ok(None),
        }
    }

    /// Timers on a project's tasks, for showing who is working on what.
    pub(super) fn timers_of_project(&self, project: NodeRef) -> SesResult<Vec<TimerDto>> {
        let now = now_ms();
        let mut out = Vec::new();
        for task in self.task_nodes(project)? {
            for edge in self.graph.edges_at(&task, Some(kinds::TIMER_ON))? {
                if let Some(node) = edge.role("timer")
                    && let Some(rec) = self.graph.get_json::<TimerRec>(&node)?
                {
                    out.push(self.timer_dto(node, &rec, now)?);
                }
            }
        }
        Ok(out)
    }

    /// The entries `rec` turns into, and the steps that save them and remove
    /// the timer. Nothing is applied here, so a switch can save the old timer
    /// and start the new one as a single step.
    fn closing_ops(
        &self,
        node: NodeRef,
        rec: &TimerRec,
        now: i64,
        offset: i32,
        minutes: Option<u32>,
    ) -> SesResult<(Vec<SavedTime>, Vec<Op>)> {
        let days: Vec<(String, u32)> = match minutes {
            Some(0) => Vec::new(),
            Some(m) => {
                let first = rec.segments.first().map(|s| s.start).unwrap_or(now);
                vec![(local_date(first, offset), m)]
            }
            None => minutes_by_day(&split_by_day(&rec.segments, now, offset)),
        };
        let project: ProjectRec = self.load(rec.project, spaces::PROJECT, "project")?;
        if !days.is_empty() && project.status == ProjectStatus::Closed {
            return Err(SesError::Conflict(
                "The project was closed while the timer ran; ask its manager to reopen it, or discard the timer".into(),
            ));
        }
        let mut saved = Vec::new();
        let mut ops = Vec::new();
        for (date, m) in days {
            if m > 24 * 60 {
                return Err(SesError::Invalid(format!(
                    "The timer shows more than 24 hours on {date}. Enter the time you really worked."
                )));
            }
            self.check_day_total(rec.person, &date, m, None)
                .map_err(|_| {
                    SesError::Invalid(format!(
                        "Saving this timer would put more than 24 hours on {date}. Enter the time you really worked."
                    ))
                })?;
            let entry = TimeRec {
                project: rec.project,
                task: rec.task,
                person: rec.person,
                date: date.clone(),
                minutes: m,
                note: rec.note.clone(),
                billable: rec.billable,
                status: TimeStatus::Draft,
                reject_reason: None,
                drawn: None,
                approved_by: None,
                updated_at: now,
                tag: rec.tag.clone(),
            };
            let id = self.graph.alloc_node(spaces::TIME_ENTRY)?;
            ops.push(Op::put_json(id, &entry)?);
            ops.push(Op::Link(NewEdge::new(
                kinds::TIME_LOGS,
                vec![
                    Endpoint::new("entry", id),
                    Endpoint::new("task", rec.task),
                    Endpoint::new("person", rec.person),
                ],
            )));
            saved.push(SavedTime {
                entry: id,
                task: rec.task,
                date,
                minutes: m,
            });
        }
        for edge in self.graph.edges_at(&node, Some(kinds::TIMER_ON))? {
            ops.push(Op::Unlink(edge.id));
        }
        ops.push(Op::Delete { node });
        Ok((saved, ops))
    }

    pub fn start_timer(&self, p: &Principal, start: StartTimer) -> SesResult<TimerOutcome> {
        check_offset(start.offset_minutes)?;
        let _lock = self.graph.command();
        let task: TaskRec = self.load(start.task, spaces::TASK, "task")?;
        self.work_access(p, task.project)?;
        let project: ProjectRec = self.load(task.project, spaces::PROJECT, "project")?;
        if project.status == ProjectStatus::Closed {
            return Err(SesError::Conflict("The project is closed".into()));
        }
        let now = now_ms();
        let mut saved = Vec::new();
        let mut ops = Vec::new();
        if let Some((old, rec)) = self.find_timer(p.person)? {
            let (s, o) = self
                .closing_ops(old, &rec, now, start.offset_minutes, None)
                .map_err(|e| {
                    SesError::Conflict(format!("Stop your other timer first: {}", e.message()))
                })?;
            saved = s;
            ops = o;
        }
        let rec = TimerRec {
            person: p.person,
            project: task.project,
            task: start.task,
            tag: start.tag.cleaned(),
            billable: start.billable,
            note: clip(&start.note),
            segments: vec![Segment {
                start: now,
                end: None,
            }],
            updated_at: now,
        };
        let node = self.graph.alloc_node(spaces::TIMER)?;
        ops.push(Op::put_json(node, &rec)?);
        ops.push(Op::Link(NewEdge::new(
            kinds::TIMER_ON,
            vec![
                Endpoint::new("timer", node),
                Endpoint::new("task", start.task),
                Endpoint::new("person", p.person),
            ],
        )));
        self.graph.apply(ops)?;
        Ok(TimerOutcome {
            saved,
            timer: Some(self.timer_dto(node, &rec, now)?),
        })
    }

    fn my_timer_or_err(&self, p: &Principal) -> SesResult<(NodeRef, TimerRec)> {
        self.find_timer(p.person)?
            .ok_or_else(|| SesError::NotFound("You have no timer running".into()))
    }

    pub fn pause_timer(&self, p: &Principal) -> SesResult<TimerOutcome> {
        let _lock = self.graph.command();
        let (node, mut rec) = self.my_timer_or_err(p)?;
        let now = now_ms();
        if let Some(last) = rec.segments.last_mut()
            && last.end.is_none()
        {
            last.end = Some(now.max(last.start));
        }
        rec.updated_at = now;
        self.graph.apply(vec![Op::put_json(node, &rec)?])?;
        Ok(TimerOutcome {
            saved: Vec::new(),
            timer: Some(self.timer_dto(node, &rec, now)?),
        })
    }

    pub fn resume_timer(&self, p: &Principal) -> SesResult<TimerOutcome> {
        let _lock = self.graph.command();
        let (node, mut rec) = self.my_timer_or_err(p)?;
        let now = now_ms();
        if !rec.running() {
            rec.segments.push(Segment {
                start: now,
                end: None,
            });
        }
        rec.updated_at = now;
        self.graph.apply(vec![Op::put_json(node, &rec)?])?;
        Ok(TimerOutcome {
            saved: Vec::new(),
            timer: Some(self.timer_dto(node, &rec, now)?),
        })
    }

    /// Change what the running timer is for: the step, the rate, billable or
    /// not, the note. The time already on it moves with it.
    pub fn edit_timer(&self, p: &Principal, edit: EditTimer) -> SesResult<TimerOutcome> {
        let _lock = self.graph.command();
        let (node, mut rec) = self.my_timer_or_err(p)?;
        let now = now_ms();
        if let Some(tag) = edit.tag {
            rec.tag = tag.cleaned();
        }
        if let Some(b) = edit.billable {
            rec.billable = b;
        }
        if let Some(n) = edit.note {
            rec.note = clip(&n);
        }
        rec.updated_at = now;
        self.graph.apply(vec![Op::put_json(node, &rec)?])?;
        Ok(TimerOutcome {
            saved: Vec::new(),
            timer: Some(self.timer_dto(node, &rec, now)?),
        })
    }

    /// Stop and save. Draft entries appear in My time, ready to submit.
    pub fn stop_timer(&self, p: &Principal, stop: StopTimer) -> SesResult<TimerOutcome> {
        check_offset(stop.offset_minutes)?;
        let _lock = self.graph.command();
        let (node, mut rec) = self.my_timer_or_err(p)?;
        if let Some(n) = stop.note {
            rec.note = clip(&n);
        }
        let now = now_ms();
        let (saved, ops) = self.closing_ops(node, &rec, now, stop.offset_minutes, stop.minutes)?;
        self.graph.apply(ops)?;
        if !saved.is_empty() {
            let total: u32 = saved.iter().map(|s| s.minutes).sum();
            self.note(
                rec.project,
                p.person,
                &format!("timed {} on a task", format_minutes(total)),
            );
        }
        Ok(TimerOutcome { saved, timer: None })
    }

    /// Throw the timer away without saving any time.
    pub fn discard_timer(&self, p: &Principal) -> SesResult<TimerOutcome> {
        let _lock = self.graph.command();
        let (node, _) = self.my_timer_or_err(p)?;
        let mut ops: Vec<Op> = self
            .graph
            .edges_at(&node, Some(kinds::TIMER_ON))?
            .into_iter()
            .map(|e| Op::Unlink(e.id))
            .collect();
        ops.push(Op::Delete { node });
        self.graph.apply(ops)?;
        Ok(TimerOutcome {
            saved: Vec::new(),
            timer: None,
        })
    }
}

fn check_offset(offset: i32) -> SesResult<()> {
    if offset.abs() > MAX_OFFSET {
        return Err(SesError::Invalid("That time zone offset is not real".into()));
    }
    Ok(())
}

fn clip(note: &str) -> String {
    note.trim().chars().take(500).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3_600_000;

    #[test]
    fn a_session_across_midnight_splits_into_two_days() {
        // 2026-12-01 22:00 to 02:00 Denver time (UTC-7): 05:00 to 09:00 UTC.
        let start = 1_796_187_600_000; // 2026-12-02 05:00 UTC
        let segs = [Segment {
            start,
            end: Some(start + 4 * H),
        }];
        let days = minutes_by_day(&split_by_day(&segs, 0, -420));
        assert_eq!(
            days,
            vec![("2026-12-01".into(), 120), ("2026-12-02".into(), 120)]
        );
        // In UTC the same work is one day.
        let days = minutes_by_day(&split_by_day(&segs, 0, 0));
        assert_eq!(days, vec![("2026-12-02".into(), 240)]);
    }

    #[test]
    fn pauses_are_not_counted_and_rounding_is_fair() {
        let t = 1_796_187_600_000;
        let segs = [
            Segment {
                start: t,
                end: Some(t + 20 * 60_000 + 29_000),
            },
            // a 2-hour lunch in between is not time worked
            Segment {
                start: t + 2 * H,
                end: Some(t + 2 * H + 10 * 60_000 + 31_000),
            },
        ];
        // 20m29s + 10m31s = 31m00s
        let days = minutes_by_day(&split_by_day(&segs, 0, 0));
        assert_eq!(days, vec![("2026-12-02".into(), 31)]);
    }

    #[test]
    fn a_few_seconds_saves_nothing_but_forty_seconds_saves_a_minute() {
        let t = 1_796_187_600_000;
        let short = [Segment {
            start: t,
            end: Some(t + 20_000),
        }];
        assert!(minutes_by_day(&split_by_day(&short, 0, 0)).is_empty());
        let longer = [Segment {
            start: t,
            end: Some(t + 40_000),
        }];
        assert_eq!(
            minutes_by_day(&split_by_day(&longer, 0, 0)),
            vec![("2026-12-02".into(), 1)]
        );
    }

    #[test]
    fn a_running_segment_counts_up_to_now() {
        let t = 1_796_187_600_000;
        let segs = [Segment {
            start: t,
            end: None,
        }];
        let days = minutes_by_day(&split_by_day(&segs, t + 90 * 60_000, 0));
        assert_eq!(days, vec![("2026-12-02".into(), 90)]);
    }
}
