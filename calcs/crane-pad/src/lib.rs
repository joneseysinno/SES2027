//! Outrigger crane-pad bearing check.
//!
//! Thin wrapper around [`ses_soil::bearing`] that keeps the stored calculator
//! id and wire types stable.

mod describe;
mod form;

pub use describe::{schema, views};

pub use form::parse_crane_pad;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_check::{CalcError, Check, Step};
use ses_soil::{BearingInput, evaluate_bearing};

use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};

pub const ID: &str = "crane_pad_bearing";
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CranePadInput {
    /// Vertical outrigger reaction, kips.
    pub outrigger_reaction_kips: f64,
    /// Pad length, feet.
    pub pad_length_ft: f64,
    /// Pad width, feet.
    pub pad_width_ft: f64,
    /// Allowable ground bearing pressure, psf.
    pub allowable_pressure_psf: f64,
    /// Weight of the pad itself, kips. Optional; defaults to zero.
    #[serde(default)]
    pub pad_self_weight_kips: f64,
}

impl Default for CranePadInput {
    fn default() -> Self {
        Self {
            outrigger_reaction_kips: 60.0,
            pad_length_ft: 4.0,
            pad_width_ft: 4.0,
            allowable_pressure_psf: 4000.0,
            pad_self_weight_kips: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CranePadResult {
    /// Contact area, square feet.
    pub area_sf: f64,
    /// Reaction plus pad self weight, kips.
    pub total_load_kips: f64,
    /// Applied bearing pressure, psf.
    pub applied_pressure_psf: f64,
    /// Applied divided by allowable. At or below 1.0 passes.
    pub demand_capacity_ratio: f64,
    pub passes: bool,
    /// The smallest square pad that would bring the ratio to 1.0, feet.
    pub min_square_pad_side_ft: f64,
    pub assumptions: Vec<String>,
    /// The calculation, step by step, as printed and audited.
    #[serde(default)]
    pub steps: Vec<Step>,
}

pub fn evaluate_crane_pad(input: &CranePadInput) -> Result<CranePadResult, CalcError> {
    let r = evaluate_bearing(&BearingInput {
        load_kips: input.outrigger_reaction_kips,
        length_ft: input.pad_length_ft,
        width_ft: input.pad_width_ft,
        allowable_pressure_psf: input.allowable_pressure_psf,
        self_weight_kips: input.pad_self_weight_kips,
    })?;
    Ok(CranePadResult {
        area_sf: r.area_sf,
        total_load_kips: r.total_load_kips,
        applied_pressure_psf: r.applied_pressure_psf,
        demand_capacity_ratio: r.demand_capacity_ratio,
        passes: r.passes,
        min_square_pad_side_ft: r.min_square_side_ft,
        steps: steps(input, &r),
        assumptions: vec![
            "Pressure is uniform over the full pad area (rigid pad, load at the centroid).".into(),
            "The reaction is the factored-as-entered vertical load; no dynamic or impact amplification is added.".into(),
            "The allowable pressure is taken as given and compared directly; it is not adjusted for pad size, depth, or soil conditions.".into(),
            "Pad bending, punching, and settlement are not checked.".into(),
        ],
    })
}

fn s(n: &str, title: &str, formula: &str, subst: String, result: String) -> Step {
    Step {
        n: n.into(),
        title: title.into(),
        refs: Vec::new(),
        formula: formula.into(),
        subst,
        result,
        check: None,
        note: String::new(),
    }
}

/// Area, load, pressure and the check, with the smallest square pad.
fn steps(i: &CranePadInput, r: &ses_soil::BearingResult) -> Vec<Step> {
    let mut ratio = s(
        "3",
        "Bearing pressure against the allowable",
        "q = P / A ≤ q_a",
        format!(
            "q = {:.2} × 1,000 / {:.2} ;  ratio = {:.0} / {:.0}",
            r.total_load_kips, r.area_sf, r.applied_pressure_psf, i.allowable_pressure_psf
        ),
        format!(
            "q = {:.0} psf ;  ratio = {:.3}",
            r.applied_pressure_psf, r.demand_capacity_ratio
        ),
    );
    ratio.check = Some(Check {
        ok: r.passes,
        text: format!(
            "q = {:.0} psf {} q_a = {:.0} psf",
            r.applied_pressure_psf,
            if r.passes { "≤" } else { ">" },
            i.allowable_pressure_psf
        ),
        ratio: r.demand_capacity_ratio.is_finite().then_some(r.demand_capacity_ratio),
    });
    let mut side = s(
        "4",
        "Smallest square pad",
        "B = √(P / q_a)",
        format!("B = √({:.2} × 1,000 / {:.0})", r.total_load_kips, i.allowable_pressure_psf),
        format!("B = {:.2} ft", r.min_square_side_ft),
    );
    side.note = "With the pad's own weight held at the entered value.".into();
    vec![
        s(
            "1",
            "Contact area",
            "A = L × W",
            format!("A = {:.2} × {:.2}", i.pad_length_ft, i.pad_width_ft),
            format!("A = {:.2} ft²", r.area_sf),
        ),
        s(
            "2",
            "Load on the ground",
            "P = R + W_pad",
            format!("P = {:.2} + {:.2}", i.outrigger_reaction_kips, i.pad_self_weight_kips),
            format!("P = {:.2} kip", r.total_load_kips),
        ),
        ratio,
        side,
    ]
}

/// The bearing ratio the page header shows and QC reads.
pub fn governing(result: &CranePadResult) -> Vec<Governing> {
    vec![Governing::new("Bearing", result.demand_capacity_ratio, result.passes)]
}

pub struct CranePad;

impl Method for CranePad {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Crane pad bearing check"
    }

    fn description(&self) -> &'static str {
        "Outrigger reaction over pad area, compared with allowable ground pressure."
    }

    fn version(&self) -> MethodVersion {
        MethodVersion::new(VERSION as u16, 1, 0)
    }

    /// Inputs that can read the project's shared criteria values.
    fn links(&self) -> &'static [ses_calc::LinkField] {
        const LINKS: &[ses_calc::LinkField] = &[
            // Pads usually bear on mats or prepared ground, not the building's
            // design soil: offered, never linked by itself.
            ses_calc::LinkField::new("/allowable_pressure_psf", "Allowable bearing", "soil.bearing_allowable", "psf").manual(),
        ];
        LINKS
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(describe::schema())
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        describe::views(input)
    }

    fn work(&self, input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        match (serde_json::from_value::<CranePadInput>(input.clone()), serde_json::from_value::<CranePadResult>(outcome.result.clone())) {
            (Ok(i), Ok(r)) => work_of(input, &i, &r),
            _ => ses_calc::work::Work::from_result(&outcome.result),
        }
    }

    fn blank(&self) -> Value {
        serde_json::to_value(CranePadInput::default()).unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let parsed: CranePadInput = inputs.parse()?;
        let result = evaluate_crane_pad(&parsed)?;
        let passes = result.passes;
        Ok(Outcome::of(&result)?.governing(governing(&result)).passes(passes))
    }
}

/// The pad in elevation along its length, kips and ft: the outrigger
/// reaction at the centroid, the pad's weight, and the soil pressure over
/// its full width that holds them (ADR 0086).
pub fn pad_body(i: &CranePadInput, r: &CranePadResult) -> ses_calc::fbd::FreeBody {
    use ses_calc::fbd::{FreeBody, Role, Units};
    let l = i.pad_length_ft.max(0.1);
    let w = i.pad_width_ft.max(0.1);
    let mut b = FreeBody::new("fbd-pad", "Free body, pad on the ground (elevation along L)").units(Units::kip_ft());
    b.node("A", [0.0, 0.0]);
    b.node("C", [l / 2.0, 0.0]);
    b.node("B", [l, 0.0]);
    b.member("m", "A", "B", (l.max(w) * 0.05).max(0.2), ses_calc::sketch::Fill::Structure);
    if b.force("C", [0.0, -i.outrigger_reaction_kips], "Outrigger reaction R", Role::Applied) {
        b.tag("R");
    }
    if b.line("m", 0.0, l, i.pad_self_weight_kips / l, i.pad_self_weight_kips / l, [0.0, -1.0], "Pad weight, per ft of length", Role::Applied) {
        b.tag("Wpad");
    }
    let q = r.applied_pressure_psf * w / 1000.0;
    if b.line("m", 0.0, l, q, q, [0.0, 1.0], format!("Soil pressure q = {} psf × W = {} ft", ses_calc::fbd::num(r.applied_pressure_psf), ses_calc::fbd::num(w)), Role::Reaction) {
        b.tag("q");
    }
    b.balanced = true;
    b
}

fn work_of(input: &Value, i: &CranePadInput, r: &CranePadResult) -> ses_calc::work::Work {
    let mut w = ses_calc::work::Work::of_steps(&r.steps);
    let views = describe::views(input);
    for (n, t) in w.titles() {
        if t == "Contact area" {
            for v in &views {
                w.add_view(&n, v.clone());
            }
        } else {
            w.add_body(&n, pad_body(i, r));
        }
    }
    w.key = vec![
        ("Pad".into(), format!("{} × {} ft", ses_calc::fbd::num(i.pad_length_ft), ses_calc::fbd::num(i.pad_width_ft))),
        ("Bearing pressure".into(), format!("q {} · allowable {} psf", ses_calc::fbd::num(r.applied_pressure_psf), ses_calc::fbd::num(i.allowable_pressure_psf))),
        ("Smallest square pad".into(), format!("{} ft", ses_calc::fbd::num(r.min_square_pad_side_ft))),
    ];
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> CranePadInput {
        CranePadInput {
            outrigger_reaction_kips: 60.0,
            pad_length_ft: 4.0,
            pad_width_ft: 4.0,
            allowable_pressure_psf: 4000.0,
            pad_self_weight_kips: 0.0,
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn known_case_passes() {
        let r = evaluate_crane_pad(&input()).unwrap();
        assert!(close(r.area_sf, 16.0));
        assert!(close(r.applied_pressure_psf, 3750.0));
        assert!(close(r.demand_capacity_ratio, 0.9375));
        assert!(r.passes);
    }

    #[test]
    fn self_weight_is_added_to_the_load() {
        let mut i = input();
        i.pad_self_weight_kips = 4.0;
        let r = evaluate_crane_pad(&i).unwrap();
        assert!(close(r.total_load_kips, 64.0));
        assert!(close(r.applied_pressure_psf, 4000.0));
        assert!(close(r.demand_capacity_ratio, 1.0));
        assert!(r.passes, "exactly at allowable passes");
    }

    #[test]
    fn overstressed_pad_fails() {
        let mut i = input();
        i.pad_length_ft = 3.0;
        i.pad_width_ft = 3.0;
        let r = evaluate_crane_pad(&i).unwrap();
        assert!(!r.passes);
        assert!(r.demand_capacity_ratio > 1.0);
    }

    #[test]
    fn minimum_square_pad_brings_ratio_to_one() {
        let mut i = input();
        let side = evaluate_crane_pad(&i).unwrap().min_square_pad_side_ft;
        i.pad_length_ft = side;
        i.pad_width_ft = side;
        let r = evaluate_crane_pad(&i).unwrap();
        assert!((r.demand_capacity_ratio - 1.0).abs() < 1e-9);
    }

    #[test]
    fn rejects_bad_inputs() {
        for mutate in [
            |i: &mut CranePadInput| i.outrigger_reaction_kips = 0.0,
            |i: &mut CranePadInput| i.pad_length_ft = -1.0,
            |i: &mut CranePadInput| i.pad_width_ft = f64::NAN,
            |i: &mut CranePadInput| i.allowable_pressure_psf = 0.0,
            |i: &mut CranePadInput| i.pad_self_weight_kips = -0.5,
            |i: &mut CranePadInput| i.outrigger_reaction_kips = f64::INFINITY,
        ] {
            let mut i = input();
            mutate(&mut i);
            assert!(evaluate_crane_pad(&i).is_err());
        }
    }

    #[test]
    fn json_round_trip_through_the_trait() {
        let calc = CranePad;
        let out = calc
            .run(
                &serde_json::json!({
                    "outrigger_reaction_kips": 60.0,
                    "pad_length_ft": 4.0,
                    "pad_width_ft": 4.0,
                    "allowable_pressure_psf": 4000.0
                }),
                &[],
            )
            .unwrap();
        let result: CranePadResult = serde_json::from_value(out.result).unwrap();
        assert!(result.passes);
        assert!(
            calc.run(&serde_json::json!({"pad_length_ft": 4}), &[]).is_err()
        );
    }
}
