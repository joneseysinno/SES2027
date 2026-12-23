//! Reinforced concrete column: ACI 318-19 strength design, tied or spiral,
//! rectangular or round. Slenderness by moment magnification, a P–M
//! interaction diagram by strain compatibility, shear, and detailing. Math
//! is [`ses_concrete::column::check_column`]; the optimizer is
//! [`ses_concrete::column::optimize`].

mod describe;
pub mod page;
pub mod work;

pub use describe::{GOVERNING, interaction_view, schema, section_view, views};
use serde_json::{Value, json};
use ses_calc::{Governing, Inputs, LinkField, Method, MethodVersion, Outcome, Pass, Port, PortKind};
use ses_check::CalcError;
pub use ses_concrete::column::{
    ConcreteColumnInput, ConcreteColumnOption, ConcreteColumnPick, ConcreteColumnResult, Shape,
    Transverse, check_and_optimize, check_column, optimize, size_options,
};

pub const ID: &str = "concrete.column";

const LINKS: &[LinkField] = &[
    LinkField::new("/fc", "f′c", "concrete.fc", "psi"),
    LinkField::new("/fy", "fy", "rebar.fy", "psi"),
];

/// The inputs that name a section and its steel.
pub const CHOICE: &[&str] = &[
    "/shape", "/b_in", "/h_in", "/dia_in", "/bar", "/bars_b", "/bars_h", "/bars_round", "/tie", "/tie_spacing_in",
];

/// The [`CHOICE`] fields a column of each shape uses.
fn used(input: &Value) -> Vec<&'static str> {
    match input.pointer("/shape").and_then(Value::as_str) {
        Some("rect") => vec!["/shape", "/b_in", "/h_in", "/bar", "/bars_b", "/bars_h", "/tie", "/tie_spacing_in"],
        Some("round") => vec!["/shape", "/dia_in", "/bar", "/bars_round", "/tie", "/tie_spacing_in"],
        _ => CHOICE.to_vec(),
    }
}

pub struct ConcreteColumnCalc;

impl Method for ConcreteColumnCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Concrete column"
    }

    fn description(&self) -> &'static str {
        "ACI 318-19 column, tied or spiral, rectangular or round. Every Table 5.3.1 combination, slenderness by moment magnification (nonsway or sway) with the minimum moment, a P–M interaction diagram by strain compatibility about each axis, shear with the axial load, and the 1% to 8% steel, bar spacing, tie and spiral rules. The optimizer gives the smallest section with the least steel beside yours."
    }

    fn version(&self) -> MethodVersion {
        // 2.0.0 (2026-12-15): strength rows are the project's ASCE 7 2.3.1 and
        // 2.3.6 from the code library, not ACI Table 5.3.1's 7-16 copy (7-22
        // snow: 1.0S, 0.3S, 0.15S).
        MethodVersion::new(2, 0, 0)
    }

    fn ports(&self) -> &'static [Port] {
        const PORTS: &[Port] = &[Port::CRITERIA, Port::optional("diaphragm", PortKind::Json, "Wood diaphragm")];
        PORTS
    }

    fn links(&self) -> &'static [LinkField] {
        LINKS
    }

    /// Its loads at the base, unfactored, for the footing below.
    fn passes(&self) -> &'static [Pass] {
        const P: &[Pass] = &[Pass::new("force", "/link", PortKind::CaseLoads)];
        P
    }

    fn blank(&self) -> Value {
        serde_json::to_value(ConcreteColumnInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let mut input: ConcreteColumnInput = inputs.parse()?;
        if let Some(k) = ses_criteria::bound_asce7(&inputs) {
            input.asce7 = k;
        }
        crate::wood_column::refresh(&mut input.areas, &inputs);
        crate::wood_column::refresh(&mut input.axial, &inputs);
        let result = check_and_optimize(&input).map_err(CalcError::Invalid)?;
        let gov = governing(&result);
        Ok(Outcome::of(&result)?.governing(gov).passes(result.passes))
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(describe::schema())
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        describe::views_value(input)
    }

    /// A section is a choice, so a sheet can offer others (ADR 0079, 0130).
    fn choice_fields(&self) -> &'static [&'static str] {
        CHOICE
    }

    fn choice(&self, input: &Value) -> Value {
        ses_calc::pick_fields(input, &used(input))
    }

    fn chosen_label(&self, _input: &Value, outcome: &Outcome) -> Option<String> {
        outcome.result.pointer("/section/label").and_then(Value::as_str).map(str::to_string)
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        work::work(input, outcome)
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, _outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        let i: ses_concrete::column::ConcreteColumnInput = serde_json::from_value(input.clone()).ok()?;
        Some(page::kernels(&i))
    }

    /// A spiral column is round in practice; ties take #3 at 12 in to start.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        ses_calc::schema::set(input, path, value.clone());
        if path == "/transverse" && value.as_str() == Some("spiral") {
            ses_calc::schema::set(input, "/shape", json!("round"));
            ses_calc::schema::set(input, "/tie_spacing_in", json!(2.5));
        }
        if path == "/transverse" && value.as_str() == Some("ties") {
            ses_calc::schema::set(input, "/tie_spacing_in", json!(12.0));
        }
    }
}

pub fn governing(r: &ConcreteColumnResult) -> Vec<Governing> {
    r.items.iter().map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0)).collect()
}
