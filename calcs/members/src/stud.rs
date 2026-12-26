//! Stud wall, NDS (ASD): the typical stud under the wall's top load, its own
//! weight and wind or earthquake on its face, and the king and trimmer studs
//! beside every opening. Math is [`ses_wood::stud::check_stud`]; the sizing
//! table is [`ses_wood::stud::size_options`]. The check a wall type's stud
//! role names. Drafting feeds `/height_ft` from the stud's height.

mod describe;
mod inputs;
mod opened;
pub mod page;
mod work;

pub use describe::{GOVERNING, elevation, views};
pub use inputs::schema;
use serde_json::{Value, json};
use ses_calc::exprs::Derived;
use ses_calc::schema::InUse;
use ses_calc::{Governing, Inputs, LinkField, Method, MethodVersion, Outcome, Port, PortKind};
use ses_check::CalcError;
use ses_wood::stud::own::assumed;
pub use ses_wood::stud::{
    Opening, OpeningCheck, StudCheck, StudCombo, StudInput, StudOption, StudPick, WORST_BLOCK, check_stud, optimize, size_options,
};
pub use work::work_of;

pub const ID: &str = "wall_stud";

/// The inputs that name a stud, its spacing and the wood it is.
pub const CHOICE: &[&str] = &["/nominal", "/spacing_in", "/species", "/grading", "/grade", "/msr"];

pub struct WallStudCalc;

impl Method for WallStudCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Stud wall"
    }

    fn description(&self) -> &'static str {
        "NDS (ASD) stud wall: the typical stud under load from above, the wall's weight, and wind or earthquake on its face (CP, Eq. 3.9-3, shear, plate bearing, wind deflection), and the king and trimmer studs at every opening, counted for you. The tallest height that passes and a sizing table of studs and spacings."
    }

    fn version(&self) -> MethodVersion {
        // 2.0.0 (2026-12-15): load combinations from the code library in the
        // project's ASCE 7 edition (7-22 snow: 0.7S, 0.525S).
        // 3.0.0 (2026-12-23): loads are lists (areas over a width, and line
        // loads) in place of four typed plf; the wall's weight and its
        // earthquake force, shear, openings with their kings and trimmers,
        // the plate's own species, moisture, incising and temperature are
        // in; without sheathing CL is worked out and Cr is 1. Lumber values
        // are those of the stud's own width. Every value and factor may be
        // the engineer's. A migrated sheathed wall keeps its old numbers and
        // gains the shear line (ADR 0154).
        // 4.0.0 (2026-12-24): a blank SDS is missing, not zero, and it
        // follows the project's (ADR 0169).
        // 4.1.0 (2026-12-26): the lumber may follow the project's (ADR 0220).
        MethodVersion::new(4, 1, 0)
    }

    fn links(&self) -> &'static [LinkField] {
        const LINKS: &[LinkField] = &[LinkField::new("/sds", "SDS", "seismic.sds", "").needed()];
        LINKS
    }

    /// The project's design criteria pick the ASCE 7 edition of the load
    /// combinations and give the pressures of building surfaces.
    fn ports(&self) -> &'static [Port] {
        const PORTS: &[Port] = &[Port::CRITERIA, Port::optional("diaphragm", PortKind::Json, "Wood diaphragm")];
        PORTS
    }

    fn migrate(&self, from: MethodVersion, input: Value) -> Result<Value, CalcError> {
        let input = if from.major < 3 { to_v3(input) } else { input };
        Ok(if from.major < 4 { ses_calc::schema::zero_is_blank(input, &["/sds"]) } else { input })
    }

    fn gives(&self, _input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        use ses_check::LoadCase::{Dead, Live, RoofLive, Snow};
        let row = |v: Option<&Value>| -> Vec<(ses_check::LoadCase, f64)> {
            let v = v.and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).unwrap_or_default();
            [Dead, Live, Snow, RoofLive].into_iter().zip(v).collect()
        };
        g.row(&row(result.get("top_plf")), "top", "Top of the wall", "plf");
        for (i, o) in result.get("openings").and_then(Value::as_array).into_iter().flatten().enumerate() {
            let label = o.get("label").and_then(Value::as_str).unwrap_or_default();
            let n = i + 1;
            let name = if label.trim().is_empty() { format!("Opening {n}") } else { label.to_string() };
            g.row(&row(o.get("reaction")), &format!("opening_{n}"), &format!("{name}, header on its jacks, each side"), "lb");
        }
        g.list()
    }

    fn blank(&self) -> Value {
        serde_json::to_value(StudInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    /// What the drawing works out goes in with the typed areas.
    fn fill(&self, input: &mut Value, path: &str, value: Value) -> bool {
        if path == ses_calc::loads::DRAWN_LOADS {
            return ses_calc::loads::put_drawn(input, "/areas", value);
        }
        ses_calc::schema::set(input, path, value)
    }

    /// The project's wood, on a sheet that follows it (ADR 0220).
    fn from_project(&self, inputs: Inputs<'_>) -> Option<Value> {
        crate::with_project_stock(&inputs, StudInput::with_stock)
    }

    fn starts_in_project(&self, inputs: Inputs<'_>) -> Option<Value> {
        crate::with_project_starts(&inputs, ses_wood::SheetStarts::stud)
    }

    fn start_fields(&self) -> &'static [&'static str] {
        &["/defl_limit", "/spacing_in", "/wall_psf"]
    }

    /// A sheet that follows takes the lightest stud and spacing that work (ADR 0180).
    fn follow(&self, inputs: Inputs<'_>, _tries: Option<&[Value]>) -> Option<Value> {
        let input = with_project(&inputs).ok().filter(|i| i.follow)?;
        let best = ses_wood::stud::optimize(&input)?.pick;
        (best != ses_wood::stud::StudPick { nominal: input.nominal, spacing_in: input.spacing_in }).then(|| serde_json::to_value(input.with_pick(&best)).ok()).flatten()
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let input = with_project(&inputs)?;
        let r = check_stud(&input).map_err(CalcError::Invalid)?;
        let gov = governing(&r);
        Ok(Outcome::of(&r)?.governing(gov).passes(r.passes))
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(inputs::schema())
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        describe::views_value(input)
    }

    /// A stud and its spacing is a choice, so a sheet can offer others
    /// (ADR 0079, 0131).
    fn choice_fields(&self) -> &'static [&'static str] {
        CHOICE
    }

    fn choice(&self, input: &Value) -> Value {
        let msr = input["grading"] == json!("msr");
        let used: Vec<&str> = CHOICE.iter().copied().filter(|p| *p != if msr { "/grade" } else { "/msr" }).collect();
        ses_calc::pick_fields(input, &used)
    }

    /// An option in other wood than the project's keeps its wood.
    fn with_choice(&self, input: &Value, choice: &Value) -> Value {
        crate::hold_wood(input, crate::put_choice(CHOICE, input, choice), choice, &["/species", "/grading", "/grade", "/msr"])
    }

    fn chosen_label(&self, _input: &Value, outcome: &Outcome) -> Option<String> {
        outcome.result.pointer("/section/label").and_then(Value::as_str).map(str::to_string)
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        let (i, r) = run_of(input, outcome)?;
        Some(page::kernels(&i, &r))
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        work::work(input, outcome)
    }

    /// The calculator's own value for every box of the engineer's.
    fn in_use(&self, input: &Value) -> Vec<InUse> {
        let Ok(i) = serde_json::from_value::<StudInput>(input.clone()) else { return Vec::new() };
        crate::own_inputs::in_use(assumed(&i), &i.left_out())
    }

    /// `b` and `d` of the stud, for expressions.
    fn derived(&self, input: &Value) -> Vec<Derived> {
        const SECTION: &[&str] = &["/own/b_in", "/own/d_in"];
        let Ok(i) = serde_json::from_value::<StudInput>(input.clone()) else { return Vec::new() };
        ses_wood::stud::section_and_factors(&i)
            .map(|(s, _)| vec![Derived::new("b", "Thickness of the stud", "in", s.b, SECTION), Derived::new("d", "Depth of the stud", "in", s.d, SECTION)])
            .unwrap_or_default()
    }

    /// A value of the engineer's goes with the stud it was typed for.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        ses_calc::schema::set(input, path, value);
        crate::keep_typed(input, path, CHOICE);
        crate::own_wood(input, path);
        if let Some(field) = path.strip_prefix("/own/")
            && let Ok(mut i) = serde_json::from_value::<StudInput>(input.clone())
        {
            i.claim(field);
            if let Ok(v) = serde_json::to_value(&i) {
                *input = v;
            }
        }
    }
}

fn with_project(inputs: &Inputs<'_>) -> Result<StudInput, CalcError> {
    let mut input: StudInput = inputs.parse()?;
    if let Some(k) = ses_criteria::bound_asce7(inputs) {
        input.asce7 = k;
    }
    if !input.wind_block.is_empty() && inputs.bound.get("criteria").is_some_and(|c| !c.is_null()) {
        follow_wind(&mut input, &inputs.port::<ses_criteria::DesignCriteria>("criteria")?).map_err(CalcError::Invalid)?;
    }
    if let Some(w) = crate::project_stock(inputs) {
        input = input.with_stock(&w);
    }
    crate::wood_column::refresh(&mut input.areas, inputs);
    crate::wood_column::refresh(&mut input.lines, inputs);
    Ok(input)
}

/// A stored run: its input, with the wind line its result was worked with.
pub(crate) fn run_of(input: &Value, outcome: &Outcome) -> Option<(StudInput, StudCheck)> {
    let mut i: StudInput = serde_json::from_value(input.clone()).ok()?;
    let r: StudCheck = serde_json::from_value(outcome.result.clone()).ok()?;
    if r.wind_line.is_some() {
        i.wind_line = r.wind_line.clone();
    }
    Some((i, r))
}

/// Reads the wind of the wall's block from the project's criteria. For
/// [`WORST_BLOCK`], the most of any block that is not a porch.
pub fn follow_wind(i: &mut StudInput, c: &ses_criteria::DesignCriteria) -> Result<(), String> {
    if i.wind_block.is_empty() {
        i.wind_line = None;
        return Ok(());
    }
    let (frame, corner) = (c.frame(), i.wind_zone == ses_wood::stud::WindZone::Corner);
    let w = if i.wind_block == WORST_BLOCK { ses_criteria::worst_wall_line(c, &frame, corner)? } else { ses_criteria::wall_line(c, &frame, &i.wind_block, corner)
        .ok_or_else(|| format!("The wind sheet has no wall wind for the block \"{}\". Pick another block, or clear it to type the wind.", i.wind_block))? };
    i.wind_line = Some(ses_wood::stud::WindLine { block: w.block, p10: w.p10, p500: w.p500 });
    Ok(())
}

pub fn governing(r: &StudCheck) -> Vec<Governing> {
    r.items.iter().map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0)).collect()
}

/// Before 3.0.0 the top load was four typed plf, and the wall's weight was
/// the engineer's to include: they become one line load, and no weight.
fn to_v3(mut input: Value) -> Value {
    let Some(o) = input.as_object_mut() else { return input };
    let cases: Vec<Value> = [("dead_plf", "dead", 300.0), ("live_plf", "live", 0.0), ("roof_live_plf", "roof_live", 0.0), ("snow_plf", "snow", 450.0)]
        .into_iter()
        // A field an old sheet did not store had this default.
        .map(|(old, id, blank)| (id, o.remove(old).and_then(|v| v.as_f64()).unwrap_or(blank)))
        .filter(|(_, v)| *v != 0.0)
        .map(|(id, v)| json!({ "load": id, "value": v, "unit": "plf" }))
        .collect();
    o.insert("areas".into(), json!([]));
    o.insert("lines".into(), json!([{ "label": "Load on the wall", "source": "entered", "cases": cases }]));
    o.insert("wall_psf".into(), json!(0.0));
    input
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a 2.0.0 sheet gave, by hand of its own golden case.
    #[test]
    fn an_old_sheet_keeps_its_numbers() {
        let old = json!({
            "height_ft": 10.0, "spacing_in": 16.0, "nominal": "N2x4", "species": "Spf", "grade": "No2",
            "dead_plf": 250.0, "live_plf": 400.0, "roof_live_plf": 0.0, "snow_plf": 300.0,
            "wind_psf": 20.0, "sheathed": true, "defl_limit": 240.0, "asce7": "asce-7-22",
        });
        let new = WallStudCalc.migrate(MethodVersion::new(2, 0, 0), old).unwrap();
        let r = check_stud(&serde_json::from_value(new).unwrap()).unwrap();
        let ratio = |n: &str| r.items.iter().find(|i| i.name == n).unwrap().ratio;
        // Recorded by wall_stud 2.0.0 (goldens/wall_stud/spf_2x4_floor_and_roof).
        for (name, was) in [("Slenderness ℓe/d", OLD[0]), ("Compression", OLD[1]), ("Compression and bending", OLD[2]), ("Bearing on the plate", OLD[3]), ("Wind deflection", OLD[4])] {
            assert!((ratio(name) - was).abs() < 1e-9, "{name}: {} was {was}", ratio(name));
        }
    }

    /// The wall reads the same number as the wind sheet at the sheet's own
    /// stud area, in both zones.
    #[test]
    fn the_wind_is_the_wind_sheets() {
        for c in [ses_criteria::examples::bailey(), ses_criteria::examples::bailey_2021()] {
            let s = ses_criteria::wind_cc(&c, &c.frame());
            let get = |k: &str| s.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == format!("wind_cc/garage/wall_framing/{k}")).and_then(|l| l.value).unwrap();
            for (zone, key) in [(ses_wood::stud::WindZone::Corner, "5n"), (ses_wood::stud::WindZone::Field, "4n")] {
                let mut i = StudInput { wind_block: "garage".into(), wind_zone: zone, ..Default::default() };
                follow_wind(&mut i, &c).unwrap();
                let p = i.wind_line.unwrap().at(get("ae"));
                assert!((p - get(key).abs()).abs() < 1e-6, "{key}: {p} is not {}", get(key));
            }
        }
        let mut i = StudInput { wind_block: "porch".into(), ..Default::default() };
        assert!(follow_wind(&mut i, &ses_criteria::examples::bailey()).is_err());
    }

    const OLD: [f64; 5] = [0.6857142857142857, 0.5325643639672607, 0.7644174040953164, 0.4227824463118581, 0.6717201166180758];
}
