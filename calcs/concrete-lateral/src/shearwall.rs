//! Method `concrete.special_shearwall`: one special structural wall, checked
//! in plane at the critical section. Demands are typed. Coupling beams, wall
//! piers and openings are other methods.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ses_calc::{Governing, Inputs, LinkField, Method, MethodVersion};
pub use ses_check::Step;
use ses_check::{CalcError, Check, CodeRef};
use ses_concrete::rebar::Bar;
use ses_concrete::wall::{
    BoundaryMethod, Demand, DirectionStrength, EndBars, SectionStrength, WallProblem,
    evaluate as wall_evaluate,
};

use crate::describe::{self, GOVERNING};

pub const ID: &str = "concrete.special_shearwall";
pub const VERSION: MethodVersion = MethodVersion::new(1, 0, 0);

const LINKS: &[LinkField] = &[
    LinkField::new("/fc_psi", "f′c", "concrete.fc", "psi"),
    LinkField::new("/fy_psi", "fy", "rebar.fy", "psi"),
    LinkField::new("/fyt_psi", "fyt", "rebar.fy", "psi"),
];

/// How many curtains of web reinforcement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Curtains {
    One,
    Two,
}

impl Curtains {
    fn count(self) -> u32 {
        match self {
            Curtains::One => 1,
            Curtains::Two => 2,
        }
    }
}

/// Vertical bars gathered at one end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EndInput {
    pub length_in: f64,
    /// Thicker than the web for a barbell. Absent: the web thickness.
    #[serde(default)]
    pub thickness_in: Option<f64>,
    pub count: f64,
    pub bar: Bar,
}

/// One factored combination. Compression is positive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DemandRow {
    pub name: String,
    pub pu_kips: f64,
    pub mu_kip_ft: f64,
    pub vu_kips: f64,
}

/// What the sheet stores. Lengths of the wall are feet; thicknesses, cover
/// and bar spacing are inches; stresses are psi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpecialWallInput {
    pub hw_ft: f64,
    pub lw_ft: f64,
    pub tw_in: f64,
    pub cover_in: f64,
    pub curtains: Curtains,
    pub fc_psi: f64,
    pub fy_psi: f64,
    pub fyt_psi: f64,
    pub lambda: f64,
    pub vertical_bar: Bar,
    pub vertical_spacing_in: f64,
    pub horizontal_bar: Bar,
    pub horizontal_spacing_in: f64,
    pub symmetric: bool,
    pub left: EndInput,
    pub right: EndInput,
    pub tie_bar: Bar,
    pub tie_spacing_in: f64,
    pub legs_through_thickness: f64,
    pub legs_along_length: f64,
    pub hx_in: f64,
    pub confinement_ft: f64,
    pub hu_ft: f64,
    /// δu/hw. Absent: the stress check is used.
    #[serde(default)]
    pub drift: Option<f64>,
    pub demands: Vec<DemandRow>,
}

impl Default for SpecialWallInput {
    fn default() -> Self {
        Self::example()
    }
}

impl SpecialWallInput {
    /// A 20 ft by 12 in wall, 40 ft tall, with #5 at 12 in and boundary zones
    /// that the checks below are written against. Numbers are derived here,
    /// not copied from a published example.
    pub fn example() -> Self {
        let end = EndInput {
            length_in: 24.0,
            thickness_in: None,
            count: 6.0,
            bar: Bar::N9,
        };
        Self {
            hw_ft: 40.0,
            lw_ft: 20.0,
            tw_in: 12.0,
            cover_in: 0.75,
            curtains: Curtains::Two,
            fc_psi: 5000.0,
            fy_psi: 60_000.0,
            fyt_psi: 60_000.0,
            lambda: 1.0,
            vertical_bar: Bar::N5,
            vertical_spacing_in: 12.0,
            horizontal_bar: Bar::N5,
            horizontal_spacing_in: 12.0,
            symmetric: true,
            left: end.clone(),
            right: end,
            tie_bar: Bar::N4,
            tie_spacing_in: 4.0,
            legs_through_thickness: 2.0,
            legs_along_length: 4.0,
            hx_in: 8.0,
            confinement_ft: 20.0,
            hu_ft: 12.0,
            // 0.020 puts c past ℓw/(600 δu/hw), so the displacement check
            // requires special boundary elements on this wall.
            drift: Some(0.020),
            demands: vec![DemandRow {
                name: "1.0D + 0.5L + 1.0E".into(),
                pu_kips: 400.0,
                mu_kip_ft: 4000.0,
                vu_kips: 500.0,
            }],
        }
    }
}

/// One combination as the result page reads it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComboView {
    pub name: String,
    pub pu_kips: f64,
    pub mu_kip_ft: f64,
    pub vu_kips: f64,
    pub c_in: f64,
    pub phi: f64,
    pub phi_mn_kip_ft: f64,
    pub phi_pn_max_kips: f64,
    pub phi_vn_kips: f64,
    pub alpha_c: f64,
    pub flexure_ratio: f64,
    pub axial_ratio: f64,
    pub shear_ratio: f64,
    pub reinforcement_ratio: f64,
    pub boundary_ratio: f64,
    pub development_ratio: f64,
    pub boundary_required: bool,
    pub equilibrated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpecialWallResult {
    pub passes: bool,
    pub hw_over_lw: f64,
    pub acv_in2: f64,
    pub rho_l: f64,
    pub rho_t: f64,
    pub combos: Vec<ComboView>,
    pub steps: Vec<Step>,
}

pub fn evaluate(input: &SpecialWallInput) -> Result<SpecialWallResult, CalcError> {
    let answer = wall_evaluate(&problem(input)).map_err(CalcError::Invalid)?;
    let mut combos = Vec::new();
    let mut steps = geometry_steps(input, &answer);
    for (i, c) in answer.combos.iter().enumerate() {
        let view = ComboView {
            name: c.name.clone(),
            pu_kips: c.pu_lb / 1000.0,
            mu_kip_ft: c.mu_lb_in / 12_000.0,
            vu_kips: c.vu_lb / 1000.0,
            c_in: weaker(&c.section).c,
            phi: weaker(&c.section).phi,
            phi_mn_kip_ft: weaker(&c.section).phi_mn_lb_in / 12_000.0,
            phi_pn_max_kips: c.section.phi_pn_max / 1000.0,
            phi_vn_kips: c.shear.phi_vn / 1000.0,
            alpha_c: c.shear.alpha_c,
            flexure_ratio: c.flexure_ratio,
            axial_ratio: c.axial_ratio,
            shear_ratio: c.shear.ratio,
            reinforcement_ratio: c.reinforcement.ratio.max(c.boundary.development_ratio),
            boundary_ratio: c.boundary.ratio,
            development_ratio: c.boundary.development_ratio,
            boundary_required: c.boundary.required,
            equilibrated: c.section.from_start.equilibrated || c.section.from_end.equilibrated,
        };
        steps.extend(combo_steps(i + 1, input, &answer, c));
        combos.push(view);
    }
    let gov = governing_of(&combos);
    let passes = gov.iter().all(|g| g.ok);
    Ok(SpecialWallResult {
        passes,
        hw_over_lw: answer.hw_over_lw,
        acv_in2: answer.acv,
        rho_l: answer.rho_l,
        rho_t: answer.rho_t,
        combos,
        steps,
    })
}

pub fn governing(result: &SpecialWallResult) -> Vec<Governing> {
    governing_of(&result.combos)
}

fn governing_of(combos: &[ComboView]) -> Vec<Governing> {
    let worst = |f: fn(&ComboView) -> f64| combos.iter().map(f).fold(0.0_f64, f64::max);
    GOVERNING
        .iter()
        .map(|label| {
            let ratio = match *label {
                "Shear" => worst(|c| c.shear_ratio),
                "Flexure" => worst(|c| c.flexure_ratio),
                "Axial" => worst(|c| c.axial_ratio),
                "Reinforcement" => worst(|c| c.reinforcement_ratio),
                "Boundary" => worst(|c| c.boundary_ratio),
                _ => 0.0,
            };
            Governing::ratio(*label, ratio)
        })
        .collect()
}

fn problem(i: &SpecialWallInput) -> WallProblem {
    let end = |e: &EndInput| EndBars {
        length_in: e.length_in.max(0.0),
        thickness_in: e.thickness_in.unwrap_or(0.0).max(0.0),
        count: count(e.count),
        bar: e.bar,
    };
    WallProblem {
        lw_in: i.lw_ft * 12.0,
        tw_in: i.tw_in,
        hw_in: i.hw_ft * 12.0,
        hu_in: i.hu_ft.max(0.0) * 12.0,
        cover_in: i.cover_in.max(0.0),
        fc_psi: i.fc_psi,
        fy_psi: i.fy_psi,
        fyt_psi: i.fyt_psi,
        lambda: i.lambda,
        curtains: i.curtains.count(),
        vertical_bar: i.vertical_bar,
        vertical_spacing_in: i.vertical_spacing_in,
        horizontal_bar: i.horizontal_bar,
        horizontal_spacing_in: i.horizontal_spacing_in,
        left: end(&i.left),
        right: end(&i.right),
        tie_bar: i.tie_bar,
        tie_spacing_in: i.tie_spacing_in,
        legs_through_thickness: count(i.legs_through_thickness),
        legs_along_length: count(i.legs_along_length),
        hx_in: i.hx_in.max(0.0),
        confinement_in: i.confinement_ft.max(0.0) * 12.0,
        drift: i.drift.filter(|d| d.is_finite() && *d >= 0.0),
        demands: i
            .demands
            .iter()
            .map(|d| Demand {
                name: d.name.clone(),
                pu_lb: d.pu_kips * 1000.0,
                mu_lb_in: d.mu_kip_ft * 12_000.0,
                vu_lb: d.vu_kips * 1000.0,
            })
            .collect(),
    }
}

fn count(v: f64) -> u32 {
    if v.is_finite() && v > 0.0 {
        v.round() as u32
    } else {
        0
    }
}

fn weaker(s: &SectionStrength) -> &DirectionStrength {
    match (s.from_start.equilibrated, s.from_end.equilibrated) {
        (true, true) if s.from_end.phi_mn_lb_in < s.from_start.phi_mn_lb_in => &s.from_end,
        (false, true) => &s.from_end,
        _ => &s.from_start,
    }
}

fn geometry_steps(i: &SpecialWallInput, a: &ses_concrete::wall::WallAnswer) -> Vec<Step> {
    vec![
        step(
            "1",
            "Wall section",
            vec![aci("18.10.3", "Vu is the shear from analysis")],
            "Acv = ℓw × tw",
            &format!(
                "hw = {:.1} ft, ℓw = {:.1} ft, tw = {:.2} in, hw/ℓw = {:.2}",
                i.hw_ft, i.lw_ft, i.tw_in, a.hw_over_lw
            ),
            &format!("Acv = {:.0} in² (web only)", a.acv),
            None,
            "A barbell flange is not shear area. Chapter 18 provisions on this sheet are flagged until they are checked against a printed ACI 318-19.",
        ),
        step(
            "2",
            "Materials",
            vec![
                aci("18.2.5", "f′c for special structural walls"),
                aci("18.2.6", "fy for special structural walls"),
            ],
            "3000 psi ≤ f′c ≤ 10000 psi; fy ≤ 80 ksi",
            &format!(
                "f′c = {:.0} psi, fy = {:.0} psi, fyt = {:.0} psi, λ = {:.2}",
                i.fc_psi, i.fy_psi, i.fyt_psi, i.lambda
            ),
            &format!(
                "f′c {} the 3000–10000 psi range; fy {} 80 ksi",
                if (3000.0..=10_000.0).contains(&i.fc_psi) {
                    "is inside"
                } else {
                    "is outside"
                },
                if i.fy_psi <= 80_000.0 {
                    "does not exceed"
                } else {
                    "exceeds"
                }
            ),
            Some(chk(
                (3000.0..=10_000.0).contains(&i.fc_psi) && i.fy_psi <= 80_000.0,
                "Material limits for a normalweight special wall",
                material_ratio(i),
            )),
            "The fy used in Vn is capped at 60 ksi (20.2.2.4), separately from this 80 ksi cap.",
        ),
        step(
            "3",
            "Web reinforcement provided",
            vec![aci("18.10.2.1", "Distributed web reinforcement")],
            "ρ = (curtains × Ab) / (tw × s)",
            &format!(
                "{} curtain(s), vertical {} @ {:.1} in, horizontal {} @ {:.1} in",
                i.curtains.count(),
                i.vertical_bar.label(),
                i.vertical_spacing_in,
                i.horizontal_bar.label(),
                i.horizontal_spacing_in
            ),
            &format!("ρℓ = {:.5}, ρt = {:.5}", a.rho_l, a.rho_t),
            None,
            "Boundary bars are not part of ρℓ. Each combination checks these ratios against 0.0025, or Table 11.6.1 when Vu is low enough.",
        ),
    ]
}

fn combo_steps(
    n: usize,
    _i: &SpecialWallInput,
    a: &ses_concrete::wall::WallAnswer,
    c: &ses_concrete::wall::ComboReport,
) -> Vec<Step> {
    let w = weaker(&c.section);
    let flex = step(
        &format!("{n}.1"),
        format!("Flexure — {}", c.name),
        vec![
            aci("18.10.5", "Flexure and axial force"),
            aci("22.2.2.4.1", "Whitney stress block"),
            aci("Table 21.2.2", "φ for moment and axial force"),
        ],
        "φMn from strain compatibility at Pu",
        &format!(
            "Pu = {:.1} kip, Mu = {:.1} kip-ft, c = {:.2} in, εt = {:.5}, φ = {:.2}",
            c.pu_lb / 1000.0,
            c.mu_lb_in / 12_000.0,
            w.c,
            w.eps_t,
            w.phi
        ),
        &format!("φMn = {:.1} kip-ft", w.phi_mn_lb_in / 12_000.0),
        Some(chk(c.flexure_ratio <= 1.0, "Mu / φMn", c.flexure_ratio)),
        if w.equilibrated {
            "The weaker direction governs. Plane sections, εcu = 0.003, elastic-plastic bars."
        } else {
            "No neutral axis equilibrates this axial force."
        },
    );
    let axial_cap = if c.pu_lb < 0.0 {
        c.section.phi_pn_tension
    } else {
        c.section.phi_pn_max
    };
    let axial = step(
        &format!("{n}.2"),
        format!("Axial — {}", c.name),
        vec![
            aci("Eq. 22.4.2.2", "Po"),
            aci("Table 22.4.2.1", "φPn,max = 0.80 Po for ties"),
        ],
        "φPn,max = 0.80 Po; tension uses 0.90 Σ fy As",
        &format!(
            "Po = {:.1} kip, φPn,max = {:.1} kip, φPn,tension = {:.1} kip",
            c.section.po / 1000.0,
            c.section.phi_pn_max / 1000.0,
            c.section.phi_pn_tension / 1000.0
        ),
        &format!(
            "Pu = {:.1} kip against {:.1} kip",
            c.pu_lb / 1000.0,
            axial_cap / 1000.0
        ),
        Some(chk(c.axial_ratio <= 1.0, "Pu / φPn", c.axial_ratio)),
        "",
    );
    let shear = step(
        &format!("{n}.3"),
        format!("Shear — {}", c.name),
        vec![
            aci("18.10.4.1", "Nominal in-plane shear"),
            aci("18.10.4.4", "Upper limit on Vn"),
            aci("21.2.4.1", "φ of 0.60 when Vn is below the shear at Mn"),
            aci("20.2.2.4", "fy in Vn not above 60 ksi"),
        ],
        "Vn = (αc λ √f′c + ρt fy) Acv ≤ 8 Acv √f′c",
        &format!(
            "αc = {:.2}, fy used = {:.0} psi, Vn = {:.1} kip, cap = {:.1} kip, φ = {:.2}",
            c.shear.alpha_c,
            c.shear.fy_used,
            c.shear.vn / 1000.0,
            c.shear.vn_cap / 1000.0,
            c.shear.phi
        ),
        &format!(
            "φVn = {:.1} kip, Vu = {:.1} kip",
            c.shear.phi_vn / 1000.0,
            c.vu_lb / 1000.0
        ),
        Some(chk(c.shear.ratio <= 1.0, "Vu / φVn", c.shear.ratio)),
        &format!(
            "Shear that develops Mn is {:.1} kip (Vu · Mn/Mu).",
            c.shear.v_at_mn / 1000.0
        ),
    );
    let r = &c.reinforcement;
    let reinf = step(
        &format!("{n}.4"),
        format!("Web reinforcement — {}", c.name),
        vec![
            aci("18.10.2.1", "ρℓ, ρt and 18 in spacing"),
            aci("18.10.2.2", "Two curtains"),
            aci("18.10.4.3", "ρℓ at least ρt when hw/ℓw ≤ 2"),
            aci("Table 11.6.1", "Lower minimum when Vu is small"),
        ],
        "ρℓ ≥ ρℓ,min and ρt ≥ ρt,min; s ≤ 18 in",
        &format!(
            "required ρℓ = {:.5}, ρt = {:.5}; provided ρℓ = {:.5}, ρt = {:.5}",
            r.rho_l_req, r.rho_t_req, a.rho_l, a.rho_t
        ),
        &format!(
            "spacing D/C = {:.2} and {:.2}; {}",
            r.spacing_l_ratio,
            r.spacing_t_ratio,
            if r.two_required {
                "two curtains are required"
            } else {
                "one curtain is permitted"
            }
        ),
        Some(chk(r.ratio <= 1.0, "Web reinforcement", r.ratio)),
        if r.low_shear {
            "Vu does not exceed Acv λ √f′c, so Table 11.6.1 may replace 0.0025."
        } else if r.squat {
            "hw/ℓw ≤ 2, so ρℓ is not taken below ρt."
        } else {
            ""
        },
    );
    let b = &c.boundary;
    let method = match b.method {
        BoundaryMethod::Displacement { delta, c_limit } => format!(
            "displacement: δu/hw = {:.4}, c limit = {:.2} in",
            delta, c_limit
        ),
        BoundaryMethod::Stress {
            sigma,
            sigma_need,
            sigma_stop,
        } => format!(
            "stress: σ = {:.0} psi, need {:.0} psi, discontinue {:.0} psi",
            sigma, sigma_need, sigma_stop
        ),
    };
    let (left, right) = (&b.ends[0], &b.ends[1]);
    let boundary = step(
        &format!("{n}.5"),
        format!("Boundary elements — {}", c.name),
        vec![
            aci("18.10.6.2", "Displacement trigger"),
            aci("18.10.6.3", "Stress trigger"),
            aci("18.10.6.4", "Length, thickness and confinement height"),
            aci("18.10.6.5", "Ordinary edge when ρ exceeds 400/fy"),
            aci("Eq. 18.7.5.4a", "Confinement Ash"),
            aci("18.7.5.3", "Tie spacing"),
        ],
        "length ≥ max(c − 0.1 ℓw, c/2); thickness ≥ hu/16; height ≥ max(ℓw, Mu/4Vu)",
        &method,
        &format!(
            "left length {:.1}/{:.1} in, right {:.1}/{:.1} in, height {:.1} in required",
            left.length_prov, left.length_req, right.length_prov, right.length_req, b.height_req
        ),
        Some(chk(b.ratio <= 1.0, "Boundary element", b.ratio)),
        if b.required {
            "Special boundary elements are required."
        } else if b.ordinary {
            "Special boundary elements are not required. An end with ρ above 400/fy still needs 18.7.5 ties."
        } else {
            "Special boundary elements are not required."
        },
    );
    let develop = step(
        &format!("{n}.6"),
        format!("Development — {}", c.name),
        vec![
            aci("Eq. 25.4.2.4a", "Development length"),
            aci("Table 25.5.2.1", "Lap splice class"),
        ],
        "ℓd of the horizontal bar, not less than 12 in, inside the confined core",
        &format!("ℓd = {:.1} in", b.ld),
        &format!(
            "shorter core {:.1} in",
            left.core_length.min(right.core_length)
        ),
        Some(chk(
            b.development_ratio <= 1.0,
            "ℓd / confined core",
            b.development_ratio,
        )),
        "Lap class is reported, not designed. A splice is Class B (1.3 ℓd) unless it qualifies as Class A.",
    );
    vec![flex, axial, shear, reinf, boundary, develop]
}

fn material_ratio(i: &SpecialWallInput) -> f64 {
    let fc = if i.fc_psi < 3000.0 {
        3000.0 / i.fc_psi
    } else if i.fc_psi > 10_000.0 {
        i.fc_psi / 10_000.0
    } else {
        0.0
    };
    let fy = if i.fy_psi > 80_000.0 {
        i.fy_psi / 80_000.0
    } else {
        0.0
    };
    fc.max(fy)
}

fn aci(loc: &str, title: &str) -> CodeRef {
    let mut r = ses_check::aci(loc, title);
    // These provisions are marked `?` in the library until a printed 318-19 is compared.
    r.confirm = loc.starts_with("18")
        || loc.starts_with("Eq. 18")
        || loc.starts_with("21.2.4")
        || loc == "Table 11.6.1"
        || loc == "Eq. 25.4.2.4a";
    r
}

fn chk(ok: bool, text: &str, ratio: f64) -> Check {
    Check {
        ok,
        text: text.into(),
        ratio: Some(ses_concrete::wall::finite(ratio)),
    }
}

fn step(
    n: &str,
    title: impl Into<String>,
    refs: Vec<CodeRef>,
    formula: &str,
    subst: &str,
    result: &str,
    check: Option<Check>,
    note: &str,
) -> Step {
    Step {
        n: n.into(),
        title: title.into(),
        refs,
        formula: formula.into(),
        subst: subst.into(),
        result: result.into(),
        check,
        note: note.into(),
    }
}

/// The method the registry holds.
#[derive(Debug, Clone, Copy)]
pub struct SpecialShearwall;

impl Method for SpecialShearwall {
    fn id(&self) -> &'static str {
        ID
    }
    fn version(&self) -> MethodVersion {
        VERSION
    }
    fn name(&self) -> &'static str {
        "Special concrete shear wall"
    }
    fn description(&self) -> &'static str {
        "ACI 318-19 special structural wall: in-plane shear, flexure and axial force, web reinforcement, and special boundary elements at one critical section."
    }
    fn links(&self) -> &'static [LinkField] {
        LINKS
    }
    fn blank(&self) -> Value {
        serde_json::to_value(SpecialWallInput::example()).unwrap_or(json!({}))
    }
    fn evaluate(&self, inputs: Inputs<'_>) -> Result<ses_calc::Outcome, CalcError> {
        let input = inputs.parse::<SpecialWallInput>()?;
        let result = evaluate(&input)?;
        let gov = governing(&result);
        let passes = result.passes;
        Ok(ses_calc::Outcome::of(&result)?
            .governing(gov)
            .passes(passes))
    }
    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(describe::schema())
    }
    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        describe::views_value(input)
    }
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        ses_calc::schema::set(input, path, value);
        let symmetric = input
            .get("symmetric")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if path == "/symmetric" && symmetric {
            if let Some(left) = input.get("left").cloned() {
                if let Some(obj) = input.as_object_mut() {
                    obj.insert("right".into(), left);
                }
            }
        } else if let Some(field) = path.strip_prefix("/left/") {
            if symmetric {
                if let Some(v) = input.pointer(path).cloned() {
                    ses_calc::schema::set(input, &format!("/right/{field}"), v);
                }
            }
        } else if path.starts_with("/right/") {
            ses_calc::schema::set(input, "/symmetric", Value::Bool(false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_runs_and_governs_in_order() {
        let r = evaluate(&SpecialWallInput::example()).unwrap();
        let labels: Vec<_> = governing(&r)
            .into_iter()
            .map(|g| g.label)
            .collect::<Vec<_>>();
        assert_eq!(
            labels,
            ["Shear", "Flexure", "Axial", "Reinforcement", "Boundary"]
        );
        assert!(
            r.combos
                .iter()
                .all(|c| c.equilibrated && c.boundary_required),
            "{:?}",
            r.combos
        );
        for g in governing(&r) {
            assert!(g.ratio.is_finite(), "{} {}", g.label, g.ratio);
        }
        // The derived wall is inside every limit. A later edit that pushes a
        // ratio over 1 should say which one.
        let over: Vec<_> = governing(&r)
            .into_iter()
            .filter(|g| !g.ok)
            .map(|g| format!("{} {:.3}", g.label, g.ratio))
            .collect();
        assert!(over.is_empty(), "example exceeds: {}", over.join(", "));
    }
}
