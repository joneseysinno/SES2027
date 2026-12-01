//! Design-criteria calculators wrapping ses-criteria slices.
//!
//! These are ribbon/tree leaves that open project criteria screens; they do
//! not create analysis runs.

use serde_json::Value;
use ses_check::CalcError;
use ses_criteria::{
    DesignCriteria, BUILDING_LOADS_ID, DESIGN_CRITERIA_VERSION, SEISMIC_ID, SITE_ID, SNOW_ID,
    WIND_BUILDING_ID, WIND_SITE_ID, evaluate_building_loads, evaluate_design_criteria,
    evaluate_seismic, evaluate_site, evaluate_snow, evaluate_wind_site,
};

use crate::calc::{Calculator, SheetGroup};

fn blank() -> Value {
    serde_json::to_value(DesignCriteria::default()).unwrap_or(Value::Object(Default::default()))
}

macro_rules! criteria_calc {
    ($ty:ident, $id:expr, $name:expr, $desc:expr, $eval:ident) => {
        pub struct $ty;

        impl Calculator for $ty {
            fn id(&self) -> &'static str {
                $id
            }

            fn name(&self) -> &'static str {
                $name
            }

            fn description(&self) -> &'static str {
                $desc
            }

            fn version(&self) -> u32 {
                DESIGN_CRITERIA_VERSION
            }

            fn group(&self) -> SheetGroup {
                SheetGroup::DesignCriteria
            }

            fn has_sheet(&self) -> bool {
                true
            }

            fn blank_input(&self) -> Value {
                blank()
            }

            fn evaluate(&self, input: &Value, _criteria: &DesignCriteria) -> Result<Value, CalcError> {
                let parsed: DesignCriteria = serde_json::from_value(input.clone())
                    .map_err(|e| CalcError::Invalid(format!("inputs could not be read: {e}")))?;
                let result = $eval(&parsed)?;
                serde_json::to_value(result).map_err(|e| CalcError::Invalid(e.to_string()))
            }
        }
    };
}

criteria_calc!(
    SiteCriteriaCalc,
    SITE_ID,
    "Site",
    "Project address, Risk Category, and site class.",
    evaluate_site
);

criteria_calc!(
    SeismicCriteriaCalc,
    SEISMIC_ID,
    "Seismic",
    "USGS ASCE 7-22 seismic design values for the project site.",
    evaluate_seismic
);

criteria_calc!(
    SnowCriteriaCalc,
    SNOW_ID,
    "Snow",
    "ASCE 7-22 ground and flat-roof snow for the project.",
    evaluate_snow
);

criteria_calc!(
    WindSiteCriteriaCalc,
    WIND_SITE_ID,
    "Wind (site)",
    "Basic wind speed and exposure for the project site.",
    evaluate_wind_site
);

/// Building directional wind — stub until Ch. 27 inputs land.
pub struct WindBuildingCriteriaCalc;

impl Calculator for WindBuildingCriteriaCalc {
    fn id(&self) -> &'static str {
        WIND_BUILDING_ID
    }

    fn name(&self) -> &'static str {
        "Wind (building)"
    }

    fn description(&self) -> &'static str {
        "ASCE 7-22 directional procedure for the building (coming next)."
    }

    fn version(&self) -> u32 {
        DESIGN_CRITERIA_VERSION
    }

    fn group(&self) -> SheetGroup {
        SheetGroup::DesignCriteria
    }

    fn has_sheet(&self) -> bool {
        true
    }

    fn blank_input(&self) -> Value {
        blank()
    }

    fn evaluate(&self, input: &Value, _criteria: &DesignCriteria) -> Result<Value, CalcError> {
        let parsed: DesignCriteria = serde_json::from_value(input.clone())
            .map_err(|e| CalcError::Invalid(format!("inputs could not be read: {e}")))?;
        // Stub sheet: reuse site wind echo until building procedure ships.
        let result = evaluate_wind_site(&parsed)?;
        serde_json::to_value(result).map_err(|e| CalcError::Invalid(e.to_string()))
    }
}

criteria_calc!(
    BuildingLoadsCalc,
    BUILDING_LOADS_ID,
    "Building loads",
    "Building surfaces and ASCE 7-22 Table 4.3-1 live loads.",
    evaluate_building_loads
);

/// Legacy id kept in the registry so old bookmarks resolve.
pub struct DesignCriteriaCalc;

impl Calculator for DesignCriteriaCalc {
    fn id(&self) -> &'static str {
        ses_criteria::ID
    }

    fn name(&self) -> &'static str {
        "Design criteria"
    }

    fn description(&self) -> &'static str {
        "Legacy entry; opens Site criteria."
    }

    fn version(&self) -> u32 {
        DESIGN_CRITERIA_VERSION
    }

    fn group(&self) -> SheetGroup {
        SheetGroup::DesignCriteria
    }

    fn has_sheet(&self) -> bool {
        // Hidden from ribbon filter: suite redirects this id to site_criteria.
        false
    }

    fn blank_input(&self) -> Value {
        blank()
    }

    fn evaluate(&self, input: &Value, _criteria: &DesignCriteria) -> Result<Value, CalcError> {
        let parsed: DesignCriteria = serde_json::from_value(input.clone())
            .map_err(|e| CalcError::Invalid(format!("inputs could not be read: {e}")))?;
        let result = evaluate_design_criteria(&parsed)?;
        serde_json::to_value(result).map_err(|e| CalcError::Invalid(e.to_string()))
    }
}
