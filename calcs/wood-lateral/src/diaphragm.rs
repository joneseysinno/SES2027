//! Wood structural panel diaphragm calculator (SDPWS 2021 / NDS 2024).

use serde_json::Value;
use ses_check::CalcError;

use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};

pub const ID: &str = "wood_diaphragm";
pub const VERSION: u32 = 1;

pub use ses_check::{Check, CodeRef, Source, Step};
pub use ses_wood::diaphragm::{
    ChordSplice, CommonNail, FramingFace, LoadEntryMode, NailSpacing, NailingZoneMode, Opening,
    PanelCase, PanelGrade, PanelMaterial, PanelThickness, WallSegment, WoodDiaphragmInput,
    WoodDiaphragmResult, evaluate as evaluate_wood_diaphragm,
};
pub use ses_wood::{Grade, Nominal, Species};

/// The diaphragm ratio the page header shows and QC reads.
pub fn governing(result: &WoodDiaphragmResult) -> Vec<Governing> {
    vec![Governing::new("Diaphragm", result.demand_capacity_ratio, result.passes)]
}

pub struct WoodDiaphragm;

impl Method for WoodDiaphragm {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Wood diaphragm"
    }

    fn description(&self) -> &'static str {
        "Wood structural panel diaphragm (SDPWS 2021 / NDS 2024), ASD wind and seismic."
    }

    fn version(&self) -> MethodVersion {
        MethodVersion::legacy(VERSION)
    }

    fn blank(&self) -> Value {
        serde_json::to_value(WoodDiaphragmInput::default())
            .unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let parsed: WoodDiaphragmInput = inputs.parse()?;
        let result = evaluate_wood_diaphragm(&parsed)?;
        let passes = result.passes;
        Ok(Outcome::of(&result)?.governing(governing(&result)).passes(passes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_evaluate_round_trips() {
        let calc = WoodDiaphragm;
        let input = serde_json::to_value(WoodDiaphragmInput::simple_example()).unwrap();
        let out = calc.run(&input, &[]).unwrap();
        assert!(!out.governing.is_empty());
        let result: WoodDiaphragmResult = serde_json::from_value(out.result).unwrap();
        assert!(result.vn_plf > 0.0);
    }
}
