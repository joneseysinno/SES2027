//! The `ProjectWork` port: how the planning suite opens projects and drives
//! tasks. Every method goes through the same rules as this suite's own
//! routes; the planning suite never touches these records directly.

use super::store::Stored;
use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{
    CorrectTime, Endpoint, LogTime, NewEdge, NodeRef, Op, Prepared, Principal, ProjectAccess,
    ProjectBasics, ProjectSummary, ProjectWork, SesError, SesResult, TaskChange, TaskTime, TimeRevision, TimerDto, WorkTask,
    now_ms, spaces,
};

use crate::dto::*;
use crate::kinds;

use super::service::{ProjectRec, ProjectService, TaskRec, clean, link};

impl ProjectService {
    fn work_task(&self, id: NodeRef, rec: &TaskRec) -> SesResult<WorkTask> {
        let dto = self.task_dto(id, rec)?;
        Ok(WorkTask {
            id,
            project: dto.project,
            name: dto.name,
            description: dto.description,
            done: dto.status == TaskStatus::Done,
            assignee: dto.assignee,
        })
    }

    fn summary_of(&self, id: NodeRef, rec: &ProjectRec) -> ProjectSummary {
        ProjectSummary {
            id,
            code: rec.code.clone(),
            name: rec.name.clone(),
            status: match rec.status {
                ProjectStatus::Active => "active".into(),
                ProjectStatus::Closed => "closed".into(),
            },
        }
    }

    /// The body of `task`, as changed so far in this command.
    fn task_in<'a>(
        &self,
        bodies: &'a mut BTreeMap<NodeRef, TaskRec>,
        project: NodeRef,
        task: NodeRef,
    ) -> SesResult<&'a mut TaskRec> {
        use std::collections::btree_map::Entry;
        match bodies.entry(task) {
            Entry::Occupied(e) => Ok(e.into_mut()),
            Entry::Vacant(e) => {
                let rec: TaskRec = self.load(task, spaces::TASK, "task")?;
                if rec.project != project {
                    return Err(SesError::Invalid("That task is on another project".into()));
                }
                Ok(e.insert(rec))
            }
        }
    }

    /// A task is kept once anyone has logged time against it, so billed
    /// hours never lose their task; mark it done instead.
    fn removable(&self, task: NodeRef, name: &str) -> SesResult<()> {
        if !self.graph.edges_at(&task, Some(kinds::TIME_LOGS))?.is_empty() {
            return Err(SesError::Conflict(format!(
                "Time is logged against \"{name}\"; mark it done instead of deleting it"
            )));
        }
        if !self.graph.edges_at(&task, Some(kinds::TIMER_ON))?.is_empty() {
            return Err(SesError::Conflict(format!(
                "Someone has a timer on \"{name}\"; stop it first"
            )));
        }
        Ok(())
    }
}

impl ProjectWork for ProjectService {
    fn create_project(&self, p: &Principal, new: ProjectBasics) -> SesResult<ProjectSummary> {
        let client = new
            .client
            .ok_or_else(|| SesError::Invalid("Pick a client for the project".into()))?;
        let dto = ProjectService::create_project(
            self,
            p,
            NewProject {
                code: new.code,
                name: new.name,
                description: new.description,
                client,
                site: ProjectSite {
                    category: new.category,
                    address: new.address,
                    city: new.city,
                    state: new.state,
                },
            },
        )?;
        self.summary(dto.id)
    }

    fn access(&self, p: &Principal, project: NodeRef) -> SesResult<ProjectAccess> {
        self.load::<ProjectRec>(project, spaces::PROJECT, "project")?;
        let a = ProjectService::access(self, p, project)?;
        Ok(ProjectAccess {
            read: a.can_read(),
            work: a.can_work(),
            manage: a.can_manage(),
        })
    }

    fn summary(&self, project: NodeRef) -> SesResult<ProjectSummary> {
        let rec: ProjectRec = self.load(project, spaces::PROJECT, "project")?;
        Ok(self.summary_of(project, &rec))
    }

    fn prepare(
        &self,
        p: &Principal,
        project: NodeRef,
        changes: Vec<TaskChange>,
    ) -> SesResult<Prepared> {
        let mut out = Prepared::default();
        if changes.is_empty() {
            return Ok(out);
        }
        self.work_access(p, project)?;
        let prec: ProjectRec = self.load(project, spaces::PROJECT, "project")?;
        let mut members: BTreeSet<NodeRef> = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .iter()
            .filter_map(|e| e.role("person"))
            .collect();
        // Several changes to one task become one stored body.
        let mut bodies: BTreeMap<NodeRef, TaskRec> = BTreeMap::new();
        let mut added = 0;
        let now = now_ms();
        for change in changes {
            match change {
                TaskChange::Join(person) => {
                    if members.insert(person) {
                        self.manage_access(p, project)?;
                        if person.space != spaces::PERSON.id || self.graph.get(&person)?.is_none() {
                            return Err(SesError::NotFound("That person does not exist".into()));
                        }
                        out.ops.push(Op::Link(
                            NewEdge::new(
                                kinds::MEMBER,
                                vec![
                                    Endpoint::new("person", person),
                                    Endpoint::new("project", project),
                                ],
                            )
                            .attr("manager", "false"),
                        ));
                        out.notes.push("added a team member".into());
                    }
                }
                TaskChange::Add(new) => {
                    if prec.status == ProjectStatus::Closed {
                        return Err(SesError::Conflict("The project is closed".into()));
                    }
                    let name = clean("Task name", &new.name, 200)?;
                    if let Some(a) = new.assignee
                        && !members.contains(&a)
                    {
                        return Err(SesError::Invalid(format!(
                            "The person assigned to \"{name}\" is not on the project"
                        )));
                    }
                    let rec = TaskRec {
                        name,
                        description: new.description.trim().to_string(),
                        status: TaskStatus::Open,
                        project,
                        created_at: now,
                    };
                    let id = self.graph.alloc_node(spaces::TASK)?;
                    out.ops.push(link(kinds::TASK, "task", id, "project", project));
                    if let Some(a) = new.assignee {
                        out.ops.push(link(kinds::ASSIGNED, "task", id, "assignee", a));
                    }
                    out.made.push(WorkTask {
                        id,
                        project,
                        name: rec.name.clone(),
                        description: rec.description.clone(),
                        done: false,
                        assignee: new.assignee,
                    });
                    bodies.insert(id, rec);
                    added += 1;
                }
                TaskChange::Rename { task, name, description } => {
                    let rec = self.task_in(&mut bodies, project, task)?;
                    rec.name = clean("Task name", &name, 200)?;
                    rec.description = description.trim().to_string();
                }
                TaskChange::Assign { task, person } => {
                    let name = self.task_in(&mut bodies, project, task)?.name.clone();
                    if let Some(a) = person
                        && !members.contains(&a)
                    {
                        return Err(SesError::Invalid(
                            "The assignee must be a member of the project".into(),
                        ));
                    }
                    for e in self.graph.edges_at(&task, Some(kinds::ASSIGNED))? {
                        out.ops.push(Op::Unlink(e.id));
                    }
                    if let Some(a) = person {
                        out.ops.push(link(kinds::ASSIGNED, "task", task, "assignee", a));
                    }
                    out.notes.push(format!("assigned task \"{name}\""));
                }
                TaskChange::Done { task, done } => {
                    let rec = self.task_in(&mut bodies, project, task)?;
                    let status = if done { TaskStatus::Done } else { TaskStatus::Open };
                    if rec.status != status {
                        rec.status = status;
                        let what = if done { "completed" } else { "reopened" };
                        out.notes.push(format!("{what} task \"{}\"", rec.name));
                    }
                }
                TaskChange::Remove(task) => {
                    let name = self.task_in(&mut bodies, project, task)?.name.clone();
                    self.removable(task, &name)?;
                    bodies.remove(&task);
                    out.ops.extend(
                        self.graph
                            .edges_at(&task, None)?
                            .into_iter()
                            .map(|e| Op::Unlink(e.id)),
                    );
                    out.ops.push(Op::Delete { node: task });
                    out.notes.push(format!("removed task \"{name}\""));
                }
            }
        }
        // Bodies first, so a relationship never names a node not yet stored.
        let mut ops = Vec::with_capacity(bodies.len() + out.ops.len());
        for (id, rec) in &bodies {
            ops.push(rec.body_op(*id)?);
        }
        ops.append(&mut out.ops);
        out.ops = ops;
        if added > 0 {
            out.notes.push(format!("added {added} task{}", if added == 1 { "" } else { "s" }));
        }
        Ok(out)
    }

    fn basics(&self, project: NodeRef) -> SesResult<ProjectBasics> {
        let r: ProjectRec = self.load(project, spaces::PROJECT, "project")?;
        Ok(ProjectBasics {
            code: r.code,
            name: r.name,
            description: r.description,
            client: Some(r.client),
            category: r.site.category,
            address: r.site.address,
            city: r.site.city,
            state: r.site.state,
        })
    }

    fn projects(&self) -> SesResult<Vec<ProjectSummary>> {
        let mut out = Vec::new();
        for (id, _) in ProjectRec::list(self.graph.as_ref())? {
            out.push(self.summary(id)?);
        }
        Ok(out)
    }

    fn tasks(&self, project: NodeRef) -> SesResult<Vec<WorkTask>> {
        let mut out = Vec::new();
        for node in self.task_nodes(project)? {
            if let Some(rec) = TaskRec::read(self.graph.as_ref(), node)? {
                out.push(self.work_task(node, &rec)?);
            }
        }
        Ok(out)
    }

    fn task(&self, task: NodeRef) -> SesResult<WorkTask> {
        let rec: TaskRec = self.load(task, spaces::TASK, "task")?;
        self.work_task(task, &rec)
    }

    fn time_on_tasks(&self, project: NodeRef) -> SesResult<Vec<TaskTime>> {
        Ok(self
            .entries_of_project(project)?
            .into_iter()
            .map(|(entry, r)| self.task_time(entry, r))
            .collect())
    }

    fn log_time(&self, p: &Principal, task: NodeRef, new: LogTime) -> SesResult<TaskTime> {
        let dto = self.create_time(
            p,
            NewTimeEntry {
                task,
                date: new.date,
                minutes: new.minutes,
                note: new.note,
                billable: new.billable,
                tag: new.tag,
            },
        )?;
        let rec = self.load_entry(dto.id)?;
        Ok(self.task_time(dto.id, rec))
    }

    fn correct_time(&self, p: &Principal, entry: NodeRef, fix: CorrectTime) -> SesResult<TaskTime> {
        let (id, rec) = self.correct_entry(p, entry, fix)?;
        Ok(self.task_time(id, rec))
    }

    fn remove_time(&self, p: &Principal, entry: NodeRef) -> SesResult<NodeRef> {
        let rec = self.load_entry(entry)?;
        self.delete_time(p, entry)?;
        self.note(
            rec.project,
            p.person,
            &format!(
                "removed {} of time ({})",
                format_minutes(rec.minutes),
                rec.date
            ),
        );
        Ok(rec.task)
    }

    fn time_history(&self, p: &Principal, entry: NodeRef) -> SesResult<Vec<TimeRevision>> {
        self.entry_history(p, entry)
    }

    fn timers_on(&self, project: NodeRef) -> SesResult<Vec<TimerDto>> {
        self.timers_of_project(project)
    }

    fn tasks_assigned_to(&self, person: NodeRef) -> SesResult<Vec<WorkTask>> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for edge in self.graph.edges_at(&person, Some(kinds::ASSIGNED))? {
            if let Some(task) = edge.role("task")
                && seen.insert(task)
                && let Some(rec) = TaskRec::read(self.graph.as_ref(), task)?
            {
                out.push(self.work_task(task, &rec)?);
            }
        }
        Ok(out)
    }
}
