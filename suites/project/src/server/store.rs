//! How project-suite records are stored (ADR 0036).
//!
//! The service works with plain record views ([`ClientRec`], [`ProjectRec`],
//! ...) that carry the nodes they point at. In the graph those references
//! are relationships, never fields: each record is stored as a small
//! numbered-field CBOR body with tags, and its references are read back
//! from edges.
//!
//! | View field              | Edge (roles)                                   |
//! |-------------------------|------------------------------------------------|
//! | project `client`        | `project.client` (project, client)             |
//! | project creator         | `project.created_by` (project, person)         |
//! | task `project`          | `project.task` (task, project)                 |
//! | time `task`, `person`   | `time.logs` (entry, task, person)              |
//! | time `project`          | the task's `project.task`                      |
//! | time `drawn`            | `time.drawn` (entry, line)                     |
//! | time approver           | `time.approved_by` (entry, person)             |
//! | activity `project`      | `activity.on` (activity, project)              |
//! | activity `actor`        | `activity.by` (activity, person)               |
//! | timer `task`, `person`  | `time.timer` (timer, task, person)             |
//! | timer `project`         | the task's `project.task`                      |
//!
//! A body is written with [`Stored::body_op`]; the edges are written where
//! the reference is set (creating a task links it to its project, approving
//! time links the approver, and so on).

use ses_ports::focus::FocusBlock;
use ses_ports::{
    Graph, GraphExt, NodeRef, Op, Record, Segment, SesError, SesResult, SpaceDecl, Tag,
    TimeRevision, TimeSource, WorkTag, spaces,
};

use crate::contacts::{self, ContactFields};
use crate::dto::{ProjectSite, ProjectStatus, TaskStatus, TimeStatus};
use crate::kinds;

/// Edge kinds that replace reference fields.
pub(super) mod refs {
    /// project (tail) - person who started it.
    pub const CREATED_BY: &str = "project.created_by";
    /// time entry (tail) - invoice line that bills it.
    pub const DRAWN: &str = "time.drawn";
    /// time entry (tail) - person who approved it.
    pub const APPROVED_BY: &str = "time.approved_by";
    /// activity (tail) - person who did it.
    pub const ACTIVITY_BY: &str = "activity.by";
}

// --- views the service works with -------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ClientRec {
    pub(super) info: ContactFields,
    /// Derived from `info.name`; also a tag, for duplicate lookup.
    pub(super) name_key: String,
    pub(super) created_at: i64,
    pub(super) updated_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ProjectRec {
    pub(super) code: String,
    pub(super) name: String,
    pub(super) description: String,
    pub(super) status: ProjectStatus,
    pub(super) client: NodeRef,
    pub(super) created_at: i64,
    pub(super) site: ProjectSite,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct TaskRec {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) status: TaskStatus,
    pub(super) project: NodeRef,
    pub(super) created_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct TimeRec {
    pub(super) project: NodeRef,
    pub(super) task: NodeRef,
    pub(super) person: NodeRef,
    pub(super) date: String,
    pub(super) minutes: u32,
    pub(super) note: String,
    pub(super) billable: bool,
    pub(super) status: TimeStatus,
    pub(super) reject_reason: Option<String>,
    /// The invoice line that bills this entry, once drawn.
    pub(super) drawn: Option<NodeRef>,
    pub(super) updated_at: i64,
    /// The step and rate it is for (empty on older entries).
    pub(super) tag: WorkTag,
    /// How it got its current figure, and why it was last changed. Every
    /// earlier figure is still in the graph's history of the entry's node.
    pub(super) source: TimeSource,
    pub(super) why: String,
    /// Breaks counted in `minutes`.
    pub(super) breaks: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ActivityRec {
    pub(super) project: NodeRef,
    pub(super) actor: NodeRef,
    pub(super) summary: String,
    pub(super) at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct TimerRec {
    /// A person's timer is found by the `time.timer` edge at the person.
    pub(super) person: NodeRef,
    pub(super) project: NodeRef,
    pub(super) task: NodeRef,
    pub(super) tag: WorkTag,
    pub(super) billable: bool,
    pub(super) note: String,
    pub(super) segments: Vec<Segment>,
    pub(super) updated_at: i64,
    pub(super) block: Option<FocusBlock>,
    /// Where its person's days split, as they said when starting it.
    pub(super) offset_minutes: i32,
}

// --- stored bodies ------------------------------------------------------------
// Field numbers are forever: add new ones, never reuse.

/// Tag keys (per space).
pub(super) mod tag {
    use ses_ports::Tag;
    pub const NAME_KEY: u32 = Tag::FIRST_KEY;
    pub const EMAIL: u32 = Tag::FIRST_KEY + 1;
    pub const CODE: u32 = Tag::FIRST_KEY + 2;
    pub const STATUS: u32 = Tag::FIRST_KEY;
    pub const DATE: u32 = Tag::FIRST_KEY + 1;
    pub const BILLABLE: u32 = Tag::FIRST_KEY + 2;
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct ClientBody {
    #[n(0)]
    pub(super) info: ContactFields,
    #[n(1)]
    pub(super) created_at: i64,
    #[n(2)]
    pub(super) updated_at: i64,
}

impl Record for ClientBody {
    fn tags(&self) -> Vec<Tag> {
        let mut out = vec![Tag::text(tag::NAME_KEY, &contacts::name_key(&self.info.name))];
        if !self.info.email.trim().is_empty() {
            out.push(Tag::text(tag::EMAIL, &self.info.email));
        }
        if !self.info.code.trim().is_empty() {
            out.push(Tag::text(tag::CODE, &self.info.code));
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct ProjectBody {
    #[n(0)]
    pub(super) code: String,
    #[n(1)]
    pub(super) name: String,
    #[n(2)]
    pub(super) description: String,
    #[n(3)]
    pub(super) status: ProjectStatus,
    #[n(4)]
    pub(super) created_at: i64,
    #[n(5)]
    pub(super) site: ProjectSite,
}

impl Record for ProjectBody {
    fn tags(&self) -> Vec<Tag> {
        vec![
            Tag::number(tag::STATUS, self.status as u64),
            Tag::text(tag::CODE, &self.code),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct TaskBody {
    #[n(0)]
    pub(super) name: String,
    #[n(1)]
    pub(super) description: String,
    #[n(2)]
    pub(super) status: TaskStatus,
    #[n(3)]
    pub(super) created_at: i64,
}

impl Record for TaskBody {
    fn tags(&self) -> Vec<Tag> {
        vec![Tag::number(tag::STATUS, self.status as u64)]
    }
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct TimeBody {
    #[n(0)]
    pub(super) date: String,
    #[n(1)]
    pub(super) minutes: u32,
    #[n(2)]
    pub(super) note: String,
    #[n(3)]
    pub(super) billable: bool,
    #[n(4)]
    pub(super) status: TimeStatus,
    #[n(5)]
    pub(super) reject_reason: Option<String>,
    #[n(6)]
    pub(super) updated_at: i64,
    #[n(7)]
    pub(super) tag: WorkTag,
    /// Absent on entries saved before 2026-12-15.
    #[n(8)]
    pub(super) source: Option<TimeSource>,
    #[n(9)]
    pub(super) why: Option<String>,
    /// Absent when it holds no breaks.
    #[n(10)]
    pub(super) breaks: Option<u32>,
}

impl Record for TimeBody {
    fn tags(&self) -> Vec<Tag> {
        vec![
            Tag::number(tag::STATUS, self.status as u64),
            Tag::text(tag::DATE, &self.date),
            Tag::flag(tag::BILLABLE, self.billable),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct ActivityBody {
    #[n(0)]
    pub(super) summary: String,
    #[n(1)]
    pub(super) at: i64,
}

impl Record for ActivityBody {}

#[derive(Clone, Debug, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct TimerBody {
    #[n(0)]
    pub(super) tag: WorkTag,
    #[n(1)]
    pub(super) billable: bool,
    #[n(2)]
    pub(super) note: String,
    #[n(3)]
    pub(super) segments: Vec<Segment>,
    #[n(4)]
    pub(super) updated_at: i64,
    #[n(5)]
    pub(super) block: Option<FocusBlock>,
    #[n(6)]
    pub(super) offset_minutes: Option<i32>,
}

impl Record for TimerBody {}

// --- reading and writing --------------------------------------------------------

/// A record view stored as a CBOR body plus relationships.
pub(super) trait Stored: Sized {
    const SPACE: SpaceDecl;
    /// The `Put` of the body (with its tags). References are written by the
    /// caller as edges.
    fn body_op(&self, id: NodeRef) -> SesResult<Op>;
    /// The view: the body, with references read from the edges at `id`.
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self>;

    fn read(graph: &dyn Graph, id: NodeRef) -> SesResult<Option<Self>> {
        if id.space != Self::SPACE.id {
            return Ok(None);
        }
        match graph.get(&id)? {
            Some(bytes) => Self::from_body(graph, id, &bytes).map(Some),
            None => Ok(None),
        }
    }

    fn list(graph: &dyn Graph) -> SesResult<Vec<(NodeRef, Self)>> {
        graph
            .list(Self::SPACE)?
            .into_iter()
            .map(|(id, bytes)| Ok((id, Self::from_body(graph, id, &bytes)?)))
            .collect()
    }
}

fn decode<T: Record>(id: NodeRef, bytes: &[u8]) -> SesResult<T> {
    ses_ports::cbor::decode(bytes)
        .map_err(|e| SesError::Internal(format!("{id} could not be read: {e}")))
}

/// The node at `role` on the edge of `kind` at `id`. A missing edge is a
/// broken record.
fn must(graph: &dyn Graph, id: NodeRef, kind: &str, role: &str) -> SesResult<NodeRef> {
    graph
        .follow(&id, kind, role)?
        .ok_or_else(|| SesError::Internal(format!("{id} has no {kind} edge ({role})")))
}

/// The project a task belongs to.
pub(super) fn task_project(graph: &dyn Graph, task: NodeRef) -> SesResult<NodeRef> {
    must(graph, task, kinds::TASK, "project")
}

impl Stored for ClientRec {
    const SPACE: SpaceDecl = spaces::CLIENT;
    fn body_op(&self, id: NodeRef) -> SesResult<Op> {
        Ok(Op::put_record(
            id,
            &ClientBody {
                info: self.info.clone(),
                created_at: self.created_at,
                updated_at: self.updated_at,
            },
        )?)
    }
    fn from_body(_: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self> {
        let b: ClientBody = decode(id, body)?;
        Ok(ClientRec {
            name_key: contacts::name_key(&b.info.name),
            info: b.info,
            created_at: b.created_at,
            updated_at: b.updated_at,
        })
    }
}

impl Stored for ProjectRec {
    const SPACE: SpaceDecl = spaces::PROJECT;
    fn body_op(&self, id: NodeRef) -> SesResult<Op> {
        Ok(Op::put_record(
            id,
            &ProjectBody {
                code: self.code.clone(),
                name: self.name.clone(),
                description: self.description.clone(),
                status: self.status,
                created_at: self.created_at,
                site: self.site.clone(),
            },
        )?)
    }
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self> {
        let b: ProjectBody = decode(id, body)?;
        Ok(ProjectRec {
            code: b.code,
            name: b.name,
            description: b.description,
            status: b.status,
            client: must(graph, id, kinds::CLIENT, "client")?,
            created_at: b.created_at,
            site: b.site,
        })
    }
}

impl Stored for TaskRec {
    const SPACE: SpaceDecl = spaces::TASK;
    fn body_op(&self, id: NodeRef) -> SesResult<Op> {
        Ok(Op::put_record(
            id,
            &TaskBody {
                name: self.name.clone(),
                description: self.description.clone(),
                status: self.status,
                created_at: self.created_at,
            },
        )?)
    }
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self> {
        let b: TaskBody = decode(id, body)?;
        Ok(TaskRec {
            name: b.name,
            description: b.description,
            status: b.status,
            project: task_project(graph, id)?,
            created_at: b.created_at,
        })
    }
}

impl Stored for TimeRec {
    const SPACE: SpaceDecl = spaces::TIME_ENTRY;
    fn body_op(&self, id: NodeRef) -> SesResult<Op> {
        Ok(Op::put_record(
            id,
            &TimeBody {
                date: self.date.clone(),
                minutes: self.minutes,
                note: self.note.clone(),
                billable: self.billable,
                status: self.status,
                reject_reason: self.reject_reason.clone(),
                updated_at: self.updated_at,
                tag: self.tag.clone(),
                source: Some(self.source),
                why: (!self.why.is_empty()).then(|| self.why.clone()),
                breaks: (self.breaks > 0).then_some(self.breaks),
            },
        )?)
    }
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self> {
        let b: TimeBody = decode(id, body)?;
        let logs = graph
            .edges_at(&id, Some(kinds::TIME_LOGS))?
            .into_iter()
            .next()
            .ok_or_else(|| SesError::Internal(format!("{id} has no time.logs edge")))?;
        let task = logs
            .role("task")
            .ok_or_else(|| SesError::Internal(format!("{id}: time.logs has no task")))?;
        let person = logs
            .role("person")
            .ok_or_else(|| SesError::Internal(format!("{id}: time.logs has no person")))?;
        Ok(TimeRec {
            project: task_project(graph, task)?,
            task,
            person,
            date: b.date,
            minutes: b.minutes,
            note: b.note,
            billable: b.billable,
            status: b.status,
            reject_reason: b.reject_reason,
            drawn: graph.follow(&id, refs::DRAWN, "line")?,
            updated_at: b.updated_at,
            tag: b.tag,
            source: b.source.unwrap_or_default(),
            why: b.why.unwrap_or_default(),
            breaks: b.breaks.unwrap_or_default(),
        })
    }
}

/// One stored figure of a time entry, read from the graph's history of its
/// node (no edges needed: a history payload is just the body).
pub(super) fn time_revision(id: NodeRef, body: &[u8]) -> SesResult<TimeRevision> {
    let b: TimeBody = decode(id, body)?;
    Ok(TimeRevision {
        at: b.updated_at,
        date: b.date,
        minutes: b.minutes,
        item_label: b.tag.item_label,
        source: b.source.unwrap_or_default(),
        why: b.why.unwrap_or_default(),
    })
}

impl Stored for ActivityRec {
    const SPACE: SpaceDecl = spaces::ACTIVITY;
    fn body_op(&self, id: NodeRef) -> SesResult<Op> {
        Ok(Op::put_record(
            id,
            &ActivityBody {
                summary: self.summary.clone(),
                at: self.at,
            },
        )?)
    }
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self> {
        let b: ActivityBody = decode(id, body)?;
        Ok(ActivityRec {
            project: must(graph, id, kinds::ACTIVITY_ON, "project")?,
            actor: must(graph, id, refs::ACTIVITY_BY, "person")?,
            summary: b.summary,
            at: b.at,
        })
    }
}

impl Stored for TimerRec {
    const SPACE: SpaceDecl = spaces::TIMER;
    fn body_op(&self, id: NodeRef) -> SesResult<Op> {
        Ok(Op::put_record(
            id,
            &TimerBody {
                tag: self.tag.clone(),
                billable: self.billable,
                note: self.note.clone(),
                segments: self.segments.clone(),
                updated_at: self.updated_at,
                block: self.block,
                offset_minutes: Some(self.offset_minutes),
            },
        )?)
    }
    fn from_body(graph: &dyn Graph, id: NodeRef, body: &[u8]) -> SesResult<Self> {
        let b: TimerBody = decode(id, body)?;
        let on = graph
            .edges_at(&id, Some(kinds::TIMER_ON))?
            .into_iter()
            .next()
            .ok_or_else(|| SesError::Internal(format!("{id} has no time.timer edge")))?;
        let task = on
            .role("task")
            .ok_or_else(|| SesError::Internal(format!("{id}: time.timer has no task")))?;
        let person = on
            .role("person")
            .ok_or_else(|| SesError::Internal(format!("{id}: time.timer has no person")))?;
        Ok(TimerRec {
            person,
            project: task_project(graph, task)?,
            task,
            tag: b.tag,
            billable: b.billable,
            note: b.note,
            segments: b.segments,
            updated_at: b.updated_at,
            block: b.block,
            offset_minutes: b.offset_minutes.unwrap_or_default(),
        })
    }
}
