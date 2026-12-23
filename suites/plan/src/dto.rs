//! Wire types for the planning suite. The server and the desktop UI share them.

use serde::{Deserialize, Deserializer, Serialize};
use ses_ports::cbor::Later;
use ses_ports::{NodeRef, ProjectAccess, ProjectBasics, ProjectSummary, TaskTime, TimerDto};

use crate::flow::StepRule;

/// Departments offered for a task. A template may use others (typed in);
/// these are the ones the pickers suggest, in this order. "Construction
/// Support" was "Construction Management" until 2026-12-15 (ADR 0064); the
/// old name still reads as the new one (`ses_ports::current_work_name`).
pub const DEPARTMENTS: &[&str] = &["Office", "Engineering", "Drafting", "Construction Support"];

/// One stage of a job (Intake, Design, Drafting, Field ...). `key` is stable
/// inside one template or plan; `name` is what people read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct Phase {
    #[n(0)]
    pub key: String,
    #[n(1)]
    pub name: String,
}

impl Phase {
    pub fn new(key: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
        }
    }
}

/// A task inside a template.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct TemplateTask {
    /// Stable within the template; dependencies name it.
    #[n(0)]
    pub key: String,
    #[n(1)]
    pub name: String,
    #[serde(default)]
    #[n(2)]
    pub description: String,
    /// The `key` of its phase.
    #[n(3)]
    pub phase: String,
    #[n(4)]
    pub department: String,
    /// Earliest start, in working days after the job starts.
    #[serde(default)]
    #[n(5)]
    pub offset: u32,
    /// Working days it takes (0 for a one-day milestone).
    #[serde(default = "one")]
    #[n(6)]
    pub days: u32,
    /// Estimated hours of effort, for loading people (0 = no estimate).
    #[serde(default)]
    #[n(7)]
    pub hours: u32,
    /// Keys of tasks that must finish first.
    #[serde(default)]
    #[n(8)]
    pub depends_on: Vec<String>,
    /// Steps to tick off inside the task.
    #[serde(default)]
    #[n(9)]
    pub checklist: Vec<String>,
    /// Which rate bills its time; empty means its department's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[n(10)]
    pub rate_class: String,
    /// Time on it is billable unless the template says otherwise.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    #[n(11)]
    pub billable: bool,
    /// Conditions, proof, approval and reactions. Plain steps have none.
    #[serde(default, skip_serializing_if = "plain")]
    #[n(12)]
    pub rule: Later<StepRule>,
}

fn plain(r: &Later<StepRule>) -> bool {
    r.0 == StepRule::default()
}

fn one() -> u32 {
    1
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

/// Everything a person edits on a template.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(default)]
pub struct TemplateBody {
    #[n(0)]
    pub name: String,
    #[n(1)]
    pub description: String,
    /// Project type it suits: suggested on the new project (house, ICF ...).
    #[n(2)]
    pub category: String,
    #[n(3)]
    pub phases: Vec<Phase>,
    #[n(4)]
    pub tasks: Vec<TemplateTask>,
}

impl TemplateBody {
    /// Total estimated hours, and per department in [`DEPARTMENTS`] order
    /// (others after).
    pub fn hours_by_department(&self) -> Vec<(String, u32)> {
        let mut out: Vec<(String, u32)> = Vec::new();
        for t in &self.tasks {
            match out.iter_mut().find(|(d, _)| *d == t.department) {
                Some((_, h)) => *h += t.hours,
                None => out.push((t.department.clone(), t.hours)),
            }
        }
        out.sort_by_key(|(d, _)| department_rank(d));
        out
    }

    /// Departments the template uses, in [`DEPARTMENTS`] order.
    pub fn departments(&self) -> Vec<String> {
        self.hours_by_department()
            .into_iter()
            .map(|(d, _)| d)
            .collect()
    }
}

/// Sort key that puts the standard departments first, in their order.
pub fn department_rank(d: &str) -> (usize, String) {
    let i = DEPARTMENTS
        .iter()
        .position(|x| ses_ports::same_work(x, d))
        .unwrap_or(DEPARTMENTS.len());
    (i, d.to_ascii_lowercase())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateDto {
    pub id: NodeRef,
    #[serde(flatten)]
    pub body: TemplateBody,
    /// Set on the templates that ship with the app (`residential-wood` ...).
    #[serde(default)]
    pub starter: Option<String>,
    #[serde(default)]
    pub archived: bool,
    /// Counts up each time its content is saved. Jobs stay on the version
    /// they started with until someone moves them.
    #[serde(default)]
    pub version: u32,
    /// Jobs on an older version than this are asked to move.
    #[serde(default)]
    pub required: u32,
    #[serde(default)]
    pub owner: Owner,
    #[serde(default)]
    pub came_from: Option<CameFrom>,
    /// How many plans were started from it.
    #[serde(default)]
    pub used: u32,
    /// Milliseconds since the Unix epoch.
    #[serde(default)]
    pub updated_at: i64,
    /// Graph version; send back as `?version=` on save.
    #[serde(default)]
    pub revision: u64,
    /// The caller may edit, archive and delete it.
    #[serde(default)]
    pub can_edit: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DuplicateTemplate {
    /// Defaults to "Copy of <name>".
    #[serde(default)]
    pub name: Option<String>,
    /// Whose copy it is.
    #[serde(default)]
    pub owner: Owner,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveTemplate {
    pub archived: bool,
}

/// Where a task stands. `Done` mirrors the project suite's done flag.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(rename_all = "snake_case")]
#[cbor(index_only)]
pub enum Stage {
    #[default]
    #[n(0)]
    Todo,
    #[n(1)]
    Doing,
    #[n(2)]
    Review,
    #[n(3)]
    Done,
}

impl Stage {
    pub const ALL: [Stage; 4] = [Stage::Todo, Stage::Doing, Stage::Review, Stage::Done];

    pub fn label(self) -> &'static str {
        match self {
            Stage::Todo => "To do",
            Stage::Doing => "In progress",
            Stage::Review => "In review",
            Stage::Done => "Done",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Stage::Todo => "todo",
            Stage::Doing => "doing",
            Stage::Review => "review",
            Stage::Done => "done",
        }
    }

    pub fn from_id(s: &str) -> Option<Stage> {
        Stage::ALL.into_iter().find(|x| x.id() == s)
    }
}

/// A step inside a card. Time can be recorded against one step, so a card's
/// hours split by what they were spent on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub struct CheckItem {
    /// Stable inside its card; time entries name it. The server fills it in
    /// for new steps.
    #[serde(default)]
    #[n(0)]
    pub key: String,
    #[n(1)]
    pub text: String,
    #[serde(default)]
    #[n(2)]
    pub done: bool,
    /// Bill this step at another type of work's rate (empty: the card's).
    #[serde(default)]
    #[n(3)]
    pub rate_class: String,
}

impl CheckItem {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Default::default()
        }
    }
}

/// Something a card is about: a thing, a calculation, a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AboutLink {
    /// Names the link; send it back to take the link away.
    pub key: String,
    pub name: String,
    /// The record itself. `None` once it was deleted: the card remembers
    /// the name, so a lost link is seen instead of silently dropped.
    pub node: Option<NodeRef>,
}

/// Whether an approval stop has been passed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(rename_all = "snake_case")]
#[cbor(index_only)]
pub enum Passed {
    #[default]
    #[n(0)]
    No,
    #[n(1)]
    Approved,
    /// Someone let the work go on without the approval, and said why.
    #[n(2)]
    Overridden,
}

/// One of a step's "done when" facts, as it stands now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeedDto {
    /// "every calculation is issued (wall)".
    pub label: String,
    pub met: bool,
    /// "3 of 5 calculations issued".
    pub says: String,
}

/// Something that happened to a card, kept for good.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardEvent {
    /// `approved`, `overridden`, `sent_back`, `reassigned`, `reopened`,
    /// `accepted`, `finished`, `reminder`, `asked`, `refused`, `told`.
    pub kind: String,
    pub by: Option<NodeRef>,
    /// Who it was given to, for `reassigned`.
    #[serde(default)]
    pub whom: Option<NodeRef>,
    /// Milliseconds since the Unix epoch.
    pub at: i64,
    pub says: String,
    pub round: u32,
}

/// A card as a step of a workflow. Everything but `rule` and the log is
/// worked out when read; only a person's decisions are stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StepFlow {
    pub rule: StepRule,
    /// Which of the plan's runs it belongs to, and its step there. A card
    /// added by hand has neither.
    pub run: Option<u32>,
    pub step: String,
    /// Its conditions hold on this project. A step that is not needed holds
    /// nothing up.
    pub needed: bool,
    /// A newer version of the workflow dropped it, but work was started.
    pub retired: bool,
    /// Unpassed approvals it must wait for.
    pub held_by: Vec<NodeRef>,
    /// Nothing before it is open.
    pub ready: bool,
    pub needs: Vec<NeedDto>,
    /// A stamp also rests on these, met or not; a change to them after it
    /// was given shows in `changed`.
    pub rests: Vec<NeedDto>,
    /// It has a "done when", and all of it is true.
    pub proven: bool,
    /// Finished, but these no longer stand as they did then.
    pub changed: Vec<String>,
    pub passed: Passed,
    /// How often it was sent back.
    pub round: u32,
    /// Newest first.
    pub log: Vec<CardEvent>,
}

impl Default for StepFlow {
    fn default() -> Self {
        Self {
            rule: StepRule::default(),
            run: None,
            step: String::new(),
            needed: true,
            retired: false,
            held_by: Vec::new(),
            ready: true,
            needs: Vec::new(),
            rests: Vec::new(),
            proven: false,
            changed: Vec::new(),
            passed: Passed::No,
            round: 0,
            log: Vec::new(),
        }
    }
}

/// One workflow laid out on a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunDto {
    pub run: u32,
    pub name: String,
    /// Gone when the template was deleted.
    pub template: Option<NodeRef>,
    /// The version the job is on; 0 on jobs laid out before versions.
    pub version: u32,
    /// The newest version, when it is newer than the job's.
    #[serde(default)]
    pub newer: Option<u32>,
    /// The company asks jobs to move to at least this version.
    #[serde(default)]
    pub required: bool,
}

/// A step that can be added to the plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub run: u32,
    pub step: String,
    pub name: String,
    /// The item a repeated step is for; `None` for an optional step.
    pub each: Option<NodeRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TakeOffer {
    pub run: u32,
    pub step: String,
    #[serde(default)]
    pub each: Option<NodeRef>,
}

/// What a person does with a step that is not an ordinary edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Approve,
    /// Back to the step the approval names, one round later. Needs a reason.
    SendBack,
    /// Go on without the approval. Needs a reason; never a stamp.
    Override,
    /// What the step relied on changed, and it makes no difference. Needs a
    /// reason.
    Accept,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Decide {
    pub decision: Decision,
    #[serde(default)]
    pub reason: String,
    /// What the page showed while deciding. Approving, or saying a change
    /// makes no difference, is refused when any of it has moved since; without it nothing is compared.
    #[serde(default)]
    pub seen: Option<Vec<Seen>>,
}

/// One [`ses_ports::Piece`] as a reviewer saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub node: NodeRef,
    pub version: u64,
    pub title: String,
    pub says: String,
}

impl Seen {
    pub fn of(p: &ses_ports::Piece) -> Self {
        Seen { node: p.node, version: p.version, title: p.title.clone(), says: p.says.clone() }
    }
}

/// What an approval needs from its person, in the order to look at them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewGroup {
    /// Approved, and something it rested on is not as it was.
    Changed,
    /// Everything before it is finished.
    Ready,
    /// Work before it is still open.
    Coming,
    /// Sent back, and not back yet.
    SentBack,
}

/// One of my approvals, on any project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewItem {
    pub project: ProjectSummary,
    pub phase: String,
    pub task: PlanTaskDto,
    pub group: ReviewGroup,
    /// Open steps that cannot start until it is given.
    pub holds_up: u32,
    /// What it still waits for, in words.
    pub waiting: Vec<String>,
    /// The reason it was last sent back.
    #[serde(default)]
    pub asked: Option<CardEvent>,
}

/// Everything one decision needs, on one page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewDto {
    pub item: ReviewItem,
    pub basics: ProjectBasics,
    /// What to look at: the closest to its limit first in each group.
    pub pieces: Vec<ses_ports::Piece>,
    /// Against what the caller saw when they last decided, or first looked;
    /// empty on a first look.
    pub since: Vec<Since>,
    /// When that was (ms since epoch).
    pub looked_at: Option<i64>,
    /// The caller's own note. Nobody else is given it.
    pub note: String,
    /// What the team wrote for the reviewer this round, newest first.
    pub said: Vec<CardEvent>,
    /// The steps that lead to it directly.
    pub before: Vec<StepBefore>,
    pub can_work: bool,
}

/// One thing that is not as the reviewer last saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Since {
    pub node: NodeRef,
    pub title: String,
    pub what: SinceKind,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SinceKind {
    Changed,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepBefore {
    pub task: NodeRef,
    pub name: String,
    pub assignee: Option<NodeRef>,
    pub done: bool,
    /// Checklist lines nobody ticked.
    pub unticked: Vec<String>,
}

/// Leave an approval undecided, with a note to oneself.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaveReview {
    pub note: String,
    pub seen: Vec<Seen>,
}

/// Where the caller left off on a card, in their own words. Nobody else is
/// given it. On an approval this is the same note as the review page's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOff {
    #[serde(default)]
    pub note: String,
    /// When it was written (ms since epoch); not read from a caller.
    #[serde(default)]
    pub at: Option<i64>,
}

/// Tell the reviewer something about the work that led to an approval.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TellReviewer {
    pub says: String,
}

/// One difference between the version a job is on and a newer one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepChange {
    pub step: String,
    pub name: String,
    pub what: ChangeKind,
    /// In words: "estimate 4 h to 6 h", "yours is kept: assigned department".
    pub says: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    /// New, but the job is already past where it goes. Added only if asked.
    AddedPast,
    Changed,
    /// Taken off the plan: nobody started it.
    Removed,
    /// Kept because work was done on it.
    Retired,
    /// Finished steps keep their record.
    Finished,
}

/// What moving a run to the newest version would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunUpdate {
    pub run: u32,
    pub name: String,
    pub from: u32,
    pub to: u32,
    pub changes: Vec<StepChange>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TakeRunUpdate {
    /// The version the comparison showed.
    pub to: u32,
    /// Steps to add although the job is past them.
    pub add_past: Vec<String>,
}

/// Who owns a workflow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "id")]
pub enum Owner {
    #[default]
    Company,
    Project(NodeRef),
    Person(NodeRef),
}

/// Where a workflow was copied from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameFrom {
    pub template: NodeRef,
    pub name: String,
    /// The source's version when it was copied or last taken.
    pub version: u32,
    /// The source's version now.
    pub now: u32,
}

/// Time recorded on one step of a card (or on the card as a whole, `key`
/// empty).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepTime {
    pub key: String,
    pub label: String,
    pub minutes: u32,
    pub billable_minutes: u32,
}

/// Everything recorded on a card: totals, the split by step and by person,
/// and how long it took from first work to done.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardTime {
    pub minutes: u32,
    pub billable_minutes: u32,
    pub entries: u32,
    /// Card-level time first (key empty), then steps in checklist order,
    /// then steps that have since been removed.
    pub by_step: Vec<StepTime>,
    /// `(person, minutes)`, most first.
    pub by_person: Vec<(NodeRef, u32)>,
    /// Minutes per type of work, most first.
    pub by_rate: Vec<(String, u32)>,
    /// First and last day with time on it, `YYYY-MM-DD`.
    pub first_day: Option<String>,
    pub last_day: Option<String>,
    /// Every entry, newest day first: who, when, which step, how much, and
    /// whether it came from a timer, was typed in, or was corrected. Open
    /// entries can be corrected by the person who logged them.
    #[serde(default)]
    pub log: Vec<TaskTime>,
}

impl CardTime {
    pub fn step(&self, key: &str) -> Option<&StepTime> {
        self.by_step.iter().find(|s| s.key == key)
    }
}

/// A task in a project's plan: the project suite's task plus its schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanTaskDto {
    /// The project suite's task id (time is logged against it).
    pub id: NodeRef,
    pub name: String,
    pub description: String,
    /// Phase key; empty for tasks added outside the plan (shown as "Other").
    pub phase: String,
    pub department: String,
    pub assignee: Option<NodeRef>,
    pub stage: Stage,
    /// `YYYY-MM-DD`.
    pub start: Option<String>,
    pub due: Option<String>,
    pub hours: u32,
    pub depends_on: Vec<NodeRef>,
    /// Dependencies not finished yet.
    pub waiting_on: Vec<NodeRef>,
    pub checklist: Vec<CheckItem>,
    /// Past its due date and not done.
    pub late: bool,
    /// Which rate bills its time: as set on the card, else its department.
    #[serde(default)]
    pub rate_class: String,
    /// The rate was set on the card rather than taken from the department.
    #[serde(default)]
    pub rate_class_set: bool,
    /// Time on it is billable by default (a timer can still say otherwise).
    #[serde(default = "yes")]
    pub billable: bool,
    /// When it first left "To do" and when it was finished (ms since epoch).
    #[serde(default)]
    pub started_at: Option<i64>,
    #[serde(default)]
    pub done_at: Option<i64>,
    #[serde(default)]
    pub time: CardTime,
    /// Timers on it right now (running or paused), anyone's.
    #[serde(default)]
    pub timers: Vec<TimerDto>,
    /// What the task is about, by name; deleted ones stay listed.
    #[serde(default)]
    pub about: Vec<AboutLink>,
    /// The step of the workflow it came from, and how that stands.
    #[serde(default)]
    pub flow: StepFlow,
    /// The card's graph version. Send it back when replacing a whole list
    /// (checklist, dependencies), so a list someone else changed is not
    /// overwritten. 0 when the card is not on the plan yet.
    #[serde(default)]
    pub revision: u64,
}

impl PlanTaskDto {
    pub fn done(&self) -> bool {
        self.stage == Stage::Done
    }

    /// Why a finished card may have been finished too soon: tasks before it
    /// are open, or its checklist is not ticked. Empty when all is well.
    pub fn done_early(&self) -> Option<String> {
        if !self.done() {
            return None;
        }
        let open = self.checklist.iter().filter(|c| !c.done).count();
        let mut why = Vec::new();
        if !self.waiting_on.is_empty() {
            let n = self.waiting_on.len();
            why.push(format!("{n} task{} before it still open", if n == 1 { " is" } else { "s are" }));
        }
        if open > 0 {
            why.push(format!("{open} checklist step{} not ticked", if open == 1 { " is" } else { "s are" }));
        }
        (!why.is_empty()).then(|| why.join(" and "))
    }

    pub fn lost_links(&self) -> impl Iterator<Item = &AboutLink> {
        self.about.iter().filter(|a| a.node.is_none())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanDto {
    pub project: ProjectSummary,
    /// Names of the templates applied, in order.
    pub templates: Vec<String>,
    /// Job start, `YYYY-MM-DD`.
    pub start: Option<String>,
    pub phases: Vec<Phase>,
    /// In plan order (phase, then schedule).
    pub tasks: Vec<PlanTaskDto>,
    pub access: ProjectAccess,
    /// The server's date, `YYYY-MM-DD`, so "late" agrees everywhere.
    pub today: String,
    /// The workflows laid out on this job, in order.
    #[serde(default)]
    pub runs: Vec<RunDto>,
    /// Steps that could be added now: optional ones, and one per new item a
    /// repeated step has no card for.
    #[serde(default)]
    pub offers: Vec<Offer>,
    /// Who leads each department on this job.
    #[serde(default)]
    pub leads: Vec<Lead>,
    /// The plan's graph version; send it back when changing its shape.
    #[serde(default)]
    pub revision: u64,
}

impl PlanDto {
    /// `(done, total)`.
    pub fn progress(&self) -> (usize, usize) {
        (
            self.tasks.iter().filter(|t| t.flow.needed && t.done()).count(),
            self.tasks.iter().filter(|t| t.flow.needed).count(),
        )
    }

    pub fn phase_name(&self, key: &str) -> String {
        self.phases
            .iter()
            .find(|p| p.key == key)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Other".to_string())
    }

    pub fn task(&self, id: NodeRef) -> Option<&PlanTaskDto> {
        self.tasks.iter().find(|t| t.id == id)
    }
}

/// Who leads a department on this job. Every task of that department starts
/// out assigned to them (and they join the project team).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lead {
    pub department: String,
    pub person: NodeRef,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyTemplate {
    pub template: NodeRef,
    /// Job start, `YYYY-MM-DD`. Defaults to the plan's start, else today.
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub leads: Vec<Lead>,
}

/// Open a project and lay out its plan in one step.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewPlannedProject {
    pub project: ProjectBasics,
    pub template: Option<NodeRef>,
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub leads: Vec<Lead>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NewPlanTask {
    pub name: String,
    pub description: String,
    pub phase: String,
    pub department: String,
    pub assignee: Option<NodeRef>,
    pub start: Option<String>,
    pub due: Option<String>,
    pub hours: u32,
}

/// Change some fields of a plan task; absent fields stay as they are.
/// `assignee`, `start` and `due` take `null` to clear.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EditPlanTask {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub department: Option<String>,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub assignee: Option<Option<NodeRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<Stage>,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub start: Option<Option<String>>,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub due: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hours: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depends_on: Option<Vec<NodeRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checklist: Option<Vec<CheckItem>>,
    /// Empty goes back to the department's rate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub billable: Option<bool>,
}

/// A field that is present (even as `null`) becomes `Some(..)`, so "clear
/// it" and "leave it" are different requests.
fn present<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(d).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetPhases {
    pub phases: Vec<Phase>,
}

/// Move the whole plan to a new start date, keeping each task's length and
/// its place after the tasks it waits on.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reschedule {
    pub start: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveAsTemplate {
    pub name: String,
    pub description: String,
    pub category: String,
    pub owner: Owner,
}

/// One of my tasks, with the project it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MyWorkItem {
    pub project: ProjectSummary,
    pub phase: String,
    pub task: PlanTaskDto,
    /// The caller's note from when they last stopped.
    #[serde(default)]
    pub left_off: LeftOff,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_tells_clear_from_leave() {
        let e: EditPlanTask = serde_json::from_str(r#"{"assignee": null}"#).unwrap();
        assert_eq!(e.assignee, Some(None));
        assert_eq!(e.due, None);
        let e: EditPlanTask = serde_json::from_str(r#"{"due": "2027-01-04"}"#).unwrap();
        assert_eq!(e.due, Some(Some("2027-01-04".into())));
        assert_eq!(e.assignee, None);
        // And it survives a round trip through the client.
        let back: EditPlanTask =
            serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back.due, e.due);
        assert_eq!(back.assignee, None);
    }

    #[test]
    fn departments_sort_standard_first() {
        let mut d = vec!["Zoning", "Drafting", "Office", "Engineering"];
        d.sort_by_key(|x| department_rank(x));
        assert_eq!(d, ["Office", "Engineering", "Drafting", "Zoning"]);
    }
}

// --- stages 2 to 6 of ADR 0133: what the workflow screens ask for -----------

/// What workflows may name: every suite's signals and requests.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub signals: Vec<ses_ports::SignalDecl>,
    pub requests: Vec<ses_ports::RequestDecl>,
}

/// Taking a source's newer version into a copy: what would change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateUpdate {
    pub from: u32,
    pub to: u32,
    pub changes: Vec<StepChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetOwner {
    pub owner: Owner,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetRequired {
    /// Jobs on an older version are asked to move; 0 asks nothing.
    pub version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TakeUpdate {
    /// The version the comparison showed.
    pub to: u32,
}

/// Who leads a department on a job from now on; `None` clears it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetLead {
    pub department: String,
    #[serde(default)]
    pub person: Option<NodeRef>,
}

/// A workflow to try, saved or not.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TryWorkflow {
    pub body: TemplateBody,
    /// The template it is a version of: its jobs match by step, others by
    /// the step's name.
    #[serde(default)]
    pub template: Option<NodeRef>,
}

/// How a workflow would have fitted one past job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayJob {
    pub project: ProjectSummary,
    /// Every task of the job is done.
    pub finished: bool,
    /// Steps the job also did.
    pub matched: u32,
    /// Work the job did that the workflow has no step for.
    pub extra: Vec<String>,
    /// Steps the job never had.
    pub unused: Vec<String>,
    /// Steps its conditions leave out on this job.
    pub not_needed: Vec<String>,
    /// Matched steps that were finished although their proof is not true.
    pub unproven: Vec<String>,
    /// Estimate of the matched steps, and the time recorded on them.
    pub planned_minutes: u32,
    pub actual_minutes: u32,
}

/// What a step took on past jobs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Estimate {
    pub step: String,
    /// Finished jobs with time on this step.
    pub jobs: u32,
    pub low: u32,
    /// The middle job, in minutes like the rest.
    pub typical: u32,
    pub high: u32,
    /// The latest job of the same type, if any: its code and minutes.
    #[serde(default)]
    pub closest: Option<(String, u32)>,
}

/// A workflow as a file another company can bring in. It holds steps and
/// words only: no owner, people, jobs, times or history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowPackage {
    /// [`WorkflowPackage::FORMAT`].
    pub format: String,
    pub body: TemplateBody,
    /// What the workflow needs from other suites, described so a reader
    /// without one of them still knows what was meant.
    #[serde(default)]
    pub signals: Vec<ses_ports::SignalDecl>,
    #[serde(default)]
    pub requests: Vec<ses_ports::RequestDecl>,
}

impl WorkflowPackage {
    pub const FORMAT: &str = "ses-workflow/1";
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportDto {
    pub package: WorkflowPackage,
    /// Projects its words mention, to clear before it leaves the company.
    pub mentions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportPackage {
    pub package: WorkflowPackage,
    #[serde(default)]
    pub owner: Owner,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Imported {
    pub template: TemplateDto,
    /// What it asks of suites this installation does not have.
    pub missing: Vec<String>,
}
