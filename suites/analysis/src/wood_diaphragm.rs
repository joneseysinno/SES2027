//! Wood structural panel diaphragm calculator (SDPWS 2021 / NDS 2024).

use serde_json::Value;
use ses_check::CalcError;
use ses_criteria::DesignCriteria;

use crate::calc::{Calculator, SheetGroup};

pub const ID: &str = "wood_diaphragm";
pub const VERSION: u32 = 1;

pub use ses_check::{Check, CodeRef, Source, Step};
pub use ses_wood::diaphragm::{
    ChordSplice, CommonNail, FramingFace, LoadEntryMode, NailSpacing, NailingZoneMode, Opening,
    PanelCase, PanelGrade, PanelMaterial, PanelThickness, WallSegment, WoodDiaphragmInput,
    WoodDiaphragmResult, evaluate as evaluate_wood_diaphragm,
};
pub use ses_wood::{Grade, Nominal, Species};

pub struct WoodDiaphragm;

impl Calculator for WoodDiaphragm {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Wood diaphragm"
    }

    fn description(&self) -> &'static str {
        "Wood structural panel diaphragm (SDPWS 2021 / NDS 2024), ASD wind and seismic."
    }

    fn version(&self) -> u32 {
        VERSION
    }

    fn group(&self) -> SheetGroup {
        SheetGroup::Lateral
    }

    fn has_sheet(&self) -> bool {
        true
    }

    fn blank_input(&self) -> Value {
        serde_json::to_value(WoodDiaphragmInput::default())
            .unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(
        &self,
        input: &Value,
        _criteria: &DesignCriteria,
    ) -> std::result::Result<Value, CalcError> {
        let parsed: WoodDiaphragmInput = serde_json::from_value(input.clone())
            .map_err(|e| CalcError::Invalid(format!("inputs could not be read: {e}")))?;
        let result = evaluate_wood_diaphragm(&parsed)?;
        serde_json::to_value(result).map_err(|e| CalcError::Invalid(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_evaluate_round_trips() {
        let calc = WoodDiaphragm;
        let input = serde_json::to_value(WoodDiaphragmInput::simple_example()).unwrap();
        let out = Calculator::evaluate(&calc, &input, &DesignCriteria::default()).unwrap();
        let result: WoodDiaphragmResult = serde_json::from_value(out).unwrap();
        assert!(result.vn_plf > 0.0);
    }
}
