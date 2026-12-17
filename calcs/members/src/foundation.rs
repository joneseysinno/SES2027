//! Foundation member: bearing via ses-soil, footing flexure via ses-concrete.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_check::{CalcError, CaseLoads, Check, Step, aci, asce};
use ses_concrete::{phi_mn_rect, phi_vc_one_way, Bar, RectSection};
use ses_soil::{BearingInput, evaluate_bearing};

use ses_calc::fbd::{Diagram, FreeBody, Role, num};
use ses_calc::sketch::Fill;
use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};

pub mod page;

pub const ID: &str = "foundation";
/// 2 (2026-12-15): load combinations from the code library in the
/// project's ASCE 7 edition, every row (was 1.2D + 1.6L only).
pub const VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundationInput {
    /// Footing length, ft.
    pub length_ft: f64,
    /// Footing width, ft.
    pub width_ft: f64,
    /// Thickness, in.
    pub thickness_in: f64,
    pub allowable_pressure_psf: f64,
    /// Unfactored vertical loads from the column / wall (axial in lb).
    #[serde(default)]
    pub loads: CaseLoads,
    /// ASCE 7 edition key of the load combinations (`asce-7-22`): the
    /// project's. Empty means the SES default.
    #[serde(default)]
    pub asce7: String,
}

impl Default for FoundationInput {
    fn default() -> Self {
        Self {
            length_ft: 4.0,
            width_ft: 4.0,
            thickness_in: 12.0,
            allowable_pressure_psf: 3000.0,
            loads: CaseLoads::default(),
            asce7: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundationResult {
    pub service_load_kips: f64,
    pub bearing_ratio: f64,
    pub bearing_passes: bool,
    pub flexure_ratio: f64,
    pub shear_ratio: f64,
    pub passes: bool,
    pub steps: Vec<Step>,
    pub assumptions: Vec<String>,
    /// The numbers the free bodies are drawn from (ADR 0087).
    #[serde(default)]
    pub strip: FootingStrip,
}

/// A 1 ft strip across the footing's width: what each step sums.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FootingStrip {
    pub width_ft: f64,
    pub length_ft: f64,
    /// Column width assumed, ft.
    pub column_ft: f64,
    /// Service column load (governing 2.4.1 row), lb.
    pub p_service_lb: f64,
    /// Footing weight, psf.
    pub self_weight_psf: f64,
    /// Service bearing pressure, psf.
    pub q_psf: f64,
    /// Factored net pressure, psf.
    pub qu_psf: f64,
    pub cantilever_ft: f64,
    pub d_in: f64,
    /// Factored moment at the column face and shear at d from it, per ft.
    pub mu_lb_ft: f64,
    pub vu_lb: f64,
    pub phi_vc_lb: f64,
    pub asd_row: String,
    pub lrfd_row: String,
}

pub fn evaluate_foundation(input: &FoundationInput) -> Result<FoundationResult, CalcError> {
    for (label, v) in [
        ("Length", input.length_ft),
        ("Width", input.width_ft),
        ("Thickness", input.thickness_in),
        ("Allowable pressure", input.allowable_pressure_psf),
    ] {
        if !(v.is_finite() && v > 0.0) {
            return Err(CalcError::Invalid(format!(
                "{label} must be greater than zero"
            )));
        }
    }

    // The project's ASCE 7 rows from the code library: bearing is an
    // allowable check, so the governing 2.4.1 row; flexure and shear the
    // governing 2.3.1 row.
    use ses_codes::combos::{Loads, Set, governing};
    let loads = Loads::axial(&input.loads);
    let asd = governing(&input.asce7, Set::Asd, &loads).map_err(CalcError::Invalid)?;
    let lrfd = governing(&input.asce7, Set::Strength, &loads).map_err(CalcError::Invalid)?;
    let p_lb = asd.apply(&loads);
    let self_weight_kips =
        input.length_ft * input.width_ft * (input.thickness_in / 12.0) * 0.150;
    let bearing = evaluate_bearing(&BearingInput {
        load_kips: (p_lb / 1000.0).max(0.001),
        length_ft: input.length_ft,
        width_ft: input.width_ft,
        allowable_pressure_psf: input.allowable_pressure_psf,
        self_weight_kips,
    })?;

    // Strength flexure of a 1-ft strip at the face of a centered 12" column.
    let col = 12.0_f64; // in
    let cantilever_ft = (input.width_ft * 12.0 - col) / 2.0 / 12.0;
    let qu = lrfd.apply(&loads) / (input.length_ft * input.width_ft); // psf, net of footing weight
    let mu = qu * cantilever_ft * cantilever_ft / 2.0; // lb-ft/ft
    let d = input.thickness_in - 3.0; // 3" cover to bottom bars
    let flex = phi_mn_rect(RectSection {
        b: 12.0,
        d,
        as_: Bar::N5.area() * 12.0 / 12.0,
        fc: 3000.0,
        fy: 60_000.0,
        pu: 0.0,
    });
    let flex_ratio = if flex.phi_mn > 0.0 {
        mu / flex.phi_mn
    } else {
        0.0
    };
    let vu = qu * (cantilever_ft - d / 12.0).max(0.0);
    let phi_v = phi_vc_one_way(12.0, d, 3000.0, true);
    let shear_ratio = if phi_v > 0.0 { vu / phi_v } else { 0.0 };

    let passes = bearing.passes && flex_ratio <= 1.0 && shear_ratio <= 1.0;
    let steps = vec![
        Step {
            n: "1".into(),
            title: "Service bearing pressure".into(),
            refs: vec![asce("2.4.1", "Allowable stress load combinations")],
            formula: "q = P / A ≤ q_allow".into(),
            subst: format!(
                "{}: P = {:.1} kips; A = {:.1} sf",
                asd.name(),
                bearing.total_load_kips, bearing.area_sf
            ),
            result: format!("{:.0} psf (ratio {:.2})", bearing.applied_pressure_psf, bearing.demand_capacity_ratio),
            check: Some(Check {
                ok: bearing.passes,
                text: format!("q / q_allow = {:.2}", bearing.demand_capacity_ratio),
                ratio: Some(bearing.demand_capacity_ratio),
            }),
            note: format!("Governing service row {} of the linked column's loads.", asd.cite),
        },
        Step {
            n: "2".into(),
            title: "Footing flexure φMn".into(),
            refs: vec![asce("2.3.1", "Strength load combinations"), aci("13.3", "Shallow foundations"), aci("22.2", "Flexural strength")],
            formula: "M_u = q_u ℓ² / 2".into(),
            subst: format!("{}: q_u = {qu:.0} psf; ℓ = {cantilever_ft:.2} ft; M_u = {mu:.0} lb-ft/ft", lrfd.name()),
            result: format!("φMn = {:.0} lb-ft/ft", flex.phi_mn),
            check: Some(Check {
                ok: flex_ratio <= 1.0,
                text: format!("M_u / φMn = {:.2}", flex_ratio),
                ratio: Some(flex_ratio),
            }),
            note: String::new(),
        },
        Step {
            n: "3".into(),
            title: "Footing one-way shear φVc".into(),
            refs: vec![aci("13.3", "Shallow foundations"), aci("22.5", "One-way shear strength")],
            formula: "V_u = q_u (ℓ − d) ;  φV_c = φ 2λ√f′c b d".into(),
            subst: format!(
                "{}: q_u = {qu:.0} psf; ℓ − d = {cantilever_ft:.2} − {:.2} ft; V_u = {vu:.0} lb/ft",
                lrfd.name(),
                d / 12.0
            ),
            result: format!("φVc = {:.0} lb/ft", phi_v),
            check: Some(Check {
                ok: shear_ratio <= 1.0,
                text: format!("V_u / φVc = {:.2}", shear_ratio),
                ratio: Some(shear_ratio),
            }),
            note: "Taken at d from the column face; f′c = 3,000 psi, normalweight.".into(),
        },
    ];
    let strip = FootingStrip {
        width_ft: input.width_ft,
        length_ft: input.length_ft,
        column_ft: col / 12.0,
        p_service_lb: (p_lb).max(1.0),
        self_weight_psf: input.thickness_in / 12.0 * 150.0,
        q_psf: bearing.applied_pressure_psf,
        qu_psf: qu,
        cantilever_ft,
        d_in: d,
        mu_lb_ft: mu,
        vu_lb: vu,
        phi_vc_lb: phi_v,
        asd_row: asd.name().to_string(),
        lrfd_row: lrfd.name().to_string(),
    };

    Ok(FoundationResult {
        service_load_kips: bearing.total_load_kips,
        bearing_ratio: bearing.demand_capacity_ratio,
        bearing_passes: bearing.passes,
        flexure_ratio: flex_ratio,
        shear_ratio,
        passes,
        steps,
        strip,
        assumptions: vec![
            "Bearing uses unfactored service loads; flexure uses strength combinations.".into(),
            "Centered 12 in. column assumed for cantilever length.".into(),
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
        ],
    })
}

pub struct FoundationCalc;

impl Method for FoundationCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Foundation"
    }

    fn description(&self) -> &'static str {
        "Spread footing: soil bearing and concrete flexure/shear from linked column loads."
    }

    /// The project's design criteria pick the ASCE 7 edition of the load
    /// combinations.
    fn ports(&self) -> &'static [ses_calc::Port] {
        const PORTS: &[ses_calc::Port] = &[ses_calc::Port::CRITERIA];
        PORTS
    }

    fn version(&self) -> MethodVersion {
        MethodVersion::legacy(VERSION)
    }

    /// Inputs that can read the project's shared criteria values.
    fn links(&self) -> &'static [ses_calc::LinkField] {
        const LINKS: &[ses_calc::LinkField] = &[
            ses_calc::LinkField::new("/allowable_pressure_psf", "Allowable bearing", "soil.bearing_allowable", "psf"),
        ];
        LINKS
    }

    fn blank(&self) -> Value {
        serde_json::to_value(FoundationInput::default())
            .unwrap_or(Value::Object(Default::default()))
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let mut parsed: FoundationInput = inputs.parse()?;
        if let Some(k) = ses_criteria::bound_asce7(&inputs) {
            parsed.asce7 = k;
        }
        let result = evaluate_foundation(&parsed)?;
        let passes = result.passes;
        let gov = vec![
            Governing::new("Bearing", result.bearing_ratio, result.bearing_passes),
            Governing::ratio("Flexure", result.flexure_ratio),
            Governing::ratio("Shear", result.shear_ratio),
        ];
        Ok(Outcome::of(&result)?.governing(gov).passes(passes))
    }

    fn page(&self, input: &Value, outcome: &Outcome) -> Option<ses_calc::page::Page> {
        page::page(input, outcome)
    }

    fn kernels(&self, input: &Value, _outcome: &Outcome) -> Option<ses_calc::evaluate::Kernels> {
        let i: FoundationInput = serde_json::from_value(input.clone()).ok()?;
        Some(page::kernels(&i))
    }

    fn work(&self, _input: &Value, outcome: &Outcome) -> ses_calc::work::Work {
        match serde_json::from_value::<FoundationResult>(outcome.result.clone()) {
            Ok(r) => work_of(&r),
            Err(_) => ses_calc::work::Work::from_result(&outcome.result),
        }
    }
}

/// A 1 ft strip across the width under service loads: the column load
/// spread over the column, the footing's weight, and the soil pressure
/// that holds them.
pub fn bearing_body(s: &FootingStrip) -> FreeBody {
    let w = s.width_ft.max(0.5);
    let c = s.column_ft.min(w);
    let mut b = FreeBody::new("fbd-bearing", format!("Free body, 1 ft strip, service ({})", s.asd_row));
    b.node("A", [0.0, 0.0]);
    b.node("B", [w, 0.0]);
    b.member("m", "A", "B", 0.0, Fill::Concrete);
    let x0 = (w - c) / 2.0;
    let per_ft = s.p_service_lb / s.length_ft.max(0.5) / c.max(1e-6);
    b.line("m", x0, x0 + c, per_ft, per_ft, [0.0, -1.0], "Column load, per ft of footing length", Role::Applied);
    b.line("m", 0.0, w, s.self_weight_psf, s.self_weight_psf, [0.0, -1.0], "Footing weight", Role::Applied);
    if b.line("m", 0.0, w, s.q_psf, s.q_psf, [0.0, 1.0], "Soil bearing pressure q", Role::Reaction) {
        b.tag("q");
    }
    b.balanced = true;
    b
}

/// The same strip under the strength row: net soil pressure qu against the
/// column, with the moment it makes at the column face.
pub fn strength_body(s: &FootingStrip) -> FreeBody {
    let w = s.width_ft.max(0.5);
    let c = s.column_ft.min(w);
    let mut b = FreeBody::new("fbd-strength", format!("Free body, 1 ft strip, factored ({})", s.lrfd_row));
    b.node("A", [0.0, 0.0]);
    b.node("B", [w, 0.0]);
    b.member("m", "A", "B", (s.d_in + 3.0) / 12.0, Fill::Concrete);
    let x0 = (w - c) / 2.0;
    b.line("m", x0, x0 + c, s.qu_psf * w / c.max(1e-6), s.qu_psf * w / c.max(1e-6), [0.0, -1.0], "Column load Pu, per ft of footing length", Role::Applied);
    if b.line("m", 0.0, w, s.qu_psf, s.qu_psf, [0.0, 1.0], "Net factored soil pressure qu", Role::Reaction) {
        b.tag("qu");
    }
    b.balanced = true;
    b.note(format!("Flexure is checked at the column face, {} ft from the edge: Mu = {} ft·lb per ft (the cantilever below).", num(s.cantilever_ft), num(s.mu_lb_ft)));
    b.with_diagrams("m", &[Diagram::Shear, Diagram::Moment])
}

/// The cantilever from the column face to the edge, cut at the face.
pub fn cantilever_body(s: &FootingStrip, shear: bool) -> FreeBody {
    let l = s.cantilever_ft.max(0.1);
    let (id, title) = if shear {
        ("fbd-cantilever-shear", "Free body, cantilever from the column face (shear at d)")
    } else {
        ("fbd-cantilever", "Free body, cantilever from the column face")
    };
    let mut b = FreeBody::new(id, title);
    b.node("F", [0.0, 0.0]);
    b.node("E", [l, 0.0]);
    b.member("m", "F", "E", (s.d_in + 3.0) / 12.0, Fill::Concrete);
    if b.line("m", 0.0, l, s.qu_psf, s.qu_psf, [0.0, 1.0], "Net factored soil pressure qu", Role::Applied) {
        b.tag("qu");
    }
    b.cut("F");
    if shear {
        let d = s.d_in / 12.0;
        b.note(format!("Shear is taken at d = {} ft from the face: Vu = qu (ℓ − d) = {} lb/ft ≤ φVc = {} lb/ft.", num(d), num(s.vu_lb), num(s.phi_vc_lb)));
        b.with_diagrams("m", &[Diagram::Shear])
    } else {
        b.note(format!("Mu at the face = qu ℓ²/2 = {} ft·lb per ft.", num(s.mu_lb_ft)));
        b.with_diagrams("m", &[Diagram::Shear, Diagram::Moment])
    }
}

pub fn work_of(r: &FoundationResult) -> ses_calc::work::Work {
    let mut w = ses_calc::work::Work::of_steps(&r.steps);
    for (n, t) in w.titles() {
        if t.starts_with("Service bearing") {
            w.add_body(&n, bearing_body(&r.strip));
        } else if t.starts_with("Footing flexure") {
            w.add_body(&n, strength_body(&r.strip));
            w.add_body(&n, cantilever_body(&r.strip, false));
        } else if t.contains("shear") {
            w.add_body(&n, cantilever_body(&r.strip, true));
        }
    }
    let s = &r.strip;
    w.key = vec![
        ("Footing".into(), format!("{} × {} ft", num(s.length_ft), num(s.width_ft))),
        ("Bearing pressure q".into(), format!("{} psf ({:.0}%)", num(s.q_psf), r.bearing_ratio * 100.0)),
        ("Mu at the face".into(), format!("{} ft·lb/ft ({:.0}%)", num(s.mu_lb_ft), r.flexure_ratio * 100.0)),
        ("Vu at d".into(), format!("{} lb/ft ({:.0}%)", num(s.vu_lb), r.shear_ratio * 100.0)),
    ];
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_check::{CaseLoad, LoadCase};

    #[test]
    fn column_link_feeds_bearing() {
        let mut loads = CaseLoads::default();
        loads.push(CaseLoad::new(LoadCase::Dead, 20_000.0, 0.0, 0.0));
        loads.push(CaseLoad::new(LoadCase::Live, 10_000.0, 0.0, 0.0));
        let r = evaluate_foundation(&FoundationInput {
            length_ft: 5.0,
            width_ft: 5.0,
            thickness_in: 12.0,
            allowable_pressure_psf: 3000.0,
            loads,
            asce7: String::new(),
        })
        .unwrap();
        assert!(r.bearing_ratio > 0.0);
        assert!(r.service_load_kips > 30.0);
        // Every free body closes, and the cantilever's face moment is Mu.
        assert!(bearing_body(&r.strip).closes(1e-9));
        assert!(strength_body(&r.strip).closes(1e-9));
        let c = cantilever_body(&r.strip, false);
        assert!(c.closes(1e-9));
        let m = c.stations("m", 50).iter().map(|x| x.m.abs()).fold(0.0, f64::max);
        assert!((m - r.strip.mu_lb_ft).abs() < 1e-4 * m.max(1.0), "{m} vs {}", r.strip.mu_lb_ft);
    }
}
