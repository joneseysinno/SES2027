//! Column member: reads unfactored case loads from framing members.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_cfs::ColdFormed;
use ses_check::{
    CalcError, CaseLoad, CaseLoads, ColumnDemand, ColumnMaterial, ColumnOption, LoadCase,
};
use ses_concrete::Concrete;
use ses_steel::Steel;
use ses_wood::Wood;

use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};

pub mod page;

pub const ID: &str = "column";
/// 2 (2026-12-15): load combinations from the code library in the
/// project's ASCE 7 edition, every row (was 1.2D + 1.6L only).
pub const VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnInput {
    /// Unbraced length, ft.
    pub length_ft: f64,
    /// Unfactored case loads from beams / tributary (axial in lb).
    #[serde(default)]
    pub loads: CaseLoads,
    /// Optional extra dead load from the column's own tributary, lb.
    #[serde(default)]
    pub extra_dead_lb: f64,
    /// ASCE 7 edition key of the load combinations (`asce-7-22`): the
    /// project's. Empty means the SES default.
    #[serde(default)]
    pub asce7: String,
}

impl Default for ColumnInput {
    fn default() -> Self {
        Self {
            length_ft: 10.0,
            loads: CaseLoads::new(vec![
                CaseLoad::new(LoadCase::Dead, 5_000.0, 0.0, 0.0),
                CaseLoad::new(LoadCase::Live, 8_000.0, 0.0, 0.0),
            ]),
            extra_dead_lb: 0.0,
            asce7: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnResult {
    pub demand: ColumnDemand,
    pub options: Vec<ColumnOption>,
    pub assumptions: Vec<String>,
}

/// Every material's options for one demand.
pub fn column_options(demand: &ColumnDemand) -> Vec<ColumnOption> {
    let mut options = Vec::new();
    options.extend(Concrete.design_column(demand));
    options.extend(Wood.design_column(demand));
    options.extend(Steel.design_column(demand));
    options.extend(ColdFormed.design_column(demand));
    options
}

pub fn evaluate_column(input: &ColumnInput) -> Result<ColumnResult, CalcError> {
    if !(input.length_ft.is_finite() && input.length_ft > 0.0) {
        return Err(CalcError::Invalid(
            "Column length must be greater than zero".into(),
        ));
    }
    let mut loads = input.loads.clone();
    if input.extra_dead_lb != 0.0 {
        loads.push(CaseLoad::new(
            LoadCase::Dead,
            input.extra_dead_lb,
            0.0,
            0.0,
        ));
    }
    let demand = ColumnDemand {
        length_ft: input.length_ft,
        loads,
        asce7: input.asce7.clone(),
    };

    let options = column_options(&demand);

    Ok(ColumnResult {
        demand,
        options,
        assumptions: vec![
            "Incoming loads are unfactored case loads from linked members.".into(),
            "Each material applies its own combinations and member parameters (e.g. wood Cp vs beam CL).".into(),
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
        ],
    })
}

pub struct ColumnCalc;

impl Method for ColumnCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Column"
    }

    fn description(&self) -> &'static str {
        "Column from unfactored linked loads, with concrete, wood, and steel options."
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

    /// The load it passes on along a force flow, unfactored.
    fn passes(&self) -> &'static [ses_calc::Pass] {
        const P: &[ses_calc::Pass] = &[ses_calc::Pass::new("force", "/demand/loads", ses_calc::PortKind::CaseLoads)];
        P
    }

    fn blank(&self) -> Value {
        serde_json::to_value(ColumnInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let mut parsed: ColumnInput = inputs.parse()?;
        if let Some(k) = ses_criteria::bound_asce7(&inputs) {
            parsed.asce7 = k;
        }
        let result = evaluate_column(&parsed)?;
        // One ratio per material option.
        let gov = result
            .options
            .iter()
            .map(|o| Governing::new(o.option.material.label(), o.option.ratio, o.option.passes))
            .collect();
        Ok(Outcome::of(&result)?.governing(gov))
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, _outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        let i: ColumnInput = serde_json::from_value(input.clone()).ok()?;
        Some(page::kernels(&i))
    }

    fn work(&self, _input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        match serde_json::from_value::<ColumnResult>(outcome.result.clone()) {
            Ok(r) => {
                let opts: Vec<_> = r.options.iter().map(|o| &o.option).collect();
                let mut w = crate::framing_work::options::column_work(&r.demand, &opts);
                w.key = r.options.iter().map(|o| (format!("{} {}", o.option.material.label(), o.option.section), format!("{:.0}%", o.option.ratio * 100.0))).take(ses_calc::work::SUMMARY_KEY_ROWS).collect();
                w
            }
            Err(_) => ses_calc::work::Work::from_result(&outcome.result),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beam::{BeamInput, evaluate_beam};
    use ses_check::MaterialId;

    #[test]
    fn reads_beam_link() {
        let beam = evaluate_beam(&BeamInput {
            span_ft: 12.0,
            tributary_ft: 1.0,
            dead: 200.0,
            live: 300.0,
            snow: 0.0,
            roof_live: 0.0,
            unbraced_ft: 0.0,
            line_loads: true,
            asce7: String::new(),
        })
        .unwrap();
        let col = evaluate_column(&ColumnInput {
            length_ft: 10.0,
            loads: beam.link,
            extra_dead_lb: 0.0,
            asce7: String::new(),
        })
        .unwrap();
        assert!(col.options.iter().any(|o| o.option.material == MaterialId::Wood));
        assert!(col.options.iter().any(|o| o.option.material == MaterialId::Concrete));
        // Dead reaction 200*12/2 = 1200, not factored
        assert!((col.demand.loads.axial(LoadCase::Dead) - 1200.0).abs() < 1e-6);
    }
}
