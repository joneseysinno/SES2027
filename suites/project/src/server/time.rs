use super::store::{Stored, refs};
use std::collections::BTreeSet;

use ses_ports::{
    CorrectTime, Endpoint, NewEdge, NodeRef, Op, Principal, SesError, SesResult, TaskTime,
    TimeRevision, TimeSource, now_ms, spaces,
};

use crate::dto::*;
use crate::kinds;

use super::service::{
    ProjectRec, ProjectService, TaskRec, TimeRec, clean, validate_date, validate_minutes,
};

impl ProjectService {
    pub(super) fn time_dto(&self, id: NodeRef, rec: &TimeRec) -> SesResult<TimeEntryDto> {
        let task_name = TaskRec::read(self.graph.as_ref(), rec.task)?
            .map(|t| t.name)
            .unwrap_or_default();
        let (project_code, project_name) = ProjectRec::read(self.graph.as_ref(), rec.project)?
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
            tag: rec.tag.clone(),
            breaks: rec.breaks,
        })
    }

    pub(super) fn entries_of_task(&self, task: NodeRef) -> SesResult<Vec<(NodeRef, TimeRec)>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&task, Some(kinds::TIME_LOGS))? {
            if let Some(entry) = edge.role("entry") {
                if let Some(rec) = TimeRec::read(self.graph.as_ref(), entry)? {
                    out.push((entry, rec));
                }
            }
        }
        Ok(out)
    }

    pub(super) fn entries_of_project(
        &self,
        project: NodeRef,
    ) -> SesResult<Vec<(NodeRef, TimeRec)>> {
        let mut out = Vec::new();
        for task in self.task_nodes(project)? {
            out.extend(self.entries_of_task(task)?);
        }
        Ok(out)
    }

    pub(super) fn entries_of_person(&self, person: NodeRef) -> SesResult<Vec<(NodeRef, TimeRec)>> {
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&person, Some(kinds::TIME_LOGS))? {
            if let Some(entry) = edge.role("entry") {
                if let Some(rec) = TimeRec::read(self.graph.as_ref(), entry)? {
                    out.push((entry, rec));
                }
            }
        }
        Ok(out)
    }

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
            updated_at: now_ms(),
            tag: new.tag.cleaned(),
            source: TimeSource::Typed,
            why: String::new(),
            breaks: 0,
        };
        let id = self.graph.alloc_node(spaces::TIME_ENTRY)?;
        self.graph.apply(vec![
            rec.body_op(id)?,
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
    pub(super) fn check_day_total(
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

    pub(super) fn load_entry(&self, entry: NodeRef) -> SesResult<TimeRec> {
        self.load(entry, spaces::TIME_ENTRY, "time entry")
    }

    fn require_owner_and_editable(&self, p: &Principal, rec: &TimeRec) -> SesResult<()> {
        if rec.person != p.person {
            return Err(SesError::Forbidden("That is not your time entry".into()));
        }
        if rec.drawn.is_some() {
            return Err(SesError::Conflict(
                "This time has been billed and is locked".into(),
            ));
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
        rec.breaks = rec.breaks.min(upd.minutes);
        rec.note = upd.note.trim().to_string();
        rec.billable = upd.billable;
        if let Some(class) = &upd.rate_class {
            rec.tag.rate_class = class.trim().chars().take(60).collect();
        }
        rec.source = TimeSource::Corrected;
        rec.why = upd
            .why
            .as_deref()
            .unwrap_or("")
            .trim()
            .chars()
            .take(300)
            .collect();
        rec.status = TimeStatus::Draft;
        rec.reject_reason = None;
        rec.updated_at = now_ms();
        self.graph.apply(vec![rec.body_op(entry)?])?;
        self.time_dto(entry, &rec)
    }

    pub fn delete_time(&self, p: &Principal, entry: NodeRef) -> SesResult<()> {
        let _lock = self.graph.command();
        let rec = self.load_entry(entry)?;
        self.require_owner_and_editable(p, &rec)?;
        // Every relationship of the entry goes with it.
        let mut ops: Vec<Op> = self
            .graph
            .edges_at(&entry, None)?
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
        self.graph.apply(vec![rec.body_op(entry)?])?;
        self.note(
            rec.project,
            p.person,
            &format!(
                "submitted {} for approval ({})",
                format_minutes(rec.minutes),
                rec.date
            ),
        );
        self.time_dto(entry, &rec)
    }

    pub fn approve_time(&self, p: &Principal, entry: NodeRef) -> SesResult<TimeEntryDto> {
        let _lock = self.graph.command();
        let mut rec = self.load_entry(entry)?;
        self.manage_access(p, rec.project)?;
        if rec.status != TimeStatus::Submitted {
            return Err(SesError::Conflict(
                "Only submitted time can be approved".into(),
            ));
        }
        rec.status = TimeStatus::Approved;
        rec.updated_at = now_ms();
        // Who approved it is a relationship; a re-approval replaces it.
        let mut ops = vec![rec.body_op(entry)?];
        for e in self.graph.edges_at(&entry, Some(refs::APPROVED_BY))? {
            ops.push(Op::Unlink(e.id));
        }
        ops.push(super::service::link(refs::APPROVED_BY, "entry", entry, "person", p.person));
        self.graph.apply(ops)?;
        self.note(
            rec.project,
            p.person,
            &format!(
                "approved {} of time ({})",
                format_minutes(rec.minutes),
                rec.date
            ),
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
            return Err(SesError::Conflict(
                "Only submitted time can be rejected".into(),
            ));
        }
        rec.status = TimeStatus::Rejected;
        rec.reject_reason = Some(reason);
        rec.updated_at = now_ms();
        self.graph.apply(vec![rec.body_op(entry)?])?;
        self.note(
            rec.project,
            p.person,
            &format!(
                "sent back {} of time ({})",
                format_minutes(rec.minutes),
                rec.date
            ),
        );
        self.time_dto(entry, &rec)
    }

    /// Correct one of the caller's own open entries from the plan page: the
    /// figure, the day, or the step it is for. The entry keeps its node, so
    /// the figure it had stays in the graph's history, and the project's
    /// activity says what changed.
    pub(super) fn correct_entry(
        &self,
        p: &Principal,
        entry: NodeRef,
        fix: CorrectTime,
    ) -> SesResult<(NodeRef, TimeRec)> {
        let _lock = self.graph.command();
        let mut rec = self.load_entry(entry)?;
        self.require_owner_and_editable(p, &rec)?;
        let before = (rec.minutes, rec.date.clone());
        if let Some(date) = fix.date {
            validate_date(&date)?;
            rec.date = date;
        }
        if let Some(m) = fix.minutes {
            validate_minutes(m)?;
            rec.minutes = m;
            rec.breaks = rec.breaks.min(m);
        }
        if let Some(tag) = fix.tag {
            rec.tag = tag.cleaned();
        }
        self.check_day_total(rec.person, &rec.date, rec.minutes, Some(entry))?;
        rec.source = TimeSource::Corrected;
        rec.why = fix.why.trim().chars().take(300).collect();
        rec.status = TimeStatus::Draft;
        rec.reject_reason = None;
        rec.updated_at = now_ms();
        self.graph.apply(vec![rec.body_op(entry)?])?;
        if before != (rec.minutes, rec.date.clone()) {
            let why = if rec.why.is_empty() {
                String::new()
            } else {
                format!(": {}", rec.why)
            };
            self.note(
                rec.project,
                p.person,
                &format!(
                    "corrected time from {} ({}) to {} ({}){why}",
                    format_minutes(before.0),
                    before.1,
                    format_minutes(rec.minutes),
                    rec.date
                ),
            );
        }
        Ok((entry, rec))
    }

    /// Every figure the entry has had, oldest first. Anyone who can read
    /// the project sees its history.
    pub fn entry_history(&self, p: &Principal, entry: NodeRef) -> SesResult<Vec<TimeRevision>> {
        let rec = self.load_entry(entry)?;
        self.read_access(p, rec.project)?;
        self.graph
            .history(&entry)?
            .iter()
            .map(|b| super::store::time_revision(entry, b))
            .collect()
    }

    pub(super) fn task_time(&self, entry: NodeRef, r: TimeRec) -> TaskTime {
        let changes = self
            .graph
            .history(&entry)
            .map(|h| h.len().saturating_sub(1) as u32)
            .unwrap_or(0);
        TaskTime {
            entry,
            task: r.task,
            person: r.person,
            date: r.date,
            minutes: r.minutes,
            billable: r.billable,
            open: r.drawn.is_none() && matches!(r.status, TimeStatus::Draft | TimeStatus::Rejected),
            tag: r.tag,
            note: r.note,
            source: r.source,
            breaks: r.breaks,
            changes,
        }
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
                ProjectRec::list(self.graph.as_ref())?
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

    fn dtos_newest_first(
        &self,
        mut entries: Vec<(NodeRef, TimeRec)>,
    ) -> SesResult<Vec<TimeEntryDto>> {
        entries.sort_by(|a, b| {
            b.1.date
                .cmp(&a.1.date)
                .then(b.1.updated_at.cmp(&a.1.updated_at))
        });
        entries
            .iter()
            .map(|(id, r)| self.time_dto(*id, r))
            .collect()
    }
}
