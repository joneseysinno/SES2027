//! Calculator registry for the analysis suite.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_check::CalcError;
use ses_criteria::DesignCriteria;

use crate::crane_pad::CranePad;
use crate::design_criteria_calc::DesignCriteriaCalc;
use crate::members::{BeamCalc, ColumnCalc, FoundationCalc};
use crate::retaining_wall::RetainingWall;
use crate::wood_diaphragm::WoodDiaphragm;

/// What a client needs to render a calculator picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalculatorInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: u32,
}

/// A calculator the analysis suite can run, with JSON in and out so the suite
/// can store a run without knowing the calculator's types.
pub trait Calculator: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn version(&self) -> u32;
    fn evaluate(&self, input: &Value, criteria: &DesignCriteria) -> Result<Value, CalcError>;

    fn info(&self) -> CalculatorInfo {
        CalculatorInfo {
            id: self.id().to_string(),
            name: self.name().to_string(),
            description: self.description().to_string(),
            version: self.version(),
        }
    }
}

/// Every calculator SES ships.
pub fn registry() -> Vec<Box<dyn Calculator>> {
    vec![
        Box::new(DesignCriteriaCalc),
        Box::new(CranePad),
        Box::new(RetainingWall),
        Box::new(BeamCalc),
        Box::new(ColumnCalc),
        Box::new(FoundationCalc),
        Box::new(WoodDiaphragm),
    ]
}

pub fn find(id: &str) -> Result<Box<dyn Calculator>, CalcError> {
    registry()
        .into_iter()
        .find(|c| c.id() == id)
        .ok_or_else(|| CalcError::Unknown(id.to_string()))
}
