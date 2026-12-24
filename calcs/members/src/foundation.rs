//! Footing: a spot footing under a post, column or pedestal, and a
//! continuous footing under a wall. Soil by allowable stress, concrete by
//! ACI 318-19. Math is [`ses_concrete::footing::check_footing`]; the
//! optimizer is [`ses_concrete::footing::optimize`].

mod describe;
mod inputs;
mod opened;
pub mod page;
pub mod work;

pub use describe::{plan_view, pressure_view, section_view, views};
pub use inputs::schema;
pub use opened::{service as service_table, strength as strength_table};
use serde_json::{Value, json};
use ses_calc::exprs::Derived;
use ses_calc::schema::InUse;
use ses_calc::{Governing, Inputs, LinkField, Method, MethodVersion, Outcome, Port, PortKind};
use ses_check::CalcError;
use ses_concrete::footing::own::assumed;
pub use ses_concrete::footing::{
    CHECKS as GOVERNING, FootingInput, FootingItem, FootingKind, FootingLoads, FootingOption, FootingPick, FootingResult, NO_CAPACITY,
    Support, WallPoint, check_and_optimize, check_footing, optimize, size_options,
};

/// Kept from the spread footing design aid this sheet grew from, so stored
/// sheets open here.
pub const ID: &str = "foundation";

const LINKS: &[LinkField] = &[
    LinkField::new("/allowable_pressure_psf", "Allowable bearing", "soil.bearing_allowable", "psf"),
    LinkField::new("/frost_in", "Frost depth", "soil.frost_depth", "in"),
    LinkField::new("/fc", "f′c", "concrete.fc", "psi"),
    LinkField::new("/fy", "fy", "rebar.fy", "psi"),
    LinkField::new("/sds", "SDS", "seismic.sds", "g").needed(),
];

/// The inputs that name a size and its steel.
pub const CHOICE: &[&str] = &["/width_ft", "/length_ft", "/thickness_in", "/bar", "/bars_b", "/bars_l", "/cross_spacing_in"];

/// The [`CHOICE`] fields a footing of each kind uses.
fn used(input: &Value) -> Vec<&'static str> {
    match input.pointer("/kind").and_then(Value::as_str) {
        Some("spot") => vec!["/width_ft", "/length_ft", "/thickness_in", "/bar", "/bars_b", "/bars_l"],
        Some("continuous") => vec!["/width_ft", "/thickness_in", "/bar", "/bars_l", "/cross_spacing_in"],
        _ => CHOICE.to_vec(),
    }
}

pub struct FoundationCalc;

impl Method for FoundationCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Footing"
    }

    fn description(&self) -> &'static str {
        "Spot footing under a post, or continuous footing under a wall. Every ASCE 7 combination on the soil (bearing with the load off centre, uplift, overturning, sliding) and on the concrete (ACI 318-19 bending, one-way and two-way shear, bearing), as reinforced concrete where the bars are developed and as plain concrete where they are not. Posts and hold-downs on a wall footing are spread along it as a grade beam. The optimizer gives the least concrete that works beside yours."
    }

    fn version(&self) -> MethodVersion {
        // 2 (2026-12-15): load combinations from the code library in the
        // project's ASCE 7 edition, every row (was 1.2D + 1.6L only).
        // 3.0.0 (2026-12-23): rebuilt on `ses_concrete::footing`. The steel,
        // the support, f′c, fy and the depth were fixed numbers and are
        // inputs; moment, uplift, overturning, sliding, two-way shear and
        // continuous footings are new. One-way shear uses ACI 318-19 Table
        // 22.5.5.1(c), not 2√f′c, and bars count only where developed.
        // 4.0.0 (2026-12-24): a blank SDS is missing, not zero (ADR 0169).
        // 4.1.0: gives its loads and bearing to other sheets (ADR 0170).
        // 4.2.0: with no load from above it does not pass (ADR 0174).
        // 4.3.0: a point load beside an opening, and each of the point loads
        // along a wall (ADR 0179).
        MethodVersion::new(4, 3, 0)
    }

    /// The project's design criteria pick the ASCE 7 edition of the load
    /// combinations; a post, column or wall gives its loads by force flow.
    fn ports(&self) -> &'static [Port] {
        const PORTS: &[Port] = &[Port::CRITERIA, Port::optional("diaphragm", PortKind::Json, "Wood diaphragm")];
        PORTS
    }

    /// Inputs that can read the project's shared criteria values.
    fn links(&self) -> &'static [LinkField] {
        LINKS
    }

    /// Before 3.0.0 the sheet knew a rectangle under a 12 in column, with
    /// #5 at 12 in, 3,000 psi concrete and no soil over it.
    fn migrate(&self, from: MethodVersion, input: Value) -> Result<Value, CalcError> {
        if from.major >= 3 {
            return Ok(if from.major < 4 { ses_calc::schema::zero_is_blank(input, &["/sds"]) } else { input });
        }
        let num = |k: &str, or: f64| input.get(k).and_then(Value::as_f64).unwrap_or(or);
        let (l, b, t) = (num("length_ft", 4.0), num("width_ft", 4.0), num("thickness_in", 12.0));
        let new = FootingInput {
            width_ft: b,
            length_ft: l,
            thickness_in: t,
            allowable_pressure_psf: num("allowable_pressure_psf", 3000.0),
            bar: ses_concrete::Bar::N5,
            bars_b: l.ceil().max(2.0),
            bars_l: b.ceil().max(2.0),
            support_b_in: 12.0,
            support_l_in: 12.0,
            stem_ft: 0.0,
            depth_in: t.max(12.0),
            frost_in: 0.0,
            areas: Vec::new(),
            ..Default::default()
        };
        let mut out = serde_json::to_value(new).map_err(|e| CalcError::Invalid(e.to_string()))?;
        for k in ["loads", "asce7"] {
            if let Some(v) = input.get(k).filter(|v| !v.is_null()) {
                out[k] = v.clone();
            }
        }
        Ok(out)
    }

    fn blank(&self) -> Value {
        serde_json::to_value(FootingInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    /// The tributary areas the drawing works out go in with the typed ones.
    fn fill(&self, input: &mut Value, path: &str, value: Value) -> bool {
        if path == ses_calc::loads::DRAWN_LOADS {
            // A wall's come with the point loads along it (ADR 0179).
            let Value::Object(mut both) = value else { return ses_calc::loads::put_drawn(input, "/areas", value) };
            let mut take = |k: &str| both.remove(k).unwrap_or_else(|| json!([]));
            let (areas, points) = (take("areas"), take("points"));
            return ses_calc::loads::put_drawn(input, "/areas", areas) && ses_calc::loads::put_drawn(input, "/points", points);
        }
        ses_calc::schema::set(input, path, value)
    }

    /// What it puts on the soil, unfactored, and the worst bearing.
    fn gives(&self, input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        let Ok(loads) = serde_json::from_value::<FootingLoads>(result.get("loads").cloned().unwrap_or_default()) else {
            return g.list();
        };
        let spot = input.pointer("/kind").and_then(Value::as_str) == Some("spot");
        let (what, unit) = if spot { ("On the soil", "lb") } else { ("On the soil, per foot of wall", "plf") };
        let mut soil = loads.p;
        soil[0] += loads.footing_lb + loads.stem_lb + loads.soil_lb;
        let by_case = |v: &[f64; 6]| -> Vec<_> { ses_concrete::footing::LOAD_CASES.iter().copied().zip(v.iter().copied()).collect() };
        g.row(&by_case(&soil), "soil", what, unit);
        if !spot {
            g.row(&by_case(&loads.point), "point", "Point load on the wall", "lb");
        }
        g.add("own_weight", what, "Footing, stem and soil over it", loads.footing_lb + loads.stem_lb + loads.soil_lb, unit);
        let service: Vec<ses_concrete::footing::ServiceRow> =
            result.get("service").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
        // A footing that tips off its edge has no pressure to give.
        let tips = service.iter().any(|r| r.contact_ft <= 0.0 && r.n > 0.0);
        if let Some(q) = service.iter().map(|r| r.q_max).reduce(f64::max).filter(|_| !tips) {
            g.add("bearing", what, "Largest soil pressure, gross, ASD", q, "psf");
        }
        g.list()
    }

    /// A sheet that follows takes the least concrete that works (ADR 0180).
    fn follow(&self, inputs: Inputs<'_>, _tries: Option<&[Value]>) -> Option<Value> {
        let input = with_project(&inputs).ok().filter(|i| i.follow)?;
        let best = ses_concrete::footing::optimize(&input)?.pick;
        (best != input.pick()).then(|| serde_json::to_value(input.with_pick(&best)).ok()).flatten()
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let input = with_project(&inputs)?;
        let result = check_and_optimize(&input).map_err(CalcError::Invalid)?;
        let gov = governing(&result);
        let mut out = Outcome::of(&result)?.governing(gov).passes(result.passes);
        out.warnings = result.notes;
        Ok(out)
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(schema())
    }

    fn in_use(&self, input: &Value) -> Vec<InUse> {
        facts(input).0
    }

    fn derived(&self, input: &Value) -> Vec<Derived> {
        facts(input).1
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        describe::views_value(input)
    }

    /// A size is a choice, so a sheet can offer others (ADR 0079, 0131).
    fn choice_fields(&self) -> &'static [&'static str] {
        CHOICE
    }

    fn choice(&self, input: &Value) -> Value {
        ses_calc::pick_fields(input, &used(input))
    }

    fn chosen_label(&self, _input: &Value, outcome: &Outcome) -> Option<String> {
        outcome.result.pointer("/label").and_then(Value::as_str).map(str::to_string)
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        work::work(input, outcome)
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        page::run(input, outcome).map(|(i, _)| page::kernels(&i))
    }

    /// Picking a kind sets a size and a support that make sense for it.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        let was = input.pointer(path).cloned();
        ses_calc::schema::set(input, path, value.clone());
        crate::keep_typed(input, path, CHOICE);
        if path != "/kind" || was.as_ref() == Some(&value) {
            return;
        }
        let sizes: &[(&str, f64)] = match value.as_str() {
            Some("continuous") => &[("/width_ft", 1.5), ("/bars_l", 2.0), ("/support_b_in", 6.0)],
            Some("spot") => &[("/width_ft", 2.0), ("/length_ft", 2.0), ("/bars_b", 3.0), ("/bars_l", 3.0), ("/support_b_in", 8.0), ("/support_l_in", 8.0)],
            _ => &[],
        };
        for (p, v) in sizes {
            ses_calc::schema::set(input, p, json!(v));
        }
    }
}

fn with_project(inputs: &Inputs<'_>) -> Result<FootingInput, CalcError> {
    let mut input: FootingInput = inputs.parse()?;
    if let Some(k) = ses_criteria::bound_asce7(inputs) {
        input.asce7 = k;
    }
    for rows in [&mut input.areas, &mut input.lines, &mut input.axial, &mut input.shears, &mut input.moments] {
        crate::wood_column::refresh(rows, inputs);
    }
    Ok(input)
}

/// What each blank box means, and what the sheet works out.
fn facts(input: &Value) -> (Vec<InUse>, Vec<Derived>) {
    type Facts = (Vec<InUse>, Vec<Derived>);
    thread_local!(static LAST: ses_calc::recent::Recent<Facts> = const { ses_calc::recent::Recent::new() });
    LAST.with(|l| {
        l.get(input, || {
            let Ok(i) = serde_json::from_value::<FootingInput>(input.clone()) else { return Facts::default() };
            let mut derived = Vec::new();
            if let Ok(r) = check_footing(&i) {
                derived.push(Derived::new("A", "Area on the soil (a foot of a wall footing)", "ft²", i.width_ft * i.strip_ft(), &["/width_ft", "/length_ft"]));
                derived.push(Derived::new("W", "Footing, stem and soil", "lb", r.loads.footing_lb + r.loads.stem_lb + r.loads.soil_lb, &["/width_ft", "/length_ft", "/thickness_in", "/stem_ft", "/depth_in"]));
            }
            (crate::own_inputs::in_use(assumed(&i), &[]), derived)
        })
    })
}

/// The checks that can act on this footing, in order. All of them are
/// listed, so the lists of two runs line up.
pub fn governing(r: &FootingResult) -> Vec<Governing> {
    r.items.iter().map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0)).collect()
}

#[cfg(test)]
mod tests;
