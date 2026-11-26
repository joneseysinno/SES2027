//! Read-only lookups a suite can ask for without naming another suite's types.

use serde::{Deserialize, Serialize};

use crate::error::SesResult;
use crate::node::NodeRef;

/// Who a person is, by name. Implemented by the server's people directory.
pub trait PersonDirectory: Send + Sync {
    fn display_name(&self, person: &NodeRef) -> Option<String>;
}

/// What an invoice needs to know about a project and its client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInfo {
    pub project: NodeRef,
    pub code: String,
    pub name: String,
    pub client_name: String,
    pub client_email: String,
    pub closed: bool,
}

/// Implemented by the project suite.
pub trait ProjectLookup: Send + Sync {
    fn project_info(&self, project: NodeRef) -> SesResult<ProjectInfo>;
}
