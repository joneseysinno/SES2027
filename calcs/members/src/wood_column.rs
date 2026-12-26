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
mod inputs;
mod opened;
pub mod page;
pub mod work;

pub(crate) use describe::axial_bars;
pub use describe::{GOVERNING, capacity, elevation, section, views};
pub use inputs::schema;
use serde_json::{Value, json};
use ses_calc::exprs::Derived;
use ses_calc::schema::InUse;
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome, Pass, Port, PortKind};
use ses_check::CalcError;
pub use ses_wood::column::{
    ColumnKind, ColumnOption, ColumnPick, WoodColumnInput, WoodColumnResult, check_and_optimize,
    check_column, optimize, size_options,
};
use ses_wood::column::{own::assumed, section_and_factors};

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
        "NDS (ASD) wood column: solid 4x and timber posts, nailed or bolted built-up 2x columns (Kf, with the nailing), glulam, PSL. Column stability CP about each axis with Ke from Appendix G, bending from a load off centre either way or wind (15.4.1, Eq. 3.9-3), base bearing, uplift, and the post base. Each ASD combination gets its own CD. The optimizer gives the smallest post that works beside yours."
    }

    fn version(&self) -> MethodVersion {
        // 2.0.0 (2026-12-14): lumber and timber values come from the code
        // library (Tables 4A-4D, Southern Pine, MSR); SCL is a maker product
        // whose Fc and Ft are the maker's, and the default product changed.
        // 3.0.0 (2026-12-15): load combinations from the code library in the
        // project's ASCE 7 edition (7-22 snow: 0.7S, 0.525S).
        // 3.1.0 (2026-12-23): every reference value and adjustment factor
        // may be replaced by the engineer's own (`own`); the sustained
        // temperature and the part of P·e taken are inputs. Left alone, no
        // number changes (ADR 0138).
        // 4.0.0 (2026-12-23): a built-up column takes the lower CP of both
        // axes, Kf across the plies (it took Kf only when that axis was also
        // the slenderer); a load off centre grows by 1 + 0.234 fc/FcE
        // (15.4.1) and may be off centre both ways; Compression reports
        // every combination, bent or not; end grain bearing takes the worst
        // combination for its duration, not the heaviest; uplift adds the
        // wind's bending; the post base and the nailing are chosen
        // (ADR 0157).
        // 4.1.0 (2026-12-26): the lumber may follow the project's (ADR 0218).
        MethodVersion::new(4, 1, 0)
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

    fn gives(&self, _input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        g.cases(result.get("link").unwrap_or(&Value::Null), "base", "Base, own weight in", "lb");
        g.read(result, "/uplift_lb", "base/uplift", "Base, own weight in", "Net uplift, ASD, up positive", "lb");
        g.list()
    }

    fn blank(&self) -> Value {
        serde_json::to_value(WoodColumnInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    /// The tributary areas the drawing works out go in with the typed ones.
    fn fill(&self, input: &mut Value, path: &str, value: Value) -> bool {
        if path == ses_calc::loads::DRAWN_LOADS {
            return ses_calc::loads::put_drawn(input, "/areas", value);
        }
        ses_calc::schema::set(input, path, value)
    }

    /// The project's wood, on a sheet that follows it (ADR 0218).
    fn from_project(&self, inputs: Inputs<'_>) -> Option<Value> {
        crate::with_project_stock(&inputs, WoodColumnInput::with_stock)
    }

    /// A sheet that follows takes the smallest post that works (ADR 0180).
    fn follow(&self, inputs: Inputs<'_>, _tries: Option<&[Value]>) -> Option<Value> {
        let input = with_project(&inputs).ok().filter(|i| i.follow)?;
        let best = ses_wood::column::optimize(&input)?.pick;
        (best != input.pick()).then(|| serde_json::to_value(input.with_pick(&best)).ok()).flatten()
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let input = with_project(&inputs)?;
        let result = check_and_optimize(&input).map_err(CalcError::Invalid)?;
        let gov = governing(&result);
        Ok(Outcome::of(&result)?.governing(gov).passes(result.passes))
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(inputs::schema())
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

    /// A section is a choice, so a sheet can offer others (ADR 0079, 0131).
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
        outcome.result.pointer("/section/label").and_then(Value::as_str).map(str::to_string)
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        work::work(input, outcome)
    }

    /// The calculator's own value for every box of the engineer's.
    fn in_use(&self, input: &Value) -> Vec<InUse> {
        facts(input).0
    }

    /// `b` and `d` of the check, for expressions.
    fn derived(&self, input: &Value) -> Vec<Derived> {
        facts(input).1
    }

    /// Picking a kind sets sizes that make sense for it. A value of the
    /// engineer's goes with the member it was typed for.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        ses_calc::schema::set(input, path, value.clone());
        crate::keep_typed(input, path, CHOICE);
        crate::own_wood(input, path);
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
        if let Some(field) = path.strip_prefix("/own/")
            && let Ok(mut i) = serde_json::from_value::<WoodColumnInput>(input.clone())
        {
            i.claim(field);
            if let Ok(v) = serde_json::to_value(&i) {
                *input = v;
            }
        }
    }
}

type Facts = (Vec<InUse>, Vec<Derived>);

/// What the sheet works out that its inputs do not say.
fn facts(input: &Value) -> Facts {
    thread_local!(static LAST: ses_calc::recent::Recent<Facts> = const { ses_calc::recent::Recent::new() });
    LAST.with(|l| {
        l.get(input, || {
            let Ok(i) = serde_json::from_value::<WoodColumnInput>(input.clone()) else { return Facts::default() };
            let in_use = crate::own_inputs::in_use(assumed(&i), &i.left_out());
            let derived = section_and_factors(&i)
                .map(|(s, ..)| {
                    const SECTION: &[&str] = &["/plies", "/width_in", "/depth_in", "/own/b_in", "/own/d_in"];
                    vec![
                        Derived::new("b", "Narrow side of the section", "in", s.b, SECTION),
                        Derived::new("d", "Wide side of the section", "in", s.d, SECTION),
                    ]
                })
                .unwrap_or_default();
            (in_use, derived)
        })
    })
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

fn with_project(inputs: &Inputs<'_>) -> Result<WoodColumnInput, CalcError> {
    let mut input: WoodColumnInput = inputs.parse()?;
    if let Some(k) = ses_criteria::bound_asce7(inputs) {
        input.asce7 = k;
    }
    if let Some(w) = crate::project_stock(inputs) {
        input = input.with_stock(&w);
    }
    refresh(&mut input.areas, inputs);
    refresh(&mut input.axial, inputs);
    Ok(input)
}

/// Tributary rows from a building surface or a diaphragm follow it.
pub(crate) fn refresh(rows: &mut [ses_calc::loads::TypedLoad], inputs: &Inputs<'_>) {
    let criteria = inputs.port::<ses_criteria::DesignCriteria>("criteria").unwrap_or_default();
    let docs = inputs.bound.get("diaphragms").or(inputs.bound.get("diaphragm"));
    ses_criteria::loads::refresh_loads(rows, &criteria, docs);
}
