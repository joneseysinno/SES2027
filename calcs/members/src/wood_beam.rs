//! Wood beam and header on two or more supports, NDS (ASD). The engineer
//! enters a table of supports (where, and what the beam bears on) and one list of loads (area, line,
//! partial or point, by case); the sizing table checks every section of the
//! families ticked and the sheet follows the lightest that passes until one
//! is kept. Math is [`ses_wood::beam::check_beam`].
//!
//! A header in a wood wall is this check (building types: the `$header`
//! role is `checked-by wood.beam`).

pub(crate) mod describe;
mod inputs;
pub(crate) mod opened;
pub mod page;
mod work;

pub use describe::{GOVERNING, diagrams, elevation, free_body, lengths_text, section, views};
pub use inputs::schema;
pub(crate) use opened::basis_of;
pub use work::{n0, page_steps, steps_from, work_of, work_steps, work_with};
use serde_json::{Value, json};
use ses_calc::exprs::Derived;
use ses_calc::schema::InUse;
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome, Port, PortKind};
use ses_check::CalcError;
pub use ses_wood::beam::{
    BearsOn, MemberKind, PositionsTo, SectionPick, Support, SizeOption, SizeTry, SpanRule, WoodBeamInput,
    WoodBeamResult, check_beam, size_options, suggested,
};
use ses_wood::beam::{first_layout, own::assumed, section_of};

mod migrate;

pub const ID: &str = "wood.beam";

/// The inputs that name a section (see [`SectionPick`]) plus the lumber it
/// is cut from, so an alternate says the whole member ("(3) 2x10 DF-L
/// No.2", not "(3) 2x10 of whatever this sheet uses").
pub const CHOICE: &[&str] = &[
    "/member", "/plies", "/nominal", "/glulam", "/width_in", "/scl", "/ply_width_in", "/depth_in",
    "/timber", "/species", "/grading", "/grade", "/msr",
];

/// The [`CHOICE`] fields a member of each kind uses: a glulam has no plies
/// or species, a visual grade no MSR grade.
fn used(input: &Value) -> Vec<&'static str> {
    let text = |p: &str| input.pointer(p).and_then(Value::as_str).unwrap_or_default().to_string();
    let mut out: Vec<&'static str> = vec!["/member"];
    let stock = |out: &mut Vec<&'static str>| {
        out.extend(["/species", "/grading", "/grade"]);
        if text("/grading") == "msr" {
            out.push("/msr");
        }
    };
    match text("/member").as_str() {
        "sawn" => {
            out.extend(["/plies", "/nominal"]);
            stock(&mut out);
        }
        "timber" => {
            out.push("/timber");
            stock(&mut out);
        }
        "glulam" => out.extend(["/glulam", "/width_in", "/depth_in"]),
        "scl" => out.extend(["/scl", "/plies", "/ply_width_in", "/depth_in"]),
        // Not a member choice (an input still being read): every field.
        _ => return CHOICE.to_vec(),
    }
    out
}

/// What `input`'s section is, as an alternate.
pub fn choice_of(input: &WoodBeamInput) -> Value {
    WoodBeamCalc.choice(&serde_json::to_value(input).unwrap_or_default())
}

pub struct WoodBeamCalc;

impl Method for WoodBeamCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Wood beam / header"
    }

    fn description(&self) -> &'static str {
        "NDS (ASD) wood beam or header on any number of supports, with overhangs: 2x plies, glulam, LVL, PSL, or LSL. Bending with CL and size or volume factors, shear at d, bearing at each support, live and total deflection. Live and snow load are placed for the worst effect on a beam of several spans. Wind is checked up and down, with the net uplift at each support. Each ASD combination gets its own load duration factor. A sizing table lists the lightest sections that work."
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
        // 5.0.0 (2026-12-15): the engineer enters the clear opening and
        // what each end bears on (jack studs by count or Auto, a post, a
        // plate, a wall, a hanger); the span is centre to centre of the
        // bearing provided. One load list replaces the floor, roof and wall
        // fields, the strips, and the partial and point tables. `kept` says
        // the engineer picked the section (old sheets: yes). Migrated sheets
        // check to the same numbers (ADR 0080).
        // 6.0.0 (2026-12-22): a table of supports replaces the opening and
        // the two ends, so a beam may have several spans and overhangs, with
        // patterned live and snow load and the bottom edge checked over
        // supports. Two supports are the old simple span and check to the
        // same numbers, but for one correction: a point load within d of a
        // support face counts in shear at x/d of itself (NDS 3.4.3.1(a))
        // where it was left out whole (ADR 0127).
        // 6.0.1 (2026-12-22): the deflection picture over several spans draws
        // the worst at every point, not one placing of the live load. No
        // checked number changes.
        // 6.1.0 (2026-12-22): a distributed load may taper: its width or its
        // amounts have a second value at the To end (ADR 0129). Nothing
        // else changes.
        // 6.2.0 (2026-12-23): every reference value and adjustment factor
        // may be replaced by the engineer's own (`own`), and the sustained
        // temperature, shear near supports, patterned loads and the overhang
        // limit are inputs. Left alone, no number changes (ADR 0138).
        // 7.0.0 (2026-12-23): wind on the beam is checked, up and down, in
        // every ASD combination that has it, with the net uplift at each
        // support (ADR 0148). A beam with no wind load checks to the same
        // numbers.
        // 7.1.0 (2026-12-26): the species, grade, glulam and LVL may follow
        // the project's (ADR 0218). A sheet saved before keeps its own.
        MethodVersion::new(7, 1, 0)
    }

    /// The largest reaction by case, unfactored, for the post, trimmer or
    /// footing below (a flow gives it to each support whole).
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

    fn migrate(&self, from: MethodVersion, input: Value) -> Result<Value, CalcError> {
        let input = if from.major < 5 { migrate::to_v5(input) } else { input };
        Ok(if from.major < 6 { migrate::to_v6(input) } else { input })
    }

    fn migrate_exprs(&self, from: MethodVersion, input: &Value, exprs: ses_calc::exprs::Exprs) -> ses_calc::exprs::Exprs {
        // Before 5.0.0 no sheet kept expressions.
        if from.major == 5 { migrate::exprs_to_v6(input, exprs) } else { exprs }
    }

    /// A drawn member gives its span as `/opening_ft`: the position of the
    /// second support from the first.
    fn fill(&self, input: &mut Value, path: &str, value: Value) -> bool {
        if path == ses_calc::loads::DRAWN_LOADS {
            return ses_calc::loads::put_drawn(input, "/loads", value);
        }
        if path != "/opening_ft" {
            return ses_calc::schema::set(input, path, value);
        }
        let (Some(v), Some(rows)) = (value.as_f64(), input.pointer_mut("/supports").and_then(Value::as_array_mut)) else { return false };
        let from = rows.first().and_then(|r| r["x_ft"].as_f64()).unwrap_or(0.0);
        match rows.get_mut(1) {
            Some(r) => {
                r["x_ft"] = json!(from + v);
                true
            }
            None => false,
        }
    }

    fn gives(&self, _input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        for (i, link) in result.pointer("/links").and_then(Value::as_array).into_iter().flatten().enumerate() {
            let name = result.pointer(&format!("/geometry/names/{i}")).and_then(Value::as_str).unwrap_or("end");
            g.cases(link, &format!("support_{name}"), &format!("Support {name}"), "lb");
        }
        g.list()
    }

    fn blank(&self) -> Value {
        serde_json::to_value(WoodBeamInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    /// The project's wood, on a sheet that follows it (ADR 0218).
    fn from_project(&self, inputs: Inputs<'_>) -> Option<Value> {
        crate::with_project_stock(&inputs, WoodBeamInput::with_stock)
    }

    fn starts_in_project(&self, inputs: Inputs<'_>) -> Option<Value> {
        crate::with_project_starts(&inputs, ses_wood::SheetStarts::beam)
    }

    fn start_fields(&self) -> &'static [&'static str] {
        &["/live_limit", "/total_limit"]
    }

    /// The lightest that works, as the page follows it.
    fn follow(&self, inputs: Inputs<'_>, tries: Option<&[Value]>) -> Option<Value> {
        let input = with_project(&inputs).ok().filter(|i| !i.kept)?;
        let tries = tries.map_or_else(|| input.usual_tries(), |t| t.iter().filter_map(|t| serde_json::from_value(t.clone()).ok()).collect());
        let options = size_options(&input, &tries);
        let best = suggested(&options).filter(|o| !input.is_on_sheet(o))?;
        serde_json::to_value(input.with_option(best)).ok()
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let input = with_project(&inputs)?;
        let result = check_beam(&input).map_err(CalcError::Invalid)?;
        let gov = governing(&result);
        Ok(Outcome::of(&result)?.governing(gov).passes(result.passes))
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(inputs::schema())
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        describe::views_value(input)
    }

    /// A section is the member kind, its size and its stock (ADR 0079).
    fn choice_fields(&self) -> &'static [&'static str] {
        CHOICE
    }

    fn choice(&self, input: &Value) -> Value {
        ses_calc::pick_fields(input, &used(input))
    }

    /// An option in other wood than the project's keeps its wood.
    fn with_choice(&self, input: &Value, choice: &Value) -> Value {
        crate::hold_wood(input, crate::put_choice(CHOICE, input, choice), choice, ses_wood::stock::STOCK_FIELDS)
    }

    fn chosen_label(&self, _input: &Value, outcome: &Outcome) -> Option<String> {
        outcome.result.pointer("/section/label").and_then(Value::as_str).map(str::to_string)
    }

    /// Every step with the picture it works from (ADR 0078).
    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        work::work(input, outcome)
    }

    /// The page as a bigraph for the node editor (ADR 0100).
    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        let i: WoodBeamInput = serde_json::from_value(input.clone()).ok()?;
        let r: ses_wood::beam::WoodBeamResult = serde_json::from_value(outcome.result.clone()).ok()?;
        Some(page::kernels(&i, &r))
    }

    /// The calculator's own value for every box of the engineer's.
    fn in_use(&self, input: &Value) -> Vec<InUse> {
        facts(input).in_use
    }

    /// `L`, `b` and `d` of the check, for expressions.
    fn derived(&self, input: &Value) -> Vec<Derived> {
        facts(input).derived
    }

    /// Picking an SCL product sets its usual ply: PSL is one 3.5 in ply,
    /// LVL and LSL 1.75 in plies. A section field edited by hand keeps the
    /// section, and a value of the engineer's goes with the member it was
    /// typed for.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        ses_calc::schema::set(input, path, value.clone());
        crate::own_wood(input, path);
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
        if CHOICE.contains(&path) {
            ses_calc::schema::set(input, "/kept", json!(true));
        }
        if let Some(field) = path.strip_prefix("/own/")
            && let Ok(mut i) = serde_json::from_value::<WoodBeamInput>(input.clone())
        {
            i.claim(field);
            // A value typed for this member keeps it, as Use does. Following
            // Suggested, the "0" of "0.9" would fail every size of the
            // family and move the sheet to another before the 9 is typed.
            let member = |f: &(&str, ses_wood::own::Scope, &str, &str, &str)| f.0 == field && f.1 != ses_wood::own::Scope::Any;
            if !value.is_null() && ses_wood::beam::own::OwnValues::FIELDS.iter().any(member) {
                i.kept = true;
            }
            if let Ok(v) = serde_json::to_value(&i) {
                *input = v;
            }
        }
    }
}

/// What the sheet works out that its inputs do not say.
#[derive(Clone, Default)]
struct Facts {
    in_use: Vec<InUse>,
    derived: Vec<Derived>,
}

fn facts(input: &Value) -> Facts {
    thread_local!(static LAST: ses_calc::recent::Recent<Facts> = const { ses_calc::recent::Recent::new() });
    LAST.with(|l| {
        l.get(input, || match serde_json::from_value::<WoodBeamInput>(input.clone()) {
            Ok(i) => Facts { in_use: in_use(&i), derived: derived(&i) },
            Err(_) => Facts::default(),
        })
    })
}

pub(crate) fn in_use(i: &WoodBeamInput) -> Vec<InUse> {
    let mut out = crate::own_inputs::in_use(assumed(i), &i.left_out());
    let line = first_layout(i).line;
    if line.supports.len() > 2 || line.segments().iter().any(|s| s.overhang) {
        let longest = line.segments().iter().map(|s| s.length()).fold(0.0, f64::max);
        out.push(InUse::new("/bottom_unbraced_ft", longest, "the longest span or overhang, with nothing holding the bottom edge between supports"));
    } else if i.loads.iter().any(|l| l.cases.iter().any(|c| c.load == "wind" && (c.value < 0.0 || c.to.is_some_and(|v| v < 0.0)))) {
        out.push(InUse::new("/bottom_unbraced_ft", line.length(), "the whole span, where wind bends the beam upward"));
    }
    out
}

pub(crate) fn derived(i: &WoodBeamInput) -> Vec<Derived> {
    const AT: &[&str] = &["/supports", "/positions_to", "/span_rule"];
    const BEAM: &[&str] = &["/supports", "/positions_to", "/span_rule", "/overhang_left_ft", "/overhang_right_ft"];
    const SECTION: &[&str] = &["/plies", "/width_in", "/ply_width_in", "/depth_in", "/own/b_in", "/own/d_in"];
    let r = check_beam(i).ok();
    let g = r.as_ref().map(|r| r.geometry.clone()).unwrap_or_else(|| first_layout(i));
    let spans: Vec<f64> = g.line.supports.windows(2).map(|w| w[1] - w[0]).collect();
    let mut out = Vec::new();
    if !spans.is_empty() {
        let longest = spans.iter().copied().fold(0.0, f64::max);
        out.push(Derived::new("L", if spans.len() == 1 { "Design span" } else { "Longest design span" }, "ft", longest, AT));
    }
    if spans.len() > 1 {
        out.extend(spans.iter().enumerate().map(|(k, l)| Derived::new(&format!("L{}", k + 1), &format!("Design span {}", k + 1), "ft", *l, AT)));
    }
    out.push(Derived::new("Lbeam", "Length of the beam", "ft", g.beam_length_ft, BEAM));
    if let Some(s) = r.map(|r| r.section).or_else(|| section_of(i).ok().map(|(s, _)| s)) {
        out.push(Derived::new("b", "Width of the section", "in", s.b, SECTION));
        out.push(Derived::new("d", "Depth of the section", "in", s.d, SECTION));
    }
    out
}

pub fn governing(r: &WoodBeamResult) -> Vec<Governing> {
    r.items.iter().map(|i| Governing::new(&i.name, i.ratio, i.ratio <= 1.0)).collect()
}

/// The input with the project's code edition and surface loads in it.
fn with_project(inputs: &Inputs<'_>) -> Result<WoodBeamInput, CalcError> {
    let mut input: WoodBeamInput = inputs.parse()?;
    if let Some(k) = ses_criteria::bound_asce7(inputs) {
        input.asce7 = k;
    }
    if let Some(w) = crate::project_stock(inputs) {
        input = input.with_stock(&w);
    }
    refresh_beam_loads(&mut input, inputs);
    Ok(input)
}

pub(crate) fn refresh_beam_loads(input: &mut WoodBeamInput, inputs: &Inputs<'_>) {
    let criteria = inputs
        .port::<ses_criteria::DesignCriteria>("criteria")
        .unwrap_or_default();
    let docs = inputs
        .bound
        .get("diaphragms")
        .or(inputs.bound.get("diaphragm"));
    ses_criteria::loads::refresh_loads(&mut input.loads, &criteria, docs);
}

#[cfg(test)]
mod choice_tests {
    use super::*;

    /// An option is the member alone: what the sheet happens to hold in the
    /// fields that member does not use must not make it another option.
    #[test]
    fn an_option_is_the_same_whatever_else_the_sheet_holds() {
        let glulam = WoodBeamInput { member: MemberKind::Glulam, ..WoodBeamInput::default() };
        let other = WoodBeamInput { plies: glulam.plies + 1.0, ..glulam.clone() };
        assert_eq!(choice_of(&glulam), choice_of(&other), "a glulam has no plies");
        let sawn = |plies| WoodBeamInput { member: MemberKind::Sawn, plies, ..WoodBeamInput::default() };
        assert_ne!(choice_of(&sawn(2.0)), choice_of(&sawn(3.0)));
        // Written over another sheet, the choice reads back as itself.
        let base = serde_json::to_value(sawn(2.0)).unwrap();
        for m in [&glulam, &sawn(3.0)] {
            let c = choice_of(m);
            assert_eq!(WoodBeamCalc.choice(&WoodBeamCalc.with_choice(&base, &c)), c);
        }
    }

    #[test]
    fn columns_offer_options_too() {
        let wood = crate::WoodColumnCalc;
        let mut v = wood.blank();
        let mut seen = Vec::new();
        for kind in ["sawn", "built_up", "glulam", "scl"] {
            v["kind"] = json!(kind);
            let c = wood.choice(&v);
            assert_eq!(c["kind"], kind);
            assert_eq!(wood.choice(&wood.with_choice(&wood.blank(), &c)), c);
            assert!(!seen.contains(&c));
            seen.push(c);
        }
        let conc = crate::ConcreteColumnCalc;
        let mut v = conc.blank();
        for shape in ["rect", "round"] {
            v["shape"] = json!(shape);
            let c = conc.choice(&v);
            assert_eq!(conc.choice(&conc.with_choice(&conc.blank(), &c)), c);
            assert_eq!(c.get("dia_in").is_some(), shape == "round");
        }
    }
}
