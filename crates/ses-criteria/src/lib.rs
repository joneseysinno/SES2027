//! IBC / IRC / ASCE 7 design criteria and load combinations.

pub mod work;
pub mod building_criteria;
pub mod combinations;
pub mod definitions;
pub mod examples;
pub mod frame;
pub mod geometry;
pub mod parts;
mod pictures;
pub mod roof_snow;
pub mod seismic_building;
pub mod seismic_motion;
mod seismic_pictures;
pub mod wind_building;
pub mod wind_cc;
mod wind_audit;
mod wind_components;
pub mod wind_inputs;
mod wind_figures;
pub mod seismic_input_views;
pub mod snow_input_views;
pub mod building_input_views;
pub mod wind_input_views;
mod wind_views;
pub use wind_figures::wind_sections;
pub mod loads;
pub mod office;
pub mod sheet;
pub mod site;
pub mod site_data;
pub mod soil;
pub mod topo;
pub mod values;
pub mod uses;
pub mod utah_snow;

pub use combinations::{
    CombinedEffects, Combination, CombinationSet, ComboOptions, TransientCase, apply_all,
    asd_combinations, axial_only, expand_roof_slot, strength_combinations,
};
pub use site::{
    is_criteria_sheet, BuildingCode, BuildingLoadsSheet, BuildingSurface, DesignCriteria,
    DesignCriteriaResult, LiveLoadOccupancy, RiskCategory, SeismicSheet, SeismicSnapshot,
    SiteClass, SiteCriteria, SiteSheet, SnowCriteria, SnowSheet, SurfaceKind, SurfaceLine,
    WindBuildingCriteria, WindExposure, WindSiteCriteria, WindSiteSheet, evaluate_building_loads,
    evaluate_design_criteria, evaluate_seismic, evaluate_site, evaluate_snow, evaluate_snow_in,
    evaluate_wind_site,
    validate_seismic, validate_site, validate_snow, validate_wind_site, BUILDING_LOADS_ID,
    BUILDING_CRITERIA_ID, CRITERIA_SHEET_IDS, GEOMETRY_ID, SEISMIC_BUILDING_ID, SEISMIC_BUILDING_VERSION, SEISMIC_ID, SITE_ID, SNOW_ID, WIND_BUILDING_ID, WIND_CC_ID, WIND_SITE_ID,
    ID as DESIGN_CRITERIA_ID, VERSION as DESIGN_CRITERIA_VERSION,
};
pub use office::OfficeDefaults;
pub use loads::{LoadLine, LoadType, MaterialCriteria, SurfaceLoad, default_loads};
pub use site::{ID, VERSION};
pub use values::{CriteriaValue, criteria_values, criteria_values_in};
pub use work::{CriteriaWork, criteria_work};
pub use frame::{Adoption, Cite, Cited, Frame, Worked, criteria_site_is_utah, site_is_utah};
pub use wind_building::{WindBuildingSheet, WindMethod, evaluate_wind_building, wind_building};
pub use wind_inputs::{BlockWindEntry, Collects, ExposureFrom, Place, Topography, Torsion, WindComponent, WindEntered};
pub use wind_cc::{WallLine, WindCcSheet, evaluate_wind_cc, wall_line, wind_cc, worst_wall_line};
pub use seismic_building::{
    DiaphragmForce, ItemWeight, SeismicBuildingCriteria, SeismicBuildingSheet, StoryItem, StoryLevel, WeightComponent, WeightFrom, WeightPiece,
    evaluate_seismic_building,
    seismic_building,
};
pub use sheet::{
    SheetLine, SheetPod, SiteCriteriaSheet, apply_presumptive_soil, evaluate_site_sheet,
    evaluate_site_sheet_in, flat_roof,
};
pub use roof_snow::{RoofExposure, RoofMembers, RoofPs, RoofSurface, SnowRoof, Thermal, roofs_of};
pub use soil::{RainIceCriteria, SoilCriteria, SoilSource, soil_class_label};
pub use parts::{Connection, FloorFraming, PlanProposal, FoundationForm, Link, Overhangs, Part, PartKind, Porch, Relation, Structure, SystemOn};
pub use geometry::{
    Axis, Block, BuildingGeometry, GeometrySheet, RoofForm, Side, Step, evaluate_geometry,
    steps as building_steps,
};
pub use site_data::{Observation, SiteDataSheet, SiteProposal, Survey, site_data_sheet};
pub use topo::{Compass, DirectionKzt, Shape, TerrainGrid, TopoResult};
pub use building_criteria::{
    BuildingCriteria, BuildingCriteriaSheet, SystemFactors, building_criteria, evaluate_building_criteria,
    system_factors,
};

/// The project's ASCE 7 edition key when design criteria are linked to a
/// calculation (`criteria` port bound), else `None` and the calculation
/// keeps its own (the SES default). Calculators that take `asce7` call this
/// so the project's edition, never a typed one, picks the combinations.
pub fn bound_asce7(inputs: &ses_calc::Inputs<'_>) -> Option<String> {
    match inputs.bound.get("criteria") {
        None | Some(serde_json::Value::Null) => None,
        Some(_) => inputs.port::<DesignCriteria>("criteria").ok().map(|c| c.asce7_key()),
    }
}
