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
use ses_ports::cbor::Later;
use ses_ports::{
    ActivityLog, Edge, Graph, NodeRef, Principal, ProjectWork, RequestTarget, SesError, SesResult, SignalSource,
    SpaceDecl,
};

use super::store::Persist;
use crate::dto::*;
use crate::flow::StepRule;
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
    /// Never 0: a template saved before versions is version 1.
    #[serde(default = "first")]
    pub(super) version: u32,
    #[serde(default)]
    pub(super) required: u32,
    #[serde(default)]
    pub(super) owner: Owner,
}

fn first() -> u32 {
    1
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
    /// Where each of `templates` came from (`run` = its place there). Read
    /// from the edges; written by whoever lays out or updates a run.
    #[serde(skip)]
    pub(super) runs: Vec<RunRec>,
    #[serde(skip)]
    pub(super) leads: Vec<Lead>,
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
    /// Name of each `work.about` link, by link id.
    #[serde(default)]
    pub(super) about: Vec<AboutNote>,
    #[serde(default)]
    pub(super) more: CardMore,
}

/// One `plan.from_template` edge.
#[derive(Clone, Debug)]
pub(super) struct RunRec {
    pub(super) run: u32,
    pub(super) template: NodeRef,
    /// 0 on plans laid out before versions.
    pub(super) version: u32,
    /// Who laid it out; reactions nobody is present for act as them.
    pub(super) by: Option<NodeRef>,
    pub(super) edge: Edge,
}

/// The workflow side of a card, as stored.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(default)]
pub(super) struct CardMore {
    #[n(0)]
    pub(super) rule: StepRule,
    #[n(1)]
    pub(super) run: Option<u32>,
    /// The step's key in the template.
    #[n(2)]
    pub(super) step: String,
    #[n(3)]
    pub(super) retired: bool,
    #[n(4)]
    pub(super) passed: Passed,
    #[n(5)]
    pub(super) round: u32,
    /// Shortfalls a person accepted, as they read then.
    #[n(6)]
    pub(super) accepted: Vec<String>,
    /// How many records the finish rested on, so a deleted one is noticed.
    #[n(7)]
    pub(super) proofs: u32,
    /// A stamp that also rests on what the suites say every stamp does.
    /// Not on stamps given before 2026-12-23, which have nothing to compare.
    #[n(8)]
    pub(super) watched: Later<bool>,
}

/// What a card's link was called when it was drawn. The link itself is an
/// edge, which goes when its target is deleted; this stays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
pub(super) struct AboutNote {
    #[n(0)]
    pub(super) link: String,
    #[n(1)]
    pub(super) name: String,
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
            about: Vec::new(),
            more: CardMore::default(),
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
    /// Other suites' facts, in the order they were added.
    pub(super) sources: Vec<Arc<dyn SignalSource>>,
    /// Suites a workflow may ask to do something.
    pub(super) targets: Vec<Arc<dyn RequestTarget>>,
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
            sources: Vec::new(),
            targets: Vec::new(),
        }
    }

    /// Let workflows wait for `source`'s signals, and name its records.
    pub fn with_source(mut self, source: Arc<dyn SignalSource>) -> Self {
        self.sources.push(source);
        self
    }

    /// Let workflows ask `target`.
    pub fn with_target(mut self, target: Arc<dyn RequestTarget>) -> Self {
        self.targets.push(target);
        self
    }

    /// What people call `node`, asked of the suite that owns it.
    pub(super) fn title_of(&self, node: NodeRef) -> String {
        self.sources
            .iter()
            .find_map(|s| s.title(node).ok().flatten())
            .unwrap_or_else(|| "a linked item".into())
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
