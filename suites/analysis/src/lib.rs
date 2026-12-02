//! The analysis suite: run a calculator against a project and keep the run.
//!
//! Member modules (beam, wall, column, diaphragm, shear wall, foundation) and
//! pure calculators live here. Material capacity comes from ses-concrete,
//! ses-wood, ses-steel, ses-cfs; loads and combinations from ses-criteria; soil
//! from ses-soil. Links between members carry unfactored [`ses_check::CaseLoads`].

pub mod calc;
pub mod crane_pad;
mod design_criteria_calc;
pub mod dto;
mod form;
pub mod members;
mod meta;
pub mod retaining_wall;
pub mod wood_diaphragm;
pub mod wood_shearwall;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;

pub use calc::{Calculator, CalculatorInfo, SheetGroup, find, registry};
pub use crane_pad::{CranePad, CranePadInput, CranePadResult, evaluate_crane_pad};
pub use form::parse_crane_pad;
pub use members::{BeamCalc, ColumnCalc, FoundationCalc};
pub use meta::AnalysisSuite;
pub use retaining_wall::{RetainingWall, RetainingWallResult};
pub use wood_diaphragm::{
    WoodDiaphragm, WoodDiaphragmInput, WoodDiaphragmResult, evaluate_wood_diaphragm,
};
pub use wood_shearwall::{
    WoodShearwall, WoodShearwallInput, WoodShearwallResult, evaluate_wood_shearwall,
};
pub use ses_check::CalcError;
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

    pub fn run(id: impl Display) -> String {
        format!("analysis/run/{id}")
    }
}

pub mod kinds {
    /// run (role `run`) - project (role `project`). Written by this suite.
    pub const ABOUT: &str = "analysis.about";
    /// project (role `project`) - criteria (role `criteria`). Current design criteria.
    pub const CRITERIA: &str = "analysis.criteria";
    /// criteria (role `newer`) - criteria (role `older`). Prior revision.
    pub const SUPERSEDES: &str = "criteria.supersedes";
    /// criteria (role `criteria`) - surface (role `surface`). Current design criteria.
    pub const SURFACE: &str = "criteria.surface";
    /// run (role `run`) - criteria (role `criteria`). Snapshot used by the run.
    pub const USED: &str = "analysis.used";
    /// run (role `run`) - revision (role `revision`). Prior save of the sheet.
    pub const HISTORY: &str = "analysis.history";
}

/// Saves closer together than this are one editing session: history keeps
/// one row for the session instead of one per auto-save.
pub const SESSION_GAP_MS: i64 = 10 * 60 * 1000;
