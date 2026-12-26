//! Retaining wall design: a basement wall propped at the top by a floor
//! diaphragm, or a free-standing cantilever wall. Either can carry the load of
//! a wall or building above as top-of-wall load lines.
//!
//! Every calculation step carries its formula, the numbers substituted, the
//! result and the provisions it relies on, from ACI 318-19 and Bowles,
//! Foundation Analysis and Design, 5th ed. The entered values are design
//! criteria: [`solve`] chooses the thickness, reinforcement and footing, and
//! [`analyze`] writes the calculation sheet for the chosen wall.
//!
//! Units are US customary throughout: lb, ft, in, psf, pcf, psi. Per 1 ft strip.

pub mod calc;
pub mod cantilever;
pub mod describe;
pub mod design;
pub mod detail;
mod empirical;
mod opened;
mod explain;
pub mod fbd;
pub mod inputs;
pub mod math;
pub mod own;
pub mod rebar;
pub mod refs;
pub mod report;
pub mod schedule;
pub mod soil;
pub mod work;

pub use calc::{Check, Group, Results, Step, analyze, analyze_for, combination_names};
pub use cantilever::CantSummary;
pub use design::{Solved, apply_overrides, check_yours, design_summary, design_wall, optimize, solve};
pub use detail::{detail_svg, loads_svg};
pub use fbd::{Fbd, fbd, fbd_svg, fbd_table_html};
pub use inputs::*;
pub use math::{MATH_CSS, equations_html, step_html, text_html};
pub use refs::{CodeRef, Source};
pub use report::{
    detail_results_html, detail_summary_html, one_page_html, report_html, section_detail_html,
};
pub use schedule::{ScheduleRow, schedule, schedule_html, steel_weight};
pub use soil::{SoilPreset, presets};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_check::CalcError;
use ses_criteria::DesignCriteria;

use ses_calc::{Governing, Inputs as CalcInputs, Method, MethodVersion, Outcome, Port, PortKind};

pub const ID: &str = "retaining_wall";
/// 3: seismic earth pressure (Mononobe–Okabe or Seed–Whitman) for SDC D/E/F.
/// 4: hooked stem bars take ψ_r = 1.0 when spaced s ≥ 6d_b (ACI 318-19
///    Table 25.4.3.2), not 1.6 always; cantilever footings get thinner.
/// 5: fixed-base propped walls get a minimum full-height soil-face layer plus
///    base bars cut off per 7.7.3, hooked into the footing (ℓ_dh checked and
///    the footing sized for it); P–Δ results reported.
/// 6: a pinned propped wall sits centred on its footing.
/// 7: a cantilever stem may have one curtain (ACI 318-19 11.7.2.3 exempts
///    cantilever retaining walls), at the soil face or centered; the designer
///    tries each layout and keeps the cheapest that passes.
/// 8: one curtain at the soil face by default (two only when no single
///    curtain passes); the cheapest layout only when the engineer asks.
/// 9: the sheet is the engineer's design: the stem thickness and footing as
///    entered, bars fixed by the engineer or picked by the designer for those
///    sizes. The designer's own wall rides along as `optimized` for a side by
///    side comparison. A footing search that fails shows the entered footing,
///    not the largest size tried, and says why a gross bearing basis fails.
///    A held stem thickness (`design.thickness`) from v8 moves into the
///    entered thickness.
pub const VERSION: u32 = 9;

/// What a run stores: the engineer's wall checked, its calculation sheet,
/// and the designer's own wall for comparison.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetainingWallResult {
    /// True when the engineer's wall passes every check.
    pub designed: bool,
    /// One-line summary, or what fails.
    pub message: String,
    /// The engineer's wall: sizes as entered, bars fixed or designed.
    pub wall: Inputs,
    /// The calculation sheet for `wall`.
    pub sheet: Results,
    /// The designer's lightest passing wall (or why none passes). `None` on
    /// results stored before version 9.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optimized: Option<Box<DesignOption>>,
}

/// One designed wall and its sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignOption {
    pub designed: bool,
    pub message: String,
    pub wall: Inputs,
    pub sheet: Results,
}

/// Check the engineer's wall and design the optimized one, and analyse both.
///
/// `criteria` supplies the project Seismic Design Category (when a USGS
/// snapshot is present) so category D/E/F can require a seismic earth-pressure method.
pub fn evaluate_retaining_wall(input: &Inputs, criteria: &DesignCriteria) -> RetainingWallResult {
    // The project's ASCE 7 edition picks the load combinations' factors.
    let key = criteria.asce7_key();
    let owned;
    let input = if input.asce7 == key {
        input
    } else {
        owned = Inputs { asce7: key, ..input.clone() };
        &owned
    };
    let motion = criteria.motion().values;
    let sdc = motion.as_ref().map(|s| s.sdc.as_str());
    let sheet_for = |w: &Inputs| {
        let mut sheet = analyze_for(w, sdc);
        finite(&mut sheet);
        sheet
    };
    let yours = check_yours(input);
    let opt = optimize(input);
    let opt_sheet = sheet_for(&opt.inputs);
    let sheet = sheet_for(&yours.inputs);
    RetainingWallResult {
        designed: yours.ok && sheet.all_ok,
        message: yours.message,
        wall: yours.inputs,
        sheet,
        optimized: Some(Box::new(DesignOption {
            designed: opt.ok && opt_sheet.all_ok,
            message: opt.message,
            wall: opt.inputs,
            sheet: opt_sheet,
        })),
    }
}

/// True when IBC 1803.5.12 requires earthquake earth pressures (SDC D, E or F).
pub fn sdc_requires_seismic_earth(sdc: &str) -> bool {
    matches!(sdc.trim().to_uppercase().as_str(), "D" | "E" | "F")
}

/// JSON has no infinity: an unbounded ratio or safety factor is stored as a
/// very large number so that the stored run reads back.
fn finite(r: &mut Results) {
    let fix = |v: &mut f64| {
        if !v.is_finite() {
            *v = if v.is_nan() {
                0.0
            } else {
                1e99_f64.copysign(*v)
            };
        }
    };
    for s in &mut r.steps {
        if let Some(c) = s.check.as_mut()
            && let Some(x) = c.ratio.as_mut()
        {
            fix(x);
        }
    }
    for v in [
        &mut r.k,
        &mut r.p_soil,
        &mut r.p_sur,
        &mut r.r_top,
        &mut r.r_bot,
        &mut r.m_base,
        &mut r.y_max,
        &mut r.m_max,
        &mut r.q_heel,
        &mut r.q_toe,
        &mut r.d_wall,
    ] {
        fix(v);
    }
    for d in &mut r.diagram {
        fix(&mut d.0);
        fix(&mut d.1);
        fix(&mut d.2);
    }
    if let Some(c) = r.cant.as_mut() {
        for v in [
            &mut c.h_virtual,
            &mut c.h_heel,
            &mut c.pah,
            &mut c.pav,
            &mut c.pqh,
            &mut c.pp,
            &mut c.pbh,
            &mut c.fs_overturning,
            &mut c.fs_sliding,
            &mut c.m_stem,
            &mut c.v_stem,
            &mut c.p_virtual,
            &mut c.p_virtual_q,
            &mut c.defl_top,
            &mut c.ldh,
            &mut c.ldh_avail,
            &mut c.delta_pah,
            &mut c.delta_arm,
        ] {
            fix(v);
        }
    }
    fix(&mut r.delta_pah);
    fix(&mut r.delta_arm);
}

pub struct RetainingWall;

impl Method for RetainingWall {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Retaining wall"
    }

    fn description(&self) -> &'static str {
        "Cantilever or top-supported (basement) wall, with loads from a wall above: earth pressure, stability, stem and footing design per ACI 318-19 and Bowles."
    }

    fn version(&self) -> MethodVersion {
        // 10.0.0 (2026-12-15): snow factors of the strength rows come from the
        // project's ASCE 7 edition (7-22: 1.0S, 0.3S, 0.15S with E).
        // 10.1.0 (2026-12-23): every coefficient, factor and minimum is open
        // to the engineer (`Inputs::own`, ADR 0138). A seismic pressure from
        // the report no longer needs a k_h as well, and is in the strength
        // combinations of the cantilever wall without one.
        // 11.0.0 (2026-12-23): in SDC D, E and F the earthquake earth pressure
        // is asked for only above 6 ft of backfill (IBC 1803.5.12 item 1); snow
        // takes the edition's service factor (0.7S in ASCE 7-22) in bearing,
        // stability and deflection; a
        // propped wall may have one centered curtain; IBC Table 1610.1 soil
        // loads with the flexible diaphragm exception; comparison with
        // Utah's empirical wall table.
        // 11.1.0 (2026-12-25): the soil on the other side of a free wall can
        // push back, so a wall filled on both sides is designed for the net
        // push (ADR 0211). Off by default: earlier results are unchanged.
        MethodVersion::new(11, 1, 0)
    }

    fn ports(&self) -> &'static [Port] {
        const PORTS: &[Port] = &[
            Port::CRITERIA,
            Port::optional("diaphragm", PortKind::Json, "Wood diaphragm"),
        ];
        PORTS
    }

    /// Inputs that can read the project's shared criteria values.
    fn links(&self) -> &'static [ses_calc::LinkField] {
        const LINKS: &[ses_calc::LinkField] = &[
            ses_calc::LinkField::new("/wall/fc", "Concrete f′c", "concrete.fc", "psi"),
            ses_calc::LinkField::new("/wall/fy", "Reinforcement fy", "rebar.fy", "psi"),
            ses_calc::LinkField::new(
                "/soil/q_allow",
                "Allowable bearing",
                "soil.bearing_allowable",
                "psf",
            ),
        ];
        LINKS
    }

    /// v9: the sheet checks the entered stem thickness, so a thickness held
    /// for the designer before v9 becomes the entered one.
    fn migrate(&self, from: MethodVersion, mut input: Value) -> Result<Value, CalcError> {
        if from < MethodVersion::legacy(9) {
            migrate_held_thickness(&mut input);
        }
        // Before v11 a propped wall ignored the curtain choice, so one left
        // over from a cantilever must not start to count.
        if from < MethodVersion::legacy(11)
            && input.pointer("/kind").and_then(Value::as_str) != Some("Cantilever")
            && let Some(d) = input.get_mut("design").and_then(Value::as_object_mut)
        {
            d.remove("curtain");
        }
        Ok(input)
    }

    fn gives(&self, _input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        g.read(result, "/sheet/r_top", "top", "Per foot of wall", "Reaction at the top, unfactored", "plf");
        g.read(result, "/sheet/r_bot", "bottom", "Per foot of wall", "Reaction at the base, unfactored", "plf");
        g.read(result, "/sheet/r_top_e", "top_seismic", "Per foot of wall", "Earthquake reaction at the top (E)", "plf");
        g.read(result, "/sheet/r_bot_e", "bottom_seismic", "Per foot of wall", "Earthquake reaction at the base (E)", "plf");
        g.list()
    }

    fn blank(&self) -> Value {
        serde_json::to_value(Inputs::foundation_example().with_optimized_sizes())
            .unwrap_or(Value::Object(Default::default()))
    }

    /// What a blank box means: the calculator's value, worked for the wall
    /// the designer draws, and the bar spacings it picked.
    fn in_use(&self, input: &Value) -> Vec<ses_calc::schema::InUse> {
        use ses_calc::schema::InUse;
        thread_local!(static LAST: ses_calc::recent::Recent<Vec<InUse>> = const { ses_calc::recent::Recent::new() });
        LAST.with(|l| {
            l.get(input, || {
                let Ok(i) = serde_json::from_value::<Inputs>(input.clone()) else { return Vec::new() };
                let d = check_yours(&i).inputs;
                let mut out = ses_calc::own_form::in_use(own::assumed(&d), &[]);
                let cant = d.kind == WallType::Cantilever;
                if cant {
                    out.push(InUse::new("/cant/friction", (2.0 * d.soil.phi.to_radians() / 3.0).tan(), "tan(⅔ φ), concrete cast on soil"));
                }
                let picked = "the designer's pick for your sizes";
                let mut bars = vec![
                    ("stem_soil", d.wall.vert_outside),
                    ("horiz", d.wall.horiz),
                    ("footing_bottom", d.footing.bars),
                ];
                if !cantilever::single(&d) {
                    bars.push(("stem_front", d.wall.vert_inside));
                }
                if cant {
                    bars.push(("footing_top", d.footing.top_bars));
                }
                for (at, layer) in bars {
                    out.push(InUse::new(&format!("/design/overrides/{at}/spacing"), layer.spacing, picked));
                }
                out.push(InUse::new("/design/overrides/long_count", f64::from(d.footing.long_count), picked));
                out
            })
        })
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(describe::schema())
    }

    fn sketch(&self, input: &Value) -> Option<ses_calc::Sketch> {
        describe::sketch_value(input)
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        describe::views_value(input)
    }

    /// Every step of the sheet beside the free body it is worked from.
    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        work::work(input, outcome)
    }

    /// Soil values go through `Soil::edit` (marks them hand-entered and
    /// keeps the other values' sources); a wall-type switch also switches
    /// the usual earth pressure, as the hand-built screen does.
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        if path == "/design/overrides/long_count" {
            // A count: the form sends numbers as floats.
            let n = value
                .as_f64()
                .filter(|x| x.is_finite() && *x >= 1.0)
                .map(|x| Value::from(x.round() as u64))
                .unwrap_or(Value::Null);
            ses_calc::schema::set(input, path, n);
            return;
        }
        let Ok(mut typed) = serde_json::from_value::<Inputs>(input.clone()) else {
            ses_calc::schema::set(input, path, value);
            return;
        };
        let soil = match path {
            "/soil/gamma" => Some(SoilValue::Gamma),
            "/soil/phi" => Some(SoilValue::Phi),
            "/soil/cohesion" => Some(SoilValue::Cohesion),
            "/soil/q_allow" => Some(SoilValue::QAllow),
            _ => None,
        };
        match (soil, value.as_f64()) {
            (Some(which), Some(x)) => typed.soil.edit(which, x),
            _ if path == "/soil/preset" => {
                // A Bowles preset fills the soil values; "custom" keeps them.
                let id = value.as_str().unwrap_or("custom").to_string();
                match crate::soil::presets().into_iter().find(|p| p.id == id) {
                    Some(p) => {
                        typed.soil.description = format!("{} ({})", p.name, p.uscs);
                        typed.soil.gamma = p.gamma;
                        typed.soil.phi = p.phi;
                        typed.soil.cohesion = p.cohesion;
                        typed.soil.q_allow = p.q_allow;
                        typed.soil.sources = None;
                        typed.soil.preset = p.id;
                    }
                    None => typed.soil.preset = "custom".into(),
                }
            }
            _ if path == "/kind" => {
                let Ok(kind) = serde_json::from_value::<WallType>(value) else {
                    return;
                };
                if typed.kind == kind {
                    return;
                }
                typed.set_kind(kind);
            }
            _ => {
                ses_calc::schema::set(input, path, value);
                return;
            }
        }
        if let Ok(v) = serde_json::to_value(&typed) {
            *input = v;
        }
    }

    fn evaluate(&self, inputs: CalcInputs<'_>) -> Result<Outcome, CalcError> {
        let criteria: DesignCriteria = inputs.port("criteria")?;
        let mut parsed: Inputs = inputs.parse()?;
        refresh_lines(&mut parsed.loads.lines, &inputs, &criteria);
        let result = evaluate_retaining_wall(&parsed, &criteria);
        if result.sheet.steps.is_empty() && !result.designed {
            // Criteria the designer rejects outright (a zero height, a slope steeper than φ).
            let why = if result.sheet.warnings.is_empty() {
                result.message.clone()
            } else {
                result.sheet.warnings.join(" ")
            };
            return Err(CalcError::Invalid(why));
        }
        let passes = result.designed;
        Ok(Outcome::of(&result)?
            .governing(governing(&result.sheet))
            .passes(passes))
    }
}

fn refresh_lines(lines: &mut [LoadLine], inputs: &CalcInputs<'_>, criteria: &DesignCriteria) {
    let docs = inputs
        .bound
        .get("diaphragms")
        .or(inputs.bound.get("diaphragm"));
    for line in lines {
        if line.source != ses_calc::loads::source_building()
            && line.source != ses_calc::loads::source_diaphragm()
        {
            continue;
        }
        let mut typed = ses_calc::loads::TypedLoad {
            label: line.title.clone(),
            source: line.source.clone(),
            surface_id: line.surface_id.clone(),
            diaphragm_id: line.diaphragm_id.clone(),
            line: line.line.clone(),
            width_ft: line.width_ft,
            cases: line.cases.clone(),
            place: match line.place {
                LoadPlace::WallTop => "WallTop".into(),
                LoadPlace::Backfill => "Backfill".into(),
            },
            ..ses_calc::loads::TypedLoad::default()
        };
        ses_criteria::loads::refresh_loads(std::slice::from_mut(&mut typed), criteria, docs);
        if line.title.is_empty() {
            line.title = typed.label;
        }
        line.cases = typed.cases;
    }
}

/// v8 → v9: `design.thickness` (held for the designer) becomes
/// `wall.thickness`, the thickness your design is checked at, and the
/// optimized design is left free to choose its own.
fn migrate_held_thickness(input: &mut Value) {
    let held = input.pointer("/design/thickness").and_then(Value::as_f64);
    if let (Some(t), Some(wall)) = (held, input.get_mut("wall").and_then(Value::as_object_mut)) {
        wall.insert("thickness".into(), Value::from(t));
        if let Some(d) = input.get_mut("design").and_then(Value::as_object_mut) {
            d.insert("thickness".into(), Value::Null);
        }
    }
}

#[cfg(test)]
mod calculator_tests {
    use super::*;

    #[test]
    fn v8_held_thickness_becomes_the_entered_one() {
        let mut i = Inputs::default();
        i.wall.thickness = 8.0;
        i.design.thickness = Some(10.0);
        let v = serde_json::to_value(&i).unwrap();
        let m = RetainingWall.migrate(MethodVersion::legacy(8), v).unwrap();
        let back: Inputs = serde_json::from_value(m).unwrap();
        assert_eq!(back.wall.thickness, 10.0);
        assert_eq!(back.design.thickness, None);
        // Already v9: left alone.
        let v = serde_json::to_value(&i).unwrap();
        let m = RetainingWall.migrate(MethodVersion::legacy(9), v.clone()).unwrap();
        assert_eq!(m, v);
    }

    #[test]
    fn the_result_carries_your_design_and_the_optimized_one() {
        let mut i = Inputs::default();
        i.footing.width = 4.0;
        i.footing.heel = 18.0;
        let r = evaluate_retaining_wall(&i, &DesignCriteria::default());
        assert_eq!(r.wall.footing.width, 4.0);
        let o = r.optimized.as_ref().expect("optimized");
        assert!(o.designed, "{}", o.message);
        assert!(o.wall.footing.width < 4.0);
        assert!(!o.sheet.steps.is_empty());
        // Results stored before v9 have no optimized wall and still read.
        let mut v = serde_json::to_value(&r).unwrap();
        v.as_object_mut().unwrap().remove("optimized");
        let old: RetainingWallResult = serde_json::from_value(v).unwrap();
        assert!(old.optimized.is_none());
    }

    #[test]
    fn json_round_trip_for_both_wall_types() {
        let calc = RetainingWall;
        for input in [
            Inputs::default().with_optimized_sizes(),
            Inputs::cantilever_example().with_optimized_sizes(),
            Inputs::foundation_example().with_optimized_sizes(),
            Inputs::house_basement_example().with_optimized_sizes(),
        ] {
            let out = calc
                .run(&serde_json::to_value(&input).unwrap(), &[])
                .unwrap();
            assert!(!out.governing.is_empty());
            let r: RetainingWallResult = serde_json::from_value(out.result).unwrap();
            assert!(r.designed, "{}", r.message);
            assert_eq!(r.wall.kind, input.kind);
            assert!(r.sheet.all_ok && !r.sheet.steps.is_empty());
        }
        assert!(calc.run(&serde_json::json!({"wall": 1}), &[]).is_err());
    }

    /// aj, 2026-12-23: foundation walls are 8 in. unless the engineer says
    /// otherwise, and the starting wall passes with soil to its top.
    #[test]
    fn a_new_foundation_wall_is_eight_inches() {
        let blank: Inputs = serde_json::from_value(RetainingWall.blank()).unwrap();
        for i in [blank, Inputs::house_basement_example().with_optimized_sizes()] {
            assert_eq!(i.wall.thickness, 8.0);
            let r = evaluate_retaining_wall(&i, &DesignCriteria::default());
            assert!(r.sheet.all_ok, "{}: {:?}", i.meta.project, other_failures(&r.sheet));
            assert_eq!(r.optimized.expect("a designer's wall").wall.wall.thickness, 8.0);
        }
    }

    #[test]
    fn rejected_criteria_are_an_error() {
        let mut i = Inputs::cantilever_example();
        i.cant.slope = 40.0;
        assert!(
            RetainingWall
                .run(&serde_json::to_value(&i).unwrap(), &[])
                .is_err()
        );
    }

    #[test]
    fn stored_input_stays_small() {
        let n = serde_json::to_vec(&Inputs::cantilever_example())
            .unwrap()
            .len();
        assert!(n < 16 * 1024, "{n} bytes");
    }

    /// A wall can fail on bar development alone; the report must name it.
    #[test]
    fn every_failing_check_is_named() {
        let golden: Value = serde_json::from_str(include_str!("../../../crates/ses-calcs/goldens/retaining_wall/cantilever_sdc_d.json")).unwrap();
        let wall: Inputs = serde_json::from_value(golden["input"].clone()).unwrap();
        let mut sheet = evaluate_retaining_wall(&wall, &DesignCriteria::default()).sheet;
        for s in &mut sheet.steps {
            if let Some(c) = &mut s.check {
                c.ok = !s.title.starts_with("Development");
            }
        }
        let failing = sheet.steps.iter().filter(|s| s.check.as_ref().is_some_and(|c| !c.ok)).count();
        assert!(failing > 0);
        assert!(governing(&sheet).iter().all(|g| g.ok), "the chips alone would say it passes");
        assert_eq!(other_failures(&sheet).len(), failing);
    }
}

/// Worst moment, shear, bearing, overturning and sliding on a sheet: the
/// ratios the page header shows and QC reads.
pub fn governing(sheet: &Results) -> Vec<Governing> {
    const LABELS: [&str; 5] = ["Moment", "Shear", "Bearing", "Overturning", "Sliding"];
    let mut slots: [Option<(f64, bool)>; 5] = [None; 5];
    for (step, c) in sheet.steps.iter().filter_map(|s| Some((s, s.check.as_ref()?))) {
        let (Some(idx), Some(ratio)) = (slot(step, c), c.ratio) else {
            continue;
        };
        match slots[idx] {
            None => slots[idx] = Some((ratio, c.ok)),
            Some((prev, prev_ok)) if ratio > prev || (!c.ok && prev_ok) => slots[idx] = Some((ratio, c.ok)),
            _ => {}
        }
    }

    slots
        .iter()
        .zip(LABELS)
        .filter_map(|(slot, label)| slot.map(|(r, ok)| Governing::new(label, r, ok)))
        .collect()
}

/// The failing checks no chip of [`governing`] stands for (bar development,
/// bar spacing), each under its step's title. A report that lists only the
/// chips would leave them out.
pub fn other_failures(sheet: &Results) -> Vec<Governing> {
    sheet
        .steps
        .iter()
        .filter_map(|s| Some((s, s.check.as_ref().filter(|c| !c.ok)?)))
        .filter(|(s, c)| slot(s, c).is_none())
        .map(|(s, c)| Governing::new(s.title.clone(), c.ratio.unwrap_or(f64::INFINITY), false))
        .collect()
}

/// The chip a check belongs to: 0 moment, 1 shear, 2 bearing, 3 overturning,
/// 4 sliding.
fn slot(step: &calc::Step, c: &calc::Check) -> Option<usize> {
    c.ratio.filter(|x| x.is_finite())?;
    let blob = format!("{} {}", step.title, c.text).to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| blob.contains(w));
    match step.group {
        Group::WallFlexure => Some(0),
        Group::WallShear => Some(1),
        Group::Stability if has(&["overturn"]) => Some(3),
        Group::Stability if has(&["slid"]) => Some(4),
        Group::Stability if has(&["q_max", "bearing", "q_a"]) => Some(2),
        Group::Footing if has(&["v_u", "shear", "φv"]) => Some(1),
        Group::Footing if has(&["m_u", "moment", "φm"]) => Some(0),
        Group::Footing if has(&["q_max", "bearing"]) => Some(2),
        _ => None,
    }
}
