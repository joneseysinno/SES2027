//! Wood-frame shear wall calculator (SDPWS 2021 / NDS 2024).

use serde_json::Value;
use ses_check::CalcError;
use ses_criteria::DesignCriteria;

use crate::calc::{Calculator, SheetGroup};

pub const ID: &str = "wood_shearwall";
pub const VERSION: u32 = 1;

pub use ses_check::{Check, CodeRef, Source, Step};
pub use ses_wood::diaphragm::{
    CommonNail, FramingFace, PanelGrade, PanelMaterial, PanelThickness,
};
pub use ses_wood::shearwall::{
    DesignMethod, EdgeSpacing, FiberboardSpacing, FiberboardThickness, GypsumEdgeSpacing,
    GypsumFastener, GypsumOrientation, GypsumThickness, LumberLayout, MaterialKind, Opening,
    PierForces, PlasterFastener, PlasterSpacing, SheathingFace, TransferStrap, TransferZone,
    WoodShearwallInput, WoodShearwallResult, evaluate as evaluate_wood_shearwall,
};
pub use ses_wood::{Grade, Nominal, Species};

pub struct WoodShearwall;

impl Calculator for WoodShearwall {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Wood shear wall"
    }

    fn description(&self) -> &'static str {
        "Wood-frame shear wall (SDPWS 2021 / NDS 2024), ASD wind and seismic."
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
        serde_json::to_value(WoodShearwallInput::default())
            .unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(
        &self,
        input: &Value,
        _criteria: &DesignCriteria,
    ) -> std::result::Result<Value, CalcError> {
        let parsed: WoodShearwallInput = serde_json::from_value(input.clone())
            .map_err(|e| CalcError::Invalid(format!("inputs could not be read: {e}")))?;
        let result = evaluate_wood_shearwall(&parsed)?;
        serde_json::to_value(result).map_err(|e| CalcError::Invalid(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_evaluate_round_trips() {
        let calc = WoodShearwall;
        let input = serde_json::to_value(WoodShearwallInput::simple_example()).unwrap();
        let out = Calculator::evaluate(&calc, &input, &DesignCriteria::default()).unwrap();
        let result: WoodShearwallResult = serde_json::from_value(out).unwrap();
        assert!(result.vn_plf > 0.0);
    }
}
