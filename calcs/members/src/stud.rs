//! Wall stud: one sawn stud in a bearing wall, axial load from above and
//! out-of-plane wind (NDS, ASD). The check a wall type's stud role names.
//! Drafting feeds `/height_ft` from the stud's height.

use serde_json::Value;
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};
use ses_check::CalcError;
use ses_wood::stud::{StudInput, check_stud};

pub mod page;

pub const ID: &str = "wall_stud";

pub struct WallStudCalc;

impl Method for WallStudCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Wall stud"
    }

    fn description(&self) -> &'static str {
        "Sawn wall stud to NDS: axial load from above, out-of-plane wind, bearing on the plate and wind deflection, with the tallest height that passes."
    }

    /// The project's design criteria pick the ASCE 7 edition of the load
    /// combinations.
    fn ports(&self) -> &'static [ses_calc::Port] {
        const PORTS: &[ses_calc::Port] = &[ses_calc::Port::CRITERIA];
        PORTS
    }

    fn version(&self) -> MethodVersion {
        // 2.0.0 (2026-12-15): load combinations from the code library in the
        // project's ASCE 7 edition (7-22 snow: 0.7S, 0.525S).
        MethodVersion::new(2, 0, 0)
    }

    fn blank(&self) -> Value {
        serde_json::to_value(StudInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let mut input: StudInput = inputs.parse()?;
        if let Some(k) = ses_criteria::bound_asce7(&inputs) {
            input.asce7 = k;
        }
        let r = check_stud(&input).map_err(CalcError::Invalid)?;
        let gov = r
            .items
            .iter()
            .map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0))
            .collect();
        Ok(Outcome::of(&r)?.governing(gov))
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        let i: StudInput = serde_json::from_value(input.clone()).ok()?;
        let r: ses_wood::stud::StudCheck = serde_json::from_value(outcome.result.clone()).ok()?;
        Some(page::kernels(&i, &r))
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        match (serde_json::from_value::<StudInput>(input.clone()), serde_json::from_value::<ses_wood::stud::StudCheck>(outcome.result.clone())) {
            (Ok(i), Ok(r)) => crate::framing_work::stud::work(&i, &r),
            _ => ses_calc::work::Work::from_result(&outcome.result),
        }
    }
}
