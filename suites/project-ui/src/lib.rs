//! Desktop screens for the project suite. The shell mounts these under its
//! routes; they only need an `ApiClient` and the signed-in `Principal` from
//! context.

mod approvals;
mod contacts;
mod frame;
mod import;
mod members_card;
mod project;
mod projects;
pub mod sheet;
mod tasks_card;
mod time;
mod tree;

pub use approvals::ApprovalsPage;
pub use contacts::{ContactPage, ContactsPage};
pub use frame::{OverviewFrame, ProjectsFrame};
pub use import::ImportContactsPage;
pub use project::{
    ProjectActivityPage, ProjectPage, ProjectTasksPage, ProjectTeamPage, ProjectTimePage,
};
pub use projects::ProjectsPage;
pub use time::MyTimePage;
pub use tree::OverviewTree;

use dioxus::prelude::Element;
use ses_ui::{Status, Tone, status_badge as paint};
use suite_project::dto::{ProjectStatus, TimeStatus};

/// Local wrapper so this crate can implement [`Status`] for the suite's enums
/// without the enums depending on Dioxus.
#[derive(Clone, Copy)]
struct Shown<T>(T);

trait BadgeOf: Copy {
    fn label(self) -> &'static str;
    fn tone(self) -> Tone;
}

impl<T: BadgeOf> Status for Shown<T> {
    fn label(self) -> &'static str {
        self.0.label()
    }
    fn tone(self) -> Tone {
        self.0.tone()
    }
}

impl BadgeOf for TimeStatus {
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

impl BadgeOf for ProjectStatus {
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

pub(crate) fn status_badge(status: impl BadgeOf) -> Element {
    paint(Shown(status))
}
