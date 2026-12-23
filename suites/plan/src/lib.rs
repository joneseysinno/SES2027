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
//! * A **workflow** is a template whose steps also say when they apply, what
//!   proves them, who approves and what follows ([`flow`], ADR 0133). A job
//!   stays on the version it was laid out from until someone moves it.
//!
//! Pure rules (scheduling, validation, starters, merging versions) live outside `server` so the
//! UI can use them too, e.g. to preview a template's dates.

pub mod dto;
pub mod flow;
pub mod merge;
mod meta;
pub mod next;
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
    /// plan (tail) - template it was started from - person who laid it out
    /// (role `by`), attrs `run` (which of the plan's runs) and `version`.
    /// Plans laid out before 2026-12-22 have neither the person nor attrs.
    pub const FROM_TEMPLATE: &str = "plan.from_template";
    /// template (tail) - the project or person that owns it. None: the
    /// company's.
    pub const OWNED_BY: &str = "plan.owned_by";
    /// template (role `copy`) - template it was copied from (role
    /// `source`), attr `version`: the source's version then. Provenance
    /// only; nothing acts through it.
    pub const CAME_FROM: &str = "plan.came_from";
    /// plan (tail) - person who leads a department (attr `department`).
    pub const LEAD: &str = "plan.lead";
    /// card (role `item`) - record its finish rested on (role `proof`),
    /// attrs `version`, `title`.
    pub const PROOF: &str = "plan.proof";
    /// card (role `item`) - person (role `person`), attrs `kind`, `at`,
    /// `says`, `round`: what happened to the card and why. Never changed.
    pub const EVENT: &str = "plan.event";
    /// look (tail) - card (role `item`) - person (role `person`): where they
    /// left off and, on an approval, what they had seen of it. Theirs alone.
    pub const LOOK: &str = "plan.look";
    /// card (role `item`) - the item it was repeated for (role `each`).
    pub const EACH: &str = "plan.each";
    /// task (role `task`) - anything the work is about (role `about`):
    /// a thing, a calc, a sheet. Drawn by the node editor.
    pub const ABOUT: &str = "work.about";
    /// Task `before` comes before task `after`. Made from the plan's
    /// `depends_on` for the node editor; not stored as an edge.
    pub const DEPENDS: &str = "plan.depends";
}
