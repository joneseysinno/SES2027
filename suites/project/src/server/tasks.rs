use super::store::Stored;
use ses_ports::{NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces};

use crate::dto::*;
use crate::kinds;

use super::service::{ProjectRec, ProjectService, TaskRec, clean, link};

impl ProjectService {
    pub(super) fn task_dto(&self, id: NodeRef, rec: &TaskRec) -> SesResult<TaskDto> {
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

    pub(super) fn task_nodes(&self, project: NodeRef) -> SesResult<Vec<NodeRef>> {
        Ok(self
            .graph
            .edges_at(&project, Some(kinds::TASK))?
            .iter()
            .filter_map(|e| e.role("task"))
            .collect())
    }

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
            rec.body_op(id)?,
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
        self.note(
            rec.project,
            p.person,
            &format!("assigned task \"{}\"", rec.name),
        );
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
            self.graph.apply(vec![rec.body_op(task)?])?;
            let what = match status {
                TaskStatus::Done => "completed",
                TaskStatus::Open => "reopened",
            };
            self.note(
                rec.project,
                p.person,
                &format!("{what} task \"{}\"", rec.name),
            );
        }
        self.task_dto(task, &rec)
    }
}
