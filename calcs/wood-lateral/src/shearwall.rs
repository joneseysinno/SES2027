//! Wood-frame shear wall calculator (SDPWS 2021 / NDS 2024).

use serde_json::Value;
use ses_check::CalcError;

use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};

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

/// Shear, tension, compression, anchorage and drift ratios: what the page
/// header shows and QC reads.
pub fn governing(result: &WoodShearwallResult) -> Vec<Governing> {
    let mut shear = 0.0_f64;
    if result.v_allow_wind_plf > 0.0 {
        shear = shear.max(result.v_wind_plf / result.v_allow_wind_plf);
    } else if result.v_wind_plf > 0.0 {
        shear = f64::INFINITY;
    }
    if result.v_allow_seismic_plf > 0.0 {
        shear = shear.max(result.v_seismic_plf / result.v_allow_seismic_plf);
    } else if result.v_seismic_plf > 0.0 {
        shear = f64::INFINITY;
    }
    let mut out = vec![
        Governing::ratio("Shear", shear),
        Governing::ratio("Tension", result.tension_ratio),
        Governing::ratio("Compression", result.compression_ratio),
    ];
    if let Some(r) = result.anchorage_ratio {
        out.push(Governing::ratio("Anchorage", r));
    }
    if let Some(r) = result.drift_ratio {
        out.push(Governing::ratio("Drift", r));
    }
    out
}

pub struct WoodShearwall;

impl Method for WoodShearwall {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Wood shear wall"
    }

    fn description(&self) -> &'static str {
        "Wood-frame shear wall (SDPWS 2021 / NDS 2024), ASD wind and seismic."
    }

    fn version(&self) -> MethodVersion {
        MethodVersion::legacy(VERSION)
    }

    fn blank(&self) -> Value {
        serde_json::to_value(WoodShearwallInput::default())
            .unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let parsed: WoodShearwallInput = inputs.parse()?;
        let result = evaluate_wood_shearwall(&parsed)?;
        let gov = governing(&result);
        let passes = gov.iter().all(|g| g.ok);
        Ok(Outcome::of(&result)?.governing(gov).passes(passes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_evaluate_round_trips() {
        let calc = WoodShearwall;
        let input = serde_json::to_value(WoodShearwallInput::simple_example()).unwrap();
        let out = calc.run(&input, &[]).unwrap();
        assert!(!out.governing.is_empty());
        let result: WoodShearwallResult = serde_json::from_value(out.result).unwrap();
        assert!(result.vn_plf > 0.0);
    }
}
