//! Project-suite records as they were stored before ADR 0036 (JSON), kept
//! only so `ses-server migrate` can convert them. References the old records
//! held as fields either already had an edge (client, task, time.logs,
//! activity.on, time.timer) or get one here (creator, approver, invoice
//! line, activity actor). Delete this module once every database has
//! migrated.

use serde::{Deserialize, Serialize};
use ses_ports::migrate::{Converted, Converter};
use ses_ports::{Endpoint, NewEdge, NodeRef, Segment, WorkTag, spaces};

use crate::contacts::ContactFields;
use crate::dto::{ProjectSite, ProjectStatus, TaskStatus, TimeStatus};

use super::store::{
    ActivityBody, ClientBody, ProjectBody, TaskBody, TimeBody, TimerBody, refs,
};

#[derive(Serialize, Deserialize, Clone)]
struct ClientJson {
    #[serde(flatten)]
    info: ContactFields,
    #[serde(default)]
    name_key: String,
    created_at: i64,
    #[serde(default)]
    updated_at: i64,
}

#[derive(Serialize, Deserialize, Clone)]
struct ProjectJson {
    code: String,
    name: String,
    description: String,
    status: ProjectStatus,
    client: NodeRef,
    created_at: i64,
    created_by: NodeRef,
    #[serde(default)]
    site: ProjectSite,
}

#[derive(Serialize, Deserialize, Clone)]
struct TaskJson {
    name: String,
    description: String,
    status: TaskStatus,
    project: NodeRef,
    created_at: i64,
}

#[derive(Serialize, Deserialize, Clone)]
struct TimeJson {
    project: NodeRef,
    task: NodeRef,
    person: NodeRef,
    date: String,
    minutes: u32,
    note: String,
    billable: bool,
    status: TimeStatus,
    reject_reason: Option<String>,
    drawn: Option<NodeRef>,
    approved_by: Option<NodeRef>,
    updated_at: i64,
    #[serde(flatten, default)]
    tag: WorkTag,
}

#[derive(Serialize, Deserialize, Clone)]
struct ActivityJson {
    project: NodeRef,
    actor: NodeRef,
    summary: String,
    at: i64,
}

#[derive(Serialize, Deserialize, Clone)]
struct TimerJson {
    person: NodeRef,
    project: NodeRef,
    task: NodeRef,
    #[serde(flatten, default)]
    tag: WorkTag,
    billable: bool,
    #[serde(default)]
    note: String,
    #[serde(default)]
    segments: Vec<Segment>,
    updated_at: i64,
}

pub fn converters() -> Vec<Converter> {
    vec![
        Converter { space: spaces::CLIENT, convert: client },
        Converter { space: spaces::PROJECT, convert: project },
        Converter { space: spaces::TASK, convert: task },
        Converter { space: spaces::TIME_ENTRY, convert: time },
        Converter { space: spaces::ACTIVITY, convert: activity },
        Converter { space: spaces::TIMER, convert: timer },
    ]
}

fn parse<J: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<J, String> {
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

fn edge(kind: &str, r1: &str, n1: NodeRef, r2: &str, n2: NodeRef) -> NewEdge {
    NewEdge::new(kind, vec![Endpoint::new(r1, n1), Endpoint::new(r2, n2)])
}

fn client(_: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    // `name_key` is derived from the name; the old copy is only compared.
    let old: ClientJson = parse(bytes)?;
    Converter::check::<ClientJson, ClientBody>(
        bytes,
        |j| ClientBody { info: j.info, created_at: j.created_at, updated_at: j.updated_at },
        |b| ClientJson {
            info: b.info.clone(),
            name_key: old.name_key.clone(),
            created_at: b.created_at,
            updated_at: b.updated_at,
        },
    )
}

fn project(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    let old: ProjectJson = parse(bytes)?;
    let out = Converter::check::<ProjectJson, ProjectBody>(
        bytes,
        |j| ProjectBody {
            code: j.code,
            name: j.name,
            description: j.description,
            status: j.status,
            created_at: j.created_at,
            site: j.site,
        },
        |b| ProjectJson {
            code: b.code.clone(),
            name: b.name.clone(),
            description: b.description.clone(),
            status: b.status,
            client: old.client,
            created_at: b.created_at,
            created_by: old.created_by,
            site: b.site.clone(),
        },
    )?;
    // `client` is already the `project.client` edge.
    Ok(out.with_link(edge(refs::CREATED_BY, "project", node, "person", old.created_by)))
}

fn task(_: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    // `project` is already the `project.task` edge.
    let old: TaskJson = parse(bytes)?;
    Converter::check::<TaskJson, TaskBody>(
        bytes,
        |j| TaskBody {
            name: j.name,
            description: j.description,
            status: j.status,
            created_at: j.created_at,
        },
        |b| TaskJson {
            name: b.name.clone(),
            description: b.description.clone(),
            status: b.status,
            project: old.project,
            created_at: b.created_at,
        },
    )
}

fn time(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    // `task` and `person` are already the `time.logs` edge; `project` is the
    // task's.
    let old: TimeJson = parse(bytes)?;
    let mut out = Converter::check::<TimeJson, TimeBody>(
        bytes,
        |j| TimeBody {
            date: j.date,
            minutes: j.minutes,
            note: j.note,
            billable: j.billable,
            status: j.status,
            reject_reason: j.reject_reason,
            updated_at: j.updated_at,
            tag: j.tag,
            source: None,
            why: None,
            breaks: None,
        },
        |b| TimeJson {
            project: old.project,
            task: old.task,
            person: old.person,
            date: b.date.clone(),
            minutes: b.minutes,
            note: b.note.clone(),
            billable: b.billable,
            status: b.status,
            reject_reason: b.reject_reason.clone(),
            drawn: old.drawn,
            approved_by: old.approved_by,
            updated_at: b.updated_at,
            tag: b.tag.clone(),
        },
    )?;
    if let Some(line) = old.drawn {
        out = out.with_link(edge(refs::DRAWN, "entry", node, "line", line));
    }
    if let Some(person) = old.approved_by {
        out = out.with_link(edge(refs::APPROVED_BY, "entry", node, "person", person));
    }
    Ok(out)
}

fn activity(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    let old: ActivityJson = parse(bytes)?;
    let out = Converter::check::<ActivityJson, ActivityBody>(
        bytes,
        |j| ActivityBody { summary: j.summary, at: j.at },
        |b| ActivityJson {
            project: old.project,
            actor: old.actor,
            summary: b.summary.clone(),
            at: b.at,
        },
    )?;
    Ok(out.with_link(edge(refs::ACTIVITY_BY, "activity", node, "person", old.actor)))
}

fn timer(_: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    // `task` and `person` are already the `time.timer` edge.
    let old: TimerJson = parse(bytes)?;
    Converter::check::<TimerJson, TimerBody>(
        bytes,
        |j| TimerBody {
            tag: j.tag,
            billable: j.billable,
            note: j.note,
            segments: j.segments,
            updated_at: j.updated_at,
            block: None,
            offset_minutes: None,
        },
        |b| TimerJson {
            person: old.person,
            project: old.project,
            task: old.task,
            tag: b.tag.clone(),
            billable: b.billable,
            note: b.note.clone(),
            segments: b.segments.clone(),
            updated_at: b.updated_at,
        },
    )
}
