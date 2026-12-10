//! Wall stud: one sawn stud in a bearing wall, axial load from above and
//! out-of-plane wind (NDS, ASD). The check a wall type's stud role names.
//! Drafting feeds `/height_ft` from the stud's height.

use serde_json::Value;
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};
use ses_check::CalcError;
use ses_wood::stud::{StudInput, check_stud};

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

    fn version(&self) -> MethodVersion {
        MethodVersion::new(1, 0, 0)
    }

    fn blank(&self) -> Value {
        serde_json::to_value(StudInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let input: StudInput = inputs.parse()?;
        let r = check_stud(&input).map_err(CalcError::Invalid)?;
        let gov = r
            .items
            .iter()
            .map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0))
            .collect();
        Ok(Outcome::of(&r)?.governing(gov))
    }
}
