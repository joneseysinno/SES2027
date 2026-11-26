//! Project suite rules. Plain synchronous methods over the `Graph` port so
//! they can be tested without HTTP.
//!
//! Who may do what:
//! * Admin: everything, on every project.
//! * Accountant and billing: read every project, no edits.
//! * Everyone else: projects they are a member of. Members add tasks and log
//!   their own time. Project managers (a flag on membership) also manage
//!   members, close the project, and approve time.
//! * Only an admin or engineer starts a project, and becomes its manager.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ses_ports::{
    now_ms, spaces, ActivityLog, BillableLine, BillableTime, Draw, Edge, Endpoint, Graph,
    GraphError, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult, SpaceDecl,
};

use crate::dto::*;
use crate::kinds;

#[derive(Serialize, Deserialize, Clone)]
struct ClientRec {
    name: String,
    email: String,
    notes: String,
    created_at: i64,
}

#[derive(Serialize, Deserialize, Clone)]
struct ProjectRec {
    code: String,
    name: String,
    description: String,
    status: ProjectStatus,
    client: NodeRef,
    created_at: i64,
    created_by: NodeRef,
}

#[derive(Serialize, Deserialize, Clone)]
struct TaskRec {
    name: String,
    description: String,
    status: TaskStatus,
    project: NodeRef,
    created_at: i64,
}

#[derive(Serialize, Deserialize, Clone)]
struct TimeRec {
    project: NodeRef,
    task: NodeRef,
    person: NodeRef,
    date: String,
    minutes: u32,
    note: String,
    billable: bool,
    status: TimeStatus,
    reject_reason: Option<String>,
    /// The invoice line that bills this entry, once drawn.
    drawn: Option<NodeRef>,
    approved_by: Option<NodeRef>,
    updated_at: i64,
}

#[derive(Serialize, Deserialize, Clone)]
struct ActivityRec {
    project: NodeRef,
    actor: NodeRef,
    summary: String,
    at: i64,
}

#[derive(Clone, Copy)]
struct Access {
    admin: bool,
    member: bool,
    manager: bool,
    all_seer: bool,
}

impl Access {
    fn can_read(&self) -> bool {
        self.admin || self.member || self.all_seer
    }
    fn can_work(&self) -> bool {
        self.admin || self.member
    }
    fn can_manage(&self) -> bool {
        self.admin || self.manager
    }
}

pub struct ProjectService {
    graph: Arc<dyn Graph>,
}

fn link(kind: &str, r1: &str, n1: NodeRef, r2: &str, n2: NodeRef) -> Op {
    Op::Link(NewEdge::new(
        kind,
        vec![Endpoint::new(r1, n1), Endpoint::new(r2, n2)],
    ))
}

fn clean(label: &str, value: &str, max: usize) -> SesResult<String> {
    let v = value.trim();
    if v.is_empty() {
        return Err(SesError::Invalid(format!("{label} is required")));
    }
    if v.chars().count() > max {
        return Err(SesError::Invalid(format!("{label} is too long")));
    }
    Ok(v.to_string())
}

fn validate_date(s: &str) -> SesResult<()> {
    let format = time::macros::format_description!("[year]-[month]-[day]");
    let date = time::Date::parse(s, &format)
        .map_err(|_| SesError::Invalid("The date must look like 2027-03-14".into()))?;
    let today = time::OffsetDateTime::now_utc().date();
    if date > today.saturating_add(time::Duration::days(1)) {
        return Err(SesError::Invalid("The date is in the future".into()));
    }
    if date.year() < 2000 {
        return Err(SesError::Invalid("The date is too far in the past".into()));
    }
    Ok(())
}

fn validate_minutes(minutes: u32) -> SesResult<()> {
    if minutes == 0 || minutes > 24 * 60 {
        return Err(SesError::Invalid(
            "Time must be between 1 minute and 24 hours".into(),
        ));
    }
    Ok(())
}

impl ProjectService {
    pub fn new(graph: Arc<dyn Graph>) -> Self {
        Self { graph }
    }

    // ----- lookups ---------------------------------------------------------

    fn load<T: serde::de::DeserializeOwned>(
        &self,
        node: NodeRef,
        space: SpaceDecl,
        what: &str,
    ) -> SesResult<T> {
        if node.space != space.id {
            return Err(SesError::Invalid(format!("That is not a {what}")));
        }
        self.graph
            .get_json(&node)?
            .ok_or_else(|| SesError::NotFound(format!("{what} not found")))
    }

    fn access(&self, p: &Principal, project: NodeRef) -> SesResult<Access> {
        let membership = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .into_iter()
            .find(|e| e.role("person") == Some(p.person));
        Ok(Access {
            admin: p.is_admin(),
            member: membership.is_some(),
            manager: membership.as_ref().is_some_and(|e| e.attr("manager") == Some("true")),
            all_seer: p.sees_all_projects(),
        })
    }

    fn read_access(&self, p: &Principal, project: NodeRef) -> SesResult<Access> {
        let a = self.access(p, project)?;
        if a.can_read() {
            Ok(a)
        } else {
            Err(SesError::Forbidden("You are not on this project".into()))
        }
    }

    fn work_access(&self, p: &Principal, project: NodeRef) -> SesResult<Access> {
        let a = self.access(p, project)?;
        if a.can_work() {
            Ok(a)
        } else {
            Err(SesError::Forbidden(
                "Only members of this project can do that".into(),
            ))
        }
    }

    fn manage_access(&self, p: &Principal, project: NodeRef) -> SesResult<Access> {
        let a = self.access(p, project)?;
        if a.can_manage() {
            Ok(a)
        } else {
            Err(SesError::Forbidden(
                "Only a project manager can do that".into(),
            ))
        }
    }

    fn project_dto(&self, id: NodeRef, rec: &ProjectRec) -> SesResult<ProjectDto> {
        let client_name = self
            .graph
            .get_json::<ClientRec>(&rec.client)?
            .map(|c| c.name)
            .unwrap_or_else(|| "(unknown client)".into());
        Ok(ProjectDto {
            id,
            code: rec.code.clone(),
            name: rec.name.clone(),
            description: rec.description.clone(),
            status: rec.status,
            client: rec.client,
            client_name,
        })
    }

    fn task_dto(&self, id: NodeRef, rec: &TaskRec) -> SesResult<TaskDto> {
        let assignee = self
            .graph
            .edges_at(&id, Some(kinds::ASSIGNED))?
            .first()
            .and_then(|e| e.role("assignee"));
        Ok(TaskDto {
            id,
            project: rec.project,
            name: rec.name.clone(),
            description: rec.description.clone(),
            status: rec.status,
            assignee,
        })
    }

    fn time_dto(&self, id: NodeRef, rec: &TimeRec) -> SesResult<TimeEntryDto> {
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
        Ok(TimeEntryDto {
            id,
            project: rec.project,
            project_code,
            project_name,
            task: rec.task,
            task_name,
            person: rec.person,
            date: rec.date.clone(),
            minutes: rec.minutes,
            note: rec.note.clone(),
            billable: rec.billable,
            status: rec.status,
            reject_reason: rec.reject_reason.clone(),
            billed: rec.drawn.is_some(),
        })
    }

    fn task_nodes(&self, project: NodeRef) -> SesResult<Vec<NodeRef>> {
        Ok(self
            .graph
            .edges_at(&project, Some(kinds::TASK))?
            .iter()
            .filter_map(|e| e.role("task"))
            .collect())
    }

    fn entries_of_task(&self, task: NodeRef) -> SesResult<Vec<(NodeRef, TimeRec)>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&task, Some(kinds::TIME_LOGS))? {
            if let Some(entry) = edge.role("entry") {
                if let Some(rec) = self.graph.get_json::<TimeRec>(&entry)? {
                    out.push((entry, rec));
                }
            }
        }
        Ok(out)
    }

    fn entries_of_project(&self, project: NodeRef) -> SesResult<Vec<(NodeRef, TimeRec)>> {
        let mut out = Vec::new();
        for task in self.task_nodes(project)? {
            out.extend(self.entries_of_task(task)?);
        }
        Ok(out)
    }

    fn entries_of_person(&self, person: NodeRef) -> SesResult<Vec<(NodeRef, TimeRec)>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&person, Some(kinds::TIME_LOGS))? {
            if let Some(entry) = edge.role("entry") {
                if let Some(rec) = self.graph.get_json::<TimeRec>(&entry)? {
                    out.push((entry, rec));
                }
            }
        }
        Ok(out)
    }

    fn note(&self, project: NodeRef, actor: NodeRef, summary: &str) {
        if let Err(e) = ActivityLog::record(self, project, actor, summary) {
            tracing::warn!("activity entry not recorded: {e}");
        }
    }

    // ----- clients ---------------------------------------------------------

    pub fn list_clients(&self, _p: &Principal) -> SesResult<Vec<ClientDto>> {
        let mut out: Vec<ClientDto> = self
            .graph
            .list_json::<ClientRec>(spaces::CLIENT)?
            .into_iter()
            .map(|(id, c)| ClientDto {
                id,
                name: c.name,
                email: c.email,
                notes: c.notes,
            })
            .collect();
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(out)
    }

    pub fn create_client(&self, p: &Principal, new: NewClient) -> SesResult<ClientDto> {
        if !(p.can_create_projects() || p.can_view_billing()) {
            return Err(SesError::Forbidden("You cannot add clients".into()));
        }
        let name = clean("Client name", &new.name, 200)?;
        let _lock = self.graph.command();
        let exists = self
            .graph
            .list_json::<ClientRec>(spaces::CLIENT)?
            .iter()
            .any(|(_, c)| c.name.eq_ignore_ascii_case(&name));
        if exists {
            return Err(SesError::Conflict("A client with that name already exists".into()));
        }
        let rec = ClientRec {
            name: name.clone(),
            email: new.email.trim().to_string(),
            notes: new.notes.trim().to_string(),
            created_at: now_ms(),
        };
        let id = self.graph.alloc_node(spaces::CLIENT)?;
        self.graph.apply(vec![Op::put_json(id, &rec)?])?;
        Ok(ClientDto {
            id,
            name,
            email: rec.email,
            notes: rec.notes,
        })
    }

    // ----- projects --------------------------------------------------------

    pub fn list_projects(&self, p: &Principal) -> SesResult<Vec<ProjectDto>> {
        let mut recs: Vec<(NodeRef, ProjectRec)> = Vec::new();
        if p.sees_all_projects() {
            recs = self.graph.list_json::<ProjectRec>(spaces::PROJECT)?;
        } else {
            let mut seen = BTreeSet::new();
            for edge in self.graph.edges_at(&p.person, Some(kinds::MEMBER))? {
                if let Some(project) = edge.role("project") {
                    if seen.insert(project) {
                        if let Some(rec) = self.graph.get_json::<ProjectRec>(&project)? {
                            recs.push((project, rec));
                        }
                    }
                }
            }
        }
        recs.sort_by(|a, b| a.1.code.cmp(&b.1.code));
        recs.iter().map(|(id, r)| self.project_dto(*id, r)).collect()
    }

    pub fn create_project(&self, p: &Principal, new: NewProject) -> SesResult<ProjectDto> {
        if !p.can_create_projects() {
            return Err(SesError::Forbidden("You cannot start projects".into()));
        }
        let code = clean("Project code", &new.code, 40)?;
        let name = clean("Project name", &new.name, 200)?;
        let _lock = self.graph.command();
        self.load::<ClientRec>(new.client, spaces::CLIENT, "client")?;
        let taken = self
            .graph
            .list_json::<ProjectRec>(spaces::PROJECT)?
            .iter()
            .any(|(_, r)| r.code.eq_ignore_ascii_case(&code));
        if taken {
            return Err(SesError::Conflict(format!("Project code {code} is already used")));
        }
        let rec = ProjectRec {
            code,
            name,
            description: new.description.trim().to_string(),
            status: ProjectStatus::Active,
            client: new.client,
            created_at: now_ms(),
            created_by: p.person,
        };
        let id = self.graph.alloc_node(spaces::PROJECT)?;
        self.graph.apply(vec![
            Op::put_json(id, &rec)?,
            Op::Link(
                NewEdge::new(
                    kinds::MEMBER,
                    vec![Endpoint::new("person", p.person), Endpoint::new("project", id)],
                )
                .attr("manager", "true"),
            ),
            link(kinds::CLIENT, "project", id, "client", new.client),
        ])?;
        self.note(id, p.person, &format!("started project {} {}", rec.code, rec.name));
        self.project_dto(id, &rec)
    }

    pub fn project_detail(&self, p: &Principal, project: NodeRef) -> SesResult<ProjectDetail> {
        let access = self.read_access(p, project)?;
        let rec: ProjectRec = self.load(project, spaces::PROJECT, "project")?;
        let members = self.members_of(project)?;
        let mut tasks = Vec::new();
        for node in self.task_nodes(project)? {
            if let Some(t) = self.graph.get_json::<TaskRec>(&node)? {
                tasks.push(self.task_dto(node, &t)?);
            }
        }
        tasks.sort_by(|a, b| (a.status == TaskStatus::Done, &a.name).cmp(&(b.status == TaskStatus::Done, &b.name)));
        Ok(ProjectDetail {
            project: self.project_dto(project, &rec)?,
            members,
            tasks,
            can_manage: access.can_manage(),
            can_work: access.can_work(),
        })
    }

    fn members_of(&self, project: NodeRef) -> SesResult<Vec<MemberDto>> {
        let mut members: Vec<MemberDto> = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .iter()
            .filter_map(|e| {
                e.role("person").map(|person| MemberDto {
                    person,
                    manager: e.attr("manager") == Some("true"),
                })
            })
            .collect();
        members.sort_by_key(|m| (!m.manager, m.person));
        Ok(members)
    }

    pub fn set_project_status(
        &self,
        p: &Principal,
        project: NodeRef,
        status: ProjectStatus,
    ) -> SesResult<ProjectDto> {
        let _lock = self.graph.command();
        self.manage_access(p, project)?;
        let mut rec: ProjectRec = self.load(project, spaces::PROJECT, "project")?;
        if rec.status != status {
            rec.status = status;
            self.graph.apply(vec![Op::put_json(project, &rec)?])?;
            let what = match status {
                ProjectStatus::Active => "reopened the project",
                ProjectStatus::Closed => "closed the project",
            };
            self.note(project, p.person, what);
        }
        self.project_dto(project, &rec)
    }

    pub fn add_member(
        &self,
        p: &Principal,
        project: NodeRef,
        new: NewMember,
    ) -> SesResult<Vec<MemberDto>> {
        let _lock = self.graph.command();
        self.manage_access(p, project)?;
        self.load::<ProjectRec>(project, spaces::PROJECT, "project")?;
        if new.person.space != spaces::PERSON.id || self.graph.get(&new.person)?.is_none() {
            return Err(SesError::NotFound("That person does not exist".into()));
        }
        let existing = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .into_iter()
            .find(|e| e.role("person") == Some(new.person));
        let manager = if new.manager { "true" } else { "false" };
        match existing {
            Some(mut edge) => {
                edge.attrs.insert("manager".into(), manager.into());
                self.guard_last_manager(project, &edge, new.manager)?;
                self.graph.apply(vec![Op::UpdateEdge(edge)])?;
            }
            None => {
                self.graph.apply(vec![Op::Link(
                    NewEdge::new(
                        kinds::MEMBER,
                        vec![
                            Endpoint::new("person", new.person),
                            Endpoint::new("project", project),
                        ],
                    )
                    .attr("manager", manager),
                )])?;
                self.note(project, p.person, "added a team member");
            }
        }
        self.members_of(project)
    }

    /// A project must keep at least one manager.
    fn guard_last_manager(&self, project: NodeRef, edge: &Edge, still_manager: bool) -> SesResult<()> {
        if still_manager {
            return Ok(());
        }
        let others = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .iter()
            .filter(|e| e.id != edge.id && e.attr("manager") == Some("true"))
            .count();
        if others == 0 {
            return Err(SesError::Conflict(
                "A project needs at least one manager".into(),
            ));
        }
        Ok(())
    }

    pub fn remove_member(
        &self,
        p: &Principal,
        project: NodeRef,
        person: NodeRef,
    ) -> SesResult<Vec<MemberDto>> {
        let _lock = self.graph.command();
        self.manage_access(p, project)?;
        let edge = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .into_iter()
            .find(|e| e.role("person") == Some(person))
            .ok_or_else(|| SesError::NotFound("That person is not on the project".into()))?;
        self.guard_last_manager(project, &edge, false)?;
        self.graph.apply(vec![Op::Unlink(edge.id)])?;
        self.note(project, p.person, "removed a team member");
        self.members_of(project)
    }

    // ----- tasks -----------------------------------------------------------

    pub fn create_task(&self, p: &Principal, project: NodeRef, new: NewTask) -> SesResult<TaskDto> {
        let name = clean("Task name", &new.name, 200)?;
        let _lock = self.graph.command();
        self.work_access(p, project)?;
        let prec: ProjectRec = self.load(project, spaces::PROJECT, "project")?;
        if prec.status == ProjectStatus::Closed {
            return Err(SesError::Conflict("The project is closed".into()));
        }
        if let Some(assignee) = new.assignee {
            self.require_member(project, assignee)?;
        }
        let rec = TaskRec {
            name,
            description: new.description.trim().to_string(),
            status: TaskStatus::Open,
            project,
            created_at: now_ms(),
        };
        let id = self.graph.alloc_node(spaces::TASK)?;
        let mut ops = vec![
            Op::put_json(id, &rec)?,
            link(kinds::TASK, "task", id, "project", project),
        ];
        if let Some(assignee) = new.assignee {
            ops.push(link(kinds::ASSIGNED, "task", id, "assignee", assignee));
        }
        self.graph.apply(ops)?;
        self.note(project, p.person, &format!("added task \"{}\"", rec.name));
        self.task_dto(id, &rec)
    }

    fn require_member(&self, project: NodeRef, person: NodeRef) -> SesResult<()> {
        let is_member = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .iter()
            .any(|e| e.role("person") == Some(person));
        if is_member {
            Ok(())
        } else {
            Err(SesError::Invalid(
                "The assignee must be a member of the project".into(),
            ))
        }
    }

    pub fn assign_task(
        &self,
        p: &Principal,
        task: NodeRef,
        assignee: Option<NodeRef>,
    ) -> SesResult<TaskDto> {
        let _lock = self.graph.command();
        let rec: TaskRec = self.load(task, spaces::TASK, "task")?;
        self.work_access(p, rec.project)?;
        if let Some(a) = assignee {
            self.require_member(rec.project, a)?;
        }
        let mut ops: Vec<Op> = self
            .graph
            .edges_at(&task, Some(kinds::ASSIGNED))?
            .into_iter()
            .map(|e| Op::Unlink(e.id))
            .collect();
        if let Some(a) = assignee {
            ops.push(link(kinds::ASSIGNED, "task", task, "assignee", a));
        }
        self.graph.apply(ops)?;
        self.note(rec.project, p.person, &format!("assigned task \"{}\"", rec.name));
        self.task_dto(task, &rec)
    }

    pub fn set_task_status(
        &self,
        p: &Principal,
        task: NodeRef,
        status: TaskStatus,
    ) -> SesResult<TaskDto> {
        let _lock = self.graph.command();
        let mut rec: TaskRec = self.load(task, spaces::TASK, "task")?;
        self.work_access(p, rec.project)?;
        if rec.status != status {
            rec.status = status;
            self.graph.apply(vec![Op::put_json(task, &rec)?])?;
            let what = match status {
                TaskStatus::Done => "completed",
                TaskStatus::Open => "reopened",
            };
            self.note(rec.project, p.person, &format!("{what} task \"{}\"", rec.name));
        }
        self.task_dto(task, &rec)
    }

    // ----- activity --------------------------------------------------------

    pub fn project_activity(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<ActivityDto>> {
        self.read_access(p, project)?;
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&project, Some(kinds::ACTIVITY_ON))? {
            if let Some(node) = edge.role("activity") {
                if let Some(rec) = self.graph.get_json::<ActivityRec>(&node)? {
                    out.push(ActivityDto {
                        id: node,
                        actor: rec.actor,
                        summary: rec.summary,
                        at: rec.at,
                    });
                }
            }
        }
        out.sort_by(|a, b| b.at.cmp(&a.at).then(b.id.cmp(&a.id)));
        out.truncate(200);
        Ok(out)
    }

    // ----- time ------------------------------------------------------------

    pub fn create_time(&self, p: &Principal, new: NewTimeEntry) -> SesResult<TimeEntryDto> {
        validate_date(&new.date)?;
        validate_minutes(new.minutes)?;
        let _lock = self.graph.command();
        let task: TaskRec = self.load(new.task, spaces::TASK, "task")?;
        self.work_access(p, task.project)?;
        let project: ProjectRec = self.load(task.project, spaces::PROJECT, "project")?;
        if project.status == ProjectStatus::Closed {
            return Err(SesError::Conflict("The project is closed".into()));
        }
        self.check_day_total(p.person, &new.date, new.minutes, None)?;
        let rec = TimeRec {
            project: task.project,
            task: new.task,
            person: p.person,
            date: new.date,
            minutes: new.minutes,
            note: new.note.trim().to_string(),
            billable: new.billable,
            status: TimeStatus::Draft,
            reject_reason: None,
            drawn: None,
            approved_by: None,
            updated_at: now_ms(),
        };
        let id = self.graph.alloc_node(spaces::TIME_ENTRY)?;
        self.graph.apply(vec![
            Op::put_json(id, &rec)?,
            Op::Link(NewEdge::new(
                kinds::TIME_LOGS,
                vec![
                    Endpoint::new("entry", id),
                    Endpoint::new("task", new.task),
                    Endpoint::new("person", p.person),
                ],
            )),
        ])?;
        self.time_dto(id, &rec)
    }

    /// One person cannot log more than 24 hours on one day.
    fn check_day_total(
        &self,
        person: NodeRef,
        date: &str,
        minutes: u32,
        except: Option<NodeRef>,
    ) -> SesResult<()> {
        let existing: u32 = self
            .entries_of_person(person)?
            .iter()
            .filter(|(id, r)| r.date == date && Some(*id) != except)
            .map(|(_, r)| r.minutes)
            .sum();
        if existing + minutes > 24 * 60 {
            return Err(SesError::Invalid(format!(
                "That would put more than 24 hours on {date}"
            )));
        }
        Ok(())
    }

    fn load_entry(&self, entry: NodeRef) -> SesResult<TimeRec> {
        self.load(entry, spaces::TIME_ENTRY, "time entry")
    }

    fn require_owner_and_editable(&self, p: &Principal, rec: &TimeRec) -> SesResult<()> {
        if rec.person != p.person {
            return Err(SesError::Forbidden("That is not your time entry".into()));
        }
        if rec.drawn.is_some() {
            return Err(SesError::Conflict("This time has been billed and is locked".into()));
        }
        if !matches!(rec.status, TimeStatus::Draft | TimeStatus::Rejected) {
            return Err(SesError::Conflict(format!(
                "A {} entry cannot be changed",
                rec.status.label().to_lowercase()
            )));
        }
        Ok(())
    }

    pub fn update_time(
        &self,
        p: &Principal,
        entry: NodeRef,
        upd: UpdateTimeEntry,
    ) -> SesResult<TimeEntryDto> {
        validate_date(&upd.date)?;
        validate_minutes(upd.minutes)?;
        let _lock = self.graph.command();
        let mut rec = self.load_entry(entry)?;
        self.require_owner_and_editable(p, &rec)?;
        self.check_day_total(rec.person, &upd.date, upd.minutes, Some(entry))?;
        rec.date = upd.date;
        rec.minutes = upd.minutes;
        rec.note = upd.note.trim().to_string();
        rec.billable = upd.billable;
        rec.status = TimeStatus::Draft;
        rec.reject_reason = None;
        rec.updated_at = now_ms();
        self.graph.apply(vec![Op::put_json(entry, &rec)?])?;
        self.time_dto(entry, &rec)
    }

    pub fn delete_time(&self, p: &Principal, entry: NodeRef) -> SesResult<()> {
        let _lock = self.graph.command();
        let rec = self.load_entry(entry)?;
        self.require_owner_and_editable(p, &rec)?;
        let mut ops: Vec<Op> = self
            .graph
            .edges_at(&entry, Some(kinds::TIME_LOGS))?
            .into_iter()
            .map(|e| Op::Unlink(e.id))
            .collect();
        ops.push(Op::Delete { node: entry });
        self.graph.apply(ops)?;
        Ok(())
    }

    pub fn submit_time(&self, p: &Principal, entry: NodeRef) -> SesResult<TimeEntryDto> {
        let _lock = self.graph.command();
        let mut rec = self.load_entry(entry)?;
        self.require_owner_and_editable(p, &rec)?;
        rec.status = TimeStatus::Submitted;
        rec.reject_reason = None;
        rec.updated_at = now_ms();
        self.graph.apply(vec![Op::put_json(entry, &rec)?])?;
        self.note(
            rec.project,
            p.person,
            &format!("submitted {} for approval ({})", format_minutes(rec.minutes), rec.date),
        );
        self.time_dto(entry, &rec)
    }

    pub fn approve_time(&self, p: &Principal, entry: NodeRef) -> SesResult<TimeEntryDto> {
        let _lock = self.graph.command();
        let mut rec = self.load_entry(entry)?;
        self.manage_access(p, rec.project)?;
        if rec.status != TimeStatus::Submitted {
            return Err(SesError::Conflict("Only submitted time can be approved".into()));
        }
        rec.status = TimeStatus::Approved;
        rec.approved_by = Some(p.person);
        rec.updated_at = now_ms();
        self.graph.apply(vec![Op::put_json(entry, &rec)?])?;
        self.note(
            rec.project,
            p.person,
            &format!("approved {} of time ({})", format_minutes(rec.minutes), rec.date),
        );
        self.time_dto(entry, &rec)
    }

    pub fn reject_time(
        &self,
        p: &Principal,
        entry: NodeRef,
        reason: &str,
    ) -> SesResult<TimeEntryDto> {
        let reason = clean("A reason", reason, 500)?;
        let _lock = self.graph.command();
        let mut rec = self.load_entry(entry)?;
        self.manage_access(p, rec.project)?;
        if rec.status != TimeStatus::Submitted {
            return Err(SesError::Conflict("Only submitted time can be rejected".into()));
        }
        rec.status = TimeStatus::Rejected;
        rec.reject_reason = Some(reason);
        rec.updated_at = now_ms();
        self.graph.apply(vec![Op::put_json(entry, &rec)?])?;
        self.note(
            rec.project,
            p.person,
            &format!("sent back {} of time ({})", format_minutes(rec.minutes), rec.date),
        );
        self.time_dto(entry, &rec)
    }

    pub fn my_time(&self, p: &Principal) -> SesResult<Vec<TimeEntryDto>> {
        self.dtos_newest_first(self.entries_of_person(p.person)?)
    }

    /// Time for one project. Managers and the people who see every project
    /// get everyone's entries; other members get their own.
    pub fn project_time(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<TimeEntryDto>> {
        let access = self.read_access(p, project)?;
        let mut entries = self.entries_of_project(project)?;
        if !(access.can_manage() || access.all_seer) {
            entries.retain(|(_, r)| r.person == p.person);
        }
        self.dtos_newest_first(entries)
    }

    /// Submitted entries waiting on this person: every project they manage
    /// (every project, for an admin).
    pub fn pending_approvals(&self, p: &Principal) -> SesResult<Vec<TimeEntryDto>> {
        let mut projects: BTreeSet<NodeRef> = BTreeSet::new();
        if p.is_admin() {
            projects.extend(
                self.graph
                    .list_json::<ProjectRec>(spaces::PROJECT)?
                    .into_iter()
                    .map(|(id, _)| id),
            );
        } else {
            for edge in self.graph.edges_at(&p.person, Some(kinds::MEMBER))? {
                if edge.attr("manager") == Some("true") {
                    if let Some(project) = edge.role("project") {
                        projects.insert(project);
                    }
                }
            }
        }
        let mut pending = Vec::new();
        for project in projects {
            pending.extend(
                self.entries_of_project(project)?
                    .into_iter()
                    .filter(|(_, r)| r.status == TimeStatus::Submitted),
            );
        }
        self.dtos_newest_first(pending)
    }

    fn dtos_newest_first(&self, mut entries: Vec<(NodeRef, TimeRec)>) -> SesResult<Vec<TimeEntryDto>> {
        entries.sort_by(|a, b| b.1.date.cmp(&a.1.date).then(b.1.updated_at.cmp(&a.1.updated_at)));
        entries.iter().map(|(id, r)| self.time_dto(*id, r)).collect()
    }
}

impl ActivityLog for ProjectService {
    fn record(&self, project: NodeRef, actor: NodeRef, summary: &str) -> SesResult<()> {
        let node = self.graph.alloc_node(spaces::ACTIVITY)?;
        let rec = ActivityRec {
            project,
            actor,
            summary: summary.to_string(),
            at: now_ms(),
        };
        let ops = vec![
            Op::put_json(node, &rec)?,
            link(kinds::ACTIVITY_ON, "activity", node, "project", project),
        ];
        match self.graph.apply(ops) {
            Ok(_) => Ok(()),
            // A record can touch at most 16384 relationships. A project with
            // that many feed entries keeps working; the feed just stops growing.
            Err(GraphError::Capacity(m)) => {
                tracing::warn!("activity feed is full for {project}: {m}");
                Ok(())
            }
            Err(e) => Err(e.into()),
        }
    }
}

impl ses_ports::ProjectLookup for ProjectService {
    fn project_info(&self, project: NodeRef) -> SesResult<ses_ports::ProjectInfo> {
        let rec: ProjectRec = self.load(project, spaces::PROJECT, "project")?;
        let client = self.graph.get_json::<ClientRec>(&rec.client)?;
        Ok(ses_ports::ProjectInfo {
            project,
            code: rec.code,
            name: rec.name,
            client_name: client.as_ref().map(|c| c.name.clone()).unwrap_or_else(|| "(unknown client)".into()),
            client_email: client.map(|c| c.email).unwrap_or_default(),
            closed: rec.status == ProjectStatus::Closed,
        })
    }
}

impl BillableTime for ProjectService {
    fn approved_unbilled(&self, project: NodeRef) -> SesResult<Vec<BillableLine>> {
        let mut lines: Vec<BillableLine> = self
            .entries_of_project(project)?
            .into_iter()
            .filter(|(_, r)| r.status == TimeStatus::Approved && r.billable && r.drawn.is_none())
            .map(|(entry, r)| BillableLine {
                entry,
                person: r.person,
                task: r.task,
                project: r.project,
                date: r.date,
                minutes: r.minutes,
                note: r.note,
            })
            .collect();
        lines.sort_by(|a, b| a.date.cmp(&b.date).then(a.entry.cmp(&b.entry)));
        Ok(lines)
    }

    fn mark_drawn(&self, draws: &[Draw]) -> SesResult<()> {
        let _lock = self.graph.command();
        let mut ops = Vec::with_capacity(draws.len());
        for draw in draws {
            let mut rec = self.load_entry(draw.entry)?;
            if rec.status != TimeStatus::Approved || !rec.billable || rec.drawn.is_some() {
                return Err(SesError::Conflict(format!(
                    "Time entry {} is not available to bill",
                    draw.entry
                )));
            }
            rec.drawn = Some(draw.line);
            rec.updated_at = now_ms();
            ops.push(Op::put_json(draw.entry, &rec)?);
        }
        self.graph.apply(ops)?;
        Ok(())
    }

    fn release(&self, entries: &[NodeRef]) -> SesResult<()> {
        let _lock = self.graph.command();
        let mut ops = Vec::new();
        for entry in entries {
            let mut rec = self.load_entry(*entry)?;
            if rec.drawn.is_some() {
                rec.drawn = None;
                rec.updated_at = now_ms();
                ops.push(Op::put_json(*entry, &rec)?);
            }
        }
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        Ok(())
    }
}
