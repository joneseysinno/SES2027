//! Outrigger crane-pad bearing check.
//!
//! Thin wrapper around [`ses_soil::bearing`] that keeps the stored calculator
//! id and wire types stable.

mod describe;
mod form;
pub mod own;

pub use describe::{schema, views};

pub use form::parse_crane_pad;
pub use own::OwnValues;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_check::{CalcError, Check, Step};
use ses_soil::{BearingInput, evaluate_bearing};

use ses_calc::fbd;
use ses_calc::own::{Replaced, own_note, own_step};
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
    /// The engineer's own values, in place of the calculator's.
    #[serde(default, skip_serializing_if = "own::is_blank")]
    pub own: OwnValues,
}

impl Default for CranePadInput {
    fn default() -> Self {
        Self {
            outrigger_reaction_kips: 60.0,
            pad_length_ft: 4.0,
            pad_width_ft: 4.0,
            allowable_pressure_psf: 4000.0,
            pad_self_weight_kips: 0.0,
            own: OwnValues::default(),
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
    own::refuse(input).map_err(CalcError::Invalid)?;
    let f = Factors::of(input);
    let mut r = evaluate_bearing(&BearingInput {
        load_kips: f.impact * input.outrigger_reaction_kips,
        length_ft: input.pad_length_ft,
        width_ft: input.pad_width_ft,
        allowable_pressure_psf: input.allowable_pressure_psf,
        self_weight_kips: input.pad_self_weight_kips,
    })?;
    let more = f.peak / f.contact;
    r.applied_pressure_psf *= more;
    r.demand_capacity_ratio *= more;
    r.passes = r.demand_capacity_ratio <= 1.0;
    r.min_square_side_ft = own::square(r.total_load_kips * 1000.0, input.allowable_pressure_psf, f.contact, f.e_l, f.e_w);
    let centred = f.peak == 1.0;
    let set = own::replaced(input);
    let mut assumptions = vec![
        match (centred, f.contact == 1.0) {
            (true, true) => "Pressure is uniform over the full pad area (rigid pad, load at the centroid).".into(),
            (true, false) => format!("Pressure is uniform over {} of the pad area; the load is at the centroid.", fbd::num(f.contact)),
            (false, _) => "The load is off the centre of a rigid pad, so the pressure is largest at the near edge and that edge is checked.".to_string(),
        },
        if f.impact == 1.0 {
            "The reaction is the factored-as-entered vertical load; no dynamic or impact amplification is added.".into()
        } else {
            format!("The reaction is multiplied by an impact factor of {}. The pad's own weight is not.", fbd::num(f.impact))
        },
        "The allowable pressure is taken as given and compared directly; it is not adjusted for pad size, depth, or soil conditions.".into(),
        "Pad bending, punching, and settlement are not checked.".into(),
    ];
    if !set.is_empty() {
        assumptions.push(own_note(&set, &input.own.why));
    }
    Ok(CranePadResult {
        area_sf: r.area_sf,
        total_load_kips: r.total_load_kips,
        applied_pressure_psf: r.applied_pressure_psf,
        demand_capacity_ratio: r.demand_capacity_ratio,
        passes: r.passes,
        min_square_pad_side_ft: r.min_square_side_ft,
        steps: steps(input, &f, &r, &set),
        assumptions,
    })
}

/// What the check works with: the calculator's value, or the engineer's.
struct Factors {
    impact: f64,
    contact: f64,
    e_l: f64,
    e_w: f64,
    /// Largest over average pressure, from the load off centre.
    peak: f64,
}

impl Factors {
    fn of(i: &CranePadInput) -> Self {
        let o = &i.own;
        let (e_l, e_w) = (o.e_l_ft.unwrap_or(0.0), o.e_w_ft.unwrap_or(0.0));
        Self {
            impact: o.impact.unwrap_or(1.0),
            contact: o.contact.unwrap_or(1.0),
            e_l,
            e_w,
            peak: own::peak(e_l / i.pad_length_ft, e_w / i.pad_width_ft),
        }
    }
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
fn steps(i: &CranePadInput, f: &Factors, r: &ses_soil::BearingResult, set: &[Replaced]) -> Vec<Step> {
    let mut out = vec![s(
        "1",
        "Contact area",
        "A = L × W",
        format!("A = {:.2} × {:.2}", i.pad_length_ft, i.pad_width_ft),
        format!("A = {:.2} ft²", r.area_sf),
    )];
    if !set.is_empty() {
        let (title, formula, was, now) = own_step(set, &i.own.why);
        out.push(s("1.1", &title, &formula, was, now));
    }
    out.push(if f.impact == 1.0 {
        s(
            "2",
            "Load on the ground",
            "P = R + W_pad",
            format!("P = {:.2} + {:.2}", i.outrigger_reaction_kips, i.pad_self_weight_kips),
            format!("P = {:.2} kip", r.total_load_kips),
        )
    } else {
        s(
            "2",
            "Load on the ground",
            "P = I R + W_pad",
            format!("P = {} × {:.2} + {:.2}", fbd::num(f.impact), i.outrigger_reaction_kips, i.pad_self_weight_kips),
            format!("P = {:.2} kip", r.total_load_kips),
        )
    });
    // The part bearing and the edge factor show only where they count.
    let (part, share) = if f.contact == 1.0 { ("A", String::new()) } else { ("(η A)", format!(" / {}", fbd::num(f.contact))) };
    if f.peak != 1.0 {
        let (a, b) = (f.e_l / i.pad_length_ft, f.e_w / i.pad_width_ft);
        let way = |e: f64, side: f64, n: &str| {
            if e / side <= 1.0 / 6.0 {
                (format!("(1 + 6 e_{n} / {n})"), format!("(1 + 6 × {e:.2} / {side:.2})"))
            } else {
                (format!("2 / [3 (1/2 − e_{n} / {n})]"), format!("2 / [3 (1/2 − {e:.2} / {side:.2})]"))
            }
        };
        let (l, w) = (way(f.e_l, i.pad_length_ft, "L"), way(f.e_w, i.pad_width_ft, "W"));
        let whole = a + b <= 1.0 / 6.0;
        let (formula, subst) = if f.e_w == 0.0 {
            (l.0, l.1)
        } else if f.e_l == 0.0 {
            (w.0, w.1)
        } else if whole {
            (
                "1 + 6 e_L / L + 6 e_W / W".into(),
                format!("1 + 6 × {:.2} / {:.2} + 6 × {:.2} / {:.2}", f.e_l, i.pad_length_ft, f.e_w, i.pad_width_ft),
            )
        } else {
            (format!("{} × {}", l.0, w.0), format!("{} × {}", l.1, w.1))
        };
        let mut e = s("2.1", "Load off the centre of the pad", &format!("k = {formula}"), format!("k = {subst}"), format!("k = {:.3}", f.peak));
        e.note = if whole {
            "The whole pad stays in contact. k is the pressure at the near edge over the average.".into()
        } else if f.e_l > 0.0 && f.e_w > 0.0 {
            "Part of the pad lifts. With the load off centre both ways, the product of the two is used, which is never less than the exact corner pressure.".into()
        } else {
            "Part of the pad lifts, so the pressure is a triangle with its middle under the load.".into()
        };
        if i.pad_self_weight_kips > 0.0 {
            e.note.push_str(" The pad's own weight is at the middle, so counting all of P off centre is on the safe side.");
        }
        out.push(e);
    }
    let (k, by) = if f.peak == 1.0 { ("", String::new()) } else { ("k ", format!("{:.3} × ", f.peak)) };
    let mut ratio = s(
        "3",
        "Bearing pressure against the allowable",
        &format!("q = {k}P / {part} ≤ q_a"),
        format!(
            "q = {by}{:.2} × 1,000 / {:.2}{share} ;  ratio = {:.0} / {:.0}",
            r.total_load_kips, r.area_sf, r.applied_pressure_psf, i.allowable_pressure_psf
        ),
        format!("q = {:.0} psf ;  ratio = {:.3}", r.applied_pressure_psf, r.demand_capacity_ratio),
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
    out.push(ratio);
    let b = r.min_square_side_ft;
    let mut side = if f.peak == 1.0 {
        s(
            "4",
            "Smallest square pad",
            &format!("B = √(P / {})", if f.contact == 1.0 { "q_a" } else { "(η q_a)" }),
            format!("B = √({:.2} × 1,000 / {:.0}{share})", r.total_load_kips, i.allowable_pressure_psf),
            format!("B = {b:.2} ft"),
        )
    } else {
        s(
            "4",
            "Smallest square pad",
            &format!("k P / ({} B²) = q_a", if f.contact == 1.0 { "1" } else { "η" }).replace("(1 B²)", "B²"),
            format!("{:.3} × {:.2} × 1,000 / {b:.2}²{share} = {:.0} psf", own::peak(f.e_l / b, f.e_w / b), r.total_load_kips, i.allowable_pressure_psf),
            format!("B = {b:.2} ft"),
        )
    };
    side.note = if f.peak == 1.0 {
        "With the pad's own weight held at the entered value.".into()
    } else {
        "With the pad's own weight and the distance off centre held at the entered values. Found by trial, because k depends on B.".into()
    };
    out.push(side);
    out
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
        MethodVersion::new(VERSION as u16, 3, 0)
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

    fn in_use(&self, input: &Value) -> Vec<ses_calc::schema::InUse> {
        serde_json::from_value::<CranePadInput>(input.clone())
            .map(|i| ses_calc::own_form::in_use(own::assumed(&i), &[]))
            .unwrap_or_default()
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

    /// What the pad puts on the ground, as lifted (ADR 0170).
    fn gives(&self, _input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        g.read(result, "/total_load_kips", "load", "On the ground", "Outrigger, impact and pad weight", "kips");
        g.read(result, "/applied_pressure_psf", "pressure", "On the ground", "Largest pressure under the pad", "psf");
        g.read(result, "/min_square_pad_side_ft", "square_side", "Pad", "Side of the least square pad that works", "ft");
        g.list()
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
/// its full width that holds them (ADR 0087).
pub fn pad_body(i: &CranePadInput, r: &CranePadResult) -> ses_calc::fbd::FreeBody {
    use ses_calc::fbd::{FreeBody, Role, Units};
    let l = i.pad_length_ft.max(0.1);
    let w = i.pad_width_ft.max(0.1);
    let mut b = FreeBody::new("fbd-pad", "Free body, pad on the ground (elevation along L)").units(Units::kip_ft());
    b.node("A", [0.0, 0.0]);
    let f = Factors::of(i);
    b.node("C", [l / 2.0 + f.e_l, 0.0]);
    b.node("B", [l, 0.0]);
    b.member("m", "A", "B", (l.max(w) * 0.05).max(0.2), ses_calc::sketch::Fill::Structure);
    let name = if f.impact == 1.0 { "Outrigger reaction R".to_string() } else { format!("Outrigger reaction R, times impact {}", fbd::num(f.impact)) };
    if b.force("C", [0.0, -f.impact * i.outrigger_reaction_kips], name, Role::Applied) {
        b.tag("R");
    }
    if b.line("m", 0.0, l, i.pad_self_weight_kips / l, i.pad_self_weight_kips / l, [0.0, -1.0], "Pad weight, per ft of length", Role::Applied) {
        b.tag("Wpad");
    }
    // Per ft of length, all of the width together.
    let p = r.total_load_kips;
    if f.contact == 1.0 && f.peak == 1.0 {
        let q = r.applied_pressure_psf * w / 1000.0;
        if b.line("m", 0.0, l, q, q, [0.0, 1.0], format!("Soil pressure q = {} psf × W = {} ft", fbd::num(r.applied_pressure_psf), fbd::num(w)), Role::Reaction) {
            b.tag("q");
        }
    } else {
        // The pad's weight is at the middle, so the total sits a little
        // nearer the middle than the outrigger; the check keeps it at e.
        let e = f.impact * i.outrigger_reaction_kips * f.e_l / p;
        let (from, q0, q1) = if e <= l / 6.0 {
            (0.0, p / l * (1.0 - 6.0 * e / l), p / l * (1.0 + 6.0 * e / l))
        } else {
            let on = 3.0 * (l / 2.0 - e);
            (l - on, 0.0, 2.0 * p / on)
        };
        if b.line("m", from, l, q0, q1, [0.0, 1.0], format!("Soil pressure, all of the width together. The largest is q = {} psf", fbd::num(r.applied_pressure_psf)), Role::Reaction) {
            b.tag("q");
        }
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
            ..CranePadInput::default()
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

    #[test]
    fn gives_what_it_puts_on_the_ground() {
        let r = evaluate_crane_pad(&input()).unwrap();
        let g = CranePad.gives(&Value::Null, &serde_json::to_value(&r).unwrap());
        let of = |k: &str| g.iter().find(|g| g.key == k).map(|g| (g.value, g.unit));
        assert_eq!(of("load"), Some((r.total_load_kips, "kips")));
        assert_eq!(of("pressure"), Some((r.applied_pressure_psf, "psf")));
    }
}
