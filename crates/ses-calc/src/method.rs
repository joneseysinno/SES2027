use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_check::CalcError;

use crate::outcome::Outcome;
use crate::port::{LinkField, LinkFieldInfo, Port, PortInfo};
use crate::version::MethodVersion;

/// Everything a method is evaluated with: its own literal inputs and the
/// values bound to its ports (by port name).
#[derive(Debug, Clone, Copy)]
pub struct Inputs<'a> {
    pub value: &'a Value,
    pub bound: &'a BTreeMap<String, Value>,
}

impl<'a> Inputs<'a> {
    pub fn new(value: &'a Value, bound: &'a BTreeMap<String, Value>) -> Self {
        Self { value, bound }
    }

    /// The literal inputs as the method's typed input struct.
    pub fn parse<T: DeserializeOwned>(&self) -> Result<T, CalcError> {
        serde_json::from_value(self.value.clone())
            .map_err(|e| CalcError::Invalid(format!("inputs could not be read: {e}")))
    }

    /// The value bound to `port`, or the type's default when nothing is
    /// bound (an optional port).
    pub fn port<T: DeserializeOwned + Default>(&self, port: &str) -> Result<T, CalcError> {
        match self.bound.get(port) {
            None | Some(Value::Null) => Ok(T::default()),
            Some(v) => serde_json::from_value(v.clone())
                .map_err(|e| CalcError::Invalid(format!("'{port}' could not be read: {e}"))),
        }
    }
}

/// The values of `input` at `paths`, keyed by name (the path without its
/// slash); a path that is not there is left out.
pub fn pick_fields(input: &Value, paths: &[&str]) -> Value {
    let mut out = serde_json::Map::new();
    for path in paths {
        if let Some(x) = input.pointer(path) {
            out.insert(path.trim_start_matches('/').to_string(), x.clone());
        }
    }
    Value::Object(out)
}

/// A calculator: a pure, versioned function from inputs to an [`Outcome`].
///
/// Ids are permanent: stored calculations name them. Existing ids keep
/// their original spelling (`retaining_wall`); new ones are dotted by code
/// family (`steel.beam`).
pub trait Method: Send + Sync {
    fn id(&self) -> &str;
    fn version(&self) -> MethodVersion;
    fn name(&self) -> &str;
    fn description(&self) -> &str;

    /// Slots other graph nodes can feed. Most methods take the project's
    /// design criteria ([`Port::CRITERIA`]).
    fn ports(&self) -> &'static [Port] {
        &[]
    }

    /// What this method passes on along flows (a support reaction, the
    /// load a post takes down). Most methods pass nothing on.
    fn passes(&self) -> &'static [crate::Pass] {
        &[]
    }

    /// The results other sheets of the project may use, by name
    /// ([`crate::gives`]). `result` may have been kept by an older minor
    /// version: leave out what is not in it.
    fn gives(&self, _input: &Value, _result: &Value) -> Vec<crate::Give> {
        Vec::new()
    }

    /// Inputs that may be linked to shared values (design criteria) instead
    /// of typed in. See [`LinkField`].
    fn links(&self) -> &'static [LinkField] {
        &[]
    }

    /// Why a sheet of this method cannot be issued, in words for the
    /// engineer. `None`: it can.
    fn not_for_issue(&self) -> Option<String> {
        None
    }

    /// Starting inputs for a new calculation.
    fn blank(&self) -> Value;

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError>;

    /// Bring inputs saved by an older version up to this one. Called only
    /// when `from < self.version()`. Write one small step per version that
    /// changed the input shape, and test each.
    fn migrate(&self, _from: MethodVersion, input: Value) -> Result<Value, CalcError> {
        Ok(input)
    }

    /// Bring the expressions kept beside the inputs (by input path) along
    /// when [`Method::migrate`] moves an input to another path. `input` is
    /// as it was saved, before `migrate`.
    fn migrate_exprs(&self, _from: MethodVersion, _input: &Value, exprs: crate::exprs::Exprs) -> crate::exprs::Exprs {
        exprs
    }

    /// Where a number read from the drawing goes (`feed /opening_ft span`
    /// in a type or prototype). The default writes it at `path`; a method
    /// whose inputs moved keeps the old address working here, because
    /// addresses are stored on edges.
    fn fill(&self, input: &mut Value, path: &str, value: Value) -> bool {
        crate::schema::set(input, path, value)
    }

    /// Evaluate with literal inputs and `(port, value)` bindings. A
    /// convenience for tests and live previews.
    fn run(&self, input: &Value, bound: &[(&str, Value)]) -> Result<Outcome, CalcError> {
        let bound: BTreeMap<String, Value> =
            bound.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        self.evaluate(Inputs::new(input, &bound))
    }

    /// What each input is, for generated forms and reports. `None` means
    /// the method has only a hand-built screen.
    fn schema(&self) -> Option<crate::Schema> {
        None
    }

    /// The value the method works with for each optional input left blank,
    /// and where it comes from (a table value, a span). The form shows it
    /// grey in the empty box, so an assumption is seen before it is
    /// changed. Called on every edit: cheap, and never fails.
    fn in_use(&self, _input: &Value) -> Vec<crate::schema::InUse> {
        Vec::new()
    }

    /// Numbers the method works out that expressions may name: the design
    /// span `L`, the section's `b` and `d`. Called on every edit: cheap,
    /// and leaves out what cannot be worked yet.
    fn derived(&self, _input: &Value) -> Vec<crate::exprs::Derived> {
        Vec::new()
    }

    /// A drawing of `input`, for methods whose schema says `sketch: true`.
    /// Called on every edit, so keep it cheap and never fail: draw what can
    /// be drawn and add a warning for the rest.
    fn sketch(&self, _input: &Value) -> Option<crate::Sketch> {
        None
    }

    /// Named pictures of `input` (plan, free body diagram, a section), each
    /// shown inside the form group whose `view` names it. Like `sketch`:
    /// cheap, never fails, draws what it can.
    fn views(&self, _input: &Value) -> Vec<crate::sketch::View> {
        Vec::new()
    }

    /// The inputs that together say what a sheet chose: a section, a
    /// product, a size (ADR 0079). An *alternate* is another value for
    /// exactly these, offered beside the sheet's own choice (a contractor
    /// option on the schedule). Empty: the method offers no alternates and
    /// has no schedule.
    fn choice_fields(&self) -> &'static [&'static str] {
        &[]
    }

    /// The choice `input` makes: the values of [`Self::choice_fields`] that
    /// matter for it, by name. A method whose fields depend on each other
    /// leaves out the ones its choice does not use (a glulam has no plies),
    /// so one member is always one value: two choices are the same exactly
    /// when these are equal.
    fn choice(&self, input: &Value) -> Value {
        pick_fields(input, self.choice_fields())
    }

    /// `input` with `choice` (from [`Self::choice`]) written over it.
    fn with_choice(&self, input: &Value, choice: &Value) -> Value {
        let mut v = input.clone();
        for path in self.choice_fields() {
            if let Some(x) = choice.pointer(path) {
                crate::schema::set(&mut v, path, x.clone());
            }
        }
        v
    }

    /// `inputs` with what the sheet takes from its project's criteria
    /// written in it (its wood), when that is not what it holds already.
    /// The store keeps the answer, so a stored input is always what was
    /// checked. `None`: nothing to change.
    fn from_project(&self, _inputs: Inputs<'_>) -> Option<Value> {
        None
    }

    /// A blank new sheet with its project's starting values written on it
    /// (deflection limits, spacings, dead loads). Asked once, when the
    /// sheet is made; afterwards they are the sheet's own. `None`: nothing
    /// to change.
    fn starts_in_project(&self, _inputs: Inputs<'_>) -> Option<Value> {
        None
    }

    /// The fields [`Self::starts_in_project`] writes. A sheet where only
    /// these differ from [`Self::blank`], and nobody typed them, is still
    /// the example.
    fn start_fields(&self) -> &'static [&'static str] {
        &[]
    }

    /// `inputs` with the size the sheet picks for itself, when that is not
    /// the one on it: a beam follows its sizing table until an engineer
    /// keeps a section or types one. `tries` is what the sheet's table
    /// tries, or `None` for the usual ones. `None`: nothing to change.
    fn follow(&self, _inputs: Inputs<'_>, _tries: Option<&[Value]>) -> Option<Value> {
        None
    }

    /// How a schedule names what `outcome` chose ("3-1/2 x 11-7/8 LVL").
    fn chosen_label(&self, _input: &Value, _outcome: &Outcome) -> Option<String> {
        None
    }

    /// The worked steps, their pictures and the key results of one run, for
    /// the three result levels (summary, intermediate, detailed; ADR 0078).
    /// The default reads the steps a result stores under `steps` and has no
    /// pictures: a method overrides it to draw each step.
    fn work(&self, _input: &Value, outcome: &Outcome) -> crate::work::Work {
        crate::work::Work::from_result(&outcome.result)
    }

    /// The page as a bigraph: pods holding values and the compute nodes
    /// that make them (ADR 0100). Built from a stored result, so it never
    /// changes a number. `None`: the method does not describe its page yet,
    /// and the node editor shows the calc as one card.
    fn page(&self, _input: &Value, _outcome: &Outcome) -> Option<crate::page::Page> {
        None
    }

    /// The Rust inside the page's sealed nodes (ADR 0105), so the page can
    /// run as a graph: from its inputs, wave by wave. A method that has a
    /// page must have these; the page run must give every number again.
    fn kernels(&self, _input: &Value, _outcome: &Outcome) -> Option<crate::evaluate::Kernels> {
        None
    }

    /// Apply one field edit from a generated form. The default writes the
    /// value at `path`; a method overrides it when an edit implies others
    /// (switching wall type changes the usual earth pressure; editing a soil
    /// value marks it as hand-entered).
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        crate::schema::set(input, path, value);
    }

    fn info(&self) -> MethodInfo {
        MethodInfo {
            id: self.id().to_string(),
            name: self.name().to_string(),
            description: self.description().to_string(),
            version: self.version(),
            ports: self.ports().iter().map(PortInfo::from).collect(),
            links: self.links().iter().map(LinkFieldInfo::from).collect(),
            has_schema: self.schema().is_some(),
        }
    }
}

/// What a client needs to list and label methods. Grouping, icons and which
/// screen opens a method belong to each suite's UI, not here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MethodInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: MethodVersion,
    #[serde(default)]
    pub ports: Vec<PortInfo>,
    /// Inputs that can be linked to shared values.
    #[serde(default)]
    pub links: Vec<LinkFieldInfo>,
    /// `GET /api/calc/methods/{id}/schema` describes its inputs.
    #[serde(default)]
    pub has_schema: bool,
}
