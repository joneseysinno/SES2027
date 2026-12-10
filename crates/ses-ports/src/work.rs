//! How the planning suite drives projects and tasks without naming the
//! project suite's types.
//!
//! The project suite owns a task's identity, name, done flag, assignee and
//! the time logged against it (so invoicing keeps working). The planning suite
//! owns everything a schedule needs on top: phase, department, dates,
//! dependencies, checklist. This port is the seam between the two.

use serde::{Deserialize, Serialize};

use crate::error::SesResult;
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
    /// Put `person` on the team (not as a manager). Nothing changes, and no
    /// permission is needed, if they are already on it.
    fn ensure_member(&self, p: &Principal, project: NodeRef, person: NodeRef) -> SesResult<()>;
    /// Create many tasks as one step. Assignees must already be members.
    fn create_tasks(
        &self,
        p: &Principal,
        project: NodeRef,
        tasks: Vec<NewWorkTask>,
    ) -> SesResult<Vec<WorkTask>>;
    fn tasks(&self, project: NodeRef) -> SesResult<Vec<WorkTask>>;
    fn task(&self, task: NodeRef) -> SesResult<WorkTask>;
    fn assign_task(
        &self,
        p: &Principal,
        task: NodeRef,
        assignee: Option<NodeRef>,
    ) -> SesResult<WorkTask>;
    fn set_task_done(&self, p: &Principal, task: NodeRef, done: bool) -> SesResult<WorkTask>;
    fn rename_task(
        &self,
        p: &Principal,
        task: NodeRef,
        name: &str,
        description: &str,
    ) -> SesResult<WorkTask>;
    /// Remove a task nobody has logged time against.
    fn delete_task(&self, p: &Principal, task: NodeRef) -> SesResult<()>;
    /// Open and done tasks assigned to `person`, on every project.
    fn tasks_assigned_to(&self, person: NodeRef) -> SesResult<Vec<WorkTask>>;
    /// Every time entry on the project's tasks.
    fn time_on_tasks(&self, project: NodeRef) -> SesResult<Vec<TaskTime>>;
    /// Timers (running or paused) on the project's tasks.
    fn timers_on(&self, project: NodeRef) -> SesResult<Vec<TimerDto>>;
}

/// What a stretch of time was for, beyond its task: the step inside the task
/// and the rate that bills it. Time entries and timers both carry one.
#[derive(
    Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode,
)]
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
}

/// One run of a timer, in milliseconds since the Unix epoch. `end` is empty
/// while it runs.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode,
)]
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
    /// Time on the clock when the server answered.
    pub elapsed_ms: i64,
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
