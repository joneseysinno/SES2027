//! Time on a plan's cards, typed or corrected by hand.
//!
//! The project suite owns time entries (invoices bill them), so every step
//! here goes through the [`ses_ports::ProjectWork`] port and its rules: only
//! the person who logged time may change it, and only while it is a draft or
//! was sent back. Each answer is the whole plan, like every other plan edit,
//! so the card's totals, steps and log move together.
//!
//! A correction is a new figure on the same entry node, never a new node:
//! the graph keeps every figure the node has had, which is the entry's
//! history ([`PlanService::time_history`]).

use ses_ports::{CorrectTime, LogTime, NodeRef, Principal, SesResult, TimeRevision};

use super::PlanService;
use crate::dto::PlanDto;

impl PlanService {
    /// Time typed in by hand on a card (and maybe one of its steps).
    pub fn log_time(&self, p: &Principal, task: NodeRef, new: LogTime) -> SesResult<PlanDto> {
        let project = self.work.task(task)?.project;
        self.work.log_time(p, task, new)?;
        self.plan(p, project)
    }

    /// Change the figure, day or step of one of the caller's entries.
    pub fn correct_time(
        &self,
        p: &Principal,
        entry: NodeRef,
        fix: CorrectTime,
    ) -> SesResult<PlanDto> {
        let task = self.work.correct_time(p, entry, fix)?.task;
        let project = self.work.task(task)?.project;
        self.plan(p, project)
    }

    pub fn remove_time(&self, p: &Principal, entry: NodeRef) -> SesResult<PlanDto> {
        let task = self.work.remove_time(p, entry)?;
        let project = self.work.task(task)?.project;
        self.plan(p, project)
    }

    pub fn time_history(&self, p: &Principal, entry: NodeRef) -> SesResult<Vec<TimeRevision>> {
        self.work.time_history(p, entry)
    }
}
