//! Planning suite records and shared helpers.
//!
//! Who may do what:
//! * Templates: everyone reads them; admins and engineers (the people who
//!   start projects) create, edit, duplicate, archive and delete them.
//! * A project's plan follows the project's own access: anyone who can see
//!   the project sees its plan; members move tasks along, tick checklists and
//!   change dates; project managers apply templates, change phases, reschedule
//!   the job and bring new people onto the team by assigning them.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ses_ports::{
    ActivityLog, Graph, NodeRef, Principal, ProjectWork, SesError, SesResult, SpaceDecl,
};

use super::store::Persist;
use crate::dto::*;
use crate::schedule;

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct TemplateRec {
    #[serde(flatten)]
    pub(super) body: TemplateBody,
    /// Indexed: the seeding step finds starters by this key.
    #[serde(default)]
    pub(super) starter: Option<String>,
    #[serde(default)]
    pub(super) archived: bool,
    #[serde(default)]
    pub(super) used: u32,
    #[serde(default)]
    pub(super) created_by: Option<NodeRef>,
    #[serde(default)]
    pub(super) created_at: i64,
    #[serde(default)]
    pub(super) updated_at: i64,
}

/// A project's plan, read and changed as one value (stored as a plan node
/// plus one node per card, see `store.rs`). The project suite keeps each
/// task's name, done flag and assignee. The serde shape is also the old
/// JSON record, read only by `legacy.rs`.
#[derive(Serialize, Deserialize, Clone, Default)]
pub(super) struct PlanRec {
    /// Indexed: plans are found by project.
    pub(super) project: Option<NodeRef>,
    #[serde(default)]
    pub(super) templates: Vec<String>,
    #[serde(default)]
    pub(super) start: Option<String>,
    #[serde(default)]
    pub(super) phases: Vec<Phase>,
    #[serde(default)]
    pub(super) items: Vec<ItemRec>,
    #[serde(default)]
    pub(super) updated_at: i64,
}

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct ItemRec {
    pub(super) task: Option<NodeRef>,
    #[serde(default)]
    pub(super) phase: String,
    #[serde(default)]
    pub(super) department: String,
    #[serde(default)]
    pub(super) stage: Stage,
    #[serde(default)]
    pub(super) start: Option<String>,
    #[serde(default)]
    pub(super) due: Option<String>,
    #[serde(default)]
    pub(super) hours: u32,
    #[serde(default)]
    pub(super) depends_on: Vec<NodeRef>,
    #[serde(default)]
    pub(super) checklist: Vec<CheckItem>,
    /// Empty: bill at the department's rate.
    #[serde(default)]
    pub(super) rate_class: String,
    #[serde(default = "yes")]
    pub(super) billable: bool,
    #[serde(default)]
    pub(super) started_at: Option<i64>,
    #[serde(default)]
    pub(super) done_at: Option<i64>,
}

fn yes() -> bool {
    true
}

impl Default for ItemRec {
    fn default() -> Self {
        Self {
            task: None,
            phase: String::new(),
            department: String::new(),
            stage: Stage::Todo,
            start: None,
            due: None,
            hours: 0,
            depends_on: Vec::new(),
            checklist: Vec::new(),
            rate_class: String::new(),
            billable: true,
            started_at: None,
            done_at: None,
        }
    }
}

impl ItemRec {
    pub(super) fn id(&self) -> NodeRef {
        self.task.expect("plan items always name their task")
    }
}

pub struct PlanService {
    pub(super) graph: Arc<dyn Graph>,
    pub(super) work: Arc<dyn ProjectWork>,
    pub(super) activity: Arc<dyn ActivityLog>,
    pub(super) changes: Arc<dyn ses_ports::ChangeLog>,
}

impl PlanService {
    pub fn new(
        graph: Arc<dyn Graph>,
        work: Arc<dyn ProjectWork>,
        activity: Arc<dyn ActivityLog>,
    ) -> Self {
        Self {
            graph,
            work,
            activity,
            changes: Arc::new(ses_ports::NoChanges),
        }
    }

    /// Announce each saved plan on the change feed.
    pub fn with_changes(mut self, changes: Arc<dyn ses_ports::ChangeLog>) -> Self {
        self.changes = changes;
        self
    }

    pub(super) fn announce(&self, project: NodeRef) {
        self.changes.changed(
            &crate::keys::of_project(project),
            ses_ports::now_ms().max(0) as u64,
        );
    }

    pub(super) fn load<T: Persist>(
        &self,
        node: NodeRef,
        space: SpaceDecl,
        what: &str,
    ) -> SesResult<T> {
        if node.space != space.id || space.id != T::SPACE.id {
            return Err(SesError::Invalid(format!("That is not a {what}")));
        }
        T::read(&*self.graph, node)?.ok_or_else(|| SesError::NotFound(format!("{what} not found")))
    }

    pub(super) fn note(&self, project: NodeRef, actor: &Principal, summary: &str) {
        if let Err(e) = self.activity.record(project, actor.person, summary) {
            tracing::warn!("activity entry not recorded: {e}");
        }
    }
}

pub(super) fn can_edit_templates(p: &Principal) -> bool {
    p.can_create_projects()
}

pub(super) fn today() -> String {
    schedule::fmt_date(time::OffsetDateTime::now_utc().date())
}

/// A date as typed, checked and written the one way (`YYYY-MM-DD`).
pub(super) fn clean_date(label: &str, s: &str) -> SesResult<String> {
    let d = schedule::parse_date(s)
        .ok_or_else(|| SesError::Invalid(format!("{label} must look like 2027-03-14")))?;
    if d.year() < 2000 || d.year() > 2100 {
        return Err(SesError::Invalid(format!("{label} is out of range")));
    }
    Ok(schedule::fmt_date(d))
}

pub(super) fn clean_text(label: &str, value: &str, max: usize) -> SesResult<String> {
    let v = value.trim();
    if v.is_empty() {
        return Err(SesError::Invalid(format!("{label} is required")));
    }
    if v.chars().count() > max {
        return Err(SesError::Invalid(format!("{label} is too long")));
    }
    Ok(v.to_string())
}
