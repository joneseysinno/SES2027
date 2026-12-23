//! Wood column / post: NDS (ASD). Solid 4x or timber posts, nailed or
//! bolted built-up 2x columns, glulam, or SCL. Axial load by case from the
//! members above (a force flow), tributary areas, or typed in; bending from
//! an eccentric load or wind on the face. Math is
//! [`ses_wood::column::check_column`]; the optimizer is
//! [`ses_wood::column::optimize`].
//!
//! Building types point king studs, trimmers and posts here (`$king`,
//! `$trimmer`, `$post` are `checked-by wood.column`).

mod describe;
pub mod page;
pub mod work;

pub(crate) use describe::axial_bars;
pub use describe::{GOVERNING, capacity, elevation, schema, section, views};
use serde_json::{Value, json};
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome, Pass, Port, PortKind};
use ses_check::CalcError;
pub use ses_wood::column::{
    ColumnKind, ColumnOption, ColumnPick, WoodColumnInput, WoodColumnResult, check_and_optimize,
    check_column, optimize, size_options,
};

pub const ID: &str = "wood.column";

/// The inputs that name a post and the wood it is.
pub const CHOICE: &[&str] = &[
    "/kind", "/post", "/plies", "/ply", "/species", "/grading", "/grade", "/msr", "/glulam", "/scl",
    "/width_in", "/depth_in",
];

/// The [`CHOICE`] fields a column of each kind uses.
fn used(input: &Value) -> Vec<&'static str> {
    let text = |p: &str| input.pointer(p).and_then(Value::as_str).unwrap_or_default().to_string();
    let mut out: Vec<&'static str> = vec!["/kind"];
    match text("/kind").as_str() {
        "sawn" => out.push("/post"),
        "built_up" => out.extend(["/plies", "/ply"]),
        "glulam" => return vec!["/kind", "/glulam", "/width_in", "/depth_in"],
        "scl" => return vec!["/kind", "/scl", "/width_in", "/depth_in"],
        _ => return CHOICE.to_vec(),
    }
    out.extend(["/species", "/grading", "/grade"]);
    if text("/grading") == "msr" {
        out.push("/msr");
    }
    out
}

pub struct WoodColumnCalc;

impl Method for WoodColumnCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Wood column / post"
    }

    fn description(&self) -> &'static str {
        "NDS (ASD) wood column: solid 4x and timber posts, nailed or bolted built-up 2x columns (Kf), glulam, PSL. Column stability CP about each axis with Ke from Appendix G, bending from eccentricity or wind (Eq. 3.9-3), base bearing, uplift. Each ASD combination gets its own CD. The optimizer gives the smallest post that works beside yours."
    }

    fn version(&self) -> MethodVersion {
        // 2.0.0 (2026-12-14): lumber and timber values come from the code
        // library (Tables 4A-4D, Southern Pine, MSR); SCL is a maker product
        // whose Fc and Ft are the maker's, and the default product changed.
        // 3.0.0 (2026-12-15): load combinations from the code library in the
        // project's ASCE 7 edition (7-22 snow: 0.7S, 0.525S).
        MethodVersion::new(3, 0, 0)
    }

    fn ports(&self) -> &'static [Port] {
        const PORTS: &[Port] = &[Port::CRITERIA, Port::optional("diaphragm", PortKind::Json, "Wood diaphragm")];
        PORTS
    }

    /// Its loads at the base, unfactored, for the footing below.
    fn passes(&self) -> &'static [Pass] {
        const P: &[Pass] = &[Pass::new("force", "/link", PortKind::CaseLoads)];
        P
    }

    fn blank(&self) -> Value {
        serde_json::to_value(WoodColumnInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let mut input: WoodColumnInput = inputs.parse()?;
        if let Some(k) = ses_criteria::bound_asce7(&inputs) {
            input.asce7 = k;
        }
        refresh(&mut input.areas, &inputs);
        refresh(&mut input.axial, &inputs);
        let result = check_and_optimize(&input).map_err(CalcError::Invalid)?;
        let gov = governing(&result);
        Ok(Outcome::of(&result)?.governing(gov).passes(result.passes))
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(describe::schema())
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        let i: WoodColumnInput = serde_json::from_value(input.clone()).ok()?;
        let r: WoodColumnResult = serde_json::from_value(outcome.result.clone()).ok()?;
        Some(page::kernels(&i, &r))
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

    /// Picking a kind sets sizes that make sense for it.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        ses_calc::schema::set(input, path, value.clone());
        if path == "/kind" {
            match value.as_str() {
                Some("glulam") => {
                    ses_calc::schema::set(input, "/width_in", json!(5.125));
                    ses_calc::schema::set(input, "/depth_in", json!(6.0));
                }
                Some("scl") => {
                    ses_calc::schema::set(input, "/width_in", json!(3.5));
                    ses_calc::schema::set(input, "/depth_in", json!(3.5));
                }
                _ => {}
            }
        }
    }
}

pub fn governing(r: &WoodColumnResult) -> Vec<Governing> {
    r.items
        .iter()
        .filter(|i| i.name != "Uplift tension")
        .map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0))
        .chain(std::iter::once({
            let up = r.items.iter().find(|i| i.name == "Uplift tension").map(|i| i.ratio).unwrap_or(0.0);
            Governing::new("Uplift tension", up, up <= 1.0)
        }))
        .collect()
}

/// Tributary rows from a building surface or a diaphragm follow it.
pub(crate) fn refresh(rows: &mut [ses_calc::loads::TypedLoad], inputs: &Inputs<'_>) {
    let criteria = inputs.port::<ses_criteria::DesignCriteria>("criteria").unwrap_or_default();
    let docs = inputs.bound.get("diaphragms").or(inputs.bound.get("diaphragm"));
    ses_criteria::loads::refresh_loads(rows, &criteria, docs);
}
