//! Floor joist: one repetitive member under a uniform floor load. This is
//! the engineer's calculator behind a floor template's joist check
//! (ADR 0015): drafting frames the floor and shows the same check live,
//! but only engineers change the calculation itself.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};
use ses_check::CalcError;
use ses_wood::joist::{JoistDemand, JoistSection, check_joist};
use ses_wood::section::Nominal;

pub mod page;

pub const ID: &str = "floor_joist";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FloorJoistInput {
    pub demand: JoistDemand,
    pub section: JoistSection,
}

impl Default for FloorJoistInput {
    fn default() -> Self {
        Self { demand: JoistDemand::default(), section: JoistSection::sawn(Nominal::N2x10) }
    }
}

pub struct FloorJoistCalc;

impl Method for FloorJoistCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Floor joist"
    }

    fn description(&self) -> &'static str {
        "Repetitive floor joist (sawn lumber to NDS, or a prefabricated I-joist) for bending, shear and deflection."
    }

    fn version(&self) -> MethodVersion {
        MethodVersion::new(1, 0, 0)
    }

    fn links(&self) -> &'static [ses_calc::LinkField] {
        const LINKS: &[ses_calc::LinkField] = &[
            ses_calc::LinkField::new("/demand/dead_psf", "Dead load", "load.dead", "psf"),
            ses_calc::LinkField::new("/demand/live_psf", "Live load", "load.live", "psf"),
        ];
        LINKS
    }

    fn blank(&self) -> Value {
        serde_json::to_value(FloorJoistInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let input: FloorJoistInput = inputs.parse()?;
        let r = check_joist(&input.demand, &input.section).map_err(CalcError::Invalid)?;
        let gov = r.items.iter().map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0)).collect();
        Ok(Outcome::of(&r)?.governing(gov))
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, _outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        let i: FloorJoistInput = serde_json::from_value(input.clone()).ok()?;
        Some(page::kernels(&i))
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        match (serde_json::from_value::<FloorJoistInput>(input.clone()), serde_json::from_value::<ses_wood::joist::JoistCheck>(outcome.result.clone())) {
            (Ok(i), Ok(r)) => crate::framing_work::joist::work(&i.demand, &r),
            _ => ses_calc::work::Work::from_result(&outcome.result),
        }
    }
}
