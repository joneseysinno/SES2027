//! IBC / IRC / ASCE 7 design criteria and load combinations.

pub mod combinations;
pub mod site;

pub use combinations::{
    CombinedEffects, Combination, CombinationSet, ComboOptions, TransientCase, apply_all,
    asd_combinations, axial_only, expand_roof_slot, strength_combinations,
};
pub use site::{
    BuildingCode, BuildingSurface, DesignCriteria, DesignCriteriaResult, LiveLoadOccupancy,
    RiskCategory, SeismicSnapshot, SiteClass, SiteCriteria, SurfaceKind, SurfaceLine, WindExposure,
    evaluate_design_criteria, ID as DESIGN_CRITERIA_ID, VERSION as DESIGN_CRITERIA_VERSION,
};
pub use site::{ID, VERSION};
