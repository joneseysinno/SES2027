//! Rectangular concrete beam, and a lintel as that beam with opening loads.
//!
//! ACI 318-19. Math is [`ses_concrete::check_beam`]. A lintel in a special
//! wall stays on `concrete.special_shearwall`.

mod describe;
pub mod page;
pub mod work;

pub use describe::{schema, views};
use serde_json::Value;
use ses_calc::{Governing, Inputs, LinkField, Method, MethodVersion, Outcome, Port, PortKind};
use ses_check::CalcError;
pub use ses_concrete::{ConcreteBeamInput, ConcreteBeamResult, check_beam};

pub const ID: &str = "concrete.beam";

const LINKS: &[LinkField] = &[
    LinkField::new("/fc", "f′c", "concrete.fc", "psi"),
    LinkField::new("/fy", "fy", "rebar.fy", "psi"),
];

pub struct ConcreteBeamCalc;

impl Method for ConcreteBeamCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Concrete beam"
    }

    fn description(&self) -> &'static str {
        "ACI 318-19 rectangular beam, simply supported and singly reinforced. A lintel is the same section under bearing, wall weight, and arching. A deep member is flagged for strut-and-tie."
    }

    fn version(&self) -> MethodVersion {
        // 2.0.0 (2026-12-15): the governing strength row (1.4D included) and
        // the service row come from the code library in the project's ASCE 7
        // edition (7-22 snow: 1.0S, 0.3S).
        MethodVersion::new(2, 0, 0)
    }

    fn ports(&self) -> &'static [Port] {
        const PORTS: &[Port] = &[
            Port::CRITERIA,
            Port::optional("diaphragm", PortKind::Json, "Wood diaphragm"),
        ];
        PORTS
    }

    fn links(&self) -> &'static [LinkField] {
        LINKS
    }

    fn blank(&self) -> Value {
        serde_json::to_value(ConcreteBeamInput::default())
            .unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let mut input: ConcreteBeamInput = inputs.parse()?;
        if let Some(k) = ses_criteria::bound_asce7(&inputs) {
            input.asce7 = k;
        }
        if let Some(loads) = input.uniform_loads.as_mut() {
            refresh_typed(loads, &inputs);
        }
        let result = check_beam(&input).map_err(CalcError::Invalid)?;
        let gov = governing(&result);
        let passes = gov.iter().all(|g| g.ok);
        Ok(Outcome::of(&result)?.governing(gov).passes(passes))
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(describe::schema())
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        describe::views_value(input)
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, _outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        let i: ConcreteBeamInput = serde_json::from_value(input.clone()).ok()?;
        Some(page::kernels(&i))
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        work::work(input, outcome)
    }
}

fn refresh_typed(loads: &mut [ses_calc::loads::TypedLoad], inputs: &Inputs<'_>) {
    let criteria = inputs
        .port::<ses_criteria::DesignCriteria>("criteria")
        .unwrap_or_default();
    let docs = inputs
        .bound
        .get("diaphragms")
        .or(inputs.bound.get("diaphragm"));
    ses_criteria::loads::refresh_loads(loads, &criteria, docs);
}

pub fn governing(r: &ConcreteBeamResult) -> Vec<Governing> {
    let flex_ok = r.strain_ok && !r.deep && r.flexure_ratio <= 1.0 && r.phi_mn_kip_ft > 0.0;
    vec![
        Governing::new("Flexure", r.flexure_ratio, flex_ok),
        Governing::new("Shear", r.shear_ratio, r.shear_ok && !r.deep),
        Governing::ratio("Minimum steel", r.steel_ratio),
        Governing::ratio("Tensile strain", r.strain_ratio),
        Governing::ratio("Deflection", r.deflection_ratio),
        Governing::ratio("Deep beam", r.deep_ratio),
    ]
}
