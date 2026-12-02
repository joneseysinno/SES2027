//! The project suite: contacts (clients), projects, tasks, assignments, manual time with
//! an approval step, and the activity feed colleagues read.
//!
//! It implements the `BillableTime` and `ActivityLog` ports so later suites
//! (invoicing, analysis) never need to name anything in this crate.

pub mod contacts;
pub mod dto;
mod meta;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;

pub use meta::ProjectSuite;

/// Document keys for the shared save path (see `suite_analysis::keys`).
pub mod keys {
    pub fn contact(id: impl std::fmt::Display) -> String {
        format!("project/contact/{id}")
    }
}

/// Relationship kinds this suite writes. Other suites may read the edges but
/// only this suite creates them.
pub mod kinds {
    /// person (tail) - project; attribute `manager` = "true" | "false".
    pub const MEMBER: &str = ses_ports::shared::kinds::MEMBER;
    /// task (tail) - project.
    pub const TASK: &str = "project.task";
    /// task (tail) - person.
    pub const ASSIGNED: &str = "project.assigned";
    /// project (tail) - client.
    pub const CLIENT: &str = "project.client";
    /// time entry (tail) - task - person.
    pub const TIME_LOGS: &str = "time.logs";
    /// activity (tail) - project.
    pub const ACTIVITY_ON: &str = "activity.on";
    /// timer (tail) - task - person.
    pub const TIMER_ON: &str = "time.timer";
}
