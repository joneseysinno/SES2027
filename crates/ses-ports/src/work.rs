//! How the planning suite drives projects and tasks without naming the
//! project suite's types.
//!
//! The project suite owns a task's identity, name, done flag, assignee and
//! the time logged against it (so invoicing keeps working). The planning suite
//! owns everything a schedule needs on top: phase, department, dates,
//! dependencies, checklist. This port is the seam between the two.

use serde::{Deserialize, Serialize};

use crate::error::SesResult;
use crate::focus::FocusBlock;
use crate::node::NodeRef;
use crate::roles::Principal;
use crate::shared::ProjectSummary;

/// What it takes to open a project: the Project Master columns.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectBasics {
    pub code: String,
    pub name: String,
    pub description: String,
    pub client: Option<NodeRef>,
    /// Project type: house, ICF, lift plan ...
    pub category: String,
    pub address: String,
    pub city: String,
    pub state: String,
}

/// A task as the project suite keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkTask {
    pub id: NodeRef,
    pub project: NodeRef,
    pub name: String,
    pub description: String,
    pub done: bool,
    pub assignee: Option<NodeRef>,
}

/// A task to create.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewWorkTask {
    pub name: String,
    pub description: String,
    pub assignee: Option<NodeRef>,
}

/// One change to a project's tasks or team, for [`ProjectWork::prepare`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskChange {
    /// Put a person on the team (not as a manager). Nothing changes, and no
    /// permission is needed, if they are already on it.
    Join(NodeRef),
    /// The assignee must be a member, or join earlier in the same list.
    Add(NewWorkTask),
    Rename { task: NodeRef, name: String, description: String },
    Assign { task: NodeRef, person: Option<NodeRef> },
    Done { task: NodeRef, done: bool },
    /// Refused once time is logged or a timer is on it.
    Remove(NodeRef),
}

/// Checked changes, ready to be written. The ops belong to the project
/// suite: pass them on unread, in the same `apply` as your own.
#[derive(Debug, Default)]
pub struct Prepared {
    /// The tasks made by [`TaskChange::Add`], in order.
    pub made: Vec<WorkTask>,
    pub ops: Vec<crate::graph::Op>,
    /// What to say on the project's activity feed once it is written.
    pub notes: Vec<String>,
}

/// What the caller may do on one project.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectAccess {
    /// See the project.
    pub read: bool,
    /// Add tasks, tick them off, log time.
    pub work: bool,
    /// Change the team and the plan's shape.
    pub manage: bool,
}

/// Implemented by the project suite. Every call that changes something takes
/// the caller and applies the project suite's own rules.
pub trait ProjectWork: Send + Sync {
    /// Open a project; the caller becomes its manager.
    fn create_project(&self, p: &Principal, new: ProjectBasics) -> SesResult<ProjectSummary>;
    fn access(&self, p: &Principal, project: NodeRef) -> SesResult<ProjectAccess>;
    fn summary(&self, project: NodeRef) -> SesResult<ProjectSummary>;
    /// Check `changes` against the project suite's rules and answer the
    /// steps that write them. Nothing is stored here: the caller adds its own
    /// records and applies everything as one command, so a crash cannot leave
    /// tasks without their plan. Hold the command lock from before this call
    /// until after the `apply`.
    fn prepare(
        &self,
        p: &Principal,
        project: NodeRef,
        changes: Vec<TaskChange>,
    ) -> SesResult<Prepared>;
    /// A project's type, place and status, for a workflow's conditions.
    fn basics(&self, project: NodeRef) -> SesResult<ProjectBasics>;
    /// Every project, open and closed.
    fn projects(&self) -> SesResult<Vec<ProjectSummary>>;
    fn tasks(&self, project: NodeRef) -> SesResult<Vec<WorkTask>>;
    fn task(&self, task: NodeRef) -> SesResult<WorkTask>;
    /// Open and done tasks assigned to `person`, on every project.
    fn tasks_assigned_to(&self, person: NodeRef) -> SesResult<Vec<WorkTask>>;
    /// Every time entry on the project's tasks.
    fn time_on_tasks(&self, project: NodeRef) -> SesResult<Vec<TaskTime>>;
    /// Timers (running or paused) on the project's tasks.
    fn timers_on(&self, project: NodeRef) -> SesResult<Vec<TimerDto>>;
    /// Record time typed in by hand (no timer) as the caller's draft entry.
    fn log_time(&self, p: &Principal, task: NodeRef, new: LogTime) -> SesResult<TaskTime>;
    /// Change one of the caller's own unsubmitted entries. The entry keeps
    /// its node, so the graph's history of it shows every earlier figure.
    fn correct_time(&self, p: &Principal, entry: NodeRef, fix: CorrectTime) -> SesResult<TaskTime>;
    /// Remove one of the caller's own unsubmitted entries; answers its task.
    fn remove_time(&self, p: &Principal, entry: NodeRef) -> SesResult<NodeRef>;
    /// Every figure the entry has had, oldest first (from the graph's
    /// history of the entry's node).
    fn time_history(&self, p: &Principal, entry: NodeRef) -> SesResult<Vec<TimeRevision>>;
}

/// How a time entry got its current figure.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    minicbor::Encode,
    minicbor::Decode,
)]
#[cbor(index_only)]
#[serde(rename_all = "snake_case")]
pub enum TimeSource {
    /// Saved before entries said how they were made.
    #[default]
    #[n(0)]
    Unknown,
    /// Saved by stopping (or switching) a timer.
    #[n(1)]
    Timer,
    /// Typed in by hand.
    #[n(2)]
    Typed,
    /// Changed by hand after it was saved.
    #[n(3)]
    Corrected,
}

impl TimeSource {
    pub fn label(self) -> &'static str {
        match self {
            TimeSource::Unknown => "saved",
            TimeSource::Timer => "timer",
            TimeSource::Typed => "typed in",
            TimeSource::Corrected => "corrected",
        }
    }
}

/// Time typed in by hand against a task (and maybe one of its steps).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogTime {
    /// Work date, `YYYY-MM-DD`.
    pub date: String,
    pub minutes: u32,
    pub billable: bool,
    pub note: String,
    #[serde(flatten)]
    pub tag: WorkTag,
}

/// A hand correction of a saved entry. Absent fields stay as they are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CorrectTime {
    pub minutes: Option<u32>,
    pub date: Option<String>,
    /// Move the time to another step (and its rate).
    pub tag: Option<WorkTag>,
    /// Why it changed ("left the timer running over lunch"). Kept with this
    /// figure in the entry's history.
    pub why: String,
}

/// One figure an entry has had.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeRevision {
    /// When this figure was saved (ms since the Unix epoch).
    pub at: i64,
    pub date: String,
    pub minutes: u32,
    pub item_label: String,
    pub source: TimeSource,
    pub why: String,
}

/// What a stretch of time was for, beyond its task: the step inside the task
/// and the rate that bills it. Time entries and timers both carry one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(default)]
pub struct WorkTag {
    /// A step inside the task (a plan checklist item's key). Empty means the
    /// task as a whole.
    #[n(0)]
    pub item: String,
    /// The step's text when the time was recorded, so reports and invoices
    /// still read well after the step is renamed or removed.
    #[n(1)]
    pub item_label: String,
    /// Which rate bills it (Engineering, Drafting ...). Empty means the
    /// project's default rate.
    #[n(2)]
    pub rate_class: String,
}

impl WorkTag {
    /// Trimmed, with lengths capped, so stored tags stay tidy.
    pub fn cleaned(&self) -> WorkTag {
        fn cap(s: &str, n: usize) -> String {
            s.trim().chars().take(n).collect()
        }
        WorkTag {
            item: cap(&self.item, 40),
            item_label: if self.item.trim().is_empty() {
                String::new()
            } else {
                cap(&self.item_label, 200)
            },
            rate_class: cap(&self.rate_class, 60),
        }
    }
}

/// Departments and types of work the office has renamed, `(old, new)`.
/// Stored plans, templates, time entries and rate schedules may still carry
/// an old name; everything that compares or shows one goes through
/// [`current_work_name`] or [`same_work`], so an old name keeps its rate and
/// its colour and nothing has to be rewritten in place.
///
/// "Construction Management" became "Construction Support" (ADR 0064): the
/// office answers questions that come up while others build (RFIs,
/// submittals, site questions); it does not run construction.
pub const RENAMED_WORK: &[(&str, &str)] = &[("Construction Management", "Construction Support")];

/// The name a department or type of work goes by now (trimmed).
pub fn current_work_name(name: &str) -> String {
    let name = name.trim();
    RENAMED_WORK
        .iter()
        .find(|(old, _)| old.eq_ignore_ascii_case(name))
        .map(|(_, new)| (*new).to_string())
        .unwrap_or_else(|| name.to_string())
}

/// Two department or type-of-work names mean the same thing (case and old
/// names ignored).
pub fn same_work(a: &str, b: &str) -> bool {
    current_work_name(a).eq_ignore_ascii_case(&current_work_name(b))
}

/// One time entry as the planning suite sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskTime {
    pub entry: NodeRef,
    pub task: NodeRef,
    pub person: NodeRef,
    /// Work date, `YYYY-MM-DD`.
    pub date: String,
    pub minutes: u32,
    pub billable: bool,
    #[serde(flatten)]
    pub tag: WorkTag,
    #[serde(default)]
    pub note: String,
    /// How it got its current figure.
    #[serde(default)]
    pub source: TimeSource,
    /// How many times it was changed after it was first saved.
    #[serde(default)]
    pub changes: u32,
    /// Breaks counted in `minutes` (ADR 0139).
    #[serde(default)]
    pub breaks: u32,
    /// Still a draft (or sent back) and not billed: its owner may change it.
    #[serde(default)]
    pub open: bool,
}

/// One run of a timer, in milliseconds since the Unix epoch. `end` is empty
/// while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct Segment {
    #[n(0)]
    pub start: i64,
    #[n(1)]
    pub end: Option<i64>,
}

/// A person's timer. Each person has at most one; it lives on the server so
/// closing the app, a crash, or moving to another computer loses nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerDto {
    pub id: NodeRef,
    pub person: NodeRef,
    pub project: NodeRef,
    pub project_code: String,
    pub project_name: String,
    pub task: NodeRef,
    pub task_name: String,
    #[serde(flatten)]
    pub tag: WorkTag,
    pub billable: bool,
    pub note: String,
    /// Runs so far, oldest first. Pausing closes the last one.
    pub segments: Vec<Segment>,
    pub running: bool,
    /// Time on the clock when the server answered: work plus paid breaks,
    /// which is what stopping would save.
    pub elapsed_ms: i64,
    /// The paid breaks in `elapsed_ms`.
    #[serde(default)]
    pub break_ms: i64,
    /// How much more break time today can bill.
    #[serde(default)]
    pub break_left_ms: i64,
    /// The stretch being worked, if any.
    #[serde(default)]
    pub block: Option<FocusBlock>,
    /// The server's clock when it answered.
    pub as_of: i64,
}

impl TimerDto {
    /// Time on the clock `since_ms` after the answer arrived (measured on
    /// the caller's own clock, so a skewed clock does not matter).
    pub fn elapsed_after(&self, since_ms: i64) -> i64 {
        if self.running {
            self.elapsed_ms + since_ms.max(0)
        } else {
            self.elapsed_ms
        }
    }

    /// Time left in the block; below zero once it is up.
    pub fn block_left(&self, since_ms: i64) -> Option<i64> {
        self.block
            .map(|b| b.left(self.elapsed_after(since_ms) - self.break_ms))
    }

    /// How long the present break has lasted, when not running.
    pub fn away_for(&self, since_ms: i64) -> Option<i64> {
        let end = self.segments.last()?.end?;
        Some((self.as_of - end).max(0) + since_ms.max(0))
    }

    /// Whether coming back `since_ms` after the answer still bills the
    /// whole break.
    pub fn break_is_paid(&self, since_ms: i64) -> bool {
        self.billable
            && self.away_for(since_ms).is_some_and(|m| {
                m <= crate::focus::LONGEST_PAID_BREAK_MS.min(self.break_left_ms)
            })
    }
}

/// Total time in `segments`, counting a running one up to `now`.
pub fn segments_elapsed(segments: &[Segment], now: i64) -> i64 {
    segments
        .iter()
        .map(|s| (s.end.unwrap_or(now) - s.start).max(0))
        .sum()
}

/// Start the caller's timer. A timer already running is stopped and saved
/// first, so switching tasks is one click.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartTimer {
    pub task: NodeRef,
    #[serde(flatten)]
    pub tag: WorkTag,
    #[serde(default = "yes")]
    pub billable: bool,
    #[serde(default)]
    pub note: String,
    /// The caller's offset from UTC in minutes (Denver in winter is -420),
    /// used to date the time saved from a timer it replaces.
    #[serde(default)]
    pub offset_minutes: i32,
    /// Work in a block this long. Empty: just a clock.
    #[serde(default)]
    pub block_minutes: Option<u32>,
}

/// Stop the caller's timer and save its time as draft entries, one per day
/// it ran on.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StopTimer {
    /// The caller's offset from UTC in minutes; decides which day is which.
    pub offset_minutes: i32,
    /// Save this many minutes instead (for a timer left running by mistake),
    /// dated the day it started.
    pub minutes: Option<u32>,
    /// Replaces the timer's note when given.
    pub note: Option<String>,
}

/// Change a timer while it runs; absent fields stay as they are.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EditTimer {
    pub tag: Option<WorkTag>,
    pub billable: Option<bool>,
    pub note: Option<String>,
    /// Begin a new block this long from now; 0 drops the block and leaves
    /// just the clock.
    pub block_minutes: Option<u32>,
}

/// A time entry a timer just saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedTime {
    pub entry: NodeRef,
    pub task: NodeRef,
    pub date: String,
    pub minutes: u32,
}

/// What a timer action left behind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerOutcome {
    /// Entries saved by this action (stopping, or switching away).
    pub saved: Vec<SavedTime>,
    /// The caller's timer now, if any.
    pub timer: Option<TimerDto>,
}

fn yes() -> bool {
    true
}

#[cfg(test)]
mod rename_tests {
    use super::*;

    #[test]
    fn old_work_names_read_as_the_new_ones() {
        assert_eq!(
            current_work_name(" construction management "),
            "Construction Support"
        );
        assert_eq!(current_work_name("Engineering"), "Engineering");
        assert!(same_work("Construction Management", "construction support"));
        assert!(!same_work("Drafting", "Engineering"));
    }
}
