//! Roof framing and uplift (method `wood.roof_framing`): truss and girder
//! truss reactions, rafters with their ridge beam, jacks on a ledger, uneven
//! snow, overbuild, net uplift and the tie that holds it. Engine:
//! [`ses_wood::roof`].

pub mod describe;
mod inputs;
mod opened;
pub mod page;
pub mod work;

pub use describe::views;
pub use inputs::{GOVERNING, schema};
use serde_json::{Value, json};
use ses_calc::exprs::Derived;
use ses_calc::schema::InUse;
use ses_calc::{Governing, Inputs, LinkField, Method, MethodVersion, Outcome, Pass, Port, PortKind};
use ses_check::CalcError;
pub use ses_wood::roof::{RafterOption, RoofInput, RoofKind, RoofResult, check, rafter_options, resolved, suggested};
use ses_wood::roof::assumed;

pub const ID: &str = "wood.roof_framing";

/// The inputs that name a rafter and the wood it is.
pub const CHOICE: &[&str] = &["/nominal", "/spacing_in", "/species", "/grade", "/kept"];

pub struct RoofFramingCalc;

fn with_project(inputs: &Inputs<'_>) -> Result<RoofInput, CalcError> {
    let mut input: RoofInput = inputs.parse()?;
    if let Some(k) = ses_criteria::bound_asce7(inputs) {
        input.asce7 = k;
    }
    if let Some(w) = crate::project_stock(inputs) {
        input = input.with_stock(&w);
    }
    Ok(input)
}

impl Method for RoofFramingCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Roof framing and uplift"
    }

    fn description(&self) -> &'static str {
        "Wood roof framing (NDS, ASD): reactions of trusses and girder trusses by load case, rafters with their ridge beam, jacks on a ledger, unbalanced, drifted and sliding snow, overbuild, net wind uplift and the tie that holds it. Trusses themselves are their manufacturer's design."
    }

    fn version(&self) -> MethodVersion {
        // 2.0.0 (2026-12-24): a blank leeward surcharge is missing, not zero,
        // and its width follows the project's too (ADR 0169).
        // 2.1.0 (2026-12-26): the lumber may follow the project's (ADR 0222).
        MethodVersion::new(2, 1, 0)
    }

    fn migrate(&self, from: MethodVersion, input: Value) -> Result<Value, CalcError> {
        Ok(if from.major < 2 { ses_calc::schema::zero_is_blank(input, &["/surcharge_psf", "/surcharge_ft"]) } else { input })
    }

    fn ports(&self) -> &'static [Port] {
        const PORTS: &[Port] = &[Port::CRITERIA];
        PORTS
    }

    /// The larger reaction by case, unfactored, for the beam, post or stud
    /// under it.
    fn passes(&self) -> &'static [Pass] {
        const P: &[Pass] = &[Pass::new("force", "/link", PortKind::CaseLoads)];
        P
    }

    fn links(&self) -> &'static [LinkField] {
        // A project has several dead loads, roofs and steps, so those links
        // are made by the engineer.
        const LINKS: &[LinkField] = &[
            LinkField::new("/dead_psf", "Roof dead load", "load.dead", "psf").manual(),
            LinkField::new("/roof_live_psf", "Roof live load", "load.roof_live", "psf"),
            LinkField::new("/snow_psf", "Balanced roof snow", "snow.sloped_roof", "psf"),
            LinkField::new("/surcharge_psf", "Leeward surcharge", "snow.unbalanced_surcharge", "psf").needed(),
            LinkField::new("/surcharge_ft", "Surcharge width", "snow.unbalanced_width", "ft").needed(),
            LinkField::new("/drift_psf", "Drift, at the step", "snow.drift_load", "psf").manual(),
            LinkField::new("/drift_ft", "Drift width", "snow.drift_width", "ft").manual(),
            LinkField::new("/wind_up_psf", "Wind uplift on the roof", "wind.cc_pressure", "psf").manual(),
            LinkField::new("/wind_up_overhang_psf", "Wind uplift on the overhang", "wind.cc_pressure", "psf").manual(),
            LinkField::new("/wind_corner_psf", "Wind uplift at a roof corner", "wind.cc_pressure", "psf").manual(),
            LinkField::new("/wind_corner_overhang_psf", "Wind uplift on the overhang at a corner", "wind.cc_pressure", "psf").manual(),
        ];
        LINKS
    }

    fn gives(&self, _input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        let ends = [("left", "Left bearing"), ("right", "Right bearing")];
        for (i, (key, name)) in ends.into_iter().enumerate() {
            let at = |list: &str| result.get(list).and_then(|l| l.get(i)).cloned().unwrap_or_default();
            g.cases(&at("links"), key, &format!("{name}, one member"), "lb");
            g.cases(&at("links_plf"), &format!("{key}_along"), &format!("{name}, along the wall"), "plf");
            g.read(result, &format!("/uplift/{i}"), &format!("{key}/uplift"), &format!("{name}, one member"), "Net uplift, ASD, up positive", "lb");
        }
        g.list()
    }

    fn blank(&self) -> Value {
        serde_json::to_value(RoofInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    /// The project's wood, on a sheet that follows it (ADR 0222).
    fn from_project(&self, inputs: Inputs<'_>) -> Option<Value> {
        crate::with_project_stock(&inputs, RoofInput::with_stock)
    }

    fn starts_in_project(&self, inputs: Inputs<'_>) -> Option<Value> {
        crate::with_project_starts(&inputs, ses_wood::SheetStarts::roof)
    }

    fn start_fields(&self) -> &'static [&'static str] {
        &["/live_limit", "/total_limit", "/spacing_in", "/stud_spacing_in", "/dead_psf"]
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let input = with_project(&inputs)?;
        let r = check(&resolved(&input)).map_err(CalcError::Invalid)?;
        let gov = governing(&r);
        Ok(Outcome::of(&r)?.governing(gov).passes(r.passes))
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(inputs::schema())
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        describe::views_value(input)
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        let i: RoofInput = serde_json::from_value(input.clone()).ok()?;
        let r: RoofResult = serde_json::from_value(outcome.result.clone()).ok()?;
        Some(page::kernels(&resolved(&i), &r))
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        work::work(input, outcome)
    }

    /// A rafter's size and spacing are a choice; a truss is its maker's.
    fn choice_fields(&self) -> &'static [&'static str] {
        CHOICE
    }

    /// An option in other wood than the project's keeps its wood.
    fn with_choice(&self, input: &Value, choice: &Value) -> Value {
        crate::hold_wood(input, crate::put_choice(CHOICE, input, choice), choice, &["/species", "/grade"])
    }

    fn chosen_label(&self, _input: &Value, outcome: &Outcome) -> Option<String> {
        outcome.result.pointer("/label").and_then(Value::as_str).map(str::to_string)
    }

    fn in_use(&self, input: &Value) -> Vec<InUse> {
        let Ok(i) = serde_json::from_value::<RoofInput>(input.clone()) else { return Vec::new() };
        let i = resolved(&i);
        let mut out = crate::own_inputs::in_use(assumed(&i), &i.left_out());
        let blank = RoofInput { attic_live_psf: None, lee_psf: None, windward_psf: None, wind_up_overhang_psf: None, wind_down_psf: None, dead_uplift_psf: None, nails_per_stud: None, ..i.clone() };
        let live_why = if i.kind.is_truss() { "ASCE 7 Table 4.3-1, attic without storage" } else { "a rafter or jack has no attic floor" };
        for (path, value, why) in [
            ("/attic_live_psf", blank.attic_live(), live_why),
            ("/attic_to_ft", i.loaded_span(), "the whole span"),
            ("/overbuild_to_ft", i.loaded_span() + if i.kind == RoofKind::Truss { i.overhang_right_ft } else { 0.0 }, "the end of the roof"),
            ("/lee_psf", blank.lee(), "the balanced snow, ASCE 7 7.6.1"),
            ("/windward_psf", blank.windward(), "0.3 ps, ASCE 7 7.6.1"),
            ("/wind_up_overhang_psf", blank.wind_overhang(), "the same as the roof"),
            ("/wind_down_psf", blank.wind_down(), "ASCE 7 30.2.2, the least for components and cladding"),
            ("/dead_uplift_psf", blank.dead_uplift(), "the roof dead load"),
        ] {
            out.push(InUse::new(path, value, why));
        }
        if let Some((_, overhang)) = (RoofInput { wind_corner_overhang_psf: None, ..i.clone() }).wind_corner() {
            out.push(InUse::new("/wind_corner_overhang_psf", overhang, "the larger of the corner's roof uplift and the usual overhang's"));
        }
        if let Some(l) = check(&blank).ok().and_then(|r| r.ledger) {
            out.push(InUse::new("/nails_per_stud", l.per_stud, "as many as the load needs, two at least"));
        }
        out
    }

    fn derived(&self, input: &Value) -> Vec<Derived> {
        let Ok(i) = serde_json::from_value::<RoofInput>(input.clone()) else { return Vec::new() };
        if !(i.span_ft > 0.0) {
            return Vec::new();
        }
        vec![Derived::new("Ls", "Sloped length between bearings", "ft", i.span_ft / i.cos(), &["/span_ft", "/slope_in12"])]
    }

    /// Picking a size keeps it. Picking a kind sets what usually goes with
    /// it. A value of the engineer's goes with the member it was typed for.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        ses_calc::schema::set(input, path, value.clone());
        crate::own_wood(input, path);
        match path {
            "/nominal" => {
                ses_calc::schema::set(input, "/kept", json!(true));
            }
            "/kind" => {
                let plies = if value == "girder" { 2.0 } else { 1.0 };
                ses_calc::schema::set(input, "/plies", json!(plies));
                ses_calc::schema::set(input, "/tie", json!("auto"));
            }
            _ => {}
        }
        if let Some(field) = path.strip_prefix("/own/")
            && let Ok(i) = serde_json::from_value::<RoofInput>(input.clone())
        {
            let mut i = RoofInput { nominal: resolved(&i).nominal, ..i };
            i.claim(field);
            if let Ok(v) = serde_json::to_value(&i) {
                *input = v;
            }
        }
    }
}

pub fn governing(r: &RoofResult) -> Vec<Governing> {
    r.items.iter().map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0)).collect()
}
