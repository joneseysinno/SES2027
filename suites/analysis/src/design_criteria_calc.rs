//! Design-criteria calculator wrapping ses-criteria.

use serde_json::Value;
use ses_check::CalcError;
use ses_criteria::{
    DesignCriteria, evaluate_design_criteria, DESIGN_CRITERIA_ID, DESIGN_CRITERIA_VERSION,
};

use crate::calc::{Calculator, SheetGroup};

pub struct DesignCriteriaCalc;

impl Calculator for DesignCriteriaCalc {
    fn id(&self) -> &'static str {
        DESIGN_CRITERIA_ID
    }

    fn name(&self) -> &'static str {
        "Design criteria"
    }

    fn description(&self) -> &'static str {
        "Site seismic, wind, and snow, plus building live loads from ASCE 7-22 Chapter 4."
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
        serde_json::to_value(DesignCriteria::default()).unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, input: &Value, _criteria: &DesignCriteria) -> Result<Value, CalcError> {
        let parsed: DesignCriteria = serde_json::from_value(input.clone())
            .map_err(|e| CalcError::Invalid(format!("inputs could not be read: {e}")))?;
        let result = evaluate_design_criteria(&parsed)?;
        serde_json::to_value(result).map_err(|e| CalcError::Invalid(e.to_string()))
    }
}
