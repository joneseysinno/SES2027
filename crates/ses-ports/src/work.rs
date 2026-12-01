//! How the planning suite drives projects and tasks without naming the
//! project suite's types.
//!
//! The project suite owns a task's identity, name, done flag, assignee and
//! the time logged against it (so invoicing keeps working). The planning suite
//! owns everything a schedule needs on top: phase, department, dates,
//! dependencies, checklist. This port is the seam between the two.

use serde::{Deserialize, Serialize};

use crate::error::SesResult;
use crate::node::NodeRef;
use crate::roles::Principal;
use crate::shared::ProjectSummary;

/// What it takes to open a project: the Project Master columns.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectBasics {
    pub code: String,
    pub name: String,
    pub description: String,
    pub client: Option<NodeRef>,
    /// Project type: house, ICF, lift plan ...
    pub category: String,
    pub address: String,
    pub city: String,
    pub state: String,
}

/// A task as the project suite keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkTask {
    pub id: NodeRef,
    pub project: NodeRef,
    pub name: String,
    pub description: String,
    pub done: bool,
    pub assignee: Option<NodeRef>,
}

/// A task to create.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewWorkTask {
    pub name: String,
    pub description: String,
    pub assignee: Option<NodeRef>,
}

/// What the caller may do on one project.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectAccess {
    /// See the project.
    pub read: bool,
    /// Add tasks, tick them off, log time.
    pub work: bool,
    /// Change the team and the plan's shape.
    pub manage: bool,
}

/// Implemented by the project suite. Every call that changes something takes
/// the caller and applies the project suite's own rules.
pub trait ProjectWork: Send + Sync {
    /// Open a project; the caller becomes its manager.
    fn create_project(&self, p: &Principal, new: ProjectBasics) -> SesResult<ProjectSummary>;
    fn access(&self, p: &Principal, project: NodeRef) -> SesResult<ProjectAccess>;
    fn summary(&self, project: NodeRef) -> SesResult<ProjectSummary>;
    /// Put `person` on the team (not as a manager). Nothing changes, and no
    /// permission is needed, if they are already on it.
    fn ensure_member(&self, p: &Principal, project: NodeRef, person: NodeRef) -> SesResult<()>;
    /// Create many tasks as one step. Assignees must already be members.
    fn create_tasks(
        &self,
        p: &Principal,
        project: NodeRef,
        tasks: Vec<NewWorkTask>,
    ) -> SesResult<Vec<WorkTask>>;
    fn tasks(&self, project: NodeRef) -> SesResult<Vec<WorkTask>>;
    fn task(&self, task: NodeRef) -> SesResult<WorkTask>;
    fn assign_task(
        &self,
        p: &Principal,
        task: NodeRef,
        assignee: Option<NodeRef>,
    ) -> SesResult<WorkTask>;
    fn set_task_done(&self, p: &Principal, task: NodeRef, done: bool) -> SesResult<WorkTask>;
    fn rename_task(
        &self,
        p: &Principal,
        task: NodeRef,
        name: &str,
        description: &str,
    ) -> SesResult<WorkTask>;
    /// Remove a task nobody has logged time against.
    fn delete_task(&self, p: &Principal, task: NodeRef) -> SesResult<()>;
    /// Open and done tasks assigned to `person`, on every project.
    fn tasks_assigned_to(&self, person: NodeRef) -> SesResult<Vec<WorkTask>>;
}
