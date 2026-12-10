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

/// `?version=N` on a save: the [`crate::Graph::version`] the client last
/// loaded. The server adds `Op::Expect` so a save made on top of someone
/// else's is refused with 409. Absent means "do not check" (older clients).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpectVersion {
    #[serde(default)]
    pub version: Option<u64>,
}

impl ExpectVersion {
    /// The check to add to a command, if the client asked for one.
    pub fn op(&self, node: NodeRef) -> Option<crate::Op> {
        self.version
            .map(|version| crate::Op::Expect { node, version })
    }

    pub fn query(version: u64) -> String {
        format!("version={version}")
    }
}
