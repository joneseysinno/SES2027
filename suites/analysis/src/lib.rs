//! The analysis suite: run a calculator against a project and keep the run.
//!
//! A run stores the calculator id and version, the inputs, and the result the
//! server computed. The suite never names anything from another suite. It
//! relates a run to a project through the `analysis.about` relationship, checks
//! membership through the shared `project.member` relationship, and reports
//! activity through the `ActivityLog` port.

pub mod dto;
mod form;
mod meta;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;

pub use form::parse_crane_pad;
pub use meta::AnalysisSuite;

pub mod kinds {
    /// run (role `run`) - project (role `project`). Written by this suite.
    pub const ABOUT: &str = "analysis.about";
    /// project (role `project`) - criteria (role `criteria`). Current design criteria.
    pub const CRITERIA: &str = "analysis.criteria";
    /// criteria (role `newer`) - criteria (role `older`). Prior revision.
    pub const SUPERSEDES: &str = "criteria.supersedes";
    /// criteria (role `criteria`) - surface (role `surface`).
    pub const SURFACE: &str = "criteria.surface";
    /// run (role `run`) - criteria (role `criteria`). Snapshot used by the run.
    pub const USED: &str = "analysis.used";
}
