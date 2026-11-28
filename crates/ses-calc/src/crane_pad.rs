//! Outrigger crane-pad bearing check.
//!
//! The check is the plain bearing comparison: total vertical load on the pad
//! divided by the pad's contact area, against the allowable ground pressure.
//! It is a design aid. A licensed engineer reviews it before anyone relies
//! on it. If the office worksheet does more than `P/A`, change `evaluate`
//! here and bump `VERSION`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{CalcError, Calculator};

pub const ID: &str = "crane_pad_bearing";
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CranePadInput {
    /// Vertical outrigger reaction, kips.
    pub outrigger_reaction_kips: f64,
    /// Pad length, feet.
    pub pad_length_ft: f64,
    /// Pad width, feet.
    pub pad_width_ft: f64,
    /// Allowable ground bearing pressure, psf.
    pub allowable_pressure_psf: f64,
    /// Weight of the pad itself, kips. Optional; defaults to zero.
    #[serde(default)]
    pub pad_self_weight_kips: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CranePadResult {
    /// Contact area, square feet.
    pub area_sf: f64,
    /// Reaction plus pad self weight, kips.
    pub total_load_kips: f64,
    /// Applied bearing pressure, psf.
    pub applied_pressure_psf: f64,
    /// Applied divided by allowable. At or below 1.0 passes.
    pub demand_capacity_ratio: f64,
    pub passes: bool,
    /// The smallest square pad that would bring the ratio to 1.0, feet.
    pub min_square_pad_side_ft: f64,
    pub assumptions: Vec<String>,
}

pub fn evaluate_crane_pad(input: &CranePadInput) -> Result<CranePadResult, CalcError> {
    check_positive("Outrigger reaction", input.outrigger_reaction_kips)?;
    check_positive("Pad length", input.pad_length_ft)?;
    check_positive("Pad width", input.pad_width_ft)?;
    check_positive("Allowable pressure", input.allowable_pressure_psf)?;
    if !input.pad_self_weight_kips.is_finite() || input.pad_self_weight_kips < 0.0 {
        return Err(CalcError::Invalid(
            "Pad self weight must be zero or more".into(),
        ));
    }

    let area_sf = input.pad_length_ft * input.pad_width_ft;
    let total_load_kips = input.outrigger_reaction_kips + input.pad_self_weight_kips;
    let applied_pressure_psf = total_load_kips * 1000.0 / area_sf;
    let demand_capacity_ratio = applied_pressure_psf / input.allowable_pressure_psf;
    let min_square_pad_side_ft = (total_load_kips * 1000.0 / input.allowable_pressure_psf).sqrt();

    Ok(CranePadResult {
        area_sf,
        total_load_kips,
        applied_pressure_psf,
        demand_capacity_ratio,
        passes: demand_capacity_ratio <= 1.0,
        min_square_pad_side_ft,
        assumptions: vec![
            "Pressure is uniform over the full pad area (rigid pad, load at the centroid).".into(),
            "The reaction is the factored-as-entered vertical load; no dynamic or impact amplification is added.".into(),
            "The allowable pressure is taken as given and compared directly; it is not adjusted for pad size, depth, or soil conditions.".into(),
            "Pad bending, punching, and settlement are not checked.".into(),
        ],
    })
}

fn check_positive(label: &str, value: f64) -> Result<(), CalcError> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(CalcError::Invalid(format!(
            "{label} must be greater than zero"
        )))
    }
}

pub struct CranePad;

impl Calculator for CranePad {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Crane pad bearing check"
    }

    fn description(&self) -> &'static str {
        "Outrigger reaction over pad area, compared with allowable ground pressure."
    }

    fn version(&self) -> u32 {
        VERSION
    }

    fn evaluate(
        &self,
        input: &Value,
        _criteria: &crate::DesignCriteria,
    ) -> Result<Value, CalcError> {
        let parsed: CranePadInput = serde_json::from_value(input.clone())
            .map_err(|e| CalcError::Invalid(format!("inputs could not be read: {e}")))?;
        let result = evaluate_crane_pad(&parsed)?;
        serde_json::to_value(result).map_err(|e| CalcError::Invalid(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> CranePadInput {
        CranePadInput {
            outrigger_reaction_kips: 60.0,
            pad_length_ft: 4.0,
            pad_width_ft: 4.0,
            allowable_pressure_psf: 4000.0,
            pad_self_weight_kips: 0.0,
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn known_case_passes() {
        let r = evaluate_crane_pad(&input()).unwrap();
        assert!(close(r.area_sf, 16.0));
        assert!(close(r.applied_pressure_psf, 3750.0));
        assert!(close(r.demand_capacity_ratio, 0.9375));
        assert!(r.passes);
    }

    #[test]
    fn self_weight_is_added_to_the_load() {
        let mut i = input();
        i.pad_self_weight_kips = 4.0;
        let r = evaluate_crane_pad(&i).unwrap();
        assert!(close(r.total_load_kips, 64.0));
        assert!(close(r.applied_pressure_psf, 4000.0));
        assert!(close(r.demand_capacity_ratio, 1.0));
        assert!(r.passes, "exactly at allowable passes");
    }

    #[test]
    fn overstressed_pad_fails() {
        let mut i = input();
        i.pad_length_ft = 3.0;
        i.pad_width_ft = 3.0;
        let r = evaluate_crane_pad(&i).unwrap();
        assert!(!r.passes);
        assert!(r.demand_capacity_ratio > 1.0);
    }

    #[test]
    fn minimum_square_pad_brings_ratio_to_one() {
        let mut i = input();
        let side = evaluate_crane_pad(&i).unwrap().min_square_pad_side_ft;
        i.pad_length_ft = side;
        i.pad_width_ft = side;
        let r = evaluate_crane_pad(&i).unwrap();
        assert!((r.demand_capacity_ratio - 1.0).abs() < 1e-9);
    }

    #[test]
    fn rejects_bad_inputs() {
        for mutate in [
            |i: &mut CranePadInput| i.outrigger_reaction_kips = 0.0,
            |i: &mut CranePadInput| i.pad_length_ft = -1.0,
            |i: &mut CranePadInput| i.pad_width_ft = f64::NAN,
            |i: &mut CranePadInput| i.allowable_pressure_psf = 0.0,
            |i: &mut CranePadInput| i.pad_self_weight_kips = -0.5,
            |i: &mut CranePadInput| i.outrigger_reaction_kips = f64::INFINITY,
        ] {
            let mut i = input();
            mutate(&mut i);
            assert!(evaluate_crane_pad(&i).is_err());
        }
    }

    #[test]
    fn json_round_trip_through_the_trait() {
        let calc = crate::find(ID).unwrap();
        let out = calc
            .evaluate(
                &serde_json::json!({
                    "outrigger_reaction_kips": 60.0,
                    "pad_length_ft": 4.0,
                    "pad_width_ft": 4.0,
                    "allowable_pressure_psf": 4000.0
                }),
                &crate::DesignCriteria::default(),
            )
            .unwrap();
        let result: CranePadResult = serde_json::from_value(out).unwrap();
        assert!(result.passes);
        assert!(
            calc.evaluate(
                &serde_json::json!({"pad_length_ft": 4}),
                &crate::DesignCriteria::default()
            )
            .is_err()
        );
        assert!(crate::find("nope").is_err());
    }
}
