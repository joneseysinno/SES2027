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

    /// The last fill of site data from the coordinates.
    pub fn site_data(project: impl Display) -> String {
        format!("analysis/site-data/{project}")
    }

    /// An engineer's own view of results: one document each (ADR 0132).
    /// What the office starts new projects with (ADR 0218).
    pub fn office_defaults() -> String {
        "analysis/office-defaults".into()
    }
    pub fn result_view(id: impl Display) -> String {
        format!("analysis/result-view/{id}")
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
    /// criteria (role `criteria`) - roof (role `roof`), attr `order`: a
    /// roof typed on the roof snow sheet (ADR 0073).
    pub const ROOF: &str = "criteria.roof";
    /// roof (role `roof`) - building part (role `part`): the drawn part a
    /// typed roof follows; what the roof leaves blank is read from it.
    pub const ROOF_FOLLOWS: &str = "roof.follows";
    /// criteria (role `criteria`) - building part (role `part`): a block of
    /// the building geometry, as saved before parts (ADR 0013). Read only.
    pub const BLOCK: &str = "criteria.block";
    /// criteria (role `criteria`) - building part (role `part`), attr
    /// `order`: one part of the building (foundation, floor, wall, roof,
    /// posts; ADR 0013).
    pub const PART: &str = "criteria.part";
    /// upper part (role `upper`) - one or more parts (role `lower`): the
    /// upper part sits on the lower ones. Also the gravity load path.
    pub const ON: &str = "part.on";
    /// roof (role `part`) - wall (role `host`): an attached roof. Attrs
    /// `below_eave`, `depth`, `from`, `width` (ft).
    pub const ATTACHES: &str = "part.attaches";
    /// attached roof (role `part`) - post line (role `support`).
    pub const HELD: &str = "part.held";
    /// foundation (role `part`) - foundation (role `host`): placed against
    /// the host's side. Attrs `side`, `offset` (ft).
    pub const BESIDE: &str = "part.beside";
    /// upper roof (role `upper`) - lower roof (role `lower`): a roof step.
    /// Attrs `side`, `length`, `height`, `lu_upper`, `lu_lower` (ft). Derived
    /// from the parts on every save; drifts and sliding snow read it.
    pub const ADJOINS: &str = "part.adjoins";
    /// floor part (role `part`) - framing system (role `system`): the
    /// template the floor calls out and what it changes (ADR 0015).
    pub const SYSTEM: &str = "part.system";
    /// criteria (role `criteria`) - building thing (role `building`): the
    /// building these criteria read, kept in the system store (system-core
    /// step 5). Criteria saved before that hold their own `criteria.part`
    /// nodes instead.
    pub const BUILDING: &str = "criteria.building";
    /// project (role `project`) - site survey (role `survey`): the last
    /// fill of site data from the coordinates (ADR 0014).
    pub const SITE_SURVEY: &str = "site.survey";
    /// survey (role `survey`) - everything it found (role `item`, many):
    /// site observations and terrain grids. One hyperedge per fill.
    pub const SURVEY_FOUND: &str = "survey.found";
    /// site observation (role `observation`) - hazard grid (role `grid`):
    /// the library grid a fetched number was read from (ADR 0071).
    pub const OBSERVATION_READ: &str = "observation.read";
    /// story level (role `level`) - project (role `project`), attr
    /// `order`: a level of the seismic sheet's story table (ADR 0076).
    pub const STORY_LEVEL: &str = "story.level";
    /// story item (role `item`) - story level (role `level`), attr `order`:
    /// the row's weight goes to that level.
    pub const STORY_AT: &str = "story.at";
    /// story item (role `item`) - surface (role `surface`): the Building
    /// loads component whose loads make the row's psf.
    pub const STORY_USES: &str = "story.uses";
    /// saved result view (role `view`) - who made it (role `person`).
    pub const VIEW_MADE_BY: &str = "result_view.made_by";
    /// office defaults (role `defaults`) - person (role `person`): who last
    /// set them (ADR 0218).
    pub const OFFICE_SET_BY: &str = "office.set_by";
    /// Runs (calc nodes) and what they read: see `ses_calc_store::kinds`.
    pub use ses_calc_store::kinds::{ABOUT, HISTORY, INPUT, LEGACY_USED as USED};
}

pub use ses_calc_store::SESSION_GAP_MS;
