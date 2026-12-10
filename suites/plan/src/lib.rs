//! The planning suite: the office's playbook of reusable project templates,
//! and each project's plan built from them.
//!
//! * A **template** is one document: phases plus tasks. Each task names the
//!   department that does it (Drafting, Engineering, Construction
//!   Management ...), when it starts relative to the job's start (in working
//!   days), how long it takes, what it waits on, and a checklist. Templates
//!   are duplicated, edited and reused; four starters ship with the app.
//! * A **plan** is a project's copy of one or more templates, with real dates
//!   and real people. Its tasks *are* the project suite's tasks (reached
//!   through the `ProjectWork` port), so time logged against them still flows
//!   to approvals and invoices.
//!
//! Pure rules (scheduling, validation, starters) live outside `server` so the
//! UI can use them too, e.g. to preview a template's dates.

pub mod dto;
mod meta;
pub mod schedule;
pub mod starters;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;

pub use meta::PlanSuite;

/// Change-feed keys this suite announces.
pub mod keys {
    use std::fmt::Display;

    /// A project's plan changed (tasks, dates, links drawn in the node
    /// editor). The revision is the time of the save in ms.
    pub fn of_project(project: impl Display) -> String {
        format!("plan/project/{project}")
    }
}

/// Relationship kinds this suite writes.
pub mod kinds {
    /// plan (tail) - project.
    pub const PLAN_OF: &str = "plan.of";
    /// plan (tail) - template it was started from.
    pub const FROM_TEMPLATE: &str = "plan.from_template";
    /// task (role `task`) - anything the work is about (role `about`):
    /// a thing, a calc, a sheet. Drawn by the node editor.
    pub const ABOUT: &str = "work.about";
    /// Task `before` comes before task `after`. Made from the plan's
    /// `depends_on` for the node editor; not stored as an edge.
    pub const DEPENDS: &str = "plan.depends";
}
