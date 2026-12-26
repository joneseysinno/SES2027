//! Floor joist: one of a row of joists under a floor load, sized for its
//! span and checked for bending, shear, bearing and deflection. Lumber, LVL
//! and LSL run on the wood beam's engine, page and pictures (one set of NDS
//! math); a prefabricated I-joist is checked against its maker's values.
//! Math is [`ses_wood::floor_joist::check_floor_joist`].
//!
//! Drafting frames a floor with the plain check in `ses_wood::joist`; this
//! is the engineer's sheet (ADR 0152).

mod inputs;
mod migrate;
mod opened;
pub mod page;
mod work;

pub use inputs::schema;
pub use work::{key as summary, views, work_of};

use serde_json::{Value, json};
use ses_calc::exprs::Derived;
use ses_calc::schema::InUse;
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome, Port, PortKind};
use ses_check::CalcError;
use ses_wood::floor_joist::IJoistOwn;
pub use ses_wood::floor_joist::{
    FloorJoistInput, FloorJoistResult, JoistKind, JoistOption, JoistTry, LEAST_BEARING, check_floor_joist, joist_options, suggested,
};

pub const ID: &str = "floor_joist";

/// The checks an input can move.
pub const GOVERNING: &[&str] = &["Bending", "Shear", "Bearing", "Live deflection", "Total deflection", LEAST_BEARING];

/// The inputs that name a joist.
pub const CHOICE: &[&str] = &["/kind", "/member", "/plies", "/nominal", "/species", "/grading", "/grade", "/msr", "/scl", "/ply_width_in", "/depth_in", "/ijoist"];

fn used(input: &Value) -> Vec<&'static str> {
    let is = |p: &str, v: &str| input.pointer(p).and_then(Value::as_str) == Some(v);
    if is("/kind", "i_joist") {
        vec!["/kind", "/plies", "/ijoist"]
    } else if is("/kind", "scl") {
        vec!["/kind", "/member", "/plies", "/scl", "/ply_width_in", "/depth_in"]
    } else if is("/grading", "msr") {
        vec!["/kind", "/member", "/plies", "/nominal", "/species", "/grading", "/msr"]
    } else {
        vec!["/kind", "/member", "/plies", "/nominal", "/species", "/grading", "/grade"]
    }
}

/// What `input`'s joist is, as an option.
pub fn choice_of(input: &FloorJoistInput) -> Value {
    FloorJoistCalc.choice(&serde_json::to_value(input).unwrap_or_default())
}

pub fn governing(r: &FloorJoistResult) -> Vec<Governing> {
    r.items.iter().map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0)).collect()
}

/// The input with the project's code edition and surface loads in it.
fn with_project(inputs: &Inputs<'_>) -> Result<FloorJoistInput, CalcError> {
    let mut input: FloorJoistInput = inputs.parse()?;
    if let Some(k) = ses_criteria::bound_asce7(inputs) {
        input.beam.asce7 = k;
    }
    if let Some(w) = crate::project_stock(inputs) {
        input = input.with_stock(&w);
    }
    crate::wood_beam::refresh_beam_loads(&mut input.beam, inputs);
    Ok(input)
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
        "Floor joists sized for their span, spacing and load (ASD): 2x lumber, LVL or LSL to the NDS with the repetitive member factor, or a TJI I-joist to its maker's values. Bending, shear, bearing, live and total deflection, the longest span at each spacing, and the load the joists put on each support. Lumber and LVL joists may have several spans, overhangs, and walls across them."
    }

    fn version(&self) -> MethodVersion {
        // 2.0.0 (2026-12-23): lumber, LVL and LSL run on the wood beam's
        // engine (clear span and bearing, every NDS factor, several spans,
        // other loads); shear is taken at d from the support; bearing is
        // checked. TJI values come from the code library: EI was 5 to 20%
        // too high here, and end reactions and shear deflection were left
        // out. Old sheets keep their span, loads and joist.
        // 2.1.0 (2026-12-26): the lumber may follow the project's (ADR 0218).
        MethodVersion::new(2, 1, 0)
    }

    fn passes(&self) -> &'static [ses_calc::Pass] {
        const P: &[ses_calc::Pass] = &[ses_calc::Pass::new("force", "/beam/link", PortKind::CaseLoads)];
        P
    }

    fn ports(&self) -> &'static [Port] {
        const PORTS: &[Port] = &[Port::CRITERIA];
        PORTS
    }

    fn links(&self) -> &'static [ses_calc::LinkField] {
        const LINKS: &[ses_calc::LinkField] = &[
            ses_calc::LinkField::new("/dead_psf", "Dead load", "load.dead", "psf"),
            ses_calc::LinkField::new("/live_psf", "Live load", "load.live", "psf"),
        ];
        LINKS
    }

    fn migrate(&self, from: MethodVersion, input: Value) -> Result<Value, CalcError> {
        if from.major < 2 { migrate::to_v2(input) } else { Ok(input) }
    }

    fn migrate_exprs(&self, from: MethodVersion, _input: &Value, exprs: ses_calc::exprs::Exprs) -> ses_calc::exprs::Exprs {
        if from.major < 2 { migrate::exprs_to_v2(exprs) } else { exprs }
    }

    /// A drawn joist gives its clear span as `/opening_ft` or `/span_ft`.
    fn fill(&self, input: &mut Value, path: &str, value: Value) -> bool {
        match path {
            "/opening_ft" | "/span_ft" => crate::WoodBeamCalc.fill(input, "/opening_ft", value),
            _ => ses_calc::schema::set(input, path, value),
        }
    }

    fn gives(&self, _input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        for (i, link) in result.pointer("/beam/links").and_then(Value::as_array).into_iter().flatten().enumerate() {
            let name = result.pointer(&format!("/beam/geometry/names/{i}")).and_then(Value::as_str).unwrap_or("end");
            g.cases(link, &format!("support_{name}"), &format!("Support {name}, one joist"), "lb");
        }
        // The same along the support, for a beam or wall under the joists.
        let spacing_ft = result.get("spacing_in").and_then(Value::as_f64).unwrap_or(0.0) / 12.0;
        if spacing_ft > 0.0 {
            for one in g.clone().list() {
                let key = one.key.replacen("support", "along", 1);
                g.add(key, one.group.replace(", one joist", ", along it"), one.label, one.value / spacing_ft, "plf");
            }
        }
        g.list()
    }

    fn blank(&self) -> Value {
        serde_json::to_value(FloorJoistInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    /// The project's wood, on a sheet that follows it (ADR 0218).
    fn from_project(&self, inputs: Inputs<'_>) -> Option<Value> {
        crate::with_project_stock(&inputs, FloorJoistInput::with_stock)
    }

    fn starts_in_project(&self, inputs: Inputs<'_>) -> Option<Value> {
        crate::with_project_starts(&inputs, ses_wood::SheetStarts::joist)
    }

    fn start_fields(&self) -> &'static [&'static str] {
        &["/dead_psf", "/beam/live_limit", "/beam/total_limit", "/beam/spacing_in"]
    }

    /// The first joist that works, as the page follows it.
    fn follow(&self, inputs: Inputs<'_>, tries: Option<&[Value]>) -> Option<Value> {
        let input = with_project(&inputs).ok().filter(|i| !i.beam.kept)?;
        let tries = tries.map_or_else(|| input.usual_tries(), |t| t.iter().filter_map(|t| serde_json::from_value(t.clone()).ok()).collect());
        let options = joist_options(&input, &tries);
        let choice = choice_of(&suggested(&options)?.input);
        (choice_of(&input) != choice).then(|| self.with_choice(&serde_json::to_value(&input).unwrap_or_default(), &choice))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let input = with_project(&inputs)?;
        let r = check_floor_joist(&input).map_err(CalcError::Invalid)?;
        let gov = governing(&r);
        Ok(Outcome::of(&r)?.governing(gov).passes(r.passes))
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(inputs::schema())
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        serde_json::from_value(input.clone()).map(|i| work::views(&i)).unwrap_or_default()
    }

    fn choice_fields(&self) -> &'static [&'static str] {
        CHOICE
    }

    fn choice(&self, input: &Value) -> Value {
        ses_calc::pick_fields(input, &used(input))
    }

    /// An option in other wood than the project's keeps its wood.
    fn with_choice(&self, input: &Value, choice: &Value) -> Value {
        crate::hold_wood(input, crate::put_choice(CHOICE, input, choice), choice, &["/species", "/grading", "/grade", "/msr"])
    }

    fn chosen_label(&self, _input: &Value, outcome: &Outcome) -> Option<String> {
        outcome.result.pointer("/section").and_then(Value::as_str).map(str::to_string)
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        match (serde_json::from_value(input.clone()), serde_json::from_value(outcome.result.clone())) {
            (Ok(i), Ok(r)) => work::work_of(&i, &r),
            _ => ses_calc::work::Work::from_result(&outcome.result),
        }
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page_of(&serde_json::from_value(input.clone()).ok()?, &serde_json::from_value(outcome.result.clone()).ok()?)
    }

    fn kernels(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        page::kernels(&serde_json::from_value(input.clone()).ok()?, &serde_json::from_value(outcome.result.clone()).ok()?)
    }

    fn in_use(&self, input: &Value) -> Vec<InUse> {
        serde_json::from_value(input.clone()).map(|i| inputs::in_use(&i)).unwrap_or_default()
    }

    fn derived(&self, input: &Value) -> Vec<Derived> {
        let Some(b) = serde_json::from_value::<FloorJoistInput>(input.clone()).ok().and_then(|i| i.to_beam().ok()) else { return Vec::new() };
        crate::wood_beam::derived(&b)
    }

    /// The beam's rules (a section field edited by hand keeps the joist, a
    /// value of the engineer's goes with the member it was typed for), and
    /// the kind of joist.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        if path == "/kind" {
            ses_calc::schema::set(input, "/member", json!(if value == "scl" { "scl" } else { "sawn" }));
            ses_calc::schema::set(input, path, value.clone());
            // LVL opens on a joist product, one ply.
            if value == "scl" && let Some(p) = ses_wood::beam::products::first_of("LSL") {
                ses_calc::schema::set(input, "/scl", json!(p.key));
                ses_calc::schema::set(input, "/ply_width_in", json!(1.75));
                ses_calc::schema::set(input, "/plies", json!(1.0));
            }
        } else if let Some(field) = path.strip_prefix("/ij/") {
            // Values typed for another product are dropped with the first
            // one typed for this product.
            let product = input["ijoist"].clone();
            if input.pointer("/ij/product") != Some(&product) {
                input["ij"] = serde_json::to_value(IJoistOwn { product: product.as_str().unwrap_or_default().into(), ..Default::default() }).unwrap_or_default();
            }
            if let Some(o) = input["ij"].as_object_mut() {
                o.insert(field.into(), value);
            }
        } else {
            crate::WoodBeamCalc.edit(input, path, value);
        }
        if CHOICE.contains(&path) || path.starts_with("/ij/") {
            ses_calc::schema::set(input, "/kept", json!(true));
        }
    }
}

#[cfg(test)]
mod tests;
