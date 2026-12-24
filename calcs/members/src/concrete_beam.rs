//! Rectangular concrete beam, and a lintel as that beam with opening loads.
//!
//! ACI 318-19. Math is [`ses_concrete::check_beam`]. A lintel in a special
//! wall stays on `concrete.special_shearwall`.

mod describe;
mod inputs;
pub mod page;
pub mod work;

pub use describe::views;
pub use inputs::schema;
use serde_json::Value;
use ses_calc::{Governing, Inputs, LinkField, Method, MethodVersion, Outcome, Port, PortKind};
use ses_calc::exprs::Derived;
use ses_calc::schema::InUse;
use ses_check::{CalcError, LoadCase};
use ses_concrete::beam::own::assumed;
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
        // 2.1.0 (2026-12-23): every factor, property and limit the check
        // works with is an input, and so is the beam's own weight. Left
        // alone, no number changes (ADR 0138).
        // 2.2.0 (2026-12-24): the end reaction by case, for the sheet below
        // it, and gives it to other sheets (ADR 0170).
        MethodVersion::new(2, 2, 0)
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

    /// Its end reaction by case, unfactored, and its strength demands. A
    /// lintel that arches has no reaction to give: the load over the arch
    /// reaches the jambs beside it.
    fn gives(&self, input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        if let Some(end) = result.get("end_lb").and_then(|v| serde_json::from_value::<[f64; 4]>(v.clone()).ok()) {
            let on = |p: &str| input.pointer(p).and_then(Value::as_bool).unwrap_or_default();
            let group = if on("/lintel") || on("/own_weight") { "Each end, own weight in" } else { "Each end, own weight not in" };
            let cases = [LoadCase::Dead, LoadCase::Live, LoadCase::RoofLive, LoadCase::Snow];
            g.row(&cases.into_iter().zip(end).collect::<Vec<_>>(), "end", group, "lb");
        }
        g.read(result, "/mu_kip_ft", "moment", "Midspan", "Factored moment Mu", "kip-ft");
        g.read(result, "/vu_kip", "shear", "Critical section", "Factored shear Vu", "kips");
        g.list()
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
        Some(schema())
    }

    fn in_use(&self, input: &Value) -> Vec<InUse> {
        facts(input).0
    }

    /// The effective depth, the clear span and Es, for expressions.
    fn derived(&self, input: &Value) -> Vec<Derived> {
        facts(input).1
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

/// What each blank box means, and what the sheet works out.
fn facts(input: &Value) -> (Vec<InUse>, Vec<Derived>) {
    type Facts = (Vec<InUse>, Vec<Derived>);
    thread_local!(static LAST: ses_calc::recent::Recent<Facts> = const { ses_calc::recent::Recent::new() });
    LAST.with(|l| {
        l.get(input, || {
            let Ok(i) = serde_json::from_value::<ConcreteBeamInput>(input.clone()) else { return Facts::default() };
            let mut derived = Vec::new();
            if let Ok(r) = check_beam(&i) {
                const AT: &[&str] = &["/span_ft", "/lintel", "/bearing_in"];
                derived.push(Derived::new("Lclear", "Clear span", "in", r.clear_in, AT));
                derived.push(Derived::new("As", "Tension steel", "in²", r.as_in2, &["/bar", "/bar_count"]));
            }
            (crate::own_inputs::in_use(assumed(&i), &[]), derived)
        })
    })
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
