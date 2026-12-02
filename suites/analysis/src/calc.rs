//! Calculator registry for the analysis suite.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_check::CalcError;
use ses_criteria::DesignCriteria;

use crate::crane_pad::CranePad;
use crate::design_criteria_calc::{
    BuildingLoadsCalc, DesignCriteriaCalc, SeismicCriteriaCalc, SiteCriteriaCalc, SnowCriteriaCalc,
    WindBuildingCriteriaCalc, WindSiteCriteriaCalc,
};
use crate::members::{BeamCalc, ColumnCalc, FoundationCalc};
use crate::retaining_wall::RetainingWall;
use crate::wood_diaphragm::WoodDiaphragm;
use crate::wood_shearwall::WoodShearwall;

/// Where a calculator's sheets appear in the engineering tree and ribbon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetGroup {
    DesignCriteria,
    Gravity,
    Lateral,
    Foundation,
}

impl SheetGroup {
    pub const ALL: [SheetGroup; 4] = [
        SheetGroup::DesignCriteria,
        SheetGroup::Gravity,
        SheetGroup::Lateral,
        SheetGroup::Foundation,
    ];

    pub fn id(self) -> &'static str {
        match self {
            SheetGroup::DesignCriteria => "design_criteria",
            SheetGroup::Gravity => "gravity",
            SheetGroup::Lateral => "lateral",
            SheetGroup::Foundation => "foundation",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SheetGroup::DesignCriteria => "Design criteria",
            SheetGroup::Gravity => "Gravity",
            SheetGroup::Lateral => "Lateral",
            SheetGroup::Foundation => "Foundation",
        }
    }
}

/// What a client needs to render a calculator picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalculatorInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: u32,
    pub group: SheetGroup,
    /// True when the desktop has a workbench for this calculator.
    pub has_sheet: bool,
}

/// A calculator the analysis suite can run, with JSON in and out so the suite
/// can store a run without knowing the calculator's types.
pub trait Calculator: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn version(&self) -> u32;
    fn group(&self) -> SheetGroup;
    /// Whether the desktop opens a workbench for this calculator.
    fn has_sheet(&self) -> bool {
        false
    }
    /// Starting inputs when the ribbon creates a new sheet.
    fn blank_input(&self) -> Value;
    fn evaluate(&self, input: &Value, criteria: &DesignCriteria) -> Result<Value, CalcError>;

    fn info(&self) -> CalculatorInfo {
        CalculatorInfo {
            id: self.id().to_string(),
            name: self.name().to_string(),
            description: self.description().to_string(),
            version: self.version(),
            group: self.group(),
            has_sheet: self.has_sheet(),
        }
    }
}

/// Every calculator SES ships.
pub fn registry() -> Vec<Box<dyn Calculator>> {
    vec![
        Box::new(SiteCriteriaCalc),
        Box::new(SeismicCriteriaCalc),
        Box::new(SnowCriteriaCalc),
        Box::new(WindSiteCriteriaCalc),
        Box::new(WindBuildingCriteriaCalc),
        Box::new(BuildingLoadsCalc),
        Box::new(DesignCriteriaCalc),
        Box::new(CranePad),
        Box::new(RetainingWall),
        Box::new(BeamCalc),
        Box::new(ColumnCalc),
        Box::new(FoundationCalc),
        Box::new(WoodDiaphragm),
        Box::new(WoodShearwall),
    ]
}

pub fn find(id: &str) -> Result<Box<dyn Calculator>, CalcError> {
    registry()
        .into_iter()
        .find(|c| c.id() == id)
        .ok_or_else(|| CalcError::Unknown(id.to_string()))
}
