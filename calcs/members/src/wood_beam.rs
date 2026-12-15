//! Wood beam and header: one simple span, NDS (ASD). Built-up 2x plies,
//! glulam, or SCL; tributary floor and roof loads, a wall above, point and
//! partial loads by case. Math is [`ses_wood::beam::check_beam`].
//!
//! A header in a wood wall is this check (building types: the `$header`
//! role is `checked-by wood.beam`).

mod describe;
mod work;

pub use describe::{GOVERNING, diagrams, elevation, free_body, schema, section, views};
pub use work::{work_of, work_steps};
use serde_json::{Value, json};
use ses_calc::{Governing, Inputs, LinkField, Method, MethodVersion, Outcome, Port, PortKind};
use ses_check::CalcError;
pub use ses_wood::beam::{
    MemberKind, SectionPick, SizeOption, WoodBeamInput, WoodBeamResult, check_beam, size_options,
};

pub const ID: &str = "wood.beam";

/// The inputs that name a section (see [`SectionPick`]) plus the lumber it
/// is cut from, so an alternate says the whole member ("(3) 2x10 DF-L
/// No.2", not "(3) 2x10 of whatever this sheet uses").
pub const CHOICE: &[&str] = &[
    "/member", "/plies", "/nominal", "/glulam", "/width_in", "/scl", "/ply_width_in", "/depth_in",
    "/timber", "/species", "/grading", "/grade", "/msr",
];

/// The fields of `pick` (with the sheet's stock) as an alternate: one
/// value per [`CHOICE`] path.
pub fn choice_of(input: &WoodBeamInput, pick: &SectionPick) -> Value {
    let v = serde_json::to_value(input.with_pick(pick)).unwrap_or_default();
    let mut out = serde_json::Map::new();
    for path in CHOICE {
        if let Some(x) = v.pointer(path) {
            out.insert(path.trim_start_matches('/').to_string(), x.clone());
        }
    }
    Value::Object(out)
}

const LINKS: &[LinkField] = &[
    LinkField::new("/floor_dead_psf", "Floor dead", "load.dead", "psf"),
    LinkField::new("/floor_live_psf", "Floor live", "load.live", "psf"),
    LinkField::new("/roof_dead_psf", "Roof dead", "load.dead", "psf").manual(),
    LinkField::new("/roof_snow_psf", "Roof snow", "load.snow", "psf"),
    LinkField::new("/roof_live_psf", "Roof live", "load.roof_live", "psf"),
];

pub struct WoodBeamCalc;

impl Method for WoodBeamCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Wood beam / header"
    }

    fn description(&self) -> &'static str {
        "NDS (ASD) simple-span wood beam or header: 2x plies, glulam, LVL, PSL, or LSL. Bending with CL and size or volume factors, shear at d, bearing on the beam and the studs below, live and total deflection. Each ASD combination gets its own load duration factor. A sizing table lists the lightest sections that work."
    }

    fn version(&self) -> MethodVersion {
        // 2.0.0 (2026-12-14): lumber values come from the code library (all
        // grades of Table 4A, Southern Pine 4B, MSR 4C, timbers 4D); SCL is a
        // maker product (Weyerhaeuser, Boise Cascade) with shear deflection,
        // and the default product and sizing families changed. New inputs
        // (grading, msr, timber) have defaults; old generic SCL keys still
        // read with their old numbers.
        // 3.0.0 (2026-12-15): load combinations from the code library in the
        // project's ASCE 7 edition (7-22 snow: 0.7S, 0.525S).
        // 4.0.0 (2026-12-15): a reactions step (the free body of the
        // combination that governs bending), the loads step names what each
        // strip carries, each combination records its load factors, and the
        // detailed results draw every step (ADR 0078).
        MethodVersion::new(4, 0, 0)
    }

    /// The larger end reaction by case, unfactored, for the post, trimmer
    /// or footing below (a flow gives it to each end whole).
    fn passes(&self) -> &'static [ses_calc::Pass] {
        const P: &[ses_calc::Pass] = &[ses_calc::Pass::new("force", "/link", PortKind::CaseLoads)];
        P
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
        serde_json::to_value(WoodBeamInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let mut input: WoodBeamInput = inputs.parse()?;
        if let Some(k) = ses_criteria::bound_asce7(&inputs) {
            input.asce7 = k;
        }
        refresh_beam_loads(&mut input, &inputs);
        let result = check_beam(&input).map_err(CalcError::Invalid)?;
        let gov = governing(&result);
        Ok(Outcome::of(&result)?.governing(gov).passes(result.passes))
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(describe::schema())
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        describe::views_value(input)
    }

    /// A section is the member kind, its size and its stock (ADR 0079).
    fn choice_fields(&self) -> &'static [&'static str] {
        CHOICE
    }

    fn chosen_label(&self, _input: &Value, outcome: &Outcome) -> Option<String> {
        outcome.result.pointer("/section/label").and_then(Value::as_str).map(str::to_string)
    }

    /// Every step with the picture it works from (ADR 0078).
    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        work::work(input, outcome)
    }

    /// Picking an SCL product sets its usual ply: PSL is one 3.5 in ply,
    /// LVL and LSL 1.75 in plies.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        ses_calc::schema::set(input, path, value.clone());
        if path == "/scl"
            && let Some(key) = value.as_str()
        {
            if key.starts_with("psl") {
                ses_calc::schema::set(input, "/ply_width_in", json!(3.5));
                ses_calc::schema::set(input, "/plies", json!(1.0));
            } else {
                ses_calc::schema::set(input, "/ply_width_in", json!(1.75));
            }
        }
    }
}

pub fn governing(r: &WoodBeamResult) -> Vec<Governing> {
    r.items.iter().map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0)).collect()
}

fn refresh_beam_loads(input: &mut WoodBeamInput, inputs: &Inputs<'_>) {
    let criteria = inputs
        .port::<ses_criteria::DesignCriteria>("criteria")
        .unwrap_or_default();
    let docs = inputs
        .bound
        .get("diaphragms")
        .or(inputs.bound.get("diaphragm"));
    if let Some(strips) = input.strips.as_mut() {
        ses_criteria::loads::refresh_loads(strips, &criteria, docs);
    }
    for load in &mut input.point_loads {
        refresh_case_row(
            &mut load.label,
            &load.source,
            &load.surface_id,
            &load.diaphragm_id,
            &load.line,
            load.width_ft,
            &mut load.cases,
            &criteria,
            docs,
        );
    }
    for load in &mut input.line_loads {
        refresh_case_row(
            &mut load.label,
            &load.source,
            &load.surface_id,
            &load.diaphragm_id,
            &load.line,
            load.width_ft,
            &mut load.cases,
            &criteria,
            docs,
        );
    }
}

fn refresh_case_row(
    label: &mut String,
    source: &str,
    surface_id: &str,
    diaphragm_id: &str,
    line: &str,
    width_ft: f64,
    cases: &mut Vec<ses_calc::loads::CaseAmount>,
    criteria: &ses_criteria::DesignCriteria,
    docs: Option<&Value>,
) {
    if source != ses_calc::loads::source_building() && source != ses_calc::loads::source_diaphragm()
    {
        return;
    }
    let mut typed = ses_calc::loads::TypedLoad {
        label: label.clone(),
        source: source.to_string(),
        surface_id: surface_id.to_string(),
        diaphragm_id: diaphragm_id.to_string(),
        line: line.to_string(),
        width_ft,
        cases: cases.clone(),
        ..ses_calc::loads::TypedLoad::default()
    };
    ses_criteria::loads::refresh_loads(std::slice::from_mut(&mut typed), criteria, docs);
    if label.is_empty() {
        *label = typed.label;
    }
    *cases = typed.cases;
}
