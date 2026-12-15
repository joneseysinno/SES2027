//! The `ProjectWork` port: how the planning suite opens projects and drives
//! tasks. Every method goes through the same rules as this suite's own
//! routes; the planning suite never touches these records directly.

use super::store::Stored;
use std::collections::BTreeSet;

use ses_ports::{
    CorrectTime, LogTime, NewWorkTask, NodeRef, Op, Principal, ProjectAccess, ProjectBasics,
    ProjectSummary, ProjectWork, SesError, SesResult, TaskTime, TimeRevision, TimerDto, WorkTask,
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

    /// Rename a task or change its description. Members only.
    pub fn rename_task(
        &self,
        p: &Principal,
        task: NodeRef,
        name: &str,
        description: &str,
    ) -> SesResult<TaskDto> {
        let name = clean("Task name", name, 200)?;
        let _lock = self.graph.command();
        let mut rec: TaskRec = self.load(task, spaces::TASK, "task")?;
        self.work_access(p, rec.project)?;
        let description = description.trim().to_string();
        if rec.name != name || rec.description != description {
            rec.name = name;
            rec.description = description;
            self.graph.apply(vec![rec.body_op(task)?])?;
        }
        self.task_dto(task, &rec)
    }

    /// Delete a task. Refused once anyone has logged time against it, so
    /// billed hours never lose their task; mark it done instead.
    pub fn delete_task(&self, p: &Principal, task: NodeRef) -> SesResult<()> {
        let _lock = self.graph.command();
        let rec: TaskRec = self.load(task, spaces::TASK, "task")?;
        self.work_access(p, rec.project)?;
        if !self.graph.edges_at(&task, Some(kinds::TIME_LOGS))?.is_empty() {
            return Err(SesError::Conflict(format!(
                "Time is logged against \"{}\"; mark it done instead of deleting it",
                rec.name
            )));
        }
        if !self.graph.edges_at(&task, Some(kinds::TIMER_ON))?.is_empty() {
            return Err(SesError::Conflict(format!(
                "Someone has a timer on \"{}\"; stop it first",
                rec.name
            )));
        }
        let mut ops: Vec<Op> = self
            .graph
            .edges_at(&task, None)?
            .into_iter()
            .map(|e| Op::Unlink(e.id))
            .collect();
        ops.push(Op::Delete { node: task });
        self.graph.apply(ops)?;
        self.note(rec.project, p.person, &format!("removed task \"{}\"", rec.name));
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

    fn ensure_member(&self, p: &Principal, project: NodeRef, person: NodeRef) -> SesResult<()> {
        let already = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .iter()
            .any(|e| e.role("person") == Some(person));
        if already {
            return Ok(());
        }
        self.add_member(
            p,
            project,
            NewMember {
                person,
                manager: false,
            },
        )?;
        Ok(())
    }

    fn create_tasks(
        &self,
        p: &Principal,
        project: NodeRef,
        tasks: Vec<NewWorkTask>,
    ) -> SesResult<Vec<WorkTask>> {
        if tasks.is_empty() {
            return Ok(Vec::new());
        }
        let _lock = self.graph.command();
        self.work_access(p, project)?;
        let prec: ProjectRec = self.load(project, spaces::PROJECT, "project")?;
        if prec.status == ProjectStatus::Closed {
            return Err(SesError::Conflict("The project is closed".into()));
        }
        let members: BTreeSet<NodeRef> = self
            .graph
            .edges_at(&project, Some(kinds::MEMBER))?
            .iter()
            .filter_map(|e| e.role("person"))
            .collect();
        let mut ops = Vec::new();
        let mut made = Vec::new();
        let now = now_ms();
        for new in tasks {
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
            ops.push(rec.body_op(id)?);
            ops.push(link(kinds::TASK, "task", id, "project", project));
            if let Some(a) = new.assignee {
                ops.push(link(kinds::ASSIGNED, "task", id, "assignee", a));
            }
            made.push(WorkTask {
                id,
                project,
                name: rec.name,
                description: rec.description,
                done: false,
                assignee: new.assignee,
            });
        }
        self.graph.apply(ops)?;
        let n = made.len();
        self.note(
            project,
            p.person,
            &format!("added {n} task{}", if n == 1 { "" } else { "s" }),
        );
        Ok(made)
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

    fn assign_task(
        &self,
        p: &Principal,
        task: NodeRef,
        assignee: Option<NodeRef>,
    ) -> SesResult<WorkTask> {
        ProjectService::assign_task(self, p, task, assignee)?;
        ProjectWork::task(self, task)
    }

    fn set_task_done(&self, p: &Principal, task: NodeRef, done: bool) -> SesResult<WorkTask> {
        let status = if done { TaskStatus::Done } else { TaskStatus::Open };
        self.set_task_status(p, task, status)?;
        ProjectWork::task(self, task)
    }

    fn rename_task(
        &self,
        p: &Principal,
        task: NodeRef,
        name: &str,
        description: &str,
    ) -> SesResult<WorkTask> {
        ProjectService::rename_task(self, p, task, name, description)?;
        ProjectWork::task(self, task)
    }

    fn delete_task(&self, p: &Principal, task: NodeRef) -> SesResult<()> {
        ProjectService::delete_task(self, p, task)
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
