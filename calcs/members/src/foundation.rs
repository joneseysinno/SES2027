//! Foundation member: bearing via ses-soil, footing flexure via ses-concrete.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_check::{CalcError, CaseLoads, Check, LoadCase, Step, aci};
use ses_concrete::{phi_mn_rect, phi_vc_one_way, Bar, RectSection};
use ses_soil::{BearingInput, evaluate_bearing};

use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};

pub const ID: &str = "foundation";
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundationInput {
    /// Footing length, ft.
    pub length_ft: f64,
    /// Footing width, ft.
    pub width_ft: f64,
    /// Thickness, in.
    pub thickness_in: f64,
    pub allowable_pressure_psf: f64,
    /// Unfactored vertical loads from the column / wall (axial in lb).
    #[serde(default)]
    pub loads: CaseLoads,
}

impl Default for FoundationInput {
    fn default() -> Self {
        Self {
            length_ft: 4.0,
            width_ft: 4.0,
            thickness_in: 12.0,
            allowable_pressure_psf: 3000.0,
            loads: CaseLoads::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundationResult {
    pub service_load_kips: f64,
    pub bearing_ratio: f64,
    pub bearing_passes: bool,
    pub flexure_ratio: f64,
    pub shear_ratio: f64,
    pub passes: bool,
    pub steps: Vec<Step>,
    pub assumptions: Vec<String>,
}

pub fn evaluate_foundation(input: &FoundationInput) -> Result<FoundationResult, CalcError> {
    for (label, v) in [
        ("Length", input.length_ft),
        ("Width", input.width_ft),
        ("Thickness", input.thickness_in),
        ("Allowable pressure", input.allowable_pressure_psf),
    ] {
        if !(v.is_finite() && v > 0.0) {
            return Err(CalcError::Invalid(format!(
                "{label} must be greater than zero"
            )));
        }
    }

    // Service load for bearing: D + L + max(S, Lr) unfactored, lb → kips.
    let p_lb = input.loads.axial(LoadCase::Dead)
        + input.loads.axial(LoadCase::Live)
        + input
            .loads
            .axial(LoadCase::Snow)
            .max(input.loads.axial(LoadCase::RoofLive));
    let self_weight_kips =
        input.length_ft * input.width_ft * (input.thickness_in / 12.0) * 0.150;
    let bearing = evaluate_bearing(&BearingInput {
        load_kips: (p_lb / 1000.0).max(0.001),
        length_ft: input.length_ft,
        width_ft: input.width_ft,
        allowable_pressure_psf: input.allowable_pressure_psf,
        self_weight_kips,
    })?;

    // Strength flexure of a 1-ft strip at the face of a centered 12" column.
    let col = 12.0_f64; // in
    let cantilever_ft = (input.width_ft * 12.0 - col) / 2.0 / 12.0;
    let qu = (1.2 * input.loads.axial(LoadCase::Dead)
        + 1.6 * input.loads.axial(LoadCase::Live))
        / (input.length_ft * input.width_ft); // psf factored approx
    let mu = qu * cantilever_ft * cantilever_ft / 2.0; // lb-ft/ft
    let d = input.thickness_in - 3.0; // 3" cover to bottom bars
    let flex = phi_mn_rect(RectSection {
        b: 12.0,
        d,
        as_: Bar::N5.area() * 12.0 / 12.0,
        fc: 3000.0,
        fy: 60_000.0,
        pu: 0.0,
    });
    let flex_ratio = if flex.phi_mn > 0.0 {
        mu / flex.phi_mn
    } else {
        0.0
    };
    let vu = qu * (cantilever_ft - d / 12.0).max(0.0);
    let phi_v = phi_vc_one_way(12.0, d, 3000.0, true);
    let shear_ratio = if phi_v > 0.0 { vu / phi_v } else { 0.0 };

    let passes = bearing.passes && flex_ratio <= 1.0 && shear_ratio <= 1.0;
    let steps = vec![
        Step {
            n: "1".into(),
            title: "Service bearing pressure".into(),
            refs: Vec::new(),
            formula: "q = P / A ≤ q_allow".into(),
            subst: format!(
                "P = {:.1} kips; A = {:.1} sf",
                bearing.total_load_kips, bearing.area_sf
            ),
            result: format!("{:.0} psf (ratio {:.2})", bearing.applied_pressure_psf, bearing.demand_capacity_ratio),
            check: Some(Check {
                ok: bearing.passes,
                text: format!("q / q_allow = {:.2}", bearing.demand_capacity_ratio),
                ratio: Some(bearing.demand_capacity_ratio),
            }),
            note: "Uses unfactored D+L(+S) from the linked column.".into(),
        },
        Step {
            n: "2".into(),
            title: "Footing flexure φMn".into(),
            refs: vec![aci("13.3", "Shallow foundations"), aci("22.2", "Flexural strength")],
            formula: "M_u = q_u ℓ² / 2".into(),
            subst: format!("ℓ = {cantilever_ft:.2} ft; M_u = {mu:.0} lb-ft/ft"),
            result: format!("φMn = {:.0} lb-ft/ft", flex.phi_mn),
            check: Some(Check {
                ok: flex_ratio <= 1.0,
                text: format!("M_u / φMn = {:.2}", flex_ratio),
                ratio: Some(flex_ratio),
            }),
            note: String::new(),
        },
    ];

    Ok(FoundationResult {
        service_load_kips: bearing.total_load_kips,
        bearing_ratio: bearing.demand_capacity_ratio,
        bearing_passes: bearing.passes,
        flexure_ratio: flex_ratio,
        shear_ratio,
        passes,
        steps,
        assumptions: vec![
            "Bearing uses unfactored service loads; flexure uses strength combinations.".into(),
            "Centered 12 in. column assumed for cantilever length.".into(),
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
        ],
    })
}

pub struct FoundationCalc;

impl Method for FoundationCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Foundation"
    }

    fn description(&self) -> &'static str {
        "Spread footing: soil bearing and concrete flexure/shear from linked column loads."
    }

    fn version(&self) -> MethodVersion {
        MethodVersion::legacy(VERSION)
    }

    /// Inputs that can read the project's shared criteria values.
    fn links(&self) -> &'static [ses_calc::LinkField] {
        const LINKS: &[ses_calc::LinkField] = &[
            ses_calc::LinkField::new("/allowable_pressure_psf", "Allowable bearing", "soil.bearing_allowable", "psf"),
        ];
        LINKS
    }

    fn blank(&self) -> Value {
        serde_json::to_value(FoundationInput::default())
            .unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let parsed: FoundationInput = inputs.parse()?;
        let result = evaluate_foundation(&parsed)?;
        let passes = result.passes;
        let gov = vec![
            Governing::new("Bearing", result.bearing_ratio, result.bearing_passes),
            Governing::ratio("Flexure", result.flexure_ratio),
            Governing::ratio("Shear", result.shear_ratio),
        ];
        Ok(Outcome::of(&result)?.governing(gov).passes(passes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_check::CaseLoad;

    #[test]
    fn column_link_feeds_bearing() {
        let mut loads = CaseLoads::default();
        loads.push(CaseLoad::new(LoadCase::Dead, 20_000.0, 0.0, 0.0));
        loads.push(CaseLoad::new(LoadCase::Live, 10_000.0, 0.0, 0.0));
        let r = evaluate_foundation(&FoundationInput {
            length_ft: 5.0,
            width_ft: 5.0,
            thickness_in: 12.0,
            allowable_pressure_psf: 3000.0,
            loads,
        })
        .unwrap();
        assert!(r.bearing_ratio > 0.0);
        assert!(r.service_load_kips > 30.0);
    }
}
