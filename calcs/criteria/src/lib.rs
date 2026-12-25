//! Design criteria methods wrapping ses-criteria.
//!
//! Each criteria sheet is a method so it can be listed, versioned and later
//! stored as a calc node; today the project criteria screens own their saves.

use serde_json::Value;
use ses_check::CalcError;
use ses_criteria::{
    CriteriaWork, DesignCriteria, criteria_work, BUILDING_CRITERIA_ID, BUILDING_LOADS_ID, evaluate_building_criteria, GEOMETRY_ID, evaluate_geometry, evaluate_wind_building, SEISMIC_BUILDING_ID, SEISMIC_BUILDING_VERSION, evaluate_seismic_building, DESIGN_CRITERIA_VERSION, SEISMIC_ID, SITE_ID, SNOW_ID,
    WIND_BUILDING_ID, WIND_CC_ID, WIND_SITE_ID, evaluate_wind_cc, evaluate_building_loads, evaluate_design_criteria,
    evaluate_seismic, evaluate_site_sheet, evaluate_snow, evaluate_wind_site,
};

use ses_calc::sketch::View;
use ses_calc::work::Work;
use ses_calc::{Inputs, Method, MethodVersion, Outcome};

/// The two wind sheets are ahead by one for ADR 0155 (the push on sloped
/// roofs, sloped-roof C&C) and one for ADR 0167 (parapets in the shear)
/// and one for the steep-roof Cp of Fig. 27.3-1 in the directional shear.
const WIND_VERSION: u32 = DESIGN_CRITERIA_VERSION + 3;

/// The snow sheet names the width of the leeward surcharge as a quantity, so
/// roof framing can follow it (ADR 0169). No number changes.
const SNOW_VERSION: u32 = DESIGN_CRITERIA_VERSION + 1;

fn blank() -> Value {
    serde_json::to_value(DesignCriteria::default()).unwrap_or(Value::Object(Default::default()))
}

macro_rules! criteria_calc {
    ($ty:ident, $id:expr, $name:expr, $desc:expr, $eval:ident) => {
        criteria_calc!($ty, $id, $name, $desc, $eval, DesignCriteria::default);
    };
    ($ty:ident, $id:expr, $name:expr, $desc:expr, $eval:ident, $start:path) => {
        criteria_calc!($ty, $id, $name, $desc, $eval, $start, DESIGN_CRITERIA_VERSION);
    };
    // `$start`: the criteria a new sheet opens with.
    ($ty:ident, $id:expr, $name:expr, $desc:expr, $eval:ident, $start:path, $version:expr) => {
        pub struct $ty;

        impl Method for $ty {
            fn id(&self) -> &'static str {
                $id
            }

            fn name(&self) -> &'static str {
                $name
            }

            fn description(&self) -> &'static str {
                $desc
            }

            fn version(&self) -> MethodVersion {
        MethodVersion::legacy($version)
    }

            fn blank(&self) -> Value {
                serde_json::to_value($start()).unwrap_or(Value::Object(Default::default()))
            }

            fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let parsed: DesignCriteria = inputs.parse()?;
                let result = $eval(&parsed)?;
                Ok(Outcome::of(&result)?)
            }

            // The sheet's own code formulas with their numbers, and its
            // pictures (ADR 0132): run again on a frame that keeps its work.
            fn work(&self, input: &Value, _outcome: &Outcome) -> Work {
                sheet_work($id, input).map(|w| w.work).unwrap_or_default()
            }

            fn views(&self, input: &Value) -> Vec<View> {
                sheet_work($id, input).map(|w| w.views).unwrap_or_default()
            }
        }
    };
}

fn sheet_work(id: &str, input: &Value) -> Option<CriteriaWork> {
    let c: DesignCriteria = serde_json::from_value(input.clone()).ok()?;
    criteria_work(id, &c)?.ok()
}

criteria_calc!(
    SiteCriteriaCalc,
    SITE_ID,
    "Site criteria",
    "One sheet of site values in pods: location and adopted code, snow, wind, seismic, soil, rain and ice. Each line cites the adopted edition in the code library.",
    evaluate_site_sheet
);

criteria_calc!(
    GeometryCriteriaCalc,
    GEOMETRY_ID,
    "Building parts",
    "Kept for older links; the building is drawn in Drafting. The building as plan blocks (size, eave height, roof form, parapet). Where a high roof meets a lower one the step is found from the blocks and drawn; roof snow, wind and seismic sheets read these numbers.",
    evaluate_geometry
);

criteria_calc!(
    BuildingCriteriaCalc,
    BUILDING_CRITERIA_ID,
    "Building criteria",
    "Project-wide building criteria: stories, occupancy, construction type, roof and floor diaphragm flexibility, the seismic force-resisting system from Table 12.2-1 (R, Ω0, Cd and the height limit for the project's SDC), framing, and the concrete and reinforcement strengths every calculator links to. Geometry is drawn in Drafting and read back here.",
    evaluate_building_criteria
);

criteria_calc!(
    SeismicBuildingCalc,
    SEISMIC_BUILDING_ID,
    "Seismic (building)",
    "Seismic weight by level from the blocks and surface dead loads, then base shear and level forces by the equivalent lateral force procedure (12.8) and, where the building qualifies, the simplified alternative (12.14), and the design force of each diaphragm (12.10), in the adopted ASCE 7 edition.",
    evaluate_seismic_building,
    DesignCriteria::default,
    SEISMIC_BUILDING_VERSION
);

criteria_calc!(
    SeismicCriteriaCalc,
    SEISMIC_ID,
    "Seismic (legacy)",
    "Seismic design values; now the Seismic pod of Site criteria.",
    evaluate_seismic
);

criteria_calc!(
    SnowCriteriaCalc,
    SNOW_ID,
    "Roof snow",
    "Roof snow in the adopted ASCE 7 edition: flat-roof pf and minimum pm from the site's ground snow, then per roof and roof step balanced, unbalanced, drift and sliding snow from the building geometry, drawn on sections.",
    evaluate_snow,
    DesignCriteria::default,
    SNOW_VERSION
);

criteria_calc!(
    WindSiteCriteriaCalc,
    WIND_SITE_ID,
    "Wind site (legacy)",
    "Basic wind speed and exposure; now the Wind pod of Site criteria.",
    evaluate_wind_site
);

criteria_calc!(
    WindBuildingCriteriaCalc,
    WIND_BUILDING_ID,
    "Wind (MWFRS)",
    "Main wind force resisting system in the adopted ASCE 7 edition: velocity pressure at each block's mean roof height, the pressure on each face (walls by side, roof zones) in each wind direction, internal pressure, and wind shear, by the envelope procedure (Ch. 28) for low-rise blocks and the directional procedure (Ch. 27) otherwise. Each pressure and force is linked to the building parts it acts on.",
    evaluate_wind_building,
    DesignCriteria::default,
    WIND_VERSION
);

criteria_calc!(
    WindCcCriteriaCalc,
    WIND_CC_ID,
    "Wind (C&C)",
    "Components and cladding (ASCE 7 Ch. 30, low-rise) in the adopted edition: zone pressures on walls, flat and sloped roofs, overhangs and open porch roofs for wall framing, wall cladding, roof framing and roof cladding, each at its own effective wind area (framing from the parts' spans, 26.2). Each pressure is linked to the walls or roof it acts on.",
    evaluate_wind_cc,
    DesignCriteria::default,
    WIND_VERSION
);

criteria_calc!(
    BuildingLoadsCalc,
    BUILDING_LOADS_ID,
    "Building loads",
    "Building surfaces with their dead load, Table 4.3-1 live load and every other load, then the governing allowable stress and strength totals in the adopted ASCE 7 edition. Opens with the surfaces of a house.",
    evaluate_building_loads,
    DesignCriteria::residential_preset
);

/// Legacy id kept in the registry so old bookmarks resolve.
pub struct DesignCriteriaCalc;

impl Method for DesignCriteriaCalc {
    fn id(&self) -> &'static str {
        ses_criteria::ID
    }

    fn name(&self) -> &'static str {
        "Design criteria"
    }

    fn description(&self) -> &'static str {
        "Legacy entry; opens Site criteria."
    }

    fn version(&self) -> MethodVersion {
        MethodVersion::legacy(DESIGN_CRITERIA_VERSION)
    }

    fn blank(&self) -> Value {
        blank()
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let parsed: DesignCriteria = inputs.parse()?;
        let result = evaluate_design_criteria(&parsed)?;
        Ok(Outcome::of(&result)?)
    }
}
