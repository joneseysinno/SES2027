//! Reinforced concrete column: tied or spiral, rectangular or round, checked
//! to ACI 318-19 by strength design.
//!
//! How a concrete column is checked, and so what this file does:
//!
//! 1. **Loads to factored demands.** Axial loads and end moments arrive by
//!    case (D, L, S, Lr, W, E). Every strength combination of the project's
//!    ASCE 7 edition (2.3.1 and 2.3.6, read from the code library) gives Pu and the two end moments; wind and
//!    seismic are tried in both directions.
//! 2. **Slenderness** (6.2.5). r = 0.3h (rectangle) or 0.25D (round). A
//!    braced (nonsway) column may ignore slenderness when kℓu/r ≤ 34 +
//!    12·M1/M2 ≤ 40; a sway column when kℓu/r ≤ 22. Otherwise the end moment
//!    is magnified (6.6.4.5, nonsway: δ = Cm/(1 − Pu/0.75Pc) ≥ 1 with
//!    M2 ≥ M2,min = Pu(0.6 + 0.03h)) or (6.6.4.6, sway: δs = 1/(1 −
//!    Pu/0.75Pc), with this column standing for its story). Over 100 needs a
//!    second-order analysis and is not given a strength here.
//! 3. **P–M interaction** (22.2, 22.4). The section's strength is found by
//!    strain compatibility: for each neutral-axis depth c, concrete strain
//!    0.003 at the compression face, the Whitney block 0.85f′c over β1·c,
//!    each bar at Es·ε capped at fy. φ moves from 0.65 (tied) or 0.75
//!    (spiral) to 0.90 with the strain in the extreme tension bar (Table
//!    21.2.2). φPn is capped at φ·0.80Po (tied) or φ·0.85Po (spiral). The
//!    demand ratio is measured along the ray from the origin through (Mu,
//!    Pu): the load grows at a constant eccentricity until it reaches the
//!    curve.
//! 4. **Weak axis.** A rectangle is also checked about its narrow side, with
//!    only the minimum moment if it is slender. The two axes are checked one
//!    at a time (no biaxial bending).
//! 5. **Shear** (22.5) with the axial load's help (Nu/6Ag) and the ties.
//! 6. **Detailing**: 1% to 8% steel (10.6.1.1), bar count (10.7.3.1), clear
//!    spacing (25.2.3), tie size and spacing (25.7.2), spiral ratio (25.7.3).

use serde::{Deserialize, Serialize};
use ses_calc::loads::TypedLoad;
use ses_check::{CaseLoad, CaseLoads, Check, LoadCase, Step, aci, asce};

use crate::ES;
use crate::rebar::Bar;
use own::Basis;

pub mod own;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    Rect,
    Round,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transverse {
    #[default]
    Ties,
    Spiral,
}

/// What the sheet checks. Flat, one field per row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConcreteColumnInput {
    /// Unsupported length ℓu, ft (clear between floors or beams). Drafting
    /// feeds it from the column's height.
    pub height_ft: f64,
    /// Effective length factor k (1.0 braced, pinned; 6.6.4.4.3).
    pub k: f64,
    /// The column is part of a sway (unbraced) frame.
    pub sway: bool,

    pub shape: Shape,
    /// Rectangle: b is the narrow side, h the side the moments bend.
    pub b_in: f64,
    pub h_in: f64,
    pub dia_in: f64,
    /// Clear cover to the ties or spiral, in.
    pub cover_in: f64,
    pub bar: Bar,
    /// Bars along each b face (corners in), rectangle.
    pub bars_b: f64,
    /// Bars along each h face (corners in), rectangle.
    pub bars_h: f64,
    /// Bars in a round column.
    pub bars_round: f64,
    pub transverse: Transverse,
    pub tie: Bar,
    /// Tie spacing or spiral pitch, in.
    pub tie_spacing_in: f64,
    pub fc: f64,
    pub fy: f64,

    /// Unfactored case loads from above (a force flow fills this): axial,
    /// shear, and a moment at the top, lb and ft·lb.
    pub loads: CaseLoads,
    /// Tributary areas: psf over `width_ft` × `height_ft` (the length).
    pub areas: Vec<TypedLoad>,
    /// Point loads typed in or from a diaphragm, lb.
    pub axial: Vec<TypedLoad>,
    pub self_weight: bool,
    /// End moments by case, ft·lb, about the h direction: a row at x = 0 is
    /// the bottom, any other x the top.
    pub moments: Vec<TypedLoad>,
    /// End moments bend the column in double curvature (an S). Off:
    /// single curvature, the more severe case.
    pub double_curvature: bool,
    /// Loads between the ends (wind on the face): Cm = 1.0.
    pub transverse_load: bool,

    /// Optimizer limits: widest b (a wall's thickness), smallest side.
    pub max_width_in: f64,
    pub min_size_in: f64,
    /// ASCE 7 edition key of the load combinations (`asce-7-22`): the
    /// project's. Empty means the SES default.
    pub asce7: String,
    /// The engineer's own factors, properties and limits; blank ones are
    /// the calculator's.
    #[serde(skip_serializing_if = "own::is_blank")]
    pub own: own::OwnValues,
}

impl Default for ConcreteColumnInput {
    /// A 12 x 12 interior column, 10 ft, under two floors.
    fn default() -> Self {
        let mut floor = TypedLoad::entered("Floors");
        floor.width_ft = 20.0;
        floor.height_ft = Some(20.0);
        floor.cases = vec![
            ses_calc::loads::CaseAmount::new("dead", 2.0 * 65.0, "psf"),
            ses_calc::loads::CaseAmount::new("live", 2.0 * 40.0, "psf"),
        ];
        let mut top = TypedLoad::entered("Top");
        top.x_ft = Some(10.0);
        top.cases = vec![
            ses_calc::loads::CaseAmount::new("dead", 4_000.0, "ft·lb"),
            ses_calc::loads::CaseAmount::new("live", 3_000.0, "ft·lb"),
        ];
        let mut bottom = TypedLoad::entered("Bottom");
        bottom.x_ft = Some(0.0);
        bottom.cases = vec![
            ses_calc::loads::CaseAmount::new("dead", 2_000.0, "ft·lb"),
            ses_calc::loads::CaseAmount::new("live", 1_500.0, "ft·lb"),
        ];
        Self {
            height_ft: 10.0,
            k: 1.0,
            sway: false,
            shape: Shape::Rect,
            b_in: 12.0,
            h_in: 12.0,
            dia_in: 16.0,
            cover_in: 1.5,
            bar: Bar::N6,
            bars_b: 2.0,
            bars_h: 2.0,
            bars_round: 6.0,
            transverse: Transverse::Ties,
            tie: Bar::N3,
            tie_spacing_in: 12.0,
            fc: 2_500.0,
            fy: 60_000.0,
            loads: CaseLoads::default(),
            areas: vec![floor],
            axial: Vec::new(),
            self_weight: true,
            moments: vec![top, bottom],
            double_curvature: false,
            transverse_load: false,
            max_width_in: 0.0,
            min_size_in: 10.0,
            asce7: String::new(),
            own: own::OwnValues::default(),
        }
    }
}

/// A section the optimizer can put back on the sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConcreteColumnPick {
    pub shape: Shape,
    pub b_in: f64,
    pub h_in: f64,
    pub dia_in: f64,
    pub bar: Bar,
    pub bars_b: f64,
    pub bars_h: f64,
    pub bars_round: f64,
    pub tie: Bar,
    pub tie_spacing_in: f64,
}

impl ConcreteColumnInput {
    pub fn pick(&self) -> ConcreteColumnPick {
        ConcreteColumnPick {
            shape: self.shape,
            b_in: self.b_in,
            h_in: self.h_in,
            dia_in: self.dia_in,
            bar: self.bar,
            bars_b: self.bars_b,
            bars_h: self.bars_h,
            bars_round: self.bars_round,
            tie: self.tie,
            tie_spacing_in: self.tie_spacing_in,
        }
    }

    pub fn with_pick(&self, p: &ConcreteColumnPick) -> Self {
        Self {
            shape: p.shape,
            b_in: p.b_in,
            h_in: p.h_in,
            dia_in: p.dia_in,
            bar: p.bar,
            bars_b: p.bars_b,
            bars_h: p.bars_h,
            bars_round: p.bars_round,
            tie: p.tie,
            tie_spacing_in: p.tie_spacing_in,
            ..self.clone()
        }
    }
}

/// One bar: x across b, y across h, from the centre, in.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BarAt {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnSection {
    pub label: String,
    pub ag: f64,
    pub ast: f64,
    pub rho: f64,
    pub ig: f64,
    /// Depth about the strong (moment) and the weak axis, in.
    pub h: f64,
    pub b: f64,
    pub bars: Vec<BarAt>,
    /// Centre of bar to face, in.
    pub to_bar: f64,
    pub weight_plf: f64,
}

/// One point of an interaction diagram.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PmPoint {
    /// Neutral-axis depth, in (infinite at pure compression: 1e9).
    pub c: f64,
    /// Nominal, kips and kip·ft.
    pub pn: f64,
    pub mn: f64,
    pub phi: f64,
    /// Design (φ, capped), kips and kip·ft.
    pub phi_pn: f64,
    pub phi_mn: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Interaction {
    pub axis: String,
    pub po_kip: f64,
    pub phi_pn_max_kip: f64,
    pub phi_pnt_kip: f64,
    /// From pure compression down to pure tension.
    pub points: Vec<PmPoint>,
    /// The balanced point (extreme bar at εty), kips and kip·ft, design.
    pub balanced: (f64, f64),
}

/// One combination on one axis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnCombo {
    pub name: String,
    /// kips; compression positive.
    pub pu: f64,
    /// End moments, kip·ft, magnitudes.
    pub m1: f64,
    pub m2: f64,
    pub klu_r: f64,
    pub limit: f64,
    pub slender: bool,
    pub cm: f64,
    pub pc: f64,
    pub delta: f64,
    pub m2_min: f64,
    /// Design moment after magnification, kip·ft.
    pub mc: f64,
    /// Weak axis design moment, kip·ft (minimum moment when slender).
    pub mc_weak: f64,
    pub ratio: f64,
    pub ratio_weak: f64,
    /// Factored shear, kips.
    pub vu: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnItem {
    pub name: String,
    pub demand: f64,
    pub capacity: f64,
    pub unit: String,
    pub ratio: f64,
    pub combo: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConcreteColumnOption {
    pub label: String,
    pub pick: ConcreteColumnPick,
    pub ratio: f64,
    pub governs: String,
    pub ag: f64,
    pub ast: f64,
    pub passes: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConcreteColumnResult {
    pub section: ColumnSection,
    /// Service loads by case: D, L, S, Lr, W, E; axial lb, top and bottom
    /// moments ft·lb, shear lb.
    pub axial: [f64; 6],
    pub m_top: [f64; 6],
    pub m_bot: [f64; 6],
    pub shear: [f64; 6],
    pub ec: f64,
    pub beta1: f64,
    pub r_strong: f64,
    pub r_weak: f64,
    pub strong: Interaction,
    pub weak: Option<Interaction>,
    pub combos: Vec<ColumnCombo>,
    /// The combination that governs P–M.
    pub governing: String,
    pub phi_vn_kip: f64,
    pub items: Vec<ColumnItem>,
    pub steps: Vec<Step>,
    pub link: CaseLoads,
    pub ratio: f64,
    pub passes: bool,
    pub notes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optimized: Option<ConcreteColumnOption>,
}

pub const CASES: [&str; 6] = ["Dead", "Live", "Snow", "Roof live", "Wind", "Seismic"];
const IDS: [&str; 6] = ["dead", "live", "snow", "roof_live", "wind", "seismic"];
const LOAD_CASES: [LoadCase; 6] =
    [LoadCase::Dead, LoadCase::Live, LoadCase::Snow, LoadCase::RoofLive, LoadCase::Wind, LoadCase::Seismic];

/// Factors (D, L, S, Lr, W, E) of each strength row (2.3.1, then the
/// seismic rows of 2.3.6) of the project's ASCE 7 edition, from the code
/// library. IBC 1605.1 sends strength design to ASCE 7; ACI Table 5.3.1
/// repeats the ASCE 7-16 rows, so under ASCE 7-22 (strength-level snow:
/// 1.0S and 0.3S, not 1.6S and 0.5S) the ASCE 7 rows govern. Rain rows are
/// left out: no rain case here.
fn combos(asce7: &str) -> Result<Vec<(String, [f64; 6])>, String> {
    let key = if asce7.trim().is_empty() { ses_codes::combos::DEFAULT_ASCE7 } else { asce7 };
    Ok(ses_codes::combos::combos(key, ses_codes::combos::Set::Strength)?
        .into_iter()
        .filter(|c| c.r == 0.0)
        .map(|c| (c.cite.clone(), [c.d, c.l, c.s, c.lr, c.w, c.e]))
        .collect())
}

/// "1.2D + 1.6L + 0.5S" from the factors that act.
fn combo_name(f: &[f64; 6]) -> String {
    let sym = ["D", "L", "S", "Lr", "W", "E"];
    let order = [0, 4, 5, 1, 3, 2];
    let mut parts = Vec::new();
    for k in order {
        if f[k] != 0.0 {
            parts.push(format!("{:.1}{}", f[k], sym[k]));
        }
    }
    parts.join(" + ")
}

pub fn beta1(fc: f64) -> f64 {
    (0.85 - 0.05 * (fc - 4000.0) / 1000.0).clamp(0.65, 0.85)
}

fn bar_label(b: Bar) -> String {
    b.label()
}

/// The bars and section properties.
pub fn section(i: &ConcreteColumnInput) -> Result<ColumnSection, String> {
    let to_bar = i.cover_in + i.tie.dia() + i.bar.dia() / 2.0;
    let mut bars = Vec::new();
    let (ag, ig, h, b, label);
    match i.shape {
        Shape::Rect => {
            if !(i.b_in > 0.0 && i.h_in > 0.0) {
                return Err("Column sides must be greater than zero".into());
            }
            let nb = i.bars_b.round().max(2.0) as usize;
            let nh = i.bars_h.round().max(2.0) as usize;
            let (xe, ye) = (i.b_in / 2.0 - to_bar, i.h_in / 2.0 - to_bar);
            if xe <= 0.0 || ye <= 0.0 {
                return Err("The bars do not fit inside the cover".into());
            }
            for k in 0..nb {
                let x = -xe + 2.0 * xe * k as f64 / (nb - 1) as f64;
                bars.push(BarAt { x, y: ye });
                bars.push(BarAt { x, y: -ye });
            }
            for k in 1..nh - 1 {
                let y = -ye + 2.0 * ye * k as f64 / (nh - 1) as f64;
                bars.push(BarAt { x: xe, y });
                bars.push(BarAt { x: -xe, y });
            }
            ag = i.b_in * i.h_in;
            ig = i.b_in * i.h_in.powi(3) / 12.0;
            h = i.h_in;
            b = i.b_in;
            label = format!("{} x {} with {} {}", trim(i.b_in), trim(i.h_in), bars.len(), bar_label(i.bar));
        }
        Shape::Round => {
            if i.dia_in <= 0.0 {
                return Err("Column diameter must be greater than zero".into());
            }
            let n = i.bars_round.round().max(3.0) as usize;
            let r = i.dia_in / 2.0 - to_bar;
            if r <= 0.0 {
                return Err("The bars do not fit inside the cover".into());
            }
            for k in 0..n {
                let t = std::f64::consts::TAU * k as f64 / n as f64;
                bars.push(BarAt { x: r * t.sin(), y: r * t.cos() });
            }
            ag = std::f64::consts::PI * i.dia_in * i.dia_in / 4.0;
            ig = std::f64::consts::PI * i.dia_in.powi(4) / 64.0;
            h = i.dia_in;
            b = i.dia_in;
            label = format!("{} in round with {} {}", trim(i.dia_in), bars.len(), bar_label(i.bar));
        }
    }
    let ast = bars.len() as f64 * i.bar.area();
    Ok(ColumnSection { label, ag, ast, rho: ast / ag, ig, h, b, bars, to_bar, weight_plf: ag / 144.0 * i.own.wc_pcf.unwrap_or(150.0) })
}

fn trim(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 { format!("{x:.0}") } else { format!("{x:.2}") }
}

/// Up to four decimals, no trailing zeros.
fn short(x: f64) -> String {
    let s = format!("{x:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Concrete in compression for a block of depth `a`: area, in², and its
/// centroid's distance from the compression face, in.
fn block(i: &ConcreteColumnInput, depth: f64, width: f64, a: f64) -> (f64, f64) {
    let a = a.clamp(0.0, depth);
    match i.shape {
        Shape::Rect => (width * a, a / 2.0),
        Shape::Round => {
            let d = depth;
            if a <= 0.0 {
                return (0.0, 0.0);
            }
            let th = (1.0 - 2.0 * a / d).clamp(-1.0, 1.0).acos();
            let area = d * d / 4.0 * (th - th.sin() * th.cos());
            if area <= 0.0 {
                return (0.0, 0.0);
            }
            let ybar = d.powi(3) / 12.0 * th.sin().powi(3) / area;
            (area, d / 2.0 - ybar)
        }
    }
}

/// φ from `lo` (compression-controlled) to `hi` (tension-controlled).
fn phi_of(et: f64, ety: f64, lo: f64, hi: f64) -> f64 {
    if et >= ety + 0.003 {
        hi
    } else if et <= ety {
        lo
    } else {
        lo + (hi - lo) * (et - ety) / 0.003
    }
}

/// The interaction diagram about one axis. `depths` are bar depths from the
/// compression face.
pub fn interaction(i: &ConcreteColumnInput, sec: &ColumnSection, strong: bool) -> Interaction {
    let (depth, width) = if strong { (sec.h, sec.b) } else { (sec.b, sec.h) };
    let depths: Vec<f64> = sec.bars.iter().map(|p| depth / 2.0 - if strong { p.y } else { p.x }).collect();
    let as1 = i.bar.area();
    let (fc, fy) = (i.fc, i.fy);
    let Basis { beta1: b1, phi_c, phi_t, cap, .. } = Basis::of(i);
    let ety = fy / ES;
    let po = 0.85 * fc * (sec.ag - sec.ast) + fy * sec.ast;
    let phi_pn_max = phi_c * cap * po;
    let dt = depths.iter().copied().fold(0.0, f64::max);
    let point = |c: f64| -> PmPoint {
        let a = (b1 * c).min(depth);
        let (ac, yc) = block(i, depth, width, a);
        let cc = 0.85 * fc * ac;
        let mut pn = cc;
        let mut mn = cc * (depth / 2.0 - yc);
        for d in &depths {
            let es = 0.003 * (c - d) / c;
            let mut fs = (ES * es).clamp(-fy, fy);
            if *d < a {
                fs -= 0.85 * fc;
            }
            pn += as1 * fs;
            mn += as1 * fs * (depth / 2.0 - d);
        }
        let et = 0.003 * (dt - c) / c;
        let phi = phi_of(et, ety, phi_c, phi_t);
        PmPoint {
            c,
            pn: pn / 1000.0,
            mn: mn / 12_000.0,
            phi,
            phi_pn: (phi * pn).min(phi_pn_max) / 1000.0,
            phi_mn: phi * mn / 12_000.0,
        }
    };
    let mut points = vec![PmPoint { c: 1e9, pn: po / 1000.0, mn: 0.0, phi: phi_c, phi_pn: phi_pn_max / 1000.0, phi_mn: 0.0 }];
    // c from 2·depth down to a sliver, finer near small c.
    let n = 80;
    for k in 0..=n {
        let t = k as f64 / n as f64;
        let c = 2.0 * depth * (0.01f64 / 2.0).powf(t);
        points.push(point(c));
    }
    let pnt = fy * sec.ast;
    points.push(PmPoint { c: 0.0, pn: -pnt / 1000.0, mn: 0.0, phi: phi_t, phi_pn: -phi_t * pnt / 1000.0, phi_mn: 0.0 });
    let cb = 0.003 / (0.003 + ety) * dt;
    let bal = point(cb);
    Interaction {
        axis: if strong { "strong".into() } else { "weak".into() },
        po_kip: po / 1000.0,
        phi_pn_max_kip: phi_pn_max / 1000.0,
        phi_pnt_kip: phi_t * pnt / 1000.0,
        points,
        balanced: (bal.phi_pn, bal.phi_mn),
    }
}

/// Demand over capacity along the ray from the origin through (mu, pu):
/// kips and kip·ft.
pub fn pm_ratio(d: &Interaction, pu: f64, mu: f64) -> f64 {
    let mu = mu.abs();
    if pu.abs() < 1e-9 && mu < 1e-9 {
        return 0.0;
    }
    // The design curve, starting on the axis at the cap.
    let mut pts: Vec<(f64, f64)> = vec![(0.0, d.phi_pn_max_kip)];
    pts.extend(d.points.iter().map(|p| (p.phi_mn.max(0.0), p.phi_pn)));
    let mut best = f64::INFINITY;
    for w in pts.windows(2) {
        let (m1, p1) = w[0];
        let (m2, p2) = w[1];
        // t·(mu, pu) = (m1, p1) + s·(m2 − m1, p2 − p1)
        let (dm, dp) = (m2 - m1, p2 - p1);
        let den = mu * dp - pu * dm;
        if den.abs() < 1e-12 {
            continue;
        }
        let t = (m1 * dp - p1 * dm) / den;
        let s = if dm.abs() > dp.abs() { (t * mu - m1) / dm } else { (t * pu - p1) / dp };
        if t > 0.0 && (-1e-9..=1.0 + 1e-9).contains(&s) {
            best = best.min(t);
        }
    }
    if best.is_finite() { 1.0 / best } else { f64::INFINITY }
}

/// Loads by case.
struct Cases {
    p: [f64; 6],
    top: [f64; 6],
    bot: [f64; 6],
    v: [f64; 6],
}

fn cases(i: &ConcreteColumnInput, sec: &ColumnSection) -> Cases {
    let mut c = Cases { p: [0.0; 6], top: [0.0; 6], bot: [0.0; 6], v: [0.0; 6] };
    for (k, case) in LOAD_CASES.iter().enumerate() {
        for l in i.loads.loads.iter().filter(|l| l.case == *case) {
            c.p[k] += l.axial;
            c.v[k] += l.shear;
            c.top[k] += l.moment;
        }
    }
    for t in i.areas.iter().chain(&i.axial) {
        let len = t.height_ft.unwrap_or(0.0);
        for (k, id) in IDS.iter().enumerate() {
            if let Some(a) = t.amount(id) {
                c.p[k] += ses_calc::loads::in_unit(a.value, &a.unit, "lb", t.width_ft, len);
            }
        }
    }
    for t in &i.moments {
        let at_bottom = t.x_ft.unwrap_or(0.0).abs() < 1e-6;
        for (k, id) in IDS.iter().enumerate() {
            if let Some(a) = t.amount(id) {
                if at_bottom {
                    c.bot[k] += a.value;
                } else {
                    c.top[k] += a.value;
                }
            }
        }
    }
    if i.self_weight {
        c.p[0] += sec.weight_plf * i.height_ft;
    }
    c
}

fn sum(f: &[f64; 6], x: &[f64; 6], sign: f64) -> f64 {
    (0..6).map(|k| f[k] * x[k] * if k >= 4 { sign } else { 1.0 }).sum()
}

fn n0(x: f64) -> String {
    let r = x.round() as i64;
    let s = r.abs().to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if r < 0 { format!("-{out}") } else { out }
}

fn chk(ratio: f64, text: String) -> Option<Check> {
    Some(Check { ok: ratio <= 1.0, text, ratio: Some(ratio) })
}

/// Check the column.
pub fn check_column(i: &ConcreteColumnInput) -> Result<ConcreteColumnResult, String> {
    if !(i.height_ft.is_finite() && i.height_ft > 0.0) {
        return Err("Column height must be greater than zero".into());
    }
    if !(i.fc > 0.0 && i.fy > 0.0) {
        return Err("f′c and fy must be greater than zero".into());
    }
    if !(i.k > 0.0) {
        return Err("k must be greater than zero".into());
    }
    own::refuse(&i.own)?;
    let own = own::replaced(i);
    let basis = Basis::of(i);
    let sec = section(i)?;
    let c = cases(i, &sec);
    let strong = interaction(i, &sec, true);
    let weak = (i.shape == Shape::Rect).then(|| interaction(i, &sec, false));
    let round = i.shape == Shape::Round;
    let r_strong = basis.r_h * sec.h;
    let r_weak = basis.r_h * sec.b;
    let lu = i.height_ft * 12.0;
    let ec = basis.ec;
    let ig_weak = if round { sec.ig } else { sec.h * sec.b.powi(3) / 12.0 };
    let pd = c.p[0];

    // Shear capacity (22.5): d = 0.8 of the depth for a round section.
    let (bw, dv) = Basis::shear(i, &sec);
    let av = basis.legs * i.tie.area();
    let vs = if i.tie_spacing_in > 0.0 { av * basis.fyt.min(60_000.0) * dv / i.tie_spacing_in } else { 0.0 };

    let mut combos_out = Vec::new();
    let mut phi_vn_min = f64::INFINITY;
    let present = |k: usize| c.p[k] != 0.0 || c.top[k] != 0.0 || c.bot[k] != 0.0 || c.v[k] != 0.0;
    let mut seen: Vec<[f64; 6]> = Vec::new();
    for (_, raw) in combos(&i.asce7)? {
        // Drop the factor of a case that does not act, name the row by what
        // is left, and run each distinct row once.
        let mut f = raw;
        for k in 1..6 {
            if !present(k) {
                f[k] = 0.0;
            }
        }
        if seen.contains(&f) {
            continue;
        }
        seen.push(f);
        let name = combo_name(&f);
        let lateral = (f[4] != 0.0 && (c.p[4] != 0.0 || c.top[4] != 0.0 || c.bot[4] != 0.0 || c.v[4] != 0.0))
            || (f[5] != 0.0 && (c.p[5] != 0.0 || c.top[5] != 0.0 || c.bot[5] != 0.0 || c.v[5] != 0.0));
        let has_transient = (1..4).any(|k| f[k] != 0.0 && (c.p[k] != 0.0 || c.top[k] != 0.0 || c.bot[k] != 0.0));
        if f[0] != 1.4 && !lateral && !has_transient {
            continue;
        }
        let signs: &[f64] = if lateral { &[1.0, -1.0] } else { &[1.0] };
        for &sg in signs {
            let label = if lateral { format!("{name} ({})", if sg > 0.0 { "+" } else { "−" }) } else { name.clone() };
            let pu = sum(&f, &c.p, sg);
            let mt = sum(&f, &c.top, sg) / 1000.0;
            let mb = sum(&f, &c.bot, sg) / 1000.0;
            let vu_l = sum(&f, &c.v, sg).abs() / 1000.0;
            let (m2, m1) = if mt.abs() >= mb.abs() { (mt.abs(), mb.abs()) } else { (mb.abs(), mt.abs()) };
            // M1/M2: negative in single curvature (ACI sign convention).
            let ratio_m = if m2 < 1e-9 { -1.0 } else if i.double_curvature { m1 / m2 } else { -m1 / m2 };
            let vu = vu_l + if i.double_curvature { (m1 + m2) / i.height_ft } else { (m2 - m1) / i.height_ft };
            let klu_r = i.k * lu / r_strong;
            let limit = i.own.limit.unwrap_or(if i.sway { 22.0 } else { (34.0 + 12.0 * ratio_m).min(40.0) });
            let pu_lb = pu;
            let beta = i.own.beta_dns.unwrap_or(if i.sway || pu_lb <= 0.0 { 0.0 } else { (1.2 * pd / pu_lb).clamp(0.0, 1.0) });
            let ei = basis.ei * ec * sec.ig / (1.0 + beta);
            let pc = std::f64::consts::PI.powi(2) * ei / (i.k * lu).powi(2) / 1000.0;
            let pu_k = pu / 1000.0;
            let m2_min = (pu_k.max(0.0) * Basis::e_min(i, &sec).0 / 12.0).max(0.0);
            let slender = klu_r > limit;
            let (mut cm, mut delta, mut mc) = (1.0, 1.0, m2);
            if slender {
                if pu_k >= basis.phi_k * pc {
                    delta = f64::INFINITY;
                    mc = f64::INFINITY;
                } else if i.sway {
                    delta = (1.0 / (1.0 - pu_k / (basis.phi_k * pc))).max(1.0);
                    mc = delta * m2.max(m2_min);
                } else {
                    let m2u = if m2 < m2_min { m2_min } else { m2 };
                    cm = i.own.cm.unwrap_or(if m2 < m2_min || i.transverse_load { 1.0 } else { 0.6 - 0.4 * ratio_m });
                    delta = (cm / (1.0 - pu_k / (basis.phi_k * pc))).max(1.0);
                    mc = delta * m2u;
                }
            }
            let mut ratio = pm_ratio(&strong, pu_k, mc);
            if klu_r > basis.klu_max {
                ratio = f64::INFINITY;
            }
            // Weak axis: only the minimum moment, when slender.
            let (mut mc_weak, mut ratio_weak) = (0.0, 0.0);
            if let Some(w) = &weak {
                let klu_rw = basis.k_weak * basis.lu_weak / r_weak;
                // Only the minimum moment acts: Cm = 1, as single curvature (M1/M2 = −1).
                let limit_w = basis.limit_weak;
                if klu_rw > limit_w {
                    let eiw = basis.ei * ec * ig_weak / (1.0 + beta);
                    let pcw = std::f64::consts::PI.powi(2) * eiw / (basis.k_weak * basis.lu_weak).powi(2) / 1000.0;
                    let mmin = (pu_k.max(0.0) * Basis::e_min(i, &sec).1 / 12.0).max(0.0);
                    mc_weak = if pu_k >= basis.phi_k * pcw { f64::INFINITY } else { mmin / (1.0 - pu_k / (basis.phi_k * pcw)) };
                }
                ratio_weak = if klu_rw > basis.klu_max { f64::INFINITY } else { pm_ratio(w, pu_k, mc_weak) };
            }
            // Shear strength with this axial load (Table 22.5.5.1 (a)).
            let nu_term = (pu / (6.0 * sec.ag)).min(0.05 * i.fc);
            let vc = ((2.0 * basis.lambda * i.fc.sqrt() + nu_term) * bw * dv).max(0.0);
            let phi_vn = basis.phi_v * (vc + vs) / 1000.0;
            phi_vn_min = phi_vn_min.min(phi_vn);
            combos_out.push((
                ColumnCombo { name: label, pu: pu_k, m1, m2, klu_r, limit, slender, cm, pc, delta, m2_min, mc, mc_weak, ratio, ratio_weak, vu },
                phi_vn,
            ));
        }
    }
    let gov = combos_out
        .iter()
        .max_by(|a, b| a.0.ratio.max(a.0.ratio_weak).total_cmp(&b.0.ratio.max(b.0.ratio_weak)))
        .map(|x| x.0.clone())
        .ok_or("No load combination has load")?;
    let gs = combos_out.iter().max_by(|a, b| a.0.ratio.total_cmp(&b.0.ratio)).map(|x| x.0.clone()).unwrap();
    let gw = combos_out.iter().max_by(|a, b| a.0.ratio_weak.total_cmp(&b.0.ratio_weak)).map(|x| x.0.clone()).unwrap();
    let gv = combos_out
        .iter()
        .max_by(|a, b| (a.0.vu / a.1).total_cmp(&(b.0.vu / b.1)))
        .cloned()
        .unwrap();

    let mut items = Vec::new();
    let item = |name: &str, demand: f64, capacity: f64, unit: &str, combo: &str| {
        let ratio = if capacity > 0.0 { demand / capacity } else if demand > 0.0 { f64::INFINITY } else { 0.0 };
        ColumnItem { name: name.into(), demand, capacity, unit: unit.into(), ratio, combo: combo.into() }
    };
    items.push(ColumnItem {
        name: "Axial and bending".into(),
        demand: gs.mc,
        capacity: if gs.ratio > 0.0 { gs.mc / gs.ratio } else { 0.0 },
        unit: "kip·ft".into(),
        ratio: gs.ratio,
        combo: gs.name.clone(),
    });
    items.push(ColumnItem {
        name: "Axial, weak axis".into(),
        demand: gw.pu,
        capacity: if gw.ratio_weak > 0.0 { gw.pu / gw.ratio_weak } else { 0.0 },
        unit: "kips".into(),
        ratio: if weak.is_some() { gw.ratio_weak } else { 0.0 },
        combo: if weak.is_some() { gw.name.clone() } else { "round: as strong axis".into() },
    });
    let klu_r = (i.k * lu / r_strong).max(basis.k_weak * basis.lu_weak / r_weak);
    items.push(item("Slenderness kℓu/r", klu_r, basis.klu_max, "", if i.sway { "sway" } else { "nonsway" }));
    items.push(item("Shear", gv.0.vu, gv.1, "kips", &gv.0.name));
    let (rho_min, rho_max) = (basis.rho_min, basis.rho_max);
    let rho_ratio = (rho_min / sec.rho).max(sec.rho / rho_max);
    items.push(ColumnItem {
        name: "Steel ratio".into(),
        demand: sec.rho,
        capacity: if sec.rho < rho_min { rho_min } else { rho_max },
        unit: "".into(),
        ratio: rho_ratio,
        combo: format!("{}% to {}%", short(rho_min * 100.0), short(rho_max * 100.0)),
    });
    // Bar count and clear spacing.
    let min_bars = basis.bars_min;
    let n_bars = sec.bars.len() as f64;
    let spacing = {
        let mut s = f64::INFINITY;
        for (a, p) in sec.bars.iter().enumerate() {
            for q in sec.bars.iter().skip(a + 1) {
                s = s.min(((p.x - q.x).powi(2) + (p.y - q.y).powi(2)).sqrt());
            }
        }
        s - i.bar.dia()
    };
    let need_clear = basis.clear;
    let bar_ratio = (min_bars / n_bars).max(if spacing.is_finite() && spacing > 0.0 { need_clear / spacing } else { f64::INFINITY });
    items.push(ColumnItem {
        name: "Bars".into(),
        demand: spacing,
        capacity: need_clear,
        unit: "in".into(),
        ratio: bar_ratio,
        combo: format!("{} bars, {} needed", n_bars, min_bars),
    });
    // Ties or spiral.
    let least = sec.b.min(sec.h);
    let (tie_ratio, tie_text, s_max, rho_s, rho_s_min);
    if i.transverse == Transverse::Ties {
        s_max = Basis::s_max(i, least);
        let need_tie = if i.bar.number() >= 11 { 4 } else { 3 };
        let size_ratio = if i.tie.number() >= need_tie { 0.0 } else { f64::INFINITY };
        tie_ratio = (i.tie_spacing_in / s_max).max(size_ratio);
        tie_text = format!("s ≤ {} in, #{} or larger", trim(s_max), need_tie);
        rho_s = 0.0;
        rho_s_min = 0.0;
    } else {
        let dc = sec.h - 2.0 * i.cover_in;
        let ach = std::f64::consts::PI * dc * dc / 4.0;
        rho_s = 4.0 * i.tie.area() / (dc * i.tie_spacing_in.max(1e-9));
        rho_s_min = 0.45 * (sec.ag / ach - 1.0) * i.fc / basis.fyt.min(100_000.0);
        let clear = i.tie_spacing_in - i.tie.dia();
        let pitch_ratio = if (basis.pitch_min..=basis.pitch_max).contains(&clear) { 0.0 } else { f64::INFINITY };
        s_max = basis.pitch_max + i.tie.dia();
        tie_ratio = (rho_s_min / rho_s).max(pitch_ratio);
        tie_text = format!("ρs ≥ {:.4}, clear pitch {} to {} in", rho_s_min, short(basis.pitch_min), short(basis.pitch_max));
    }
    items.push(ColumnItem {
        name: "Ties or spiral".into(),
        demand: if i.transverse == Transverse::Ties { i.tie_spacing_in } else { rho_s },
        capacity: if i.transverse == Transverse::Ties { s_max } else { rho_s_min },
        unit: if i.transverse == Transverse::Ties { "in".into() } else { "".into() },
        ratio: tie_ratio,
        combo: tie_text,
    });

    let ratio = items.iter().map(|x| x.ratio).fold(0.0, f64::max);
    let mut notes = Vec::new();
    if i.fc < 2_500.0 {
        notes.push("f′c is under 2,500 psi, the least ACI 318 allows (19.2.1.1).".into());
    }
    if i.cover_in < 1.5 {
        notes.push("Cover under 1.5 in: a column not exposed to weather or earth needs 1.5 in to the ties (Table 20.5.1.3.1).".into());
    }
    if klu_r > basis.klu_max {
        notes.push(format!("kℓu/r over {}: a nonlinear second-order analysis is required (6.2.6); this sheet does not give a strength.", short(basis.klu_max)));
    }
    if i.sway {
        notes.push("Sway frame: δs uses this column's Pu/Pc for the story's ΣPu/ΣPc, and every end moment is treated as a sway moment (conservative).".into());
    }
    if i.shape == Shape::Rect {
        notes.push("Bending is checked about each axis on its own; biaxial bending (entered moments about both axes) is not combined.".into());
    }
    if i.transverse == Transverse::Ties {
        notes.push("Every corner bar and alternate bar needs a tie corner, and no bar may sit more than 6 in clear from a supported one (25.7.2.3): add cross-ties for more than 3 bars a face.".into());
    }

    if !own.is_empty() {
        notes.push(ses_calc::own::own_note(&own, &i.own.why));
    }

    let mut link = CaseLoads::default();
    for (k, case) in LOAD_CASES.iter().enumerate() {
        let (p, v, m) = (c.p[k], c.v[k], c.bot[k]);
        if p != 0.0 || v != 0.0 || m != 0.0 {
            link.push(CaseLoad::new(*case, p, v, m));
        }
    }

    let steps = steps(i, &sec, &c, &strong, &gov, r_strong, ec, gv.0.vu, gv.1, vs / 1000.0, &items, &own);

    Ok(ConcreteColumnResult {
        section: sec,
        axial: c.p,
        m_top: c.top,
        m_bot: c.bot,
        shear: c.v,
        ec,
        beta1: basis.beta1,
        r_strong,
        r_weak,
        strong,
        weak,
        combos: combos_out.into_iter().map(|x| x.0).collect(),
        governing: gov.name.clone(),
        phi_vn_kip: phi_vn_min,
        items,
        steps,
        link,
        ratio,
        passes: ratio <= 1.0,
        notes,
        optimized: None,
    })
}

#[allow(clippy::too_many_arguments)]
fn steps(
    i: &ConcreteColumnInput,
    sec: &ColumnSection,
    c: &Cases,
    strong: &Interaction,
    g: &ColumnCombo,
    r: f64,
    ec: f64,
    vu: f64,
    phi_vn: f64,
    vs_k: f64,
    items: &[ColumnItem],
    own: &[ses_calc::own::Replaced],
) -> Vec<Step> {
    let basis = Basis::of(i);
    let mut out = Vec::new();
    let mut n = 0;
    let mut step = |title: &str, refs: Vec<ses_check::CodeRef>, formula: &str, subst: String, result: String, check: Option<Check>, note: &str| {
        n += 1;
        out.push(Step { n: n.to_string(), title: title.into(), refs, formula: formula.into(), subst, result, check, note: note.into() });
    };
    let shape_formula = if i.shape == Shape::Round { "Ag = π·D²/4;  Ast = n·Ab;  ρg = Ast/Ag" } else { "Ag = b·h;  Ast = n·Ab;  ρg = Ast/Ag" };
    step(
        "Section and steel",
        vec![aci("10.6.1.1", "Minimum and maximum longitudinal reinforcement"), aci("10.7.3.1", "Minimum number of longitudinal bars")],
        shape_formula,
        format!("Ast = {} × {:.2} in²", sec.bars.len(), i.bar.area()),
        format!("Ag = {:.1} in², Ast = {:.2} in², ρg = {:.4}", sec.ag, sec.ast, sec.rho),
        chk(items[4].ratio, format!("{} ≤ ρg = {:.4} ≤ {}", short(basis.rho_min), sec.rho, short(basis.rho_max))),
        &sec.label,
    );
    if !own.is_empty() {
        let (title, formula, was, now) = ses_calc::own::own_step(own, &i.own.why);
        step(&title, vec![], &formula, was, now, None, "The steps below work with these.");
    }
    step(
        "Service loads by case",
        vec![asce("2.3.1", "Strength load combinations of the adopted edition"), asce("2.3.6", "Strength combinations with seismic load effects")],
        "P = flow from above + tributary area × psf + typed loads (+ own weight)",
        CASES.iter().zip(c.p.iter()).filter(|(_, v)| **v != 0.0).map(|(n, v)| format!("{n} {} lb", n0(*v))).collect::<Vec<_>>().join(";  "),
        format!(
            "top M: D {} L {} ft·lb;  bottom M: D {} L {} ft·lb",
            n0(c.top[0]), n0(c.top[1]), n0(c.bot[0]), n0(c.bot[1])
        ),
        None,
        "Factored by each strength row of the project's ASCE 7 (2.3.1, 2.3.6), which ACI 5.3.1 defers to under IBC 1605.1; W and E both ways.",
    );
    step(
        "Pure compression and the axial cap",
        vec![aci("Eq. 22.4.2.2", "Nominal axial strength at zero eccentricity"), aci("Table 22.4.2.1", "Maximum axial strength"), aci("Table 21.2.2", "Strength reduction factor")],
        &format!("Po = 0.85·f′c·(Ag − Ast) + fy·Ast;  φPn,max = φ·{}·Po", i.own.cap.map_or("(0.80 or 0.85)".to_string(), short)),
        format!(
            "Po = 0.85 × {} psi × ({:.1} − {:.2}) in² + {} psi × {:.2} in²",
            n0(i.fc), sec.ag, sec.ast, n0(i.fy), sec.ast
        ),
        format!("Po = {:.1} kips, φPn,max = {:.1} kips", strong.po_kip, strong.phi_pn_max_kip),
        None,
        "The cap stands in for the accidental eccentricity every real column has.",
    );
    step(
        "Interaction diagram",
        vec![
            aci("22.2.1", "Equilibrium and strain compatibility"),
            aci("22.2.2.1", "Maximum concrete strain"),
            aci("22.2.2.4.1", "Equivalent rectangular stress distribution"),
            aci("Table 22.2.2.4.3", "β1"),
            aci("Table 21.2.2", "Strength reduction factor"),
        ],
        "εs = 0.003(c − di)/c;  fs = Es·εs ≤ fy;  a = β1·c;  Pn = 0.85f′c·A(a) + ΣAs·fs;  Mn = Σ about the centroid",
        format!("β1 = {:.3};  εty = fy/Es = {:.5};  dt = {:.2} in", basis.beta1, i.fy / ES, sec.h - sec.to_bar),
        format!("balanced point: φPn = {:.1} kips, φMn = {:.1} kip·ft", strong.balanced.0, strong.balanced.1),
        None,
        "Each point is one neutral-axis depth c. Above the balanced point the column fails by crushing, below it the steel yields first.",
    );
    let refs_sl = vec![
        aci("6.2.5.1", "Slenderness effects may be neglected"),
        aci("6.2.5.2", "Radius of gyration"),
        aci("6.6.4.4.4", "Effective flexural stiffness"),
        aci("6.6.4.4.2", "Critical buckling load"),
        aci("6.6.4.5.2", "Magnified moment"),
        aci("6.6.4.5.3", "Factor Cm"),
        aci("6.6.4.5.4", "Minimum factored moment"),
    ];
    step(
        &format!("Slenderness, {}", g.name),
        refs_sl,
        &if i.own.limit.is_some() || i.own.r_h.is_some() {
            format!("r = {}h;  kℓu/r ≤ {}", short(basis.r_h), i.own.limit.map_or("34 + 12(M1/M2) ≤ 40 (nonsway), ≤ 22 (sway)".to_string(), short))
        } else {
            "r = 0.3h;  kℓu/r ≤ 34 + 12(M1/M2) ≤ 40 (nonsway), ≤ 22 (sway)".to_string()
        },
        format!("r = {:.2} in;  kℓu/r = {} × {:.0} in / {:.2} in", r, i.k, i.height_ft * 12.0, r),
        format!("kℓu/r = {:.1} vs limit {:.1} → {}", g.klu_r, g.limit, if g.slender { "slender: magnify" } else { "short: no magnification" }),
        None,
        "M1/M2 is negative in single curvature, which lowers the limit.",
    );
    if g.slender && g.delta.is_finite() {
        step(
            &format!("Moment magnification, {}", g.name),
            vec![aci("6.6.4.4.4", "Effective flexural stiffness"), aci("6.6.4.5.2", "Magnified moment"), aci("19.2.2.1", "Modulus of elasticity")],
            &format!(
                "{}EIeff = {}EcIg/(1 + βdns);  Pc = π²EIeff/(kℓu)²;  δ = Cm/(1 − Pu/{}Pc) ≥ 1",
                if i.own.ec.is_some() { "" } else if own::lightweight(&i.own).is_some() { "Ec = 33wc^1.5√f′c;  " } else { "Ec = 57,000√f′c;  " },
                short(basis.ei),
                short(basis.phi_k)
            ),
            format!("Ec = {} psi;  Ig = {:.0} in⁴;  Cm = {:.3};  Pu = {:.1} kips;  Pc = {:.1} kips", n0(ec), sec.ig, g.cm, g.pu, g.pc),
            format!("δ = {:.3};  M2,min = {:.2} kip·ft;  Mc = {:.2} kip·ft", g.delta, g.m2_min, g.mc),
            None,
            "",
        );
    }
    step(
        &format!("Axial and bending, {}", g.name),
        vec![aci("22.4", "Axial and combined flexural and axial strength"), aci("10.5.1.1", "Design strength of columns")],
        "(Mu, Pu) inside the φ curve; ratio along the ray from the origin",
        format!("Pu = {:.1} kips;  Mc = {:.2} kip·ft", g.pu, g.mc),
        format!("demand / capacity = {:.2}", g.ratio.max(g.ratio_weak)),
        chk(g.ratio.max(g.ratio_weak), format!("{:.2} ≤ 1.0", g.ratio.max(g.ratio_weak))),
        "",
    );
    step(
        "Shear",
        vec![aci("Table 22.5.5.1", "Vc for nonprestressed members"), aci("22.5.8.5.3", "Shear strength from perpendicular stirrups"), aci("Table 21.2.1", "Strength reduction factors")],
        &format!(
            "Vc = (2{}√f′c + Nu/6Ag)·bw·d;  Vs = Av·fyt·d/s;  φVn = {}(Vc + Vs)",
            i.own.lambda.map_or(String::new(), |l| format!(" × {} × ", short(l))),
            short(basis.phi_v)
        ),
        format!("Vs = {:.1} kips;  Vu = {:.2} kips", vs_k, vu),
        format!("φVn = {:.1} kips", phi_vn),
        chk(if phi_vn > 0.0 { vu / phi_vn } else { 0.0 }, format!("Vu/φVn = {:.2}", if phi_vn > 0.0 { vu / phi_vn } else { 0.0 })),
        "End moments alone give V = (M1 ± M2)/ℓu.",
    );
    let tie = &items[6];
    let tie_rule = i.own.s_max_in.map_or("s ≤ min(16db, 48dtie, least dimension)".to_string(), |s| format!("s ≤ {} in", short(s)));
    step(
        if i.transverse == Transverse::Ties { "Ties" } else { "Spiral" },
        if i.transverse == Transverse::Ties {
            vec![aci("25.7.2.1", "Tie spacing"), aci("25.7.2.2", "Tie bar size"), aci("25.7.2.3", "Lateral support of longitudinal bars")]
        } else {
            vec![aci("25.7.3.1", "Spiral pitch"), aci("25.7.3.3", "Minimum spiral ratio")]
        },
        if i.transverse == Transverse::Ties { &tie_rule } else { "ρs = 4Asp/(Dc·s) ≥ 0.45(Ag/Ach − 1)f′c/fyt" },
        format!("{} @ {} in", i.tie.label(), trim(i.tie_spacing_in)),
        tie.combo.clone(),
        chk(tie.ratio, format!("{:.2} ≤ 1.0", tie.ratio)),
        "",
    );
    out
}

/// The lightest spiral (bar, pitch) that meets 25.7.3.3 with a clear pitch
/// of `pitch.0` to `pitch.1` in (1 to 3), for a round column of diameter
/// `dia`.
pub fn spiral_for(dia: f64, cover: f64, fc: f64, fy: f64, pitch: (f64, f64)) -> Option<(Bar, f64)> {
    let dc = dia - 2.0 * cover;
    if dc <= 0.0 {
        return None;
    }
    let ag = std::f64::consts::PI * dia * dia / 4.0;
    let ach = std::f64::consts::PI * dc * dc / 4.0;
    let need = 0.45 * (ag / ach - 1.0) * fc / fy.min(100_000.0);
    for bar in [Bar::N3, Bar::N4, Bar::N5] {
        // Largest pitch, to the 1/4 in, that still gives ρs.
        let s_need = 4.0 * bar.area() / (dc * need);
        let s = ((s_need.min(pitch.1 + bar.dia())) * 4.0).floor() / 4.0;
        if s - bar.dia() >= pitch.0 {
            return Some((bar, s));
        }
    }
    None
}

/// The optimizer's candidates, smallest section first; for each size the
/// least steel that passes. `rows` sizes are listed from the first that
/// passes (and the largest that fails just below it).
pub fn size_options(i: &ConcreteColumnInput, rows: usize) -> Vec<ConcreteColumnOption> {
    let min = i.min_size_in.max(8.0);
    let basis = Basis::of(i);
    let mut sizes: Vec<(f64, f64)> = Vec::new();
    match i.shape {
        Shape::Rect if i.max_width_in > 0.0 => {
            let b = i.max_width_in;
            let mut h = b.max(min);
            while h <= 48.0 {
                sizes.push((b, h));
                h += 2.0;
            }
        }
        Shape::Rect => {
            let mut s = (min / 2.0).ceil() * 2.0;
            while s <= 36.0 {
                sizes.push((s, s));
                s += 2.0;
            }
        }
        Shape::Round => {
            let mut s = (min / 2.0).ceil() * 2.0;
            while s <= 36.0 {
                sizes.push((s, s));
                s += 2.0;
            }
        }
    }
    let bars = [Bar::N5, Bar::N6, Bar::N7, Bar::N8, Bar::N9, Bar::N10];
    let mut out = Vec::new();
    let mut last_fail: Option<ConcreteColumnOption> = None;
    for (b, h) in sizes {
        let mut configs: Vec<ConcreteColumnPick> = Vec::new();
        for bar in bars {
            let tie = if bar.number() >= 11 { Bar::N4 } else { Bar::N3 };
            let s = Basis::s_max(&ConcreteColumnInput { bar, tie, ..i.clone() }, b.min(h)).floor().max(1.0);
            match i.shape {
                Shape::Rect => {
                    for (nb, nh) in [(2.0_f64, 2.0_f64), (2.0, 3.0), (3.0, 3.0), (2.0, 4.0), (3.0, 4.0), (4.0, 4.0), (5.0, 5.0)] {
                        let (nb, nh) = if b <= 10.0 { (2.0, nh.max(nb)) } else { (nb, nh) };
                        configs.push(ConcreteColumnPick { shape: Shape::Rect, b_in: b, h_in: h, dia_in: i.dia_in, bar, bars_b: nb, bars_h: nh, bars_round: i.bars_round, tie, tie_spacing_in: s });
                    }
                }
                Shape::Round => {
                    let (tie, s) = if i.transverse == Transverse::Spiral {
                        spiral_for(h, i.cover_in, i.fc, basis.fyt, (basis.pitch_min, basis.pitch_max)).unwrap_or((i.tie, i.tie_spacing_in))
                    } else {
                        (tie, s)
                    };
                    for n in [6.0, 8.0, 10.0, 12.0] {
                        configs.push(ConcreteColumnPick { shape: Shape::Round, b_in: i.b_in, h_in: i.h_in, dia_in: h, bar, bars_b: i.bars_b, bars_h: i.bars_h, bars_round: n, tie, tie_spacing_in: s });
                    }
                }
            }
        }
        let mut tried: Vec<ConcreteColumnOption> = configs
            .into_iter()
            .filter_map(|p| {
                let r = check_column(&i.with_pick(&p)).ok()?;
                let gov = r.items.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio))?;
                Some(ConcreteColumnOption { label: r.section.label.clone(), pick: p, ratio: r.ratio, governs: gov.name.clone(), ag: r.section.ag, ast: r.section.ast, passes: r.passes })
            })
            .collect();
        tried.sort_by(|a, b| b.passes.cmp(&a.passes).then(a.ast.total_cmp(&b.ast)));
        let Some(best) = tried.into_iter().min_by(|a, b| b.passes.cmp(&a.passes).then(if a.passes { a.ast.total_cmp(&b.ast) } else { a.ratio.total_cmp(&b.ratio) })) else {
            continue;
        };
        if best.passes {
            if out.is_empty()
                && let Some(f) = last_fail.take()
            {
                out.push(f);
            }
            out.push(best);
            if out.iter().filter(|o| o.passes).count() >= rows {
                break;
            }
        } else {
            last_fail = Some(best);
        }
    }
    if out.is_empty()
        && let Some(f) = last_fail
    {
        out.push(f);
    }
    out
}

/// The smallest section that passes, with the least steel for that size.
pub fn optimize(i: &ConcreteColumnInput) -> Option<ConcreteColumnOption> {
    size_options(i, 1).into_iter().find(|o| o.passes)
}

/// The check with the optimizer's pick, as the method stores it.
pub fn check_and_optimize(i: &ConcreteColumnInput) -> Result<ConcreteColumnResult, String> {
    let mut r = check_column(i)?;
    r.optimized = optimize(i);
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_calc::loads::CaseAmount;

    fn plain(fc: f64, d: f64, l: f64) -> ConcreteColumnInput {
        let mut p = TypedLoad::entered("P");
        p.cases = vec![CaseAmount::new("dead", d, "lb"), CaseAmount::new("live", l, "lb")];
        ConcreteColumnInput { fc, areas: vec![], axial: vec![p], moments: vec![], self_weight: false, ..ConcreteColumnInput::default() }
    }

    #[test]
    fn po_by_hand() {
        // 12 x 12, 4 #6, f'c 4000: Po = 0.85·4000·(144 − 1.76) + 60000·1.76.
        let r = check_column(&plain(4000.0, 100_000.0, 50_000.0)).unwrap();
        let po = 0.85 * 4000.0 * (144.0 - 1.76) + 60_000.0 * 1.76;
        assert!((r.strong.po_kip * 1000.0 - po).abs() < 1e-6);
        assert!((r.strong.phi_pn_max_kip * 1000.0 - 0.65 * 0.8 * po).abs() < 1e-6);
    }

    #[test]
    fn a_short_column_under_axial_load_reads_the_cap() {
        let mut i = plain(4000.0, 100_000.0, 50_000.0);
        i.height_ft = 3.0;
        let r = check_column(&i).unwrap();
        let g = r.combos.iter().find(|c| c.name == "1.2D + 1.6L").unwrap();
        assert!(!g.slender);
        assert!((g.ratio - g.pu / r.strong.phi_pn_max_kip).abs() < 1e-9, "{} vs {}", g.ratio, g.pu / r.strong.phi_pn_max_kip);
    }

    #[test]
    fn pure_bending_point_matches_a_hand_whitney() {
        // Strong-axis point with Pn ≈ 0 for 12x12, 2 #6 each face, f'c 4000.
        let i = plain(4000.0, 0.0, 0.0);
        let sec = section(&i).unwrap();
        let d = interaction(&i, &sec, true);
        // Find the point where Pn changes sign.
        let w = d.points.windows(2).find(|w| w[0].pn >= 0.0 && w[1].pn < 0.0).unwrap();
        let mn = w[0].mn;
        // Hand: As = 0.88, d = 12 − 1.5 − 0.375 − 0.375 = 9.75; compression steel
        // near yield-ish; a ≈ As fy / (0.85 f'c b) as a bound (ignoring As').
        let a = 0.88 * 60_000.0 / (0.85 * 4000.0 * 12.0);
        let mn_hand = 0.88 * 60_000.0 * (9.75 - a / 2.0) / 12_000.0;
        assert!((mn / mn_hand - 1.0).abs() < 0.08, "{mn} vs {mn_hand}");
        assert!(w[0].phi > 0.85, "a beam point is tension controlled");
    }

    #[test]
    fn round_column_block_area_is_a_circle_at_full_depth() {
        let mut i = plain(4000.0, 0.0, 0.0);
        i.shape = Shape::Round;
        let (a, y) = block(&i, 16.0, 16.0, 16.0);
        assert!((a - std::f64::consts::PI * 64.0).abs() < 1e-9);
        assert!((y - 8.0).abs() < 1e-9);
        let (a2, _) = block(&i, 16.0, 16.0, 8.0);
        assert!((a2 - std::f64::consts::PI * 32.0).abs() < 1e-9);
    }

    #[test]
    fn a_slender_column_is_magnified_and_has_a_minimum_moment() {
        let mut i = plain(4000.0, 60_000.0, 40_000.0);
        i.height_ft = 18.0;
        let r = check_column(&i).unwrap();
        let g = r.combos.iter().find(|c| c.name == "1.2D + 1.6L").unwrap();
        assert!(g.slender, "{}", g.klu_r);
        assert!((g.m2_min - g.pu * (0.6 + 0.36) / 12.0).abs() < 1e-9);
        assert_eq!(g.cm, 1.0);
        assert!(g.delta > 1.0);
        assert!((g.mc - g.delta * g.m2_min).abs() < 1e-9);
    }

    #[test]
    fn ray_ratio_is_one_on_the_curve() {
        let i = plain(4000.0, 0.0, 0.0);
        let sec = section(&i).unwrap();
        let d = interaction(&i, &sec, true);
        let p = d.points[40];
        let r = pm_ratio(&d, p.phi_pn.min(d.phi_pn_max_kip), p.phi_mn);
        assert!((r - 1.0).abs() < 1e-6, "{r}");
        assert!((pm_ratio(&d, p.phi_pn / 2.0, p.phi_mn / 2.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_optimizer_finds_the_smallest_passing_square() {
        let i = plain(2500.0, 150_000.0, 100_000.0);
        let r = check_and_optimize(&i).unwrap();
        assert!(!r.passes);
        let o = r.optimized.unwrap();
        assert!(o.passes);
        let smaller = ConcreteColumnPick { b_in: o.pick.b_in - 2.0, h_in: o.pick.h_in - 2.0, bars_b: 5.0, bars_h: 5.0, bar: Bar::N10, ..o.pick.clone() };
        let t = check_column(&i.with_pick(&smaller)).unwrap();
        assert!(!t.passes, "{} passes with the most steel", t.section.label);
    }

    #[test]
    fn a_spiral_is_sized_to_its_minimum_ratio() {
        let (bar, s) = spiral_for(18.0, 1.5, 4000.0, 60_000.0, (1.0, 3.0)).unwrap();
        let dc = 15.0;
        let rho = 4.0 * bar.area() / (dc * s);
        let need = 0.45 * (18.0f64.powi(2) / dc.powi(2) - 1.0) * 4000.0 / 60_000.0;
        assert!(rho >= need, "{rho} < {need}");
        assert!(s - bar.dia() >= 1.0 && s - bar.dia() <= 3.0);
    }

    #[test]
    fn combinations_are_named_by_what_acts_and_run_once() {
        let r = check_column(&plain(4000.0, 100_000.0, 50_000.0)).unwrap();
        let names: Vec<_> = r.combos.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["1.4D", "1.2D + 1.6L", "1.2D + 1.0L"]);
    }

    #[test]
    fn detailing_limits() {
        let mut i = plain(4000.0, 10_000.0, 0.0);
        i.b_in = 24.0;
        i.h_in = 24.0;
        i.bar = Bar::N5;
        let r = check_column(&i).unwrap();
        let rho = r.items.iter().find(|x| x.name == "Steel ratio").unwrap();
        assert!(rho.ratio > 1.0, "4 #5 in 24 x 24 is under 1%");
        i.tie_spacing_in = 16.0;
        i.b_in = 12.0;
        i.h_in = 12.0;
        let r = check_column(&i).unwrap();
        let t = r.items.iter().find(|x| x.name == "Ties or spiral").unwrap();
        // 16 db of a #5 = 10 in governs over 48 dtie = 18 in and 12 in.
        assert!((t.capacity - 10.0).abs() < 1e-9);
        assert!(t.ratio > 1.0);
    }
}
