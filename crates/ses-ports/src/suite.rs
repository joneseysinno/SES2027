use serde::{Deserialize, Serialize};

use crate::node::SpaceDecl;
use crate::roles::Principal;

/// One sidebar entry. `path` is a desktop route path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavItem {
    pub label: String,
    pub path: String,
}

impl NavItem {
    pub fn new(label: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            path: path.into(),
        }
    }
}

/// One department of a project: an icon in the project tree's icon bar.
/// `path_suffix` is appended to `/projects/<id>/`; empty means the project's
/// own page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSection {
    /// Stable id, also used to order the icon bar.
    pub id: String,
    pub label: String,
    /// Icon name understood by `ses_ui::Icon`.
    pub icon: String,
    pub path_suffix: String,
}

impl ProjectSection {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        icon: impl Into<String>,
        path_suffix: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: icon.into(),
            path_suffix: path_suffix.into(),
        }
    }

    /// The desktop route for this section of a project.
    pub fn path(&self, project: &str) -> String {
        if self.path_suffix.is_empty() {
            format!("/projects/{project}")
        } else {
            format!("/projects/{project}/{}", self.path_suffix)
        }
    }
}

/// What the shell and the server know about a suite without naming its types.
pub trait SuiteMeta: Send + Sync {
    fn id(&self) -> &'static str;
    fn label(&self) -> &'static str;
    /// Sidebar entries this principal may see; empty hides the suite.
    fn nav(&self, principal: &Principal) -> Vec<NavItem>;
    /// Departments this suite contributes to a project's icon bar. Most
    /// suites have none.
    fn project_sections(&self, _principal: &Principal) -> Vec<ProjectSection> {
        Vec::new()
    }
    /// Spaces this suite stores nodes in.
    fn spaces(&self) -> &'static [SpaceDecl];
}
