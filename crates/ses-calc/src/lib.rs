//! Pure engineering calculators.
//!
//! Each calculator is a function from validated inputs to a result with the
//! assumptions written out. Nothing here touches a database or a UI, so the
//! desktop can preview a result and the server can recompute the same number
//! before it is stored.

pub mod crane_pad;
pub mod design_criteria;
pub mod retaining_wall;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use crane_pad::{CranePad, CranePadInput, CranePadResult};
pub use design_criteria::{
    BuildingSurface, DesignCriteria, DesignCriteriaCalc, DesignCriteriaResult, LiveLoadOccupancy,
    RiskCategory, SeismicSnapshot, SiteClass, SiteCriteria, SurfaceKind, WindExposure,
    evaluate_design_criteria,
};
pub use retaining_wall::{RetainingWall, RetainingWallResult};

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CalcError {
    #[error("unknown calculator '{0}'")]
    Unknown(String),
    #[error("{0}")]
    Invalid(String),
}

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
///
/// `criteria` is the project's current design criteria (or defaults). Bump
/// `version` whenever a change could alter a result: stored runs keep the
/// version they were computed with.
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

/// Every calculator SES ships. A new calculator is one more entry here.
pub fn registry() -> Vec<Box<dyn Calculator>> {
    vec![
        Box::new(DesignCriteriaCalc),
        Box::new(CranePad),
        Box::new(RetainingWall),
    ]
}

pub fn find(id: &str) -> Result<Box<dyn Calculator>, CalcError> {
    registry()
        .into_iter()
        .find(|c| c.id() == id)
        .ok_or_else(|| CalcError::Unknown(id.to_string()))
}
