//! Wood beam and header: one simple span, NDS (ASD). Built-up 2x plies,
//! glulam, or SCL; tributary floor and roof loads, a wall above, point and
//! partial loads by case. Math is [`ses_wood::beam::check_beam`].
//!
//! A header in a wood wall is this check (building types: the `$header`
//! role is `checked-by wood.beam`).

mod describe;

pub use describe::{GOVERNING, diagrams, elevation, schema, section, views};
use serde_json::{Value, json};
use ses_calc::{Governing, Inputs, LinkField, Method, MethodVersion, Outcome};
use ses_check::CalcError;
pub use ses_wood::beam::{
    MemberKind, SectionPick, SizeOption, WoodBeamInput, WoodBeamResult, check_beam, size_options,
};

pub const ID: &str = "wood.beam";

const LINKS: &[LinkField] = &[
    LinkField::new("/floor_dead_psf", "Floor dead", "load.dead", "psf"),
    LinkField::new("/floor_live_psf", "Floor live", "load.live", "psf"),
    LinkField::new("/roof_dead_psf", "Roof dead", "load.dead", "psf").manual(),
    LinkField::new("/roof_snow_psf", "Roof snow", "load.snow", "psf"),
    LinkField::new("/roof_live_psf", "Roof live", "load.roof_live", "psf"),
];

pub struct WoodBeamCalc;

impl Method for WoodBeamCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Wood beam / header"
    }

    fn description(&self) -> &'static str {
        "NDS (ASD) simple-span wood beam or header: 2x plies, glulam, LVL, PSL, or LSL. Bending with CL and size or volume factors, shear at d, bearing on the beam and the studs below, live and total deflection. Each ASD combination gets its own load duration factor. A sizing table lists the lightest sections that work."
    }

    fn version(&self) -> MethodVersion {
        MethodVersion::new(1, 0, 0)
    }

    fn links(&self) -> &'static [LinkField] {
        LINKS
    }

    fn blank(&self) -> Value {
        serde_json::to_value(WoodBeamInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let input: WoodBeamInput = inputs.parse()?;
        let result = check_beam(&input).map_err(CalcError::Invalid)?;
        let gov = governing(&result);
        Ok(Outcome::of(&result)?.governing(gov).passes(result.passes))
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(describe::schema())
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        describe::views_value(input)
    }

    /// Picking an SCL product sets its usual ply: PSL is one 3.5 in ply,
    /// LVL and LSL 1.75 in plies.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        ses_calc::schema::set(input, path, value.clone());
        if path == "/scl"
            && let Some(key) = value.as_str()
        {
            if key.starts_with("psl") {
                ses_calc::schema::set(input, "/ply_width_in", json!(3.5));
                ses_calc::schema::set(input, "/plies", json!(1.0));
            } else {
                ses_calc::schema::set(input, "/ply_width_in", json!(1.75));
            }
        }
    }
}

pub fn governing(r: &WoodBeamResult) -> Vec<Governing> {
    r.items.iter().map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0)).collect()
}
