//! Wood connections: NDS (ASD) fasteners worked out, and makers' connectors
//! at their tested loads, for the forces the other sheets hand over. Math
//! is [`ses_wood::connection`]; the maker tables are `ses_hardware`.

mod describe;
mod inputs;
mod opened;
pub mod page;
pub mod work;

pub use describe::{joint, modes, views};
pub use inputs::schema;
use serde_json::{Value, json};
use ses_calc::schema::InUse;
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome, Port};
use ses_check::CalcError;
pub use ses_wood::connection::{
    CHECKS, ConnOption, ConnectionInput, ConnectionResult, Fastener, Kind, Layout, check, size_options,
};
use ses_wood::connection::own::assumed;

pub const ID: &str = "wood.connection";

/// The inputs that say what holds the joint.
pub const CHOICE: &[&str] = &[
    "/kind", "/model", "/count", "/fastener", "/nail", "/screw", "/lag", "/bolt", "/length_in", "/rows", "/per_row", "/spacing_in",
];

/// The [`CHOICE`] fields a joint of each kind uses.
fn used(i: &ConnectionInput) -> Vec<&'static str> {
    let mut out = vec!["/kind"];
    if i.kind != Kind::Fasteners {
        out.push("/model");
        out.push(if i.kind == Kind::Angle && i.layout == Layout::Line { "/spacing_in" } else { "/count" });
        return out;
    }
    out.push("/fastener");
    match i.fastener {
        Fastener::Nail => out.push("/nail"),
        Fastener::WoodScrew => out.extend(["/screw", "/length_in"]),
        Fastener::Lag => out.extend(["/lag", "/length_in"]),
        Fastener::Bolt => out.push("/bolt"),
    }
    out.push("/rows");
    out.push(if i.layout == Layout::Line { "/spacing_in" } else { "/per_row" });
    out
}

pub struct ConnectionCalc;

impl Method for ConnectionCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Wood connection"
    }

    fn description(&self) -> &'static str {
        "Wood connections (NDS, ASD): nails, wood screws, lag screws and bolts by the yield limit equations, withdrawal, head pull-through and both together; and hangers, strap ties, framing angles, post bases and post caps at the maker's loads for a model that fits. Each ASD combination gets its own CD. The sizing list gives the fewest or lightest that hold."
    }

    fn version(&self) -> MethodVersion {
        // 1.1.0 (2026-12-24): gives its forces and capacities (ADR 0170).
        MethodVersion::new(1, 1, 0)
    }

    fn ports(&self) -> &'static [Port] {
        const PORTS: &[Port] = &[Port::CRITERIA];
        PORTS
    }

    fn blank(&self) -> Value {
        serde_json::to_value(ConnectionInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    /// The forces it carries by case, unfactored, and each check's ASD
    /// demand and capacity.
    fn gives(&self, _input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        let Ok(r) = serde_json::from_value::<ConnectionResult>(result.clone()) else { return g.list() };
        const IDS: [&str; 6] = ["dead", "live", "snow", "roof_live", "wind", "seismic"];
        const WORDS: [&str; 6] = ["Dead", "Live", "Snow", "Roof live", "Wind (1.0W)", "Seismic (1.0E)"];
        for (key, group, row) in [("force", "Force on the joint", &r.main), ("pull", "Pull or uplift on the joint", &r.pull)] {
            for (k, v) in row.iter().enumerate() {
                g.add(format!("{key}/{}", IDS[k]), group, format!("{}, unfactored", WORDS[k]), *v, "lb");
            }
        }
        for i in r.items.iter().filter(|i| i.unit == "lb") {
            g.add(format!("demand/{}", i.name), i.name.as_str(), "Demand, ASD", i.demand, "lb");
            g.add(format!("capacity/{}", i.name), i.name.as_str(), "Capacity, ASD", i.capacity, "lb");
        }
        g.list()
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let mut input: ConnectionInput = inputs.parse()?;
        if let Some(k) = ses_criteria::bound_asce7(&inputs) {
            input.asce7 = k;
        }
        let r = check(&input).map_err(CalcError::Invalid)?;
        Ok(Outcome::of(&r)?.governing(governing(&r)).passes(r.passes))
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(inputs::schema())
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        let i: ConnectionInput = serde_json::from_value(input.clone()).ok()?;
        let r: ConnectionResult = serde_json::from_value(outcome.result.clone()).ok()?;
        Some(page::kernels(&i, &r))
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        views(&serde_json::from_value(input.clone()).unwrap_or_default())
    }

    fn choice_fields(&self) -> &'static [&'static str] {
        CHOICE
    }

    fn choice(&self, input: &Value) -> Value {
        let i: ConnectionInput = serde_json::from_value(input.clone()).unwrap_or_default();
        ses_calc::pick_fields(input, &used(&i))
    }

    fn chosen_label(&self, _input: &Value, outcome: &Outcome) -> Option<String> {
        outcome.result.get("label").and_then(Value::as_str).map(str::to_string)
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        work::work(input, outcome)
    }

    fn in_use(&self, input: &Value) -> Vec<InUse> {
        let Ok(i) = serde_json::from_value::<ConnectionInput>(input.clone()) else { return Vec::new() };
        crate::own_inputs::in_use(assumed(&i), &i.left_out())
    }

    /// A model goes with its kind, and a value of the engineer's with the
    /// joint it was typed for.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        ses_calc::schema::set(input, path, value.clone());
        match path {
            "/kind" => ses_calc::schema::set(input, "/model", json!("")),
            "/fastener" => match value.as_str() {
                Some("wood_screw") => ses_calc::schema::set(input, "/length_in", json!(3.0)),
                Some("lag") => ses_calc::schema::set(input, "/length_in", json!(4.0)),
                _ => false,
            },
            _ => false,
        };
        if let Some(field) = path.strip_prefix("/own/")
            && let Ok(mut i) = serde_json::from_value::<ConnectionInput>(input.clone())
        {
            i.claim(field);
            if let Ok(v) = serde_json::to_value(&i) {
                *input = v;
            }
        }
    }
}

pub fn governing(r: &ConnectionResult) -> Vec<Governing> {
    r.items.iter().map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0)).collect()
}
