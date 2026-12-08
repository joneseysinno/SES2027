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
pub mod fbd;
pub mod inputs;
pub mod math;
pub mod rebar;
pub mod refs;
pub mod report;
pub mod schedule;
pub mod soil;

pub use calc::{Check, Group, Results, Step, analyze, analyze_for, combination_names};
pub use cantilever::CantSummary;
pub use design::{Solved, apply_overrides, design_summary, design_wall, solve};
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

use ses_calc::{Governing, Inputs as CalcInputs, Method, MethodVersion, Outcome, Port};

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
pub const VERSION: u32 = 8;

/// What a run stores: the criteria redesigned into a wall, and its calculation sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetainingWallResult {
    /// True when a wall passing every check was found.
    pub designed: bool,
    /// One-line design summary, or why no design passes.
    pub message: String,
    /// The designed wall (the sizes last tried when nothing passes).
    pub wall: Inputs,
    /// The calculation sheet for `wall`.
    pub sheet: Results,
}

/// Redesign from the criteria and analyse the result.
///
/// `criteria` supplies the project Seismic Design Category (when a USGS
/// snapshot is present) so category D/E/F can require a seismic earth-pressure method.
pub fn evaluate_retaining_wall(input: &Inputs, criteria: &DesignCriteria) -> RetainingWallResult {
    let solved = solve(input);
    let sdc = criteria.seismic.as_ref().map(|s| s.sdc.as_str());
    let mut sheet = analyze_for(&solved.inputs, sdc);
    finite(&mut sheet);
    RetainingWallResult {
        designed: solved.ok && sheet.all_ok,
        message: solved.message,
        wall: solved.inputs,
        sheet,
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
        MethodVersion::legacy(VERSION)
    }

    fn ports(&self) -> &'static [Port] {
        &[Port::CRITERIA]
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

    fn blank(&self) -> Value {
        serde_json::to_value(Inputs::cantilever_example())
            .unwrap_or(Value::Object(Default::default()))
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(describe::schema())
    }

    fn sketch(&self, input: &Value) -> Option<ses_calc::Sketch> {
        describe::sketch_value(input)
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
        let parsed: Inputs = inputs.parse()?;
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

#[cfg(test)]
mod calculator_tests {
    use super::*;

    #[test]
    fn json_round_trip_for_both_wall_types() {
        let calc = RetainingWall;
        for input in [Inputs::default(), Inputs::cantilever_example()] {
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
}

/// Worst moment, shear, bearing, overturning and sliding on a sheet: the
/// ratios the page header shows and QC reads.
pub fn governing(sheet: &Results) -> Vec<Governing> {
    // 0 Moment, 1 Shear, 2 Bearing, 3 Overturning, 4 Sliding
    const LABELS: [&str; 5] = ["Moment", "Shear", "Bearing", "Overturning", "Sliding"];
    let mut slots: [Option<(f64, bool)>; 5] = [None; 5];
    let mut keep = |idx: usize, ratio: f64, ok: bool| match slots[idx] {
        None => slots[idx] = Some((ratio, ok)),
        Some((prev, prev_ok)) if ratio > prev || (!ok && prev_ok) => slots[idx] = Some((ratio, ok)),
        _ => {}
    };

    for step in sheet.steps.iter() {
        let Some(c) = step.check.as_ref() else {
            continue;
        };
        let Some(ratio) = c.ratio.filter(|x| x.is_finite()) else {
            continue;
        };
        let blob = format!("{} {}", step.title, c.text).to_ascii_lowercase();
        match step.group {
            Group::WallFlexure => keep(0, ratio, c.ok),
            Group::WallShear => keep(1, ratio, c.ok),
            Group::Stability => {
                if blob.contains("overturn") {
                    keep(3, ratio, c.ok);
                } else if blob.contains("slid") {
                    keep(4, ratio, c.ok);
                } else if blob.contains("q_max") || blob.contains("bearing") || blob.contains("q_a")
                {
                    keep(2, ratio, c.ok);
                }
            }
            Group::Footing => {
                if blob.contains("v_u") || blob.contains("shear") || blob.contains("φv") {
                    keep(1, ratio, c.ok);
                } else if blob.contains("m_u") || blob.contains("moment") || blob.contains("φm") {
                    keep(0, ratio, c.ok);
                } else if blob.contains("q_max") || blob.contains("bearing") {
                    keep(2, ratio, c.ok);
                }
            }
            _ => {}
        }
    }

    slots
        .iter()
        .zip(LABELS)
        .filter_map(|(slot, label)| slot.map(|(r, ok)| Governing::new(label, r, ok)))
        .collect()
}
