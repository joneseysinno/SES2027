//! Desktop screens for the project suite. The shell mounts these under its
//! routes; they only need an `ApiClient` and the signed-in `Principal` from
//! context.

mod approvals;
mod members_card;
mod project;
mod projects;
mod tasks_card;
mod time;
mod tree;

pub use approvals::ApprovalsPage;
pub use project::{ProjectActivityPage, ProjectPage, ProjectTasksPage, ProjectTeamPage, ProjectTimePage};
pub use projects::ProjectsPage;
pub use time::MyTimePage;
pub use tree::OverviewTree;

use ses_ui::{Status, Tone};

use crate::dto::{ProjectStatus, TimeStatus};

/// Where this suite's API lives.
pub(crate) const BASE: &str = "/api/project";

impl Status for TimeStatus {
    fn label(self) -> &'static str {
        TimeStatus::label(self)
    }
    fn tone(self) -> Tone {
        match self {
            TimeStatus::Draft => Tone::Neutral,
            TimeStatus::Submitted => Tone::Info,
            TimeStatus::Approved => Tone::Ok,
            TimeStatus::Rejected => Tone::Bad,
        }
    }
}

impl Status for ProjectStatus {
    fn label(self) -> &'static str {
        ProjectStatus::label(self)
    }
    fn tone(self) -> Tone {
        match self {
            ProjectStatus::Active => Tone::Ok,
            ProjectStatus::Closed => Tone::Neutral,
        }
    }
}
