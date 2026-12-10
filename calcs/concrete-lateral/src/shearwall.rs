//! Method `concrete.special_shearwall`: one special structural wall. Shear
//! and moment come from a strength-level force, or from a linked diaphragm,
//! plus optional seismic self-weight. Openings are cut into piers and lintels.

mod forces;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ses_calc::{Governing, Inputs, LinkField, Method, MethodVersion, Port, PortKind};
pub use ses_check::Step;
use ses_check::{CalcError, Check, CodeRef};
use ses_concrete::rebar::Bar;
use ses_concrete::wall::{
    BoundaryMethod, Demand, DirectionStrength, EndBars, SectionStrength, WallProblem,
    evaluate as wall_evaluate,
};

use crate::describe::{self, GOVERNING};
use forces::CheckedSegment;

pub const ID: &str = "concrete.special_shearwall";
pub const VERSION: MethodVersion = MethodVersion::new(2, 0, 0);

const PORTS: &[Port] = &[Port::optional(
    "diaphragm",
    PortKind::Json,
    "Wood diaphragm",
)];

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
    pub(crate) fn count(self) -> u32 {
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

/// Where the in-plane shear comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadSource {
    /// A strength-level force, already Vu. It is not divided.
    Point,
    /// A wall line on a linked wood diaphragm. The stored reaction is ASD.
    Diaphragm,
}

impl Default for LoadSource {
    fn default() -> Self {
        Self::Point
    }
}

/// One rectangular opening, from the left end and from the base.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpeningInput {
    #[serde(default)]
    pub name: String,
    pub x_ft: f64,
    pub sill_ft: f64,
    pub width_ft: f64,
    pub height_ft: f64,
    /// Bars each side of the opening.
    #[serde(default = "two_bars")]
    pub jamb_count: f64,
    #[serde(default = "bar_five")]
    pub jamb_bar: Bar,
    /// Bars above the opening, and the same count below it.
    #[serde(default = "two_bars")]
    pub lintel_count: f64,
    #[serde(default = "bar_five")]
    pub lintel_bar: Bar,
}

fn two_bars() -> f64 {
    2.0
}

fn bar_five() -> Bar {
    Bar::N5
}

fn default_pcf() -> f64 {
    150.0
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
    #[serde(default)]
    pub openings: Vec<OpeningInput>,
    #[serde(default)]
    pub load_source: LoadSource,
    /// Strength-level shear, kips, used when the source is a point load.
    #[serde(default)]
    pub vu_kips: f64,
    /// Height of the point load above the base. Absent: the top of the wall.
    #[serde(default)]
    pub load_height_ft: Option<f64>,
    /// Wall line on the linked diaphragm.
    #[serde(default)]
    pub line_label: String,
    /// Calc node id of the wood diaphragm run. The store reads it.
    #[serde(default)]
    pub diaphragm_id: String,
    /// Add Cs times the net concrete weight to the seismic shear.
    #[serde(default)]
    pub include_self_weight: bool,
    #[serde(default)]
    pub cs: f64,
    #[serde(default = "default_pcf")]
    pub unit_weight_pcf: f64,
    /// Gravity axial, compression positive. Absent: zero.
    #[serde(default)]
    pub pu_kips: Option<f64>,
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
            length_in: 36.0,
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
            fc_psi: 2500.0,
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
            // 36 in gives the horizontal bar a confined core at f′c = 2500 psi,
            // where ℓd is longer than it is at 5000 psi. Drift 0.020 puts c past
            // ℓw/(600 δu/hw), so the displacement check still requires the zone.
            drift: Some(0.020),
            openings: Vec::new(),
            load_source: LoadSource::Point,
            vu_kips: 80.0,
            load_height_ft: None,
            line_label: String::new(),
            diaphragm_id: String::new(),
            include_self_weight: true,
            cs: 0.1,
            unit_weight_pcf: 150.0,
            pu_kips: None,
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

/// A pier or a lintel, with the stresses and the section check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SegmentView {
    pub name: String,
    pub role: String,
    pub shape: String,
    pub length_in: f64,
    pub vu_kips: f64,
    pub mu_kip_ft: f64,
    pub pu_kips: f64,
    pub shear_stress_psi: f64,
    pub sigma_max_psi: f64,
    pub sigma_min_psi: f64,
    pub flexure_ratio: f64,
    pub shear_ratio: f64,
    pub axial_ratio: f64,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpecialWallResult {
    pub passes: bool,
    pub hw_over_lw: f64,
    pub acv_in2: f64,
    pub rho_l: f64,
    pub rho_t: f64,
    pub top_vu_kips: f64,
    pub load_height_ft: f64,
    pub weight_kips: f64,
    pub seismic_kips: f64,
    /// True when a horizontal cut of the wall is solid and that section is checked.
    pub full_section: bool,
    pub warnings: Vec<String>,
    pub combos: Vec<ComboView>,
    pub segments: Vec<SegmentView>,
    pub steps: Vec<Step>,
}

pub fn evaluate(
    input: &SpecialWallInput,
    diaphragm: Option<&Value>,
) -> Result<SpecialWallResult, CalcError> {
    let resolved = forces::resolve(input, diaphragm).map_err(CalcError::Invalid)?;
    let answer = wall_evaluate(&problem(input, &resolved)).map_err(CalcError::Invalid)?;
    let mut warnings = resolved.warnings.clone();
    if input.fc_psi < 3000.0 {
        warnings.push(format!(
            "Analysis used f′c of {:.0} psi. The drawings and the specification shall require not less than 3000 psi for a special structural wall (18.2.5).",
            input.fc_psi
        ));
    }
    let mut combos = Vec::new();
    let mut steps = geometry_steps(input, &answer);
    steps.push(load_step(input, &resolved));
    steps.extend(segment_steps(&resolved.segments));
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
        steps.extend(combo_steps(6 + i, input, &answer, c));
        combos.push(view);
    }
    let segments: Vec<SegmentView> = resolved.segments.iter().map(segment_view).collect();
    let gov = governing_of(&combos, &segments, resolved.full_section);
    let passes = gov.iter().all(|g| g.ok);
    Ok(SpecialWallResult {
        passes,
        hw_over_lw: answer.hw_over_lw,
        acv_in2: answer.acv,
        rho_l: answer.rho_l,
        rho_t: answer.rho_t,
        top_vu_kips: resolved.top_vu_kips,
        load_height_ft: resolved.load_height_ft,
        weight_kips: resolved.weight_kips,
        seismic_kips: resolved.seismic_kips,
        full_section: resolved.full_section,
        warnings,
        combos,
        segments,
        steps,
    })
}

fn segment_view(s: &CheckedSegment) -> SegmentView {
    SegmentView {
        name: s.name.clone(),
        role: s.role.clone(),
        shape: s.shape.clone(),
        length_in: s.length_in,
        vu_kips: s.vu_kips,
        mu_kip_ft: s.mu_kip_ft,
        pu_kips: s.pu_kips,
        shear_stress_psi: s.shear_stress_psi,
        sigma_max_psi: s.sigma_max_psi,
        sigma_min_psi: s.sigma_min_psi,
        flexure_ratio: s.flexure_ratio,
        shear_ratio: s.shear_ratio,
        axial_ratio: s.axial_ratio,
        note: s.note.clone(),
    }
}

pub fn governing(result: &SpecialWallResult) -> Vec<Governing> {
    governing_of(&result.combos, &result.segments, result.full_section)
}

fn governing_of(
    combos: &[ComboView],
    segments: &[SegmentView],
    full_section: bool,
) -> Vec<Governing> {
    let mut shear = segments
        .iter()
        .map(|s| s.shear_ratio)
        .fold(0.0_f64, f64::max);
    let mut flex = segments
        .iter()
        .map(|s| s.flexure_ratio)
        .fold(0.0_f64, f64::max);
    let mut axial = segments
        .iter()
        .map(|s| s.axial_ratio)
        .fold(0.0_f64, f64::max);
    let mut reinf = 0.0_f64;
    let mut boundary = 0.0_f64;
    for c in combos {
        if full_section {
            shear = shear.max(c.shear_ratio);
            flex = flex.max(c.flexure_ratio);
            axial = axial.max(c.axial_ratio);
        }
        reinf = reinf.max(c.reinforcement_ratio);
        boundary = boundary.max(c.boundary_ratio);
    }
    GOVERNING
        .iter()
        .map(|label| {
            let ratio = match *label {
                "Shear" => shear,
                "Flexure" => flex,
                "Axial" => axial,
                "Reinforcement" => reinf,
                "Boundary" => boundary,
                _ => 0.0,
            };
            Governing::ratio(*label, ratio)
        })
        .collect()
}

fn problem(i: &SpecialWallInput, resolved: &forces::Resolved) -> WallProblem {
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
        demands: vec![Demand {
            name: resolved.demand_name.clone(),
            pu_lb: resolved.pu_lb,
            mu_lb_in: resolved.mu_lb_in,
            vu_lb: resolved.vu_lb,
        }],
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
                "f′c {} 10000 psi; fy {} 80 ksi{}",
                if i.fc_psi > 10_000.0 {
                    "exceeds"
                } else {
                    "does not exceed"
                },
                if i.fy_psi <= 80_000.0 {
                    "does not exceed"
                } else {
                    "exceeds"
                },
                if i.fc_psi < 3000.0 {
                    ". f′c is below 3000 psi: the analysis uses the entered value, and the drawings shall require not less than 3000 psi"
                } else {
                    ""
                }
            ),
            Some(chk(
                i.fc_psi <= 10_000.0 && i.fy_psi <= 80_000.0,
                "Material limits for a normalweight special wall",
                material_ratio(i),
            )),
            "f′c below 3000 psi does not fail the run. The fy used in Vn is capped at 60 ksi (20.2.2.4), separately from the 80 ksi cap.",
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
    i: &SpecialWallInput,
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
        if i.pu_kips.unwrap_or(0.0).abs() < 1e-9 {
            "Gravity axial is neglected. Out-of-plane flexure and gravity axial are another sheet. Overturning axial in the piers beside an opening is calculated with the openings."
        } else {
            "Pu is the axial entered here, or carried on the diaphragm. Overturning axial beside an opening is separate, on the pier steps."
        },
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

fn load_step(i: &SpecialWallInput, r: &forces::Resolved) -> Step {
    let weight = if i.include_self_weight {
        format!(
            "Net weight {:.2} kip at {:.2} ft above the base. Cs = {:.3}, so Cs·W = {:.2} kip is added. The top force does not include the wall weight.",
            r.weight_kips, r.y_cg_ft, i.cs, r.seismic_kips
        )
    } else {
        "Wall self-weight is not included.".into()
    };
    step(
        "4",
        "Shear and moment",
        vec![aci("18.10.3", "Vu is the shear from analysis")],
        "Vbase = Vtop + Cs·W; Mbase = Vtop·h + Cs·W·ycg",
        &format!("{}. {}", r.load_note, weight),
        &format!(
            "At the section, Vu = {:.2} kip and Mu = {:.1} kip-ft",
            r.vu_lb / 1000.0,
            r.mu_lb_in / 12_000.0
        ),
        None,
        "A point load is not divided. A diaphragm reaction is ASD and is divided by 0.6 for wind or 0.7 for seismic.",
    )
}

fn segment_steps(segments: &[CheckedSegment]) -> Vec<Step> {
    segments
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let refs = if s.shape == "wall pier" {
                vec![aci("18.10.8", "Wall piers")]
            } else if s.shape == "coupling beam" {
                vec![aci("18.10.7", "Coupling beams")]
            } else {
                vec![aci("18.10.4.1", "Nominal in-plane shear")]
            };
            let ratio = s.flexure_ratio.max(s.shear_ratio).max(s.axial_ratio);
            step(
                &format!("5.{}", i + 1),
                format!(
                    "{}{}",
                    s.name,
                    if s.shape.is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", s.shape)
                    }
                ),
                refs,
                "τ = V/(tw·L); σ = P/A ± Mc/I",
                &format!(
                    "Vu = {:.2} kip, Mu = {:.1} kip-ft, Pu = {:.2} kip",
                    s.vu_kips, s.mu_kip_ft, s.pu_kips
                ),
                &format!(
                    "τ = {:.1} psi, σ from {:.1} to {:.1} psi",
                    s.shear_stress_psi, s.sigma_min_psi, s.sigma_max_psi
                ),
                Some(chk(ratio <= 1.0, "Section of this segment", ratio)),
                &s.note,
            )
        })
        .collect()
}

fn material_ratio(i: &SpecialWallInput) -> f64 {
    let fc = if i.fc_psi > 10_000.0 {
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
        "ACI 318-19 special structural wall. Shear and moment come from a strength-level force or a linked diaphragm, plus optional seismic self-weight. Openings are cut into piers and lintels."
    }
    fn ports(&self) -> &'static [Port] {
        PORTS
    }
    fn links(&self) -> &'static [LinkField] {
        LINKS
    }
    fn blank(&self) -> Value {
        serde_json::to_value(SpecialWallInput::example()).unwrap_or(json!({}))
    }
    fn evaluate(&self, inputs: Inputs<'_>) -> Result<ses_calc::Outcome, CalcError> {
        let input = inputs.parse::<SpecialWallInput>()?;
        let diaphragm = inputs.bound.get("diaphragm");
        let result = evaluate(&input, diaphragm)?;
        let gov = governing(&result);
        let passes = result.passes;
        let mut outcome = ses_calc::Outcome::of(&result)?
            .governing(gov)
            .passes(passes);
        outcome.warnings = result.warnings.clone();
        Ok(outcome)
    }
    fn migrate(&self, from: MethodVersion, input: Value) -> Result<Value, CalcError> {
        if from.major >= 2 {
            return Ok(input);
        }
        let Value::Object(mut obj) = input else {
            return Err(CalcError::Invalid(
                "special wall migrate expected an object".into(),
            ));
        };
        let mut best = 0.0_f64;
        let mut pu = 0.0_f64;
        let mut found = false;
        if let Some(Value::Array(rows)) = obj.get("demands").cloned() {
            for row in rows {
                let v = row.get("vu_kips").and_then(Value::as_f64).unwrap_or(0.0);
                if !found || v.abs() >= best {
                    best = v.abs();
                    pu = row.get("pu_kips").and_then(Value::as_f64).unwrap_or(0.0);
                    found = true;
                }
            }
        }
        obj.insert("load_source".into(), json!("point"));
        obj.insert("vu_kips".into(), json!(best));
        if found {
            obj.insert("pu_kips".into(), json!(pu));
        }
        obj.entry("include_self_weight".to_string())
            .or_insert(json!(false));
        obj.entry("cs".to_string()).or_insert(json!(0.0));
        obj.entry("unit_weight_pcf".to_string())
            .or_insert(json!(150.0));
        obj.entry("openings".to_string()).or_insert(json!([]));
        obj.entry("line_label".to_string()).or_insert(json!(""));
        obj.entry("diaphragm_id".to_string()).or_insert(json!(""));
        obj.remove("demands");
        Ok(Value::Object(obj))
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
    fn example_derives_base_shear_and_warns_on_fc() {
        let i = SpecialWallInput::example();
        let r = evaluate(&i, None).unwrap();
        let labels: Vec<_> = governing(&r)
            .into_iter()
            .map(|g| g.label)
            .collect::<Vec<_>>();
        assert_eq!(
            labels,
            ["Shear", "Flexure", "Axial", "Reinforcement", "Boundary"]
        );
        let w_kip = 20.0 * 40.0 * 1.0 * 150.0 / 1000.0;
        let cs_w = 0.1 * w_kip;
        let base = &r.combos[0];
        assert!(
            (base.vu_kips - (i.vu_kips + cs_w)).abs() < 0.05,
            "{}",
            base.vu_kips
        );
        assert!(
            (base.mu_kip_ft - (i.vu_kips * i.hw_ft + cs_w * i.hw_ft / 2.0)).abs() < 0.5,
            "{}",
            base.mu_kip_ft
        );
        assert!(
            r.warnings.iter().any(|w| w.contains("3000 psi")),
            "{:?}",
            r.warnings
        );
        assert!(base.equilibrated, "{:?}", r.combos);
        for g in governing(&r) {
            assert!(g.ratio.is_finite(), "{} {}", g.label, g.ratio);
        }
        let over: Vec<_> = governing(&r)
            .into_iter()
            .filter(|g| !g.ok)
            .map(|g| format!("{} {:.3}", g.label, g.ratio))
            .collect();
        assert!(over.is_empty(), "example exceeds: {}", over.join(", "));
    }

    #[test]
    fn one_opening_matches_the_pier_and_lintel_free_body() {
        let mut i = SpecialWallInput::example();
        i.include_self_weight = false;
        i.vu_kips = 100.0;
        i.fc_psi = 5000.0;
        i.openings = vec![OpeningInput {
            name: "A".into(),
            x_ft: 8.0,
            sill_ft: 3.0,
            width_ft: 4.0,
            height_ft: 6.0,
            jamb_count: 2.0,
            jamb_bar: Bar::N5,
            lintel_count: 2.0,
            lintel_bar: Bar::N5,
        }];
        let r = evaluate(&i, None).unwrap();
        let piers: Vec<_> = r.segments.iter().filter(|s| s.role == "pier").collect();
        let lintels: Vec<_> = r.segments.iter().filter(|s| s.role == "lintel").collect();
        assert_eq!(piers.len(), 2);
        assert_eq!(lintels.len(), 1);
        for p in &piers {
            assert!((p.vu_kips - 50.0).abs() < 0.05, "{}", p.vu_kips);
            assert!((p.mu_kip_ft - 150.0).abs() < 0.2, "{}", p.mu_kip_ft);
        }
        assert!(
            (piers[0].pu_kips + 283.333).abs() < 0.2,
            "{}",
            piers[0].pu_kips
        );
        assert!(
            (lintels[0].vu_kips - 283.333).abs() < 0.2,
            "{}",
            lintels[0].vu_kips
        );
        assert!(
            (lintels[0].mu_kip_ft - 566.667).abs() < 0.5,
            "{}",
            lintels[0].mu_kip_ft
        );
        assert_eq!(lintels[0].shape, "coupling beam");
        assert!(
            r.steps
                .iter()
                .any(|s| s.refs.iter().any(|c| c.loc.contains("18.10.7")))
        );
    }

    #[test]
    fn a_diaphragm_line_is_divided_and_a_missing_line_is_not_invented() {
        let mut i = SpecialWallInput::example();
        i.load_source = LoadSource::Diaphragm;
        i.include_self_weight = false;
        i.line_label = "A".into();
        let doc = json!({
            "lines": [{ "label": "A", "reaction_lb": 7000.0, "governing": "0.7E (flexible)" }]
        });
        let r = evaluate(&i, Some(&doc)).unwrap();
        assert!((r.top_vu_kips - 10.0).abs() < 0.01, "{}", r.top_vu_kips);
        assert!(r.steps.iter().any(|s| s.subst.contains("/ 0.7")));
        i.line_label = "missing".into();
        let missing = evaluate(&i, Some(&doc)).unwrap();
        assert!(missing.top_vu_kips.abs() < 1e-9);
        assert!(
            missing
                .warnings
                .iter()
                .any(|w| w.contains("not on the linked"))
        );
    }

    #[test]
    fn migrate_from_1_0_0_keeps_the_largest_vu_and_its_pu() {
        let mut v = serde_json::to_value(SpecialWallInput::example()).unwrap();
        let obj = v.as_object_mut().unwrap();
        for key in [
            "vu_kips",
            "load_source",
            "openings",
            "include_self_weight",
            "cs",
            "unit_weight_pcf",
            "pu_kips",
            "line_label",
            "diaphragm_id",
            "load_height_ft",
        ] {
            obj.remove(key);
        }
        obj.insert(
            "demands".into(),
            json!([
                {"name": "a", "pu_kips": 100.0, "mu_kip_ft": 1.0, "vu_kips": 40.0},
                {"name": "b", "pu_kips": 50.0, "mu_kip_ft": 2.0, "vu_kips": 90.0}
            ]),
        );
        let out = SpecialShearwall
            .migrate(MethodVersion::new(1, 0, 0), v)
            .unwrap();
        assert_eq!(out["vu_kips"], json!(90.0));
        assert_eq!(out["pu_kips"], json!(50.0));
        assert_eq!(out["load_source"], json!("point"));
        assert!(out.get("demands").is_none());
        let parsed: SpecialWallInput = serde_json::from_value(out).unwrap();
        assert!(evaluate(&parsed, None).is_ok());
    }
}
