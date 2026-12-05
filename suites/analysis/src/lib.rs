//! The analysis suite: groups calculations by project and owns the
//! project's design criteria.
//!
//! Calculators are not here. They are shared methods in `calcs/*` (behind
//! the `ses_calc::Method` contract), and saved calculations are calc nodes
//! in `ses-calc-store`. This suite forwards its run endpoints to that store
//! and feeds it the criteria port (see `server::CriteriaSource`). Which
//! screen opens a method, and how methods group in the ribbon, is the
//! analysis UI's business (`suite-analysis-ui`).

pub mod dto;
mod meta;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;

pub use meta::AnalysisSuite;
pub use ses_criteria::{
    BuildingSurface, DesignCriteria, DesignCriteriaResult, LiveLoadOccupancy, RiskCategory,
    SeismicSnapshot, SiteClass, SiteCriteria, SurfaceKind, WindExposure, evaluate_design_criteria,
};

/// Document keys: what screens open a document under (`ses_ui::use_doc`)
/// and what the server announces on the change feed after a save. One
/// function per kind, so the two sides cannot drift apart.
pub mod keys {
    use std::fmt::Display;

    pub fn criteria(project: impl Display) -> String {
        format!("analysis/criteria/{project}")
    }

    /// A run is a calc node; its key belongs to the calc store.
    pub fn run(id: impl Display) -> String {
        ses_calc_store::keys::node(id)
    }
}

pub mod kinds {
    /// project (role `project`) - criteria (role `criteria`). Current design criteria.
    pub const CRITERIA: &str = "analysis.criteria";
    /// criteria (role `newer`) - criteria (role `older`). Prior revision.
    pub const SUPERSEDES: &str = "criteria.supersedes";
    /// criteria (role `criteria`) - surface (role `surface`). Current design criteria.
    pub const SURFACE: &str = "criteria.surface";
    /// criteria (role `criteria`) - building part (role `part`): a block of
    /// the building geometry.
    pub const BLOCK: &str = "criteria.block";
    /// upper part (role `upper`) - lower part (role `lower`): a roof step.
    /// Attrs `side`, `length`, `height`, `lu_upper`, `lu_lower` (ft). Derived
    /// from the blocks on every save; drifts and sliding snow read it.
    pub const ADJOINS: &str = "part.adjoins";
    /// Runs (calc nodes) and what they read: see `ses_calc_store::kinds`.
    pub use ses_calc_store::kinds::{ABOUT, HISTORY, INPUT, LEGACY_USED as USED};
}

pub use ses_calc_store::SESSION_GAP_MS;
