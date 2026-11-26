//! Relationship names and wire shapes every suite may rely on.
//!
//! These are the platform's contract. A suite may read the relationships
//! named here but only the owning suite writes them.

use serde::{Deserialize, Serialize};

use crate::node::NodeRef;

pub mod kinds {
    /// person (role `person`) - project (role `project`); attribute
    /// `manager` is `"true"` or `"false"`. Written by the project suite.
    pub const MEMBER: &str = "project.member";
}

/// The part of a project every suite's screens need to offer a project
/// picker. The project suite's `GET /api/project/projects` answers with a
/// superset of this, so UIs decode it directly and ignore the rest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSummary {
    pub id: NodeRef,
    pub code: String,
    pub name: String,
    /// `"active"` or `"closed"`.
    pub status: String,
}

impl ProjectSummary {
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }
}
