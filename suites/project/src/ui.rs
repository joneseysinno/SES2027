//! Desktop screens for the project suite. The shell mounts these under its
//! routes; they only need an `ApiClient` and the signed-in `Principal` from
//! context.

mod approvals;
mod members_card;
mod project;
mod projects;
mod tasks_card;
mod time;

pub use approvals::ApprovalsPage;
pub use project::{ProjectActivityPage, ProjectPage, ProjectTasksPage, ProjectTeamPage, ProjectTimePage};
pub use projects::ProjectsPage;
pub use time::MyTimePage;

use crate::dto::{ProjectStatus, TimeStatus};

pub(crate) fn status_tone(status: TimeStatus) -> &'static str {
    match status {
        TimeStatus::Draft => "",
        TimeStatus::Submitted => "info",
        TimeStatus::Approved => "ok",
        TimeStatus::Rejected => "bad",
    }
}

pub(crate) fn project_tone(status: ProjectStatus) -> &'static str {
    match status {
        ProjectStatus::Active => "ok",
        ProjectStatus::Closed => "",
    }
}
