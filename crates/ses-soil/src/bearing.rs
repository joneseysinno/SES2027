//! Uniform bearing pressure check (crane pad and simple footings).

use serde::{Deserialize, Serialize};
use ses_check::CalcError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BearingInput {
    /// Vertical load, kips.
    pub load_kips: f64,
    pub length_ft: f64,
    pub width_ft: f64,
    pub allowable_pressure_psf: f64,
    #[serde(default)]
    pub self_weight_kips: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BearingResult {
    pub area_sf: f64,
    pub total_load_kips: f64,
    pub applied_pressure_psf: f64,
    pub demand_capacity_ratio: f64,
    pub passes: bool,
    pub min_square_side_ft: f64,
}

pub fn evaluate_bearing(input: &BearingInput) -> Result<BearingResult, CalcError> {
    for (label, value) in [
        ("Load", input.load_kips),
        ("Length", input.length_ft),
        ("Width", input.width_ft),
        ("Allowable pressure", input.allowable_pressure_psf),
    ] {
        if !(value.is_finite() && value > 0.0) {
            return Err(CalcError::Invalid(format!(
                "{label} must be greater than zero"
            )));
        }
    }
    if !input.self_weight_kips.is_finite() || input.self_weight_kips < 0.0 {
        return Err(CalcError::Invalid(
            "Self weight must be zero or more".into(),
        ));
    }
    let area_sf = input.length_ft * input.width_ft;
    let total_load_kips = input.load_kips + input.self_weight_kips;
    let applied_pressure_psf = total_load_kips * 1000.0 / area_sf;
    let demand_capacity_ratio = applied_pressure_psf / input.allowable_pressure_psf;
    let min_square_side_ft = (total_load_kips * 1000.0 / input.allowable_pressure_psf).sqrt();
    Ok(BearingResult {
        area_sf,
        total_load_kips,
        applied_pressure_psf,
        demand_capacity_ratio,
        passes: demand_capacity_ratio <= 1.0,
        min_square_side_ft,
    })
}
