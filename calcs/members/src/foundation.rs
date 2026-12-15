//! Foundation member: bearing via ses-soil, footing flexure via ses-concrete.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_check::{CalcError, CaseLoads, Check, Step, aci, asce};
use ses_concrete::{phi_mn_rect, phi_vc_one_way, Bar, RectSection};
use ses_soil::{BearingInput, evaluate_bearing};

use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};

pub const ID: &str = "foundation";
/// 2 (2026-12-15): load combinations from the code library in the
/// project's ASCE 7 edition, every row (was 1.2D + 1.6L only).
pub const VERSION: u32 = 2;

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
    /// ASCE 7 edition key of the load combinations (`asce-7-22`): the
    /// project's. Empty means the SES default.
    #[serde(default)]
    pub asce7: String,
}

impl Default for FoundationInput {
    fn default() -> Self {
        Self {
            length_ft: 4.0,
            width_ft: 4.0,
            thickness_in: 12.0,
            allowable_pressure_psf: 3000.0,
            loads: CaseLoads::default(),
            asce7: String::new(),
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

    // The project's ASCE 7 rows from the code library: bearing is an
    // allowable check, so the governing 2.4.1 row; flexure and shear the
    // governing 2.3.1 row.
    use ses_codes::combos::{Loads, Set, governing};
    let loads = Loads::axial(&input.loads);
    let asd = governing(&input.asce7, Set::Asd, &loads).map_err(CalcError::Invalid)?;
    let lrfd = governing(&input.asce7, Set::Strength, &loads).map_err(CalcError::Invalid)?;
    let p_lb = asd.apply(&loads);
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
    let qu = lrfd.apply(&loads) / (input.length_ft * input.width_ft); // psf, net of footing weight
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
            refs: vec![asce("2.4.1", "Allowable stress load combinations")],
            formula: "q = P / A ≤ q_allow".into(),
            subst: format!(
                "{}: P = {:.1} kips; A = {:.1} sf",
                asd.name(),
                bearing.total_load_kips, bearing.area_sf
            ),
            result: format!("{:.0} psf (ratio {:.2})", bearing.applied_pressure_psf, bearing.demand_capacity_ratio),
            check: Some(Check {
                ok: bearing.passes,
                text: format!("q / q_allow = {:.2}", bearing.demand_capacity_ratio),
                ratio: Some(bearing.demand_capacity_ratio),
            }),
            note: format!("Governing service row {} of the linked column's loads.", asd.cite),
        },
        Step {
            n: "2".into(),
            title: "Footing flexure φMn".into(),
            refs: vec![asce("2.3.1", "Strength load combinations"), aci("13.3", "Shallow foundations"), aci("22.2", "Flexural strength")],
            formula: "M_u = q_u ℓ² / 2".into(),
            subst: format!("{}: q_u = {qu:.0} psf; ℓ = {cantilever_ft:.2} ft; M_u = {mu:.0} lb-ft/ft", lrfd.name()),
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

    /// The project's design criteria pick the ASCE 7 edition of the load
    /// combinations.
    fn ports(&self) -> &'static [ses_calc::Port] {
        const PORTS: &[ses_calc::Port] = &[ses_calc::Port::CRITERIA];
        PORTS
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
        let mut parsed: FoundationInput = inputs.parse()?;
        if let Some(k) = ses_criteria::bound_asce7(&inputs) {
            parsed.asce7 = k;
        }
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
    use ses_check::{CaseLoad, LoadCase};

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
            asce7: String::new(),
        })
        .unwrap();
        assert!(r.bearing_ratio > 0.0);
        assert!(r.service_load_kips > 30.0);
    }
}
