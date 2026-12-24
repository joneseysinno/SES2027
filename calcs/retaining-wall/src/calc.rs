//! Analysis of a basement wall propped at the top by a floor diaphragm and
//! held at the base by the footing / slab-on-grade.
//!
//! Model: 1 ft strip of wall spanning vertically, pinned at the diaphragm and
//! either pinned or fixed against rotation at the top of footing.
//! Soil side loads from Bowles; concrete strength checks from ACI 318-19.

use crate::inputs::{
    BaseFixity, Factors, Inputs, LateralMode, LoadKind, LoadPlace, Loads, SeismicMethod, Soil,
    SoilValue, ValueSource, WallType,
};
use crate::refs::{CodeRef, Source, aci, asce, bowles, bowles_confirm, cite, ibc};
use crate::own::{Vals, instead, lambda_s, num, say, snow};
use crate::soil;
use ses_codes::combos::SnowFactors;
use serde::{Deserialize, Serialize};

pub(crate) const ES: f64 = 29_000_000.0; // psi, ACI 318-19 20.2.2.2

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Group {
    Soil,
    Loads,
    Analysis,
    WallFlexure,
    WallShear,
    WallDetailing,
    Footing,
    /// Overturning, sliding and bearing of a cantilever wall.
    Stability,
}

impl Group {
    /// Groups of the propped (basement) wall, in sheet order.
    pub const ALL: [Group; 7] = [
        Group::Soil,
        Group::Loads,
        Group::Analysis,
        Group::WallFlexure,
        Group::WallShear,
        Group::WallDetailing,
        Group::Footing,
    ];
    /// Groups of the cantilever wall, in sheet order: stability comes before the stem.
    pub const CANTILEVER: [Group; 8] = [
        Group::Soil,
        Group::Loads,
        Group::Stability,
        Group::Analysis,
        Group::WallFlexure,
        Group::WallShear,
        Group::WallDetailing,
        Group::Footing,
    ];
    pub fn order(kind: WallType) -> &'static [Group] {
        match kind {
            WallType::Propped => &Group::ALL,
            WallType::Cantilever => &Group::CANTILEVER,
        }
    }
    /// Heading on the calculation sheet, numbered for the wall type.
    pub fn title_for(self, kind: WallType) -> String {
        match kind {
            WallType::Propped => self.title().to_string(),
            WallType::Cantilever => {
                let n = Group::CANTILEVER
                    .iter()
                    .position(|g| *g == self)
                    .map(|i| i + 1)
                    .unwrap_or(0);
                let t = match self {
                    Group::Soil => "Soil parameters and earth pressure coefficients",
                    Group::Loads => "Applied loads and earth pressures",
                    Group::Stability => "Stability: overturning, sliding and bearing",
                    Group::Analysis => "Stem forces (cantilever from the footing)",
                    Group::WallFlexure => "Stem flexure with axial load",
                    Group::WallShear => "Stem shear",
                    Group::WallDetailing => "Stem reinforcement limits and development",
                    Group::Footing => "Footing: toe and heel",
                };
                format!("{n}. {t}")
            }
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Group::Soil => "1. Soil parameters and lateral pressure coefficient",
            Group::Loads => "2. Applied loads and lateral pressures",
            Group::Analysis => "3. Wall analysis (propped at the top)",
            Group::WallFlexure => "4. Wall flexure with axial load",
            Group::WallShear => "5. Wall out-of-plane shear",
            Group::WallDetailing => "6. Wall reinforcement limits",
            Group::Footing => "7. Wall footing",
            Group::Stability => "Stability",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub ok: bool,
    pub text: String,
    /// Demand / capacity where that is meaningful.
    pub ratio: Option<f64>,
    /// The demand and the capacity themselves, in the units of the working.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<[f64; 2]>,
}

/// One strength combination at the governing section of a propped wall,
/// kip-ft/ft.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlexRow {
    pub combo: String,
    pub pu: f64,
    pub mua: f64,
    pub delta: f64,
    pub mu: f64,
    pub phi_mn: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub n: String,
    pub group: Group,
    pub title: String,
    pub refs: Vec<CodeRef>,
    pub formula: String,
    pub subst: String,
    pub result: String,
    pub check: Option<Check>,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Results {
    pub steps: Vec<Step>,
    pub warnings: Vec<String>,
    /// Lateral pressure coefficient used.
    pub k: f64,
    /// Soil pressure at the base, psf.
    pub p_soil: f64,
    /// Surcharge pressure, psf.
    pub p_sur: f64,
    /// Service reactions, lb/ft.
    pub r_top: f64,
    pub r_bot: f64,
    /// True when the base is fixed against rotation.
    pub fixed: bool,
    /// Service fixing moment at the base, lb-ft/ft (tension on the soil face). Zero when pinned.
    pub m_base: f64,
    /// Height above base of maximum span moment, ft, and that moment, lb-ft/ft (service).
    pub y_max: f64,
    pub m_max: f64,
    /// (height above base ft, shear lb/ft, moment lb-ft/ft), service.
    pub diagram: Vec<(f64, f64, f64)>,
    /// Service bearing pressures at soil-side edge and interior edge, psf.
    pub q_heel: f64,
    pub q_toe: f64,
    /// Wall effective depth, in.
    pub d_wall: f64,
    pub all_ok: bool,
    /// Wall type the results are for.
    pub kind: WallType,
    /// Cantilever-only results for the drawings.
    pub cant: Option<crate::cantilever::CantSummary>,
    /// Seismic earth-pressure increment ΔP_AE (horizontal), lb/ft, and the
    /// height above the pressure base at which it acts, ft. Zero when none.
    #[serde(default)]
    pub delta_pah: f64,
    #[serde(default)]
    pub delta_arm: f64,
    /// Propped wall: factored span moment after P–Δ, lb-ft/ft, and the
    /// magnifier 1/[1 − 5P_uℓc²/(0.75·48E_cI_cr)] of the governing combination.
    #[serde(default)]
    pub mu_span: f64,
    #[serde(default)]
    pub magnifier: f64,
    /// Fixed-base propped wall: height above the top of footing at which the
    /// extra soil-face base bars stop, ft (0 when there are none).
    #[serde(default)]
    pub base_bar_top: f64,
    /// Propped wall: reactions to the earthquake load (E), lb/ft.
    #[serde(default)]
    pub r_top_e: f64,
    #[serde(default)]
    pub r_bot_e: f64,
    /// Propped wall: every strength combination at the span section.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flex: Vec<FlexRow>,
}

impl Results {
    /// Groups in sheet order for this wall type.
    pub fn groups(&self) -> &'static [Group] {
        Group::order(self.kind)
    }
}

// ---------- number formatting ----------

pub fn commas(v: f64, dec: usize) -> String {
    let s = format!("{:.*}", dec, v.abs());
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), Some(f.to_string())),
        None => (s, None),
    };
    let mut out = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if let Some(f) = frac {
        out.push('.');
        out.push_str(&f);
    }
    let zero = out.chars().all(|c| c == '0' || c == '.' || c == ',');
    if v < 0.0 && !zero {
        format!("-{out}")
    } else {
        out
    }
}
pub(crate) fn f0(v: f64) -> String {
    commas(v, 0)
}
pub(crate) fn f1(v: f64) -> String {
    commas(v, 1)
}
pub(crate) fn f2(v: f64) -> String {
    commas(v, 2)
}
pub(crate) fn f3(v: f64) -> String {
    commas(v, 3)
}
pub(crate) fn f4(v: f64) -> String {
    commas(v, 4)
}

pub(crate) struct Builder {
    pub(crate) steps: Vec<Step>,
    counts: [u32; 8],
    order: &'static [Group],
}

impl Builder {
    pub(crate) fn new(kind: WallType) -> Builder {
        Builder {
            steps: vec![],
            counts: [0; 8],
            order: Group::order(kind),
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add(
        &mut self,
        group: Group,
        title: &str,
        refs: Vec<CodeRef>,
        formula: impl AsRef<str>,
        subst: String,
        result: String,
        check: Option<Check>,
        note: impl AsRef<str>,
    ) {
        let gi = self
            .order
            .iter()
            .position(|g| *g == group)
            .expect("group not used by this wall type");
        self.counts[gi] += 1;
        self.steps.push(Step {
            n: format!("{}.{}", gi + 1, self.counts[gi]),
            group,
            title: title.into(),
            refs,
            formula: formula.as_ref().into(),
            subst,
            result,
            check,
            note: note.as_ref().into(),
        });
    }
}

pub(crate) fn check_le(demand: f64, cap: f64, text: String) -> Option<Check> {
    let ratio = if cap > 0.0 {
        demand / cap
    } else {
        f64::INFINITY
    };
    Some(Check {
        ok: demand <= cap * 1.0000001,
        text,
        ratio: Some(ratio),
        of: Some([demand, cap]),
    })
}
/// The worst of several "used against allowed" pairs, as one check.
pub(crate) fn check_worst(pairs: &[(f64, f64)], text: String) -> Option<Check> {
    let worst = pairs.iter().copied().max_by(|a, b| (a.0 / a.1).total_cmp(&(b.0 / b.1)))?;
    check_le(worst.0, worst.1, text)
}
pub(crate) fn check_bool(ok: bool, text: String) -> Option<Check> {
    Some(Check {
        ok,
        text,
        ratio: None,
        of: None,
    })
}

/// beta1, ACI 318-19 Table 22.2.2.4.3.
pub fn beta1(fc: f64) -> f64 {
    if fc <= 4000.0 {
        0.85
    } else {
        (0.85 - 0.05 * (fc - 4000.0) / 1000.0).max(0.65)
    }
}

/// Service shear and moment in the wall at height y above the base.
#[derive(Debug, Clone, Copy)]
struct Beam {
    l: f64,
    hs: f64,
    kg: f64, // K * gamma, psf per ft
    kq: f64, // K * q, psf
    r_top: f64,
    r_bot: f64,
    /// Fixing moment at the base, lb-ft/ft, tension on the soil face (0 when pinned).
    m_base: f64,
}

impl Beam {
    fn new(l: f64, hs: f64, kg: f64, kq: f64, fixed: bool) -> Beam {
        let p1 = 0.5 * kg * hs * hs;
        let p2 = kq * hs;
        // Propped cantilever: a point load P at y above the fixed base gives
        // M_b = P y (l - y)(2l - y) / (2 l^2). Integrate over p(y) = kq + kg (hs - y).
        let m_base = if fixed && l > 0.0 {
            let (i1, i2) = Beam::fixing_integrals(l, hs);
            ((kq + kg * hs) * i1 - kg * i2) / (2.0 * l * l)
        } else {
            0.0
        };
        let r_top = if l > 0.0 {
            (p1 * hs / 3.0 + p2 * hs / 2.0 - m_base) / l
        } else {
            0.0
        };
        Beam {
            l,
            hs,
            kg,
            kq,
            r_top,
            r_bot: p1 + p2 - r_top,
            m_base,
        }
    }

    /// Reactions and base fixing moment for a point load P at height y above the base.
    #[cfg(test)]
    fn point_load(l: f64, y: f64, p: f64, fixed: bool) -> (f64, f64, f64) {
        if l <= 0.0 || p == 0.0 {
            return (0.0, 0.0, 0.0);
        }
        let y = y.clamp(0.0, l);
        let m_base = if fixed {
            p * y * (l - y) * (2.0 * l - y) / (2.0 * l * l)
        } else {
            0.0
        };
        let r_top = (p * y - m_base) / l;
        let r_bot = p - r_top;
        (r_bot, r_top, m_base)
    }

    /// Service shear and moment at height z from a point load P at height y.
    #[cfg(test)]
    fn point_vm(&self, y: f64, p: f64, z: f64, fixed: bool) -> (f64, f64) {
        let (r_bot, r_top, m_base) = Beam::point_load(self.l, y, p, fixed);
        if z <= y {
            (r_bot, -m_base + r_bot * z)
        } else {
            (-r_top, r_top * (self.l - z))
        }
    }
    /// I1 = ∫ g dy and I2 = ∫ y g dy over [0, hs], with g = 2l²y − 3ly² + y³.
    fn fixing_integrals(l: f64, hs: f64) -> (f64, f64) {
        let i1 = l * l * hs.powi(2) - l * hs.powi(3) + hs.powi(4) / 4.0;
        let i2 = 2.0 * l * l * hs.powi(3) / 3.0 - 3.0 * l * hs.powi(4) / 4.0 + hs.powi(5) / 5.0;
        (i1, i2)
    }
    fn shear(&self, y: f64) -> f64 {
        if y <= self.hs {
            self.r_bot - self.kq * y - self.kg * (self.hs * y - y * y / 2.0)
        } else {
            -self.r_top
        }
    }
    fn moment(&self, y: f64) -> f64 {
        if y <= self.hs {
            -self.m_base + self.r_bot * y
                - self.kq * y * y / 2.0
                - self.kg * (self.hs * y * y / 2.0 - y * y * y / 6.0)
        } else {
            self.r_top * (self.l - y)
        }
    }
    /// Elastic deflected shape for unit EI, from v'' = M with v(0) = 0 and the
    /// base slope taken from the support condition. Returns (max |v| in lb-ft³,
    /// height of that maximum in ft, closure error |v(l)| in lb-ft³).
    fn deflection_unit_ei(&self) -> (f64, f64, f64) {
        let n = 4000;
        let dy = self.l / n as f64;
        let mut slope = vec![0.0; n + 1];
        let mut v = vec![0.0; n + 1];
        for i in 0..n {
            let (m0, m1) = (self.moment(i as f64 * dy), self.moment((i + 1) as f64 * dy));
            slope[i + 1] = slope[i] + 0.5 * (m0 + m1) * dy;
            v[i + 1] = v[i] + 0.5 * (slope[i] + slope[i + 1]) * dy;
        }
        // Pinned base: remove the rigid rotation so that v(l) = 0. A fixed base
        // already closes (to rounding) because M_b came from that condition.
        let fix = if self.m_base > 0.0 {
            0.0
        } else {
            v[n] / self.l
        };
        let closure = (v[n] - fix * self.l).abs();
        let (mut vmax, mut ymax) = (0.0f64, 0.0);
        for (i, vi) in v.iter().enumerate() {
            let y = i as f64 * dy;
            let val = (vi - fix * y).abs();
            if val > vmax {
                vmax = val;
                ymax = y;
            }
        }
        (vmax, ymax, closure)
    }
    /// Height of zero shear (maximum moment).
    fn y_zero(&self) -> f64 {
        let b = self.kq + self.kg * self.hs;
        if self.kg > 1e-9 {
            let disc = (b * b - 2.0 * self.kg * self.r_bot).max(0.0);
            (b - disc.sqrt()) / self.kg
        } else if self.kq > 1e-9 {
            self.r_bot / self.kq
        } else {
            self.l / 2.0
        }
    }
}

/// Linear (or partly lifted) bearing pressure under a strip footing.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bearing {
    pub(crate) b: f64,
    pub(crate) v: f64,
    pub(crate) e: f64, // + toward x = 0 (soil-side edge)
}

impl Bearing {
    pub(crate) fn full_contact(&self) -> bool {
        self.e.abs() <= self.b / 6.0 + 1e-12
    }
    /// Pressure at x from the soil-side edge, psf.
    pub(crate) fn q(&self, x: f64) -> f64 {
        if self.v <= 0.0 || self.b <= 0.0 {
            return 0.0;
        }
        if self.full_contact() {
            let avg = self.v / self.b;
            let q0 = avg * (1.0 + 6.0 * self.e / self.b);
            let qb = avg * (1.0 - 6.0 * self.e / self.b);
            q0 + (qb - q0) * x / self.b
        } else {
            let len = 3.0 * (self.b / 2.0 - self.e.abs());
            if len <= 0.0 {
                return 0.0;
            }
            let qmax = 2.0 * self.v / len;
            let dist = if self.e > 0.0 { x } else { self.b - x };
            if dist >= len {
                0.0
            } else {
                qmax * (1.0 - dist / len)
            }
        }
    }
    /// True when the resultant falls on or outside the footing edge: no bearing
    /// distribution can balance it.
    pub(crate) fn off_footing(&self) -> bool {
        self.v <= 0.0 || self.e.abs() >= self.b / 2.0 - 1e-9
    }
    pub(crate) fn q_max(&self) -> f64 {
        if self.off_footing() {
            f64::INFINITY
        } else {
            self.q(0.0).max(self.q(self.b))
        }
    }
    /// Integral of q over [x0, x1] and its first moment about `about`.
    pub(crate) fn integrate(&self, x0: f64, x1: f64, about: f64) -> (f64, f64) {
        let n = 400;
        let dx = (x1 - x0) / n as f64;
        let (mut f, mut m) = (0.0, 0.0);
        for i in 0..n {
            let x = x0 + (i as f64 + 0.5) * dx;
            let q = self.q(x);
            f += q * dx;
            m += q * dx * (x - about).abs();
        }
        (f, m)
    }
}

/// Cracked moment of inertia of a singly reinforced 12 in. strip, elastic
/// (transformed section), in⁴/ft.
pub(crate) fn icr_elastic(n: f64, as_: f64, d: f64) -> f64 {
    if as_ <= 0.0 || d <= 0.0 {
        return 0.0;
    }
    let bb = 12.0 / (n * as_);
    let kd = ((2.0 * d * bb + 1.0).sqrt() - 1.0) / bb;
    12.0 * kd.powi(3) / 3.0 + n * as_ * (d - kd).powi(2)
}

/// Effective moment of inertia, ACI 318-19 Table 24.2.3.5.
pub(crate) fn ie_table(ma: f64, mcr: f64, ig: f64, icr: f64) -> f64 {
    if ma <= 2.0 / 3.0 * mcr || icr >= ig {
        ig
    } else {
        (icr / (1.0 - (2.0 / 3.0 * mcr / ma).powi(2) * (1.0 - icr / ig))).min(ig)
    }
}

// ---------- footing, shared by the calculation sheet and the designer ----------

/// Service loads on the strip footing and the resulting bearing. x is measured
/// from the soil-side edge of the footing.
pub(crate) struct FootingService {
    /// Soil-side and interior projections, ft.
    pub heel: f64,
    pub toe: f64,
    pub geometry_ok: bool,
    /// 1 on a gross bearing basis, 0 on a net basis.
    pub gross: f64,
    m_base: f64,
    /// (label, force lb/ft, arm from the soil-side edge ft, load class)
    pub items: Vec<(String, f64, f64, LoadKind)>,
    /// Service combination used for bearing: D + L + Lr or D + L + S, whichever gives the larger q_max.
    pub service: Factors,
    pub service_name: String,
    pub vs: f64,
    pub xbar: f64,
    pub e: f64,
    pub brg: Bearing,
    /// Largest eccentricity allowed, ft: the middle third.
    pub e_limit: f64,
}

impl FootingService {
    /// ΣV and Σ(V x) for the given load factors. The wall fixing moment turns the
    /// footing toward the interior, so it adds to the moment about the soil-side
    /// edge. Zero when the base is pinned.
    pub(crate) fn sum(&self, f: &Factors, fh: f64) -> (f64, f64) {
        let mut v = 0.0;
        let mut m = 0.0;
        for (_, force, x, kind) in &self.items {
            let fac = f.of(*kind);
            v += fac * force;
            m += fac * force * x;
        }
        (v, m + fh * self.m_base)
    }
    /// Service pressure within q_a with the resultant inside the middle third.
    pub(crate) fn bearing_ok(&self, q_allow: f64) -> bool {
        self.geometry_ok
            && !self.brg.off_footing()
            && self.brg.e.abs() <= self.e_limit + 1e-12
            && self.brg.q_max() <= q_allow * 1.0000001
    }
}

pub(crate) fn footing_service(inp: &Inputs, m_base: f64) -> FootingService {
    let (w, s, ld, ft) = (&inp.wall, &inp.soil, &inp.loads, &inp.footing);
    let lc = w.height;
    let hs = w.backfill.clamp(0.0, lc);
    let h = w.thickness;
    let bw = ft.width;
    let heel = ft.heel / 12.0;
    let toe = bw - heel - h / 12.0;
    let geometry_ok = toe >= -1e-9 && heel >= 0.0;
    let toe = toe.max(0.0);
    let xw = heel + h / 24.0;
    let w_wall = w.gamma_c * h / 12.0 * lc;
    let w_ftg = w.gamma_c * ft.thickness / 12.0 * bw;
    let gross = if ft.gross_bearing { 1.0 } else { 0.0 };
    let w_soil = gross * s.gamma * heel * hs;
    let mut items: Vec<(String, f64, f64, LoadKind)> = ld
        .lines
        .iter()
        .filter(|l| l.place == LoadPlace::WallTop)
        .flat_map(|l| {
            l.contributions().into_iter().map(|(kind, value)| {
                (
                    format!("{} ({})", l.title, kind.symbol()),
                    value,
                    xw,
                    kind,
                )
            })
        })
        .collect();
    items.push(("Wall self-weight (D)".into(), w_wall, xw, LoadKind::Dead));
    items.push((
        "Footing self-weight (D)".into(),
        w_ftg,
        bw / 2.0,
        LoadKind::Dead,
    ));
    items.push((
        "Soil over soil-side projection (D)".into(),
        w_soil,
        heel / 2.0,
        LoadKind::Dead,
    ));
    for l in ld.lines.iter().filter(|l| l.place == LoadPlace::Backfill) {
        for (kind, value) in l.contributions() {
            items.push((
                format!(
                    "{} over soil-side projection ({})",
                    l.title,
                    kind.symbol()
                ),
                gross * value * heel,
                heel / 2.0,
                kind,
            ));
        }
    }
    let mut fs = FootingService {
        heel,
        toe,
        geometry_ok,
        gross,
        m_base,
        items,
        service: Factors::SERVICE,
        service_name: String::new(),
        vs: 0.0,
        xbar: 0.0,
        e: 0.0,
        brg: Bearing {
            b: bw,
            v: 0.0,
            e: 0.0,
        },
        e_limit: bw / Vals::of(inp).e_div,
    };
    // Roof live and snow are alternatives: keep the one that loads the soil harder.
    // ASCE 7-22 snow is at strength level and takes 0.7 at service.
    let snow = crate::own::service_snow(inp);
    let snow_name = if (snow - 1.0).abs() < 1e-9 { "D + L + S".to_string() } else { format!("D + L + {}S", fac(snow)) };
    let options = [
        (
            "D + L + Lr".to_string(),
            Factors {
                d: 1.0,
                l: 1.0,
                lr: 1.0,
                s: 0.0,
            },
        ),
        (
            snow_name,
            Factors {
                d: 1.0,
                l: 1.0,
                lr: 0.0,
                s: snow,
            },
        ),
    ];
    let mut best: Option<(f64, String, Factors, f64, f64)> = None;
    for (name, f) in options {
        let (vs, ms) = fs.sum(&f, 1.0);
        let e = bw / 2.0 - ms / vs;
        let q = Bearing { b: bw, v: vs, e }.q_max();
        if best.as_ref().is_none_or(|b| q > b.0) {
            best = Some((q, name, f, vs, ms));
        }
    }
    let (_, name, f, vs, ms) = best.unwrap();
    let name = if ld.has(LoadKind::RoofLive) || ld.has(LoadKind::Snow) {
        name
    } else {
        "D + L".to_string()
    };
    fs.service = f;
    fs.service_name = name;
    fs.vs = vs;
    fs.xbar = ms / vs;
    fs.e = bw / 2.0 - fs.xbar;
    fs.brg = Bearing {
        b: bw,
        v: vs,
        e: fs.e,
    };
    fs
}

/// One strength combination of ACI 318-19 Table 5.3.1. Lateral earth pressure
/// and backfill surcharge (H) take 1.6 where they add to the effect (5.3.8).
#[derive(Debug, Clone)]
pub(crate) struct Combo {
    pub name: String,
    pub loc: &'static str,
    pub f: Factors,
    pub fh: f64,
    /// Factors on the horizontal wind and seismic loads at the top of a
    /// cantilever stem (negative: acting toward the backfill). Zero elsewhere.
    pub fw: f64,
    pub fe: f64,
    /// The lateral load acts toward the backfill, against the soil: the earth
    /// pressure is taken at 0.9H and the (transient) surcharge is left out, 5.3.8(b), (c).
    pub rev: bool,
    /// Seismic earth pressure in E: the share of the total seismic thrust
    /// P_AE = P_A + ΔP_AE taken (not less than P_A), and the share of the wall
    /// inertia P_IR (AASHTO LRFD 11.6.5.1). 1 and 0 when inertia is off.
    pub ae: f64,
    pub ir: f64,
}

/// Strength combinations for the load classes present. Roof live and snow are
/// alternatives ("Lr or S or R"), so each gets its own combinations. With
/// `with_h` false the H term is left out, as for the footing of a pinned wall.
/// A load factor as a combination prints it: 1.6, 0.5, 0.15.
pub(crate) fn fac(x: f64) -> String {
    let mut n = format!("{x:.2}");
    if n.ends_with('0') {
        n.pop();
    }
    n
}

/// The factors on a roof load (Lr or S) in rows 2, 3 and 4 of the strength
/// table: Lr 0.5 / 1.6 / 0.5 in every edition; S from the edition (ASCE 7-22
/// snow is strength-level: 0.3 / 1.0 / 0.3).
pub(crate) fn roof_factors(k: LoadKind, sn: &SnowFactors, vl: &Vals) -> (f64, f64, f64) {
    if k == LoadKind::Snow {
        (sn.with_live, sn.primary, sn.with_wind)
    } else {
        (vl.lr_with, vl.lr, vl.lr_with)
    }
}

pub(crate) fn strength_combos(ld: &Loads, sn: &SnowFactors, with_h: bool, vl: &Vals) -> Vec<Combo> {
    let h = if with_h { format!(" + {}H", fac(vl.h)) } else { String::new() };
    let fh = if with_h { vl.h } else { 0.0 };
    let loc = |eq: &'static str| -> &'static str {
        match (eq, with_h) {
            ("a", true) => "Eq. (5.3.1a), 5.3.8",
            ("b", true) => "Eq. (5.3.1b), 5.3.8",
            ("c", true) => "Eq. (5.3.1c), 5.3.8",
            ("f", true) => "Eq. (5.3.1f), 5.3.8",
            ("a", false) => "Eq. (5.3.1a)",
            ("b", false) => "Eq. (5.3.1b)",
            ("c", false) => "Eq. (5.3.1c)",
            _ => "Eq. (5.3.1f)",
        }
    };
    let f = |d: f64, l: f64, lr: f64, s: f64| Factors { d, l, lr, s };
    let mut v = vec![Combo {
        name: format!("{}D{h}", fac(vl.d_only)),
        loc: loc("a"),
        f: f(vl.d_only, 0.0, 0.0, 0.0),
        fh,
        fw: 0.0,
        fe: 0.0,
        rev: false,
ae: 1.0,
ir: 0.0,
    }];
    let roofs: Vec<LoadKind> = [LoadKind::RoofLive, LoadKind::Snow]
        .into_iter()
        .filter(|k| ld.has(*k))
        .collect();
    let with_roof = |base: Factors, k: LoadKind, fr: f64| {
        if k == LoadKind::RoofLive {
            Factors { lr: fr, ..base }
        } else {
            Factors { s: fr, ..base }
        }
    };
    if roofs.is_empty() {
        v.push(Combo {
            name: format!("{}D + {}L{h}", fac(vl.d), fac(vl.l)),
            loc: loc("b"),
            f: f(vl.d, vl.l, 0.0, 0.0),
            fh,
            fw: 0.0,
            fe: 0.0,
            rev: false,
ae: 1.0,
ir: 0.0,
        });
    } else {
        for &k in &roofs {
            let r = roof_factors(k, sn, vl).0;
            v.push(Combo {
                name: format!("{}D + {}L + {}{}{h}", fac(vl.d), fac(vl.l), fac(r), k.symbol()),
                loc: loc("b"),
                f: with_roof(f(vl.d, vl.l, 0.0, 0.0), k, r),
                fh,
                fw: 0.0,
                fe: 0.0,
                rev: false,
ae: 1.0,
ir: 0.0,
            });
        }
        for &k in &roofs {
            let r = roof_factors(k, sn, vl).1;
            v.push(Combo {
                name: format!("{}D + {}{} + {}L{h}", fac(vl.d), fac(r), k.symbol(), fac(vl.l_with)),
                loc: loc("c"),
                f: with_roof(f(vl.d, vl.l_with, 0.0, 0.0), k, r),
                fh,
                fw: 0.0,
                fe: 0.0,
                rev: false,
ae: 1.0,
ir: 0.0,
            });
        }
    }
    if with_h {
        v.push(Combo {
            name: format!("{}D{h}", fac(vl.d_min_f)),
            loc: loc("f"),
            f: f(vl.d_min_f, 0.0, 0.0, 0.0),
            fh,
            fw: 0.0,
            fe: 0.0,
            rev: false,
ae: 1.0,
ir: 0.0,
        });
    }
    v
}

/// Names of the strength combinations the wall is checked for, in order.
pub fn combination_names(inp: &Inputs) -> Vec<String> {
    strength_combos(&inp.loads, &snow(inp), true, &Vals::of(inp))
        .into_iter()
        .map(|c| c.name)
        .collect()
}

/// Gravity combinations plus seismic (e, g) when a seismic earth-pressure increment is present.
fn propped_combos(ld: &Loads, sn: &SnowFactors, has_delta: bool, vl: &Vals) -> Vec<Combo> {
    let mut v = strength_combos(ld, sn, true, vl);
    if !has_delta {
        return v;
    }
    let f = |d: f64, l: f64, lr: f64, s: f64| Factors { d, l, lr, s };
    let s_fac = if ld.has(LoadKind::Snow) { sn.seismic } else { 0.0 };
    v.push(Combo {
        name: format!(
            "{}D + {}E + {}L{} + {}H",
            fac(vl.d),
            fac(vl.e),
            fac(vl.l_with),
            if s_fac > 0.0 { format!(" + {}S", fac(s_fac)) } else { String::new() },
            fac(vl.h)
        ),
        loc: "Eq. (5.3.1e), 5.3.8",
        f: f(vl.d, vl.l_with, 0.0, s_fac),
        fh: vl.h,
        fw: 0.0,
        fe: vl.e,
        rev: false,
ae: 1.0,
ir: 0.0,
    });
    v.push(Combo {
        name: format!("{}D + {}E + {}H", fac(vl.d_min_f), fac(vl.e), fac(vl.h)),
        loc: "Eq. (5.3.1g), 5.3.8",
        f: f(vl.d_min_f, 0.0, 0.0, 0.0),
        fh: vl.h,
        fw: 0.0,
        fe: vl.e,
        rev: false,
ae: 1.0,
ir: 0.0,
    });
    v
}

/// Unbalanced backfill above which IBC 1803.5.12 item 1 asks for the
/// earthquake earth pressure in SDC D, E and F, ft.
pub(crate) const SEISMIC_EARTH_MIN_BACKFILL: f64 = 6.0;

/// The lateral soil load of IBC Table 1610.1 for the backfill class.
pub(crate) fn ibc_table_step(b: &mut Builder, inp: &Inputs, k_own: &str) {
    let s = &inp.soil;
    let class = s.ibc_class.replace('_', ", ");
    let active = inp.table_active();
    let pcf = inp.fluid_pcf();
    let known = pcf > 0.0;
    b.add(
        Group::Soil,
        "Lateral soil load from the IBC table",
        vec![
            ibc("Table 1610.1", "Lateral soil load by soil class"),
            ibc("1610.1", "At rest where the top is held, active where it is free; flexible diaphragm exception"),
        ],
        "p = γ_eq z ;  K = γ_eq / γ",
        format!("{class}, {} ;  K = {} / {}", if active { "active" } else { "at rest" }, f1(pcf), f0(s.gamma)),
        format!("γ_eq = {} psf per ft ;  K = {}{k_own}", f1(pcf), f3(crate::cantilever::static_k(inp))),
        (!known).then(|| Check { ok: false, text: format!("{class} is not a backfill class of Table 1610.1"), ratio: None, of: None }),
        match (inp.kind, active) {
            (WallType::Cantilever, _) => "The top is free to move and rotate, so the active column applies. The table is the least load allowed where there is no geotechnical investigation. Drained, level backfill; no water pressure.",
            (WallType::Propped, true) => "The wall is no more than 8 ft below grade and a flexible diaphragm holds its top, so the exception of 1610.1 lets it take the active column. The table is the least load allowed where there is no geotechnical investigation. Drained, level backfill; no water pressure.",
            (WallType::Propped, false) => "The top is held, so the at-rest column applies. The table is the least load allowed where there is no geotechnical investigation. Drained, level backfill; no water pressure.",
        },
    );
}

/// Failing check when SDC D/E/F and no seismic earth-pressure method is selected.
pub(crate) fn append_sdc_seismic_check(
    b: &mut Builder,
    method: SeismicMethod,
    sdc: Option<&str>,
    backfill: f64,
) {
    let Some(sdc) = sdc.filter(|s| crate::sdc_requires_seismic_earth(s)) else {
        return;
    };
    if method == SeismicMethod::None && backfill <= SEISMIC_EARTH_MIN_BACKFILL + 1e-9 {
        b.add(
            Group::Soil,
            "Seismic Design Category requires earthquake earth pressure",
            vec![ibc(
                "1803.5.12",
                "Additional geotechnical investigation requirements for seismic design categories D through F",
            )],
            "Required where the wall supports more than 6 ft of backfill",
            format!("SDC = {sdc} ;  backfill = {} ft ≤ 6 ft", f2(backfill)),
            "Not required for this wall".into(),
            check_bool(true, format!("{} ft of backfill is not more than 6 ft", f2(backfill))),
            "IBC 1803.5.12 item 1 asks for the dynamic earth pressure in Seismic Design Category D, E or F only on walls that support more than 6 ft of backfill. Choose a method on the soil criteria to add it anyway.",
        );
        return;
    }
    if method != SeismicMethod::None {
        b.add(
            Group::Soil,
            "Seismic Design Category requires earthquake earth pressure",
            vec![ibc(
                "1803.5.12",
                "Additional geotechnical investigation requirements for seismic design categories D through F",
            )],
            "Select Mononobe–Okabe, Seed–Whitman, or report-included seismic earth pressure",
            format!("SDC = {} ;  method = {}", sdc, method.name()),
            format!("SDC {} method recorded", sdc),
            check_bool(true, format!("seismic earth pressure addressed for SDC {sdc}")),
            "IBC 1803.5.12 requires lateral earth pressures due to earthquake motions for Seismic Design Category D, E or F.",
        );
        return;
    }
    b.add(
        Group::Soil,
        "Seismic Design Category requires earthquake earth pressure",
        vec![ibc(
            "1803.5.12",
            "Additional geotechnical investigation requirements for seismic design categories D through F",
        )],
        "Select Mononobe–Okabe, Seed–Whitman, or report-included seismic earth pressure",
        format!("SDC = {} ;  method = None (static only)", sdc),
        "No seismic earth-pressure method selected".into(),
        check_bool(
            false,
            format!(
                "SDC {sdc} requires a seismic earth-pressure method (Mononobe–Okabe, Seed–Whitman, or included in the reported lateral pressure)"
            ),
        ),
        "IBC 1803.5.12 requires lateral earth pressures due to earthquake motions for Seismic Design Category D, E or F. Choose a method on the soil criteria, or mark the reported pressure as already including seismic.",
    );
}

/// "1.2 × 516 + 1.6 × 480" for the classes present at one place; empty when there are none.
pub(crate) fn factored_terms(ld: &Loads, place: LoadPlace, f: &Factors) -> String {
    LoadKind::ALL
        .iter()
        .filter(|&&k| f.of(k) != 0.0 && ld.total(place, k) != 0.0)
        .map(|&k| format!("{} × {}", f.of(k), f0(ld.total(place, k))))
        .collect::<Vec<_>>()
        .join(" + ")
}

pub(crate) struct FtgRes {
    pub qu0: f64,
    pub qub: f64,
    pub mu_toe: f64,
    pub vu_toe: f64,
    pub mu_heel: f64,
    pub off: bool,
}

/// Factored bearing and the footing moments and shears for each combination.
pub(crate) struct FootingStrength {
    pub combos: Vec<Combo>,
    pub res: Vec<FtgRes>,
}

impl FootingStrength {
    /// Combination with the largest interior-projection moment.
    pub(crate) fn governing(&self) -> usize {
        (0..self.res.len()).fold(0, |best, i| {
            if self.res[i].mu_toe > self.res[best].mu_toe {
                i
            } else {
                best
            }
        })
    }
    pub(crate) fn any_off(&self) -> bool {
        self.res.iter().any(|r| r.off)
    }
    /// Shear is taken from whichever combination gives the most, which need not be the one governing flexure.
    pub(crate) fn vu_toe(&self) -> f64 {
        self.res.iter().map(|r| r.vu_toe).fold(0.0f64, f64::max)
    }
    /// Soil-side projection moment of largest magnitude; negative is top tension.
    pub(crate) fn heel_worst(&self) -> f64 {
        self.res
            .iter()
            .map(|r| r.mu_heel)
            .fold(0.0f64, |acc, m| if m.abs() > acc.abs() { m } else { acc })
    }
}

pub(crate) fn footing_strength(inp: &Inputs, fs: &FootingService, fixed: bool) -> FootingStrength {
    let (w, s, ld, ft) = (&inp.wall, &inp.soil, &inp.loads, &inp.footing);
    let hs = w.backfill.clamp(0.0, w.height);
    let bw = ft.width;
    let tf = ft.thickness;
    let d_f = tf - ft.cover - ft.bars.bar.dia() / 2.0;
    // With a fixed base the wall moment (an H effect, factor 1.6 per 5.3.8) enters the footing.
    let combos = strength_combos(ld, &snow(inp), fixed, &Vals::of(inp));
    let (heel, toe) = (fs.heel, fs.toe);
    let x_face_toe = heel + w.thickness / 12.0;
    let res = combos
        .iter()
        .map(|c| {
            let (vu, mu) = fs.sum(&c.f, c.fh);
            let eu = bw / 2.0 - mu / vu;
            let bu = Bearing {
                b: bw,
                v: vu,
                e: eu,
            };
            let w_down = c.f.d * w.gamma_c * tf / 12.0; // footing self-weight, psf
            let (_, m_up) = bu.integrate(x_face_toe, bw, x_face_toe);
            let mu_toe = m_up - w_down * toe * toe / 2.0;
            let xd = (x_face_toe + d_f / 12.0).min(bw);
            let (f_up, _) = bu.integrate(xd, bw, xd);
            let vu_toe = f_up - w_down * (bw - xd);
            let w_down_h =
                w_down + fs.gross * (c.f.d * s.gamma * hs + ld.factored(LoadPlace::Backfill, &c.f));
            let (_, mh_up) = bu.integrate(0.0, heel, heel);
            let mu_heel = mh_up - w_down_h * heel * heel / 2.0;
            FtgRes {
                qu0: bu.q(0.0),
                qub: bu.q(bw),
                mu_toe,
                vu_toe,
                mu_heel,
                off: bu.off_footing(),
            }
        })
        .collect();
    FootingStrength { combos, res }
}

/// Strength of the footing section with its bottom bars.
pub(crate) struct FootingCapacity {
    pub d_f: f64,
    pub as_f: f64,
    pub phi: f64,
    pub mn: f64,
    pub rho: f64,
    pub vc: f64,
    pub sm: f64,
    pub phi_mn_plain: f64,
    pub as_min: f64,
}

pub(crate) fn footing_capacity(inp: &Inputs) -> FootingCapacity {
    let (w, ft) = (&inp.wall, &inp.footing);
    let (fc, fy, tf) = (w.fc, w.fy, ft.thickness);
    let vl = Vals::of(inp);
    let sqrt_fc = vl.root;
    let ety = fy / vl.es;
    let d_f = tf - ft.cover - ft.bars.bar.dia() / 2.0;
    let as_f = ft.bars.as_per_ft();
    let a_f = as_f * fy / (vl.block * fc * 12.0);
    let c_f = a_f / vl.beta1;
    let et_f = if c_f > 0.0 {
        vl.ecu * (d_f - c_f) / c_f
    } else {
        f64::INFINITY
    };
    let phi = vl.phi(et_f, ety);
    let rho = as_f / (12.0 * d_f);
    let sm = 12.0 * tf * tf / 6.0;
    FootingCapacity {
        d_f,
        as_f,
        phi,
        mn: as_f * fy * (d_f - a_f / 2.0),
        rho,
        vc: (8.0 * rho.powf(1.0 / 3.0) * sqrt_fc).min(5.0 * sqrt_fc) * 12.0 * d_f,
        sm,
        phi_mn_plain: vl.phi_p * 5.0 * sqrt_fc * sm,
        as_min: crate::own::rho_f(inp) * 12.0 * tf,
    }
}

/// Thinnest exterior basement or foundation wall, in., ACI 318-19 11.3.1.1.
pub(crate) const MIN_WALL_THICKNESS: f64 = 7.5;
/// Practical minimum footing proportions, in.
pub(crate) const MIN_FOOTING_WIDTH: f64 = 24.0;
pub(crate) const MIN_FOOTING_PROJECTION: f64 = 6.0;
pub(crate) const MIN_FOOTING_THICKNESS: f64 = 10.0;

/// (soil-side, interior) projections past the wall faces, in.
fn projections(inp: &Inputs) -> (f64, f64) {
    let ft = &inp.footing;
    (ft.heel, ft.width * 12.0 - ft.heel - inp.wall.thickness)
}

pub(crate) fn proportions_ok(inp: &Inputs) -> bool {
    let (ph, pt) = projections(inp);
    let vl = Vals::of(inp);
    inp.footing.width * 12.0 >= vl.min_width(inp.wall.thickness) - 1e-9
        && ph >= vl.proj_min - 1e-9
        && pt >= vl.proj_min - 1e-9
        && inp.footing.thickness >= vl.hf_min - 1e-9
}

/// (provided, required) longitudinal footing steel, in², ACI 318-19 24.4.3.2.
pub(crate) fn long_steel(inp: &Inputs) -> (f64, f64) {
    let ft = &inp.footing;
    (
        ft.long_count as f64 * ft.long_bar.area(),
        Vals::of(inp).rho_long * ft.width * 12.0 * ft.thickness,
    )
}

/// Every footing check on the calculation sheet, with the resultant also
/// required inside the middle third.
pub(crate) fn footing_passes(
    inp: &Inputs,
    fs: &FootingService,
    fst: &FootingStrength,
    cap: &FootingCapacity,
) -> bool {
    let vl = Vals::of(inp);
    let (as_long, as_long_req) = long_steel(inp);
    let le = |demand: f64, capacity: f64| demand <= capacity * 1.0000001;
    let heel_ok = fs.heel <= 1e-6 || {
        let m = fst.heel_worst();
        if m >= 0.0 {
            le(m * 12.0, cap.phi * cap.mn)
        } else {
            le(-m * 12.0, cap.phi_mn_plain)
        }
    };
    fs.bearing_ok(inp.soil.q_allow)
        && !fst.any_off()
        && le(fst.res[fst.governing()].mu_toe * 12.0, cap.phi * cap.mn)
        && le(fst.vu_toe(), vl.phi_v * cap.vc)
        && heel_ok
        && cap.as_f >= cap.as_min
        && cap.d_f >= vl.d_min
        && inp.footing.cover >= vl.cover_ground
        && proportions_ok(inp)
        && le(as_long_req, as_long)
}

/// Step 1.1, shared by both wall types: soil values and where each came from.
pub(crate) fn soil_properties_step(b: &mut Builder, s: &Soil, warnings: &mut Vec<String>) {
    // Each soil value carries its own source (table, report or engineer's estimate).
    let src = s.sources();
    let tag = |v: SoilValue| s.source_of(v).tag();
    let names = |which: ValueSource| {
        [
            (SoilValue::Gamma, "γ"),
            (SoilValue::Phi, "φ"),
            (SoilValue::Cohesion, "c"),
            (SoilValue::QAllow, "q_a"),
        ]
        .iter()
        .filter(|(v, _)| s.source_of(*v) == which)
        .map(|(_, n)| *n)
        .collect::<Vec<_>>()
        .join(", ")
    };
    let report_ref = if s.report.trim().is_empty() {
        String::new()
    } else {
        format!(" ({})", s.report.trim())
    };
    let mut soil_refs: Vec<CodeRef> = vec![];
    if src.any(ValueSource::General) {
        soil_refs.extend(soil::preset_refs());
    }
    if src.any(ValueSource::Report) {
        soil_refs.push(bowles(
            "§11-10",
            "Soil properties for lateral earth pressure computations",
        ));
        soil_refs.push(bowles("§12-9", "Soil properties for retaining walls"));
    }
    let soil_result = if src.every(ValueSource::General) {
        "General values for the selected soil type".to_string()
    } else if src.every(ValueSource::Report) {
        format!("Values from geotechnical report{report_ref}")
    } else if src.every(ValueSource::Estimated) {
        "Values estimated by the engineer (engineering judgment), not from a geotechnical report"
            .to_string()
    } else {
        let mut parts = vec![];
        for (which, what) in [
            (ValueSource::General, "general values".to_string()),
            (
                ValueSource::Report,
                format!("geotechnical report{report_ref}"),
            ),
            (
                ValueSource::Estimated,
                "estimated by the engineer".to_string(),
            ),
        ] {
            let n = names(which);
            if !n.is_empty() {
                parts.push(format!("{n}: {what}"));
            }
        }
        format!("Sources ;  {}", parts.join(" ;  "))
    };
    let mut soil_note: Vec<&str> = vec![];
    if src.any(ValueSource::General) {
        soil_note.push("General values are for preliminary design. Replace with geotechnical report values when available.");
    }
    if src.any(ValueSource::Report) {
        soil_note.push("Site-specific report values govern over the tabulated general values.");
    }
    if src.any(ValueSource::Estimated) {
        soil_note.push("Estimated values are the engineer's judgment and are not from a geotechnical report. Confirm them by a geotechnical investigation or field verification before construction.");
        warnings.push(format!(
            "Soil value(s) estimated by engineering judgment, not from a geotechnical report: {}.",
            names(ValueSource::Estimated)
        ));
    }
    b.add(
        Group::Soil,
        "Soil properties",
        soil_refs,
        "γ, φ, c, q_a",
        format!(
            "{}: γ = {} pcf ({}), φ = {}° ({}), c = {} psf ({}), q_a = {} psf ({})",
            s.description,
            f0(s.gamma),
            tag(SoilValue::Gamma),
            f1(s.phi),
            tag(SoilValue::Phi),
            f0(s.cohesion),
            tag(SoilValue::Cohesion),
            f0(s.q_allow),
            tag(SoilValue::QAllow)
        ),
        soil_result,
        None,
        &soil_note.join(" "),
    );
}

/// Analyse the wall. Does not apply the SDC D/E/F method requirement; use
/// [`analyze_for`] when a project seismic snapshot is available.
pub fn analyze(inp: &Inputs) -> Results {
    analyze_for(inp, None)
}

/// Analyse the wall, and when `sdc` is D, E or F require a seismic earth-pressure method.
pub fn analyze_for(inp: &Inputs, sdc: Option<&str>) -> Results {
    if let Err(why) = crate::own::refuse(&inp.own) {
        return Results { warnings: vec![why], kind: inp.kind, ..Default::default() };
    }
    if inp.kind == WallType::Cantilever {
        return crate::cantilever::analyze_cantilever_for(inp, sdc);
    }
    // One centered curtain: both faces see the same bars at mid-thickness.
    let as_entered = inp;
    let inp = &crate::cantilever::centered(inp);
    let one = crate::cantilever::single(inp);
    let mut b = Builder::new(WallType::Propped);
    let mut warnings: Vec<String> = vec![];

    let w = &inp.wall;
    let s = &inp.soil;
    let ld = &inp.loads;
    let ft = &inp.footing;

    // Guard against inputs that would make the arithmetic meaningless.
    let bad = w.height <= 0.0
        || w.thickness <= 0.0
        || w.fc <= 0.0
        || w.fy <= 0.0
        || s.gamma <= 0.0
        || ft.width <= 0.0
        || ft.thickness <= 0.0
        || w.vert_inside.spacing <= 0.0
        || w.vert_outside.spacing <= 0.0
        || w.horiz.spacing <= 0.0
        || ft.bars.spacing <= 0.0;
    if bad {
        return Results {
            warnings: vec!["Enter positive values for wall, soil, footing and bar spacing.".into()],
            ..Default::default()
        };
    }

    let lc = w.height;
    let hs = w.backfill.clamp(0.0, lc);
    if w.backfill > lc {
        warnings.push(
            "Backfill height exceeds the supported wall height; it was limited to the wall height."
                .into(),
        );
    }
    let h = w.thickness;
    let fc = w.fc;
    let fy = w.fy;
    let vl = Vals::of(inp);
    let sqrt_fc = vl.root;
    crate::cantilever::own_values_step(&mut b, inp, &mut warnings);

    // ------------------------------------------------------------------ 1. Soil
    soil_properties_step(&mut b, s, &mut warnings);

    let phi = s.phi.to_radians();
    let k_own = instead("K", inp.own.k) + &instead("K for the surcharge", inp.own.kq);
    let k_worked = match s.lateral {
        LateralMode::AtRest => {
            let k = 1.0 - phi.sin();
            b.add(
                Group::Soil,
                "At-rest pressure coefficient",
                vec![bowles_confirm("§2-8, Eq. (2-18a)", "At-rest coefficient K₀ (Jaky)"), bowles("§12-15", "Basement or foundation walls")],
                "K₀ = 1 − sin φ",
                format!("K₀ = 1 − sin({}°)", f1(s.phi)),
                format!("K₀ = {}{k_own}", f3(k)),
                None,
                "The wall is held at the top by the diaphragm and cannot yield enough to reach the active state, so at-rest pressure is used.",
            );
            k
        }
        LateralMode::Active => {
            let k = (std::f64::consts::FRAC_PI_4 - phi / 2.0).tan().powi(2);
            b.add(
                Group::Soil,
                "Rankine active pressure coefficient",
                vec![bowles("§11-5", "Rankine earth pressures"), bowles_confirm("Eq. (2-55)", "Mohr's circle: σ₃ = σ₁ tan²(45° − φ/2) − 2c tan(45° − φ/2)")],
                "Kₐ = tan²(45° − φ/2)",
                format!("Kₐ = tan²(45° − {}°/2)", f1(s.phi)),
                format!("Kₐ = {}{k_own}", f3(k)),
                None,
                if inp.active_allowed() { "Level backfill, vertical wall back, cohesion neglected. IBC 1610.1 lets a foundation wall no more than 8 ft below grade take active pressure where a flexible diaphragm holds its top, as here." } else { "Level backfill, vertical wall back, cohesion neglected. Active pressure requires wall movement that a propped basement wall may not develop; confirm before using." },
            );
            if !inp.active_allowed() {
                warnings.push("Active pressure selected for a wall restrained at the top. At-rest pressure is the usual assumption for a propped basement wall; IBC 1610.1 allows active only for a wall no more than 8 ft below grade under a flexible diaphragm.".into());
            }
            k
        }
        LateralMode::IbcTable => {
            ibc_table_step(&mut b, inp, &k_own);
            crate::cantilever::static_k(inp)
        }
        LateralMode::EquivalentFluid => {
            let k = s.efp / s.gamma;
            b.add(
                Group::Soil,
                "Equivalent fluid pressure from geotechnical report",
                vec![bowles("§11-10", "Soil properties for lateral earth pressure computations")],
                "K = γ_eq / γ",
                format!("K = {} pcf / {} pcf", f1(s.efp), f0(s.gamma)),
                format!("K = {}{k_own}", f3(k)),
                None,
                "The report's equivalent fluid weight is used directly for the soil pressure. K is back-calculated only to convert the surface surcharge to a lateral pressure.",
            );
            k
        }
    };

    let k = inp.own.k.unwrap_or(k_worked);
    let k_q = inp.own.kq.unwrap_or(k);

    let ka_ref = (std::f64::consts::FRAC_PI_4 - phi / 2.0).tan().powi(2);
    let (_, delta_pah, _, delta_arm, seismic_frac, seismic_unstable) = crate::cantilever::increment(inp, hs);
    if seismic_unstable {
        return Results {
            warnings: vec![format!(
                "Mononobe–Okabe has no real wedge for φ = {}°, k_h = {}: φ − ψ ≤ 0 with ψ = arctan k_h. Reduce k_h.",
                f1(s.phi),
                f3(s.kh)
            )],
            ..Default::default()
        };
    }
    let kae = if s.seismic == SeismicMethod::MononobeOkabe && s.kh > 0.0 {
        crate::cantilever::mononobe_okabe_kae(phi, 0.0, 0.0, s.kh.max(0.0))
            .unwrap_or(0.0)
    } else {
        0.0
    };
    crate::cantilever::add_seismic_earth_steps(
        &mut b,
        inp,
        s.seismic,
        s.kh.max(0.0),
        s.gamma,
        s.phi,
        0.0,
        ka_ref,
        kae,
        hs,
        delta_pah,
        0.0,
        delta_arm,
        s.seismic_input(),
        &mut warnings,
    );
    if s.seismic.yielding() {
        warnings.push(
            "Mononobe–Okabe and Seed–Whitman assume the wall can yield to the active state. A basement wall propped at the top cannot: Wood (1973), about k_h γ H², is the usual choice for a nonyielding wall and gives roughly twice the force.".into(),
        );
    }
    append_sdc_seismic_check(&mut b, s.seismic, sdc, hs);

    // ------------------------------------------------------------------ 2. Loads
    let q_sur = inp.service(LoadPlace::Backfill);
    let (top_lr, top_s) = (
        ld.total(LoadPlace::WallTop, LoadKind::RoofLive),
        ld.total(LoadPlace::WallTop, LoadKind::Snow),
    );
    let listing = if ld.lines.is_empty() {
        "No loads entered".to_string()
    } else {
        ld.entries()
            .iter()
            .map(|l| {
                format!(
                    "{} ({}, {}) = {} {}",
                    l.title,
                    l.kind.symbol(),
                    l.place.name().to_lowercase(),
                    f0(l.value),
                    l.place.unit()
                )
            })
            .collect::<Vec<_>>()
            .join(" ;  ")
    };
    let totals = |place: LoadPlace| {
        LoadKind::ALL
            .iter()
            .map(|&kd| format!("{} = {}", kd.symbol(), f0(ld.total(place, kd))))
            .collect::<Vec<_>>()
            .join(", ")
    };
    b.add(
        Group::Loads,
        "Applied loads",
        vec![asce("2.3.1", "Strength load combinations of the adopted edition (snow factors)"), aci("Table 5.3.1", "Load combinations; Lr, S and R are alternatives"), aci("5.3.8", "H included with factor 1.6 where it adds to the primary effect")],
        "P = Σ P_i by class on top of the wall ;  q = q_D + q_L + max(q_Lr, q_S) on the backfill",
        listing,
        format!("Top of wall: {} plf ;  backfill: {} psf ;  service surcharge q = {} psf", totals(LoadPlace::WallTop), totals(LoadPlace::Backfill), f0(q_sur)),
        None,
        &format!(
            "Each line keeps its own class and so its own load factor. Roof live and snow are never added together: the larger governs the service checks (on the wall top that is {}), and each is run in its own strength combination. Surcharge on the backfill is lateral earth pressure (H) on the wall and vertical load on the soil-side footing projection. Wall and footing self-weight are computed and added as dead load.",
            if top_lr == 0.0 && top_s == 0.0 { "neither is present".to_string() } else if top_lr >= top_s { format!("Lr = {} plf", f0(top_lr)) } else { format!("S = {} plf", f0(top_s)) }
        ),
    );
    let kg = k * s.gamma;
    let kq = k_q * q_sur;
    let p_soil = kg * hs;
    let p1 = 0.5 * kg * hs * hs;
    let p2 = kq * hs;
    b.add(
        Group::Loads,
        "Soil pressure at base of wall",
        vec![bowles("Eq. (11-9)", "Lateral earth pressure σₕ = K γ z (verified)"), bowles("§12-15", "Basement or foundation walls")],
        "pₛ = K γ Hₛ ;  Pₛ = ½ K γ Hₛ²  acting at Hₛ/3 above the base",
        format!("pₛ = {} × {} × {} ;  Pₛ = ½ × {} × {} × {}²", f3(k), f0(s.gamma), f2(hs), f3(k), f0(s.gamma), f2(hs)),
        format!("pₛ = {} psf ;  Pₛ = {} lb/ft", f0(p_soil), f0(p1)),
        None,
        "Drained backfill assumed (no hydrostatic pressure). Wall drainage is required to justify this: see Bowles §12-8.",
    );
    b.add(
        Group::Loads,
        "Lateral pressure from uniform surcharge",
        vec![bowles("§11-13", "Lateral pressures by theory of elasticity / surcharge loads"), bowles("§11-5", "Rankine earth pressures (surcharge q added to γz)")],
        "p_q = K q ;  P_q = K q Hₛ  acting at Hₛ/2 above the base",
        format!("p_q = {} × {} ;  P_q = {} × {} × {}", f3(k_q), f0(q_sur), f3(k_q), f0(q_sur), f2(hs)),
        format!("p_q = {} psf ;  P_q = {} lb/ft", f1(kq), f0(p2)),
        None,
        "Uniform surcharge of wide extent treated as an equivalent extra depth of soil, giving a rectangular pressure block.",
    );

    // ------------------------------------------------------------------ 3. Analysis
    let fixed = w.base == BaseFixity::Fixed;
    let beam = Beam::new(lc, hs, kg, kq, fixed);
    let pinned_beam = Beam::new(lc, hs, kg, kq, false);
    let m_pinned = pinned_beam.moment(pinned_beam.y_zero().clamp(0.0, lc));
    let m_base = beam.m_base;
    let y0 = beam.y_zero().clamp(0.0, lc);
    let m_max = beam.moment(y0);
    if fixed {
        let (i1, i2) = Beam::fixing_integrals(lc, hs);
        b.add(
            Group::Analysis,
            "Base fixing moment (service)",
            vec![bowles("§12-15", "Basement or foundation walls"), aci("6.6", "Linear elastic first-order analysis")],
            "M_b = [K(q + γHₛ)·I₁ − Kγ·I₂] / (2ℓc²) ;  I₁ = ℓc²Hₛ² − ℓcHₛ³ + Hₛ⁴/4 ;  I₂ = ⅔ℓc²Hₛ³ − ¾ℓcHₛ⁴ + Hₛ⁵/5",
            format!("I₁ = {} ft⁴ ;  I₂ = {} ft⁵ ;  M_b = [{} × {} − {} × {}] / (2 × {}²)", f1(i1), f1(i2), f1(kq + kg * hs), f1(i1), f2(kg), f1(i2), f2(lc)),
            format!("M_b = {} lb-ft/ft = {} kip-ft/ft  (tension on the soil face)", f0(m_base), f2(m_base / 1000.0)),
            None,
            "Propped cantilever: the footing prevents rotation at the base and the diaphragm is a pin. The expression integrates the point-load case M_b = P·y(ℓc − y)(2ℓc − y)/(2ℓc²) over the pressure diagram; with backfill to the top it reduces to Kγℓc³/15 + Kqℓc²/8. Constant wall stiffness over the height and a footing that does not rotate are assumed.",
        );
        b.add(
            Group::Analysis,
            "Support reactions (service)",
            vec![bowles("§12-15", "Basement or foundation walls (wall spans between floor and footing)"), aci("6.6", "Linear elastic first-order analysis")],
            "R_top = (Pₛ·Hₛ/3 + P_q·Hₛ/2 − M_b) / ℓc ;  R_base = Pₛ + P_q − R_top",
            format!("R_top = ({} × {}/3 + {} × {}/2 − {}) / {} ;  R_base = {} + {} − {}", f0(p1), f2(hs), f0(p2), f2(hs), f0(m_base), f2(lc), f0(p1), f0(p2), f0(beam.r_top)),
            format!("R_top = {} lb/ft ;  R_base = {} lb/ft", f0(beam.r_top), f0(beam.r_bot)),
            None,
            &format!(
                "Moments about the base, including the fixing moment. With the base pinned the reactions would be {} and {} lb/ft: fixity moves load from the diaphragm to the base. R_top goes to the floor diaphragm; R_base to the slab-on-grade / footing restraint. Both connections are designed by others.",
                f0(pinned_beam.r_top), f0(pinned_beam.r_bot)
            ),
        );
        b.add(
            Group::Analysis,
            "Maximum service moment in the span",
            vec![bowles("§12-15", "Basement or foundation walls")],
            "V(y) = R_base − K q y − K γ (Hₛ y − y²/2) = 0  →  y₀ ;  M(y) = −M_b + R_base y − K q y²/2 − K γ (Hₛ y²/2 − y³/6)",
            format!("y₀ = [K(q + γHₛ) − √(K²(q + γHₛ)² − 2 Kγ R_base)] / Kγ = [{} − √({}² − 2 × {} × {})] / {}", f1(kq + kg * hs), f1(kq + kg * hs), f2(kg), f0(beam.r_bot), f2(kg)),
            format!("y₀ = {} ft above base ;  M_max = {} lb-ft/ft = {} kip-ft/ft", f2(y0), f0(m_max), f2(m_max / 1000.0)),
            None,
            &format!(
                "y is measured up from the top of footing. Tension is on the interior face in the span and on the soil face at the base. For comparison, the span moment with the base pinned is {} kip-ft/ft. If the footing rotates, moment moves from the base back to the span, up to that pinned value.",
                f2(m_pinned / 1000.0)
            ),
        );
        warnings.push(format!(
            "Fixed base: the result depends on the footing preventing rotation. Check the footing steps for the base moment of {} kip-ft/ft, and consider also checking the span with the base pinned (span moment {} kip-ft/ft) to cover partial fixity.",
            f2(m_base / 1000.0),
            f2(m_pinned / 1000.0)
        ));
    } else {
        b.add(
            Group::Analysis,
            "Support reactions (service)",
            vec![bowles("§12-15", "Basement or foundation walls (wall spans between floor and footing)"), aci("11.8.2.1", "Wall analysed as simply supported for out-of-plane load")],
            "R_top = (Pₛ·Hₛ/3 + P_q·Hₛ/2) / ℓc ;  R_base = Pₛ + P_q − R_top",
            format!("R_top = ({} × {}/3 + {} × {}/2) / {} ;  R_base = {} + {} − {}", f0(p1), f2(hs), f0(p2), f2(hs), f2(lc), f0(p1), f0(p2), f0(beam.r_top)),
            format!("R_top = {} lb/ft ;  R_base = {} lb/ft", f0(beam.r_top), f0(beam.r_bot)),
            None,
            "Statics of a simple span. R_top must be delivered to the floor diaphragm; R_base to the slab-on-grade / footing restraint. Both connections are designed by others.",
        );
        b.add(
            Group::Analysis,
            "Maximum service moment",
            vec![bowles("§12-15", "Basement or foundation walls")],
            "V(y) = R_base − K q y − K γ (Hₛ y − y²/2) = 0  →  y₀ ;  M(y) = R_base y − K q y²/2 − K γ (Hₛ y²/2 − y³/6)",
            format!("y₀ = [K(q + γHₛ) − √(K²(q + γHₛ)² − 2 Kγ R_base)] / Kγ = [{} − √({}² − 2 × {} × {})] / {}", f1(kq + kg * hs), f1(kq + kg * hs), f2(kg), f0(beam.r_bot), f2(kg)),
            format!("y₀ = {} ft above base ;  M_max = {} lb-ft/ft = {} kip-ft/ft", f2(y0), f0(m_max), f2(m_max / 1000.0)),
            None,
            "y is measured up from the top of footing. Tension is on the interior face.",
        );
    }

    // ------------------------------------------------------------------ 4. Flexure
    let cover_ok_in = w.cover_inside >= 0.75;
    let d = h - w.cover_inside - w.vert_inside.bar.dia() / 2.0;
    let as_in = w.vert_inside.as_per_ft();
    // Soil face: the full-height layer, plus extra bars at a fixed base.
    let as_cont = w.vert_outside.as_per_ft();
    let base_bars = if fixed { w.base_bars } else { None };
    let as_out = as_cont + base_bars.map(|l| l.as_per_ft()).unwrap_or(0.0);
    let db_out = base_bars
        .map(|l| l.bar.dia())
        .unwrap_or(0.0)
        .max(w.vert_outside.bar.dia());
    let ag = 12.0 * h;
    let ig = 12.0 * h.powi(3) / 12.0;
    let ec = vl.ec;
    let n_mod = (vl.es / ec).max(6.0);
    let b1 = vl.beta1;
    let fr = vl.fr;
    let mcr = fr * ig / (h / 2.0); // lb-in
    let w_wall_above = w.gamma_c * h / 12.0 * (lc - y0);

    b.add(
        Group::WallFlexure,
        if one { "Effective depth and steel area, single curtain" } else { "Effective depth and steel area, interior face" },
        vec![aci("20.5.1.3.1", "Specified concrete cover"), aci("22.2.1", "Flexural strength: design assumptions")],
        "d = h − cover − d_b/2 ;  A_s = A_b × 12 / s",
        format!("d = {} − {} − {}/2 ;  A_s = {} × 12 / {}", f2(h), f2(w.cover_inside), f3(w.vert_inside.bar.dia()), f2(w.vert_inside.bar.area()), f2(w.vert_inside.spacing)),
        format!("d = {} in. ;  A_s = {} in²/ft  ({})", f2(d), f3(as_in), w.vert_inside.label()),
        check_bool(cover_ok_in && d > 0.0, format!("cover {} in. ≥ ¾ in. minimum for walls not exposed to weather or earth", f2(w.cover_inside))),
        if one { "One curtain at mid-thickness resists tension on either face, so d is about half the wall." } else if fixed { "Interior-face vertical bars resist the span moment. The soil-face bars resist the base moment (below)." } else { "Interior-face vertical bars resist the span moment." },
    );
    let props_own = vl.lambda != 1.0 || inp.own.ec.is_some() || inp.own.fr.is_some();
    b.add(
        Group::WallFlexure,
        "Material and section properties",
        vec![
            aci("19.2.2.1(b)", "E_c = 57,000 √f′c"),
            aci("19.2.3.1", "f_r = 7.5 λ √f′c"),
            aci("24.2.3.5", "M_cr = f_r I_g / y_t"),
            aci("Table 22.2.2.4.3", "β₁"),
        ],
        if props_own { "E_c and f_r as printed ;  M_cr = f_r I_g / (h/2)" } else { "E_c = 57,000 √f′c ;  f_r = 7.5 √f′c ;  M_cr = f_r I_g / (h/2)" },
        if props_own {
            format!("M_cr = {} × {} / {}", f1(fr), f0(ig), f2(h / 2.0))
        } else {
            format!(
                "E_c = 57,000 √{} ;  f_r = 7.5 √{} ;  M_cr = {} × {} / {}",
                f0(fc),
                f0(fc),
                f1(fr),
                f0(ig),
                f2(h / 2.0)
            )
        },
        format!(
            "E_c = {} ksi ;  f_r = {} psi ;  M_cr = {} kip-ft/ft ;  β₁ = {} ;  n = E_s/E_c = {}",
            f0(ec / 1000.0),
            f1(fr),
            f2(mcr / 12000.0),
            f2(b1),
            f2(n_mod)
        ),
        None,
        &if vl.lambda == 1.0 { say("Normalweight concrete, λ = 1.0. E_s = 29,000 ksi (ACI 20.2.2.2).", &[("29,000", vl.es / 1000.0)]) } else { format!("λ = {} for lightweight concrete. E_s = {} ksi.", num(vl.lambda), f0(vl.es / 1000.0)) },
    );

    // Seismic (E) load on the wall, service level: the earth-pressure increment
    // as a linear trapezoid over the backfill height with its resultant at the
    // method's height, plus the wall's own inertia k_h·γc·t over the full height.
    let (se_top, se_bot) = crate::cantilever::trapezoid(delta_pah, hs, seismic_frac);
    let e_earth = Beam::new(lc, hs, (se_bot - se_top) / hs.max(1e-9), se_top, fixed);
    let w_ir = if s.inertia && s.seismic.computes() && s.kh > 0.0 {
        s.kh * w.gamma_c * h / 12.0
    } else {
        0.0
    };
    let e_wall = Beam::new(lc, lc, 0.0, w_ir, fixed);
    let has_e = delta_pah > 0.0 || w_ir > 0.0;
    let e_shear = |y: f64| e_earth.shear(y) + e_wall.shear(y);
    let e_moment = |y: f64| e_earth.moment(y) + e_wall.moment(y);
    let combos = propped_combos(ld, &snow(inp), has_e, &vl);
    // Service moment from E at the span (largest anywhere: conservative, since
    // the E peak is higher up than the static one) and at the base.
    let (m_seis_span, y_seis) = if has_e {
        (0..=400)
            .map(|i| {
                let y = lc * i as f64 / 400.0;
                (e_moment(y).max(0.0), y)
            })
            .fold((0.0f64, 0.0f64), |a, b| if b.0 > a.0 { b } else { a })
    } else {
        (0.0, 0.0)
    };
    let m_seis_base = if has_e && fixed {
        (e_earth.m_base + e_wall.m_base).abs()
    } else {
        0.0
    };
    if has_e {
        let r_top_e = e_earth.r_top + e_wall.r_top;
        let r_bot_e = e_earth.r_bot + e_wall.r_bot;
        b.add(
            Group::Analysis,
            "Seismic load on the wall and diaphragm reaction (E, service)",
            vec![
                cite(Source::Aashto, "11.6.5.3", "Distribution of the seismic increment"),
                cite(Source::Wood, "Ch. 3", "Dynamic pressure on a rigid (nonyielding) wall"),
                asce("12.11.1", "Structural walls: out-of-plane force"),
                asce("12.11.2", "Anchorage of structural walls to diaphragms"),
            ],
            "p_E(y) = p_top + (p_bot − p_top)(Hₛ − y)/Hₛ ;  p_bot = 2ΔP_AE / [Hₛ(1 + r)] ;  r = (3f − 1)/(2 − 3f) ;  w_wall = k_h γc t",
            format!(
                "ΔP_AE = {} lb/ft at f = {} ;  w_wall = {} × {} × {}/12",
                f0(delta_pah),
                f2(seismic_frac),
                f3(s.kh),
                f0(w.gamma_c),
                f2(h)
            ),
            format!(
                "p_top = {} psf ;  p_bot = {} psf ;  w_wall = {} psf ;  R_top,E = {} lb/ft ;  R_base,E = {} lb/ft ;  M_E,span = {} lb-ft/ft at y = {} ft{}",
                f0(se_top),
                f0(se_bot),
                f1(w_ir),
                f0(r_top_e),
                f0(r_bot_e),
                f0(m_seis_span),
                f2(y_seis),
                if fixed { format!(" ;  M_E,base = {} lb-ft/ft", f0(m_seis_base)) } else { String::new() }
            ),
            None,
            &format!(
                "The increment is spread as a straight-line (trapezoid) pressure whose resultant sits at {} of the backfill height, instead of one point load: this gives the right shape of moment and the right split between the floor and the footing. With the resultant above H/2 the pressure is largest at the top. The wall's own inertia is {}. R_top,E is the extra (service-level E) force the floor diaphragm and its wall anchorage must take; the anchorage itself is designed by others to ASCE 7 §12.11.2, which may require more than this. The E span moment is the largest anywhere in the height and is added to the static moment at y₀, which is slightly conservative.",
                f2(seismic_frac),
                if w_ir > 0.0 { "included as a uniform load over the full wall height" } else { "not included (tick wall inertia to add it)" }
            ),
        );
    }
    struct Flex {
        pu: f64,
        mua: f64,
        ase: f64,
        a: f64,
        c: f64,
        icr: f64,
        denom: f64,
        mu: f64,
        mn: f64,
        et: f64,
        phi: f64,
        ratio: f64,
        /// The limits of the slender-wall method (11.8.1.1) hold.
        slender: bool,
        /// Euler load for the Chapter 6 magnifier, lb/ft.
        pc: f64,
    }
    let ety = fy / vl.es;
    // as_t, d: tension steel and its effective depth; m_serv: service moment, lb-ft/ft;
    // m_seis: service moment from ΔP_AE at this section; w_above: wall self-weight above, lb/ft.
    // method: None picks the slender-wall method where 11.8.1.1 allows it and the
    // Chapter 6 magnifier elsewhere (a section that is not tension-controlled
    // stays with 11.8 and fails there: a wall in bending should be ductile); Some keeps the choice made at another section.
    let ei_eff = 0.4 * ec * (12.0 * h.powi(3) / 12.0) / (1.0 + vl.bdns);
    let run = |cb: &Combo, as_t: f64, d: f64, m_serv: f64, m_seis: f64, w_above: f64, method: Option<bool>| -> Flex {
        let pu = cb.f.d * w_above + ld.factored(LoadPlace::WallTop, &cb.f);
        let mua = (cb.fh * m_serv + cb.fe.abs() * m_seis) * 12.0;
        let ase = as_t + pu / fy * (h / 2.0) / d;
        let a = ase * fy / (vl.block * fc * 12.0);
        let c = a / b1;
        let icr = n_mod * ase * (d - c).powi(2) + 12.0 * c.powi(3) / 3.0;
        let mn = ase * fy * (d - a / 2.0);
        let et = vl.ecu * (d - c) / c;
        let phi = vl.phi(et, ety);
        let slender = method.unwrap_or(
            et < ety + 0.003 || (phi * mn >= mcr && pu <= vl.p_lim * fc * 12.0 * h),
        );
        let pc = std::f64::consts::PI.powi(2) * ei_eff / (lc * 12.0).powi(2);
        let (denom, first) = if slender {
            (1.0 - 5.0 * pu * (lc * 12.0).powi(2) / (vl.phi_k * 48.0 * ec * icr), mua)
        } else {
            // C_m = 1.0 with load between the supports, k = 1.0, and the least
            // moment P_u(0.6 + 0.03h) of 6.6.4.5.4.
            (1.0 - pu / (vl.phi_k * pc), mua.max(pu * (0.6 + 0.03 * h)))
        };
        let mu = if denom > 0.0 {
            first / denom
        } else {
            f64::INFINITY
        };
        Flex {
            pu,
            mua,
            ase,
            a,
            c,
            icr,
            denom,
            mu,
            mn,
            et,
            phi,
            ratio: mu / (phi * mn),
            slender,
            pc,
        }
    };
    // Governing combination: largest M_u/φM_n (an unstable magnifier gives infinity).
    let governing = |fl: &[Flex]| {
        (0..fl.len()).fold(0, |best, i| {
            if fl[i].ratio > fl[best].ratio {
                i
            } else {
                best
            }
        })
    };
    let ratios = |fl: &[Flex]| {
        combos
            .iter()
            .zip(fl)
            .map(|(c, f)| format!("{} gives {}", c.name, f2(f.ratio)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let pu_subst = |cb: &Combo, w_above: f64| {
        let rest = factored_terms(ld, LoadPlace::WallTop, &Factors { d: 0.0, ..cb.f });
        let dead = format!(
            "{} × ({} + {})",
            cb.f.d,
            f0(ld.total(LoadPlace::WallTop, LoadKind::Dead)),
            f0(w_above)
        );
        if rest.is_empty() {
            dead
        } else {
            format!("{dead} + {rest}")
        }
    };
    let flex: Vec<Flex> = combos
        .iter()
        .map(|c| run(c, as_in, d, m_max, m_seis_span, w_wall_above, None))
        .collect();
    let gi = governing(&flex);
    let g = &flex[gi];
    let cb = &combos[gi];

    b.add(
        Group::WallFlexure,
        "Factored axial load and first-order moment",
        vec![aci("Table 5.3.1", &format!("{}; load factor on H", cb.loc)), aci("11.4.1.1", "Walls designed for maximum factored P_u and M_u")],
        &say("P_u = γ_D (P_D + wall weight above section) + Σ γ_i P_i ;  M_ua = 1.6 M_max", &[("1.6", vl.h)]),
        format!("P_u = {} ;  M_ua = {} × {}", pu_subst(cb, w_wall_above), cb.fh, f0(m_max)),
        format!("P_u = {} lb/ft ;  M_ua = {} kip-ft/ft   [governing: {}]", f0(g.pu), f2(g.mua / 12000.0), cb.name),
        None,
        &format!(
            "Every combination was run; M_u/φM_n: {}. Soil and surcharge lateral pressure are taken as H with a {} factor because they add to the primary effect. Axial load is taken as concentric on the wall.",
            ratios(&flex),
            fac(vl.h)
        ),
    );
    b.add(
        Group::WallFlexure,
        "Cracked section for slenderness (P–Δ)",
        vec![aci("11.8.3.1(c)", "I_cr for out-of-plane slender wall analysis"), aci("R11.8.3.1", "A_se,w = A_s + (P_u/f_y)(h/2)/d"), aci("22.2.2.4.1", "a = A_s f_y / (0.85 f′c b)")],
        &say("A_se,w = A_s + (P_u/f_y)(h/2)/d ;  a = A_se,w f_y / (0.85 f′c ℓw) ;  c = a/β₁ ;  I_cr = n A_se,w (d − c)² + ℓw c³/3", &[("0.85", vl.block)]),
        format!(
            "A_se,w = {} + ({}/{})({}/{}) ;  a = {} × {} / ({} × {} × 12) ;  I_cr = {} × {} × ({} − {})² + 12 × {}³/3",
            f3(as_in), f0(g.pu), f0(fy), f2(h / 2.0), f2(d), f3(g.ase), f0(fy), num(vl.block), f0(fc), f2(n_mod), f3(g.ase), f2(d), f3(g.c), f3(g.c)
        ),
        format!("A_se,w = {} in²/ft ;  a = {} in. ;  c = {} in. ;  I_cr = {} in⁴/ft", f3(g.ase), f3(g.a), f3(g.c), f1(g.icr)),
        None,
        "E_s/E_c is not taken less than 6 (11.8.3.1).",
    );
    if g.slender {
        b.add(
            Group::WallFlexure,
            "Magnified design moment",
            vec![aci("11.8.3.1(d)", "M_u = M_ua / [1 − 5 P_u ℓc² / ((0.75) 48 E_c I_cr)]")],
            &say("M_u = M_ua / [1 − 5 P_u ℓc² / (0.75 × 48 E_c I_cr)]", &[("0.75", vl.phi_k)]),
            format!("M_u = {} / [1 − 5 × {} × ({} × 12)² / ({} × 48 × {} × {})]", f2(g.mua / 12000.0), f0(g.pu), f2(lc), num(vl.phi_k), f0(ec), f1(g.icr)),
            format!("M_u = {} / {} = {} kip-ft/ft", f2(g.mua / 12000.0), f4(g.denom), f2(g.mu / 12000.0)),
            check_bool(g.denom > 0.0, "magnifier denominator positive (wall is stable)".into()),
            if fixed {
                "Section 11.8 is written for a simply supported wall under uniform load. With the base fixed this is not a literal code case: the simple-span magnifier is kept as an upper bound, because a wall fixed at one end buckles at a higher load than the pinned wall the formula assumes (effective length about 0.7ℓc; see 6.6.4.4.2 for P_c)."
            } else {
                "Section 11.8 is written for a uniform lateral load with the maximum moment at midheight. Here the maximum first-order moment of the triangular soil load is magnified with the midheight formula, which is slightly conservative for the moment and is an engineering approximation, not a literal code case."
            },
        );
    } else {
        b.add(
            Group::WallFlexure,
            "Magnified design moment",
            vec![
                aci("11.4.1.3", "Slenderness by 6.6.4, 6.7 or 6.8 where 11.8 is not used"),
                aci("6.6.4.4.2", "P_c = π²(EI)eff / (kℓu)²"),
                aci("6.6.4.4.4", "(EI)eff = 0.4 E_c I_g / (1 + β)"),
                aci("6.6.4.5.2", "Nonsway magnifier δ = C_m / (1 − P_u / (0.75 P_c)) ≥ 1"),
                aci("6.6.4.5.4", "M_2 ≥ P_u(0.6 + 0.03h)"),
                aci("6.2.5.3", "M_u with second-order effects ≤ 1.4 times the first-order M_u"),
            ],
            &say("(EI)eff = 0.4 E_c I_g / (1 + β), β = 1.0 ;  P_c = π²(EI)eff/ℓc² ;  δ = 1/(1 − P_u/(0.75 P_c)) ;  M_u = δ max[M_ua, P_u(0.6 + 0.03h)]", &[("1.0", vl.bdns), ("0.75", vl.phi_k)]),
            format!("(EI)eff = {} kip-in²/ft ;  P_c = π² × {} / ({} × 12)² ;  P_u(0.6 + 0.03 × {}) = {} kip-ft/ft", f0(ei_eff / 1000.0), f0(ei_eff), f2(lc), f2(h), f2(g.pu * (0.6 + 0.03 * h) / 12000.0)),
            format!("P_c = {} lb/ft ;  δ = {} ;  M_u = {} kip-ft/ft", f0(g.pc), if g.denom > 0.0 { f3(1.0 / g.denom) } else { "∞".into() }, f2(g.mu / 12000.0)),
            check_bool(g.denom > 1.0 / 1.4, "δ ≤ 1.4: the wall is stable under the load from above (6.2.5.3)".into()),
            "This wall is outside the limits of the slender-wall method of 11.8 (see the conditions below), so it is checked as a column strip with the magnifier of Chapter 6, which has no such limits. The wall is held top and bottom, so it does not sway: k = 1.0, and C_m = 1.0 because the soil loads it between the supports. The earth pressure is permanent, so β is 1.0.",
        );
    }
    b.add(
        Group::WallFlexure,
        "Design flexural strength",
        vec![
            aci("22.2.2.4.1", "Equivalent rectangular stress block"),
            aci(
                "Table 21.2.2",
                "φ for moment and axial force; tension-controlled limit ε_t ≥ ε_ty + 0.003",
            ),
            aci("11.5.1.1", "φM_n ≥ M_u"),
        ],
        &say("M_n = A_se,w f_y (d − a/2) ;  ε_t = 0.003 (d − c)/c ;  φM_n ≥ M_u", &[("0.003", vl.ecu)]),
        format!(
            "M_n = {} × {} × ({} − {}/2) ;  ε_t = {} × ({} − {})/{}",
            f3(g.ase),
            f0(fy),
            f2(d),
            f3(g.a),
            num(vl.ecu),
            f2(d),
            f3(g.c),
            f3(g.c)
        ),
        format!(
            "M_n = {} kip-ft/ft ;  ε_t = {} ;  φ = {} ;  φM_n = {} kip-ft/ft",
            f2(g.mn / 12000.0),
            f4(g.et),
            f2(g.phi),
            f2(g.phi * g.mn / 12000.0)
        ),
        check_le(
            g.mu,
            g.phi * g.mn,
            format!(
                "M_u = {} ≤ φM_n = {} kip-ft/ft",
                f2(g.mu / 12000.0),
                f2(g.phi * g.mn / 12000.0)
            ),
        ),
        "",
    );
    b.add(
        Group::WallFlexure,
        "Conditions for the slender-wall method",
        vec![
            aci("11.8.1.1(b)", "Wall tension-controlled"),
            aci("11.8.1.1(c)", "φM_n ≥ M_cr"),
            aci("11.8.1.1(d)", "P_u at midheight ≤ 0.06 f′c A_g"),
        ],
        &say("ε_t ≥ ε_ty + 0.003 ;  φM_n ≥ M_cr ;  P_u ≤ 0.06 f′c A_g", &[("0.06", vl.p_lim)]),
        format!("ε_t = {} vs {} ;  φM_n = {} vs M_cr = {} kip-ft/ft ;  P_u = {} vs {} × {} × {} = {} lb/ft", f4(g.et), f4(ety + 0.003), f2(g.phi * g.mn / 12000.0), f2(mcr / 12000.0), f0(g.pu), num(vl.p_lim), f0(fc), f0(ag), f0(vl.p_lim * fc * ag)),
        if g.slender {
            String::new()
        } else {
            let mut out = vec![];
            if g.phi * g.mn < mcr {
                out.push("φM_n < M_cr".to_string());
            }
            if g.pu > vl.p_lim * fc * ag {
                out.push(say("P_u > 0.06 f′c A_g", &[("0.06", vl.p_lim)]));
            }
            format!("Outside the method ({}): the Chapter 6 magnifier is used instead", out.join(", "))
        },
        if !g.slender {
            None
        } else {
            let ok = g.et >= ety + 0.003 && g.phi * g.mn >= mcr && g.pu <= vl.p_lim * fc * ag;
            let over = say("axial load exceeds 0.06 f′c A_g", &[("0.06", vl.p_lim)]);
            let mut parts = vec![];
            parts.push(if g.et >= ety + 0.003 { "tension-controlled" } else { "NOT tension-controlled" });
            parts.push(if g.phi * g.mn >= mcr { "φM_n ≥ M_cr" } else { "φM_n < M_cr" });
            parts.push(if g.pu <= vl.p_lim * fc * ag { "axial load within limit" } else { over.as_str() });
            check_bool(ok, parts.join("; "))
        },
        if !g.slender { "These are limits on one way of finding the slenderness moment, not on the wall. A wall whose φM_n is below M_cr is allowed by Chapter 11, but its bars are too light to spread the cracking once the concrete cracks. Here the strength is checked on the cracked section, without counting on the concrete in tension; closer bars add ductility if you want it." } else if fixed { "Constant cross-section over the height is assumed (11.8.1.1(a)). These are the limits of the method whose magnifier is borrowed for the fixed-base wall; they are checked at the span section." } else { "Constant cross-section over the height is assumed (11.8.1.1(a))." },
    );

    // Base section (fixed base only): tension on the soil face.
    let d_out = h - w.cover_outside - db_out / 2.0;
    let mut base_bar_top = 0.0;
    if fixed {
        let w_wall_full = w.gamma_c * h / 12.0 * lc;
        let bflex: Vec<Flex> = combos
            .iter()
            .map(|c| run(c, as_out, d_out, m_base, m_seis_base, w_wall_full, Some(g.slender)))
            .collect();
        let bi = governing(&bflex);
        let bg = &bflex[bi];
        let bcb = &combos[bi];
        b.add(
            Group::WallFlexure,
            "Effective depth and steel area, soil face (base section)",
            vec![aci("Table 20.5.1.3.1", "Specified cover: exposed to weather or in contact with ground"), aci("22.2.1", "Flexural strength: design assumptions")],
            "d_b = h − cover − d_b,bar/2 ;  A_s = Σ A_b × 12 / s  (full-height bars + base bars)",
            match base_bars {
                Some(bb) => format!("d_b = {} − {} − {}/2 ;  A_s = {} × 12 / {} + {} × 12 / {}", f2(h), f2(w.cover_outside), f3(db_out), f2(w.vert_outside.bar.area()), f2(w.vert_outside.spacing), f2(bb.bar.area()), f2(bb.spacing)),
                None => format!("d_b = {} − {} − {}/2 ;  A_s = {} × 12 / {}", f2(h), f2(w.cover_outside), f3(db_out), f2(w.vert_outside.bar.area()), f2(w.vert_outside.spacing)),
            },
            match base_bars {
                Some(bb) => format!("d_b = {} in. ;  A_s = {} in²/ft  ({} full height + {} at the base)", f2(d_out), f3(as_out), w.vert_outside.label(), bb.label()),
                None => format!("d_b = {} in. ;  A_s = {} in²/ft  ({})", f2(d_out), f3(as_out), w.vert_outside.label()),
            },
            check_bool(d_out > 0.0, "effective depth is positive".into()),
            "With the base fixed the soil face is in tension at the top of footing. The bars in tension there are hooked into the footing and extend up the wall until the full-height soil-face bars alone carry the moment, plus the extension of 7.7.3.3; see the cutoff step under detailing. d_b is taken to the larger bar.",
        );
        b.add(
            Group::WallFlexure,
            "Factored axial load and moment at the base",
            vec![
                aci("Table 5.3.1", &format!("{}; load factor on H", bcb.loc)),
                if g.slender { aci("11.8.3.1(d)", "M_u = M_ua / [1 − 5 P_u ℓc² / ((0.75) 48 E_c I_cr)]") } else { aci("6.6.4.5.2", "Nonsway magnifier δ = C_m / (1 − P_u / (0.75 P_c)) ≥ 1") },
                aci("R11.8.3.1", "A_se,w = A_s + (P_u/f_y)(h/2)/d"),
            ],
            &say(if g.slender { "P_u = γ_D (P_D + full wall weight) + Σ γ_i P_i ;  M_ua = 1.6 M_b ;  M_u = M_ua / [1 − 5 P_u ℓc² / (0.75 × 48 E_c I_cr)]" } else { "P_u = γ_D (P_D + full wall weight) + Σ γ_i P_i ;  M_ua = 1.6 M_b ;  M_u = max[M_ua, P_u(0.6 + 0.03h)] / [1 − P_u / (0.75 P_c)]" }, &[("1.6", vl.h), ("0.75", vl.phi_k)]),
            format!(
                "P_u = {} ;  M_ua = {} × {} ;  A_se,w = {} in²/ft, c = {} in., I_cr = {} in⁴/ft",
                pu_subst(bcb, w_wall_full), bcb.fh, f0(m_base), f3(bg.ase), f3(bg.c), f1(bg.icr)
            ),
            format!("P_u = {} lb/ft ;  M_ua = {} kip-ft/ft ;  M_u = {} / {} = {} kip-ft/ft   [governing: {}]", f0(bg.pu), f2(bg.mua / 12000.0), f2(bg.mua / 12000.0), f4(bg.denom), f2(bg.mu / 12000.0), bcb.name),
            check_bool(bg.denom > 0.0, "magnifier denominator positive (wall is stable)".into()),
            &format!("Same load combinations and the same magnifier as the span section, applied to the base moment as an upper bound (see the note on the magnified span moment). M_u/φM_n: {}.", ratios(&bflex)),
        );
        b.add(
            Group::WallFlexure,
            "Design flexural strength at the base",
            vec![aci("22.2.2.4.1", "Equivalent rectangular stress block"), aci("Table 21.2.2", "φ for moment and axial force; tension-controlled limit ε_t ≥ ε_ty + 0.003"), aci("11.5.1.1", "φM_n ≥ M_u")],
            &say("M_n = A_se,w f_y (d_b − a/2) ;  ε_t = 0.003 (d_b − c)/c ;  φM_n ≥ M_u", &[("0.003", vl.ecu)]),
            format!("M_n = {} × {} × ({} − {}/2) ;  ε_t = {} × ({} − {})/{}", f3(bg.ase), f0(fy), f2(d_out), f3(bg.a), num(vl.ecu), f2(d_out), f3(bg.c), f3(bg.c)),
            format!("M_n = {} kip-ft/ft ;  ε_t = {} ;  φ = {} ;  φM_n = {} kip-ft/ft", f2(bg.mn / 12000.0), f4(bg.et), f2(bg.phi), f2(bg.phi * bg.mn / 12000.0)),
            check_le(bg.mu, bg.phi * bg.mn, format!("M_u = {} ≤ φM_n = {} kip-ft/ft", f2(bg.mu / 12000.0), f2(bg.phi * bg.mn / 12000.0))),
            "Soil-face vertical bars at the top of footing. If this fails, increase the soil-face bars or add soil-face dowels at the base.",
        );

        // Where the extra base bars can stop: past the height at which the
        // full-height soil-face bars alone carry the factored moment.
        let mag = if bg.denom > 0.0 {
            1.0 / bg.denom
        } else {
            f64::INFINITY
        };
        let mu_neg = |y: f64| -> f64 {
            combos
                .iter()
                .map(|c| {
                    let m = c.fh * (-beam.moment(y))
                        + if has_e {
                            c.fe.abs() * (-e_moment(y))
                        } else {
                            0.0
                        };
                    m.max(0.0) * mag * 12.0
                })
                .fold(0.0f64, f64::max)
        };
        let d_cont = h - w.cover_outside - w.vert_outside.bar.dia() / 2.0;
        let a_c = as_cont * fy / (vl.block * fc * 12.0);
        let phi_mn_cont = vl.phi_t * as_cont * fy * (d_cont - a_c / 2.0);
        // Highest section where the full-height bars are not enough, and the inflection point.
        let n_scan = 800;
        let mut y_req = 0.0f64;
        let mut y_inf = lc;
        let mut inf_found = false;
        for i in 0..=n_scan {
            let y = lc * i as f64 / n_scan as f64;
            if mu_neg(y) > phi_mn_cont {
                y_req = y;
            }
            if !inf_found && i > 0 && beam.moment(y) >= 0.0 {
                y_inf = y;
                inf_found = true;
            }
        }
        if let Some(bb) = base_bars {
            let db = bb.bar.dia();
            let ext = d_out.max(12.0 * db);
            // Straight development of the base bars, 25.4.2.4 (ψ_t = ψ_e = ψ_g = 1, K_tr = 0).
            let (ld_b, conf, psi_s) = crate::own::straight(inp, bb, w.cover_outside + db / 2.0);
            let mut y_t = (y_req * 12.0 + ext).max(ld_b);
            // Stopping in the tension zone (below the inflection point) needs
            // V_u ≤ ⅔φV_n at the cutoff (7.7.3.5(a)); otherwise run past the inflection point.
            let y_tf = y_t / 12.0;
            let in_tension = y_tf < y_inf;
            let d_c = d_cont.max(0.1);
            let lam_c = lambda_s(inp, d_c);
            let rho_c = as_cont / (12.0 * d_c);
            let vc_c =
                (8.0 * lam_c * rho_c.powf(1.0 / 3.0) * sqrt_fc).min(5.0 * sqrt_fc) * 12.0 * d_c;
            let vu_cut = combos
                .iter()
                .map(|c| {
                    c.fh * beam.shear(y_tf.min(lc)).abs()
                        + if has_e {
                            c.fe.abs() * e_shear(y_tf.min(lc)).abs()
                        } else {
                            0.0
                        }
                })
                .fold(0.0f64, f64::max);
            let shear_ok = vu_cut <= 2.0 / 3.0 * vl.phi_v * vc_c;
            let extended = in_tension && !shear_ok;
            if extended {
                y_t = y_t.max(y_inf * 12.0 + ext);
            }
            let full = y_t >= lc * 12.0 - 2.0;
            base_bar_top = if full { lc } else { y_t / 12.0 };
            b.add(
                Group::WallDetailing,
                "Cutoff of the soil-face base bars",
                vec![
                    aci("7.7.3.3", "Reinforcement extends d or 12d_b past the point where it is no longer required"),
                    aci("7.7.3.4", "Continuing reinforcement has embedment ℓ_d past the point where bars are cut off"),
                    aci("7.7.3.5", "Cutoff in a tension zone only if V_u ≤ ⅔φV_n at the cutoff (or other conditions)"),
                    aci("25.4.2.4", "ℓ_d = (3/40)(f_y/(λ√f′c))(ψ_t ψ_e ψ_s ψ_g / ((c_b + K_tr)/d_b)) d_b"),
                ],
                &say("φM_n,cont = 0.9 A_s,cont f_y (d − a/2) ;  y_req = highest y with M_u(y) > φM_n,cont ;  y_cut = max(y_req + max(d, 12d_b), ℓ_d)", &[("0.9", vl.phi_t)]),
                format!(
                    "full-height {} : A_s = {} in²/ft, d = {} in. → φM_n,cont = {} kip-ft/ft ;  y_req = {} ft ;  extension = max({}, 12 × {}) = {} in. ;  ℓ_d = {} in. (ψ_s = {}, (c_b+K_tr)/d_b = {}) ;  inflection at {} ft ;  V_u at cutoff = {} lb/ft vs ⅔φV_c = {} lb/ft",
                    w.vert_outside.label(), f3(as_cont), f2(d_cont), f2(phi_mn_cont / 12000.0), f2(y_req), f2(d_out), f3(db), f1(ext), f1(ld_b), if psi_s < 0.9 { "0.8" } else { "1.0" }, f2(conf), f2(y_inf), f0(vu_cut), f0(2.0 / 3.0 * vl.phi_v * vc_c)
                ),
                if full {
                    format!("{} base bars run the full height (the full-height bars alone are never enough below the top)", bb.label())
                } else {
                    format!("{} base bars stop {} ft ({} in.) above the top of footing{}", bb.label(), f2(base_bar_top), f1(y_t), if extended { ", past the inflection point because V_u at the first cutoff exceeds ⅔φV_n" } else if in_tension { ", in the tension zone with V_u ≤ ⅔φV_n" } else { "" })
                },
                None,
                "M_u(y) is the factored soil-face moment envelope with the base magnifier (upper bound), so the cutoff is conservative. A_s,cont is taken without axial load (conservative). The base bars are hooked into the footing; the full-height bars carry the soil face above the cutoff.",
            );
        }
        // The bars in tension at the base are hooked into the footing.
        let hooked = base_bars.unwrap_or(w.vert_outside);
        let hk = crate::cantilever::hook_for(inp, hooked);
        b.add(
            Group::Footing,
            "Development of the soil-face base bars into the footing (standard hook)",
            vec![aci("25.4.3.1", "ℓ_dh = (f_y ψ_e ψ_r ψ_o ψ_c / (55 λ √f′c)) d_b^1.5 ≥ 8d_b, 6 in."), aci("Table 25.4.3.2", "Modification factors for hooked bars")],
            "ℓ_dh = f_y ψ_e ψ_r ψ_o ψ_c d_b^1.5 / (55 √f′c) ;  available = h_f − bottom cover − d_b,footing",
            format!("{} : s = {} in. → ψ_r = {} ;  ψ_c = {} ;  available = {} − {} − {}", hooked.label(), f2(hk.s), f1(hk.psi_r), f3(hk.psi_c), f2(ft.thickness), f2(ft.cover), f3(ft.bars.bar.dia())),
            format!("ℓ_dh = {} in.{} ;  available = {} in.", f2(hk.ldh), if inp.own.ldh.is_some() { " (set by the engineer)" } else { "" }, f2(hk.avail)),
            check_le(hk.ldh, hk.avail, format!("ℓ_dh = {} ≤ {} in. available", f2(hk.ldh), f2(hk.avail))),
            "The fixing moment is real only if the bars in tension at the base are anchored in the footing. Hooks rest on the bottom mat and turn toward the interior.",
        );
    }

    // Service deflection: 11.8.4 for the simple span, 24.2.3 for the fixed base.
    let d_lim = lc * 12.0 / vl.deflection;
    let over = num(vl.deflection);
    if fixed {
        let (v_unit, y_defl, _) = beam.deflection_unit_ei();
        let d_gross = v_unit * 1728.0 / (ec * ig);
        let icr_span = icr_elastic(n_mod, as_in, d);
        let icr_base = icr_elastic(n_mod, as_out, d_out);
        let ie_span = ie_table(m_max * 12.0, mcr, ig, icr_span);
        let ie_base = ie_table(m_base * 12.0, mcr, ig, icr_base);
        let ie = 0.5 * (ie_span + ie_base);
        let ds = if ie > 0.0 {
            d_gross * ig / ie
        } else {
            f64::INFINITY
        };
        let ps = inp.service(LoadPlace::WallTop) + w.gamma_c * h / 12.0 * (lc - y_defl);
        b.add(
            Group::WallFlexure,
            "Service out-of-plane deflection",
            vec![
                aci("Table 24.2.3.5", "Effective moment of inertia I_e"),
                aci("24.2.3.6", "Continuous members: I_e may be the average of the positive and negative moment sections"),
                aci("11.8.1.1(e)", "Δ_s ≤ ℓc/150 (slender-wall limit, adopted here)"),
            ],
            "Δ_s = Δ_g × I_g / I_e ;  I_e = I_g for M_a ≤ ⅔M_cr, otherwise I_e = I_cr / [1 − (⅔M_cr/M_a)² (1 − I_cr/I_g)] ;  I_e = ½(I_e,span + I_e,base)",
            format!(
                "Δ_g = {} in. at {} ft above base (elastic, E_c I_g) ;  span: M_a = {}, I_cr = {}, I_e = {} ;  base: M_a = {}, I_cr = {}, I_e = {}  (kip-ft/ft, in⁴/ft) ;  ⅔M_cr = {} kip-ft/ft",
                f3(d_gross), f2(y_defl), f2(m_max / 1000.0), f1(icr_span), f1(ie_span), f2(m_base / 1000.0), f1(icr_base), f1(ie_base), f2(mcr / 18000.0)
            ),
            format!("I_e = {} in⁴/ft ;  Δ_s = {} in. ;  ℓc/{over} = {} in.", f1(ie), f3(ds), f3(d_lim)),
            check_le(ds, d_lim, format!("Δ_s = {} in. ≤ ℓc/{over} = {} in.", f3(ds), f3(d_lim))),
            &format!(
                "Full service soil pressure and surcharge (D + L + H). Δ_g is the largest deflection of the propped cantilever, found by integrating M/(E_c I_g) twice with zero slope and deflection at the base. I_cr is the elastic cracked transformed section, n = {}. The service P–Δ moment, P_s Δ_s = {} kip-ft/ft, is small and is not iterated. Table 11.8.4.1 is not used because it is derived for a simple span.",
                f2(n_mod),
                f3(ps * ds / 12000.0)
            ),
        );
    } else {
        let ps = inp.service(LoadPlace::WallTop) + w_wall_above;
        let msa = m_max * 12.0;
        let lc_in = lc * 12.0;
        // Use the service-level cracked section of the governing strength case.
        let d_cr = 5.0 * mcr * lc_in * lc_in / (48.0 * ec * ig);
        let d_n = 5.0 * g.mn * lc_in * lc_in / (48.0 * ec * g.icr);
        let defl = |ma: f64| -> f64 {
            if ma <= 2.0 / 3.0 * mcr {
                ma / mcr * d_cr
            } else {
                2.0 / 3.0 * d_cr
                    + (ma - 2.0 / 3.0 * mcr) / (g.mn - 2.0 / 3.0 * mcr) * (d_n - 2.0 / 3.0 * d_cr)
            }
        };
        let mut ma = msa;
        let mut ds = defl(ma);
        for _ in 0..50 {
            let next = msa + ps * ds;
            let nd = defl(next);
            if (nd - ds).abs() < 1e-7 {
                ma = next;
                ds = nd;
                break;
            }
            ma = next;
            ds = nd;
        }
        b.add(
            Group::WallFlexure,
            "Service out-of-plane deflection",
            vec![aci("Table 11.8.4.1", "Δ_s as a function of M_a"), aci("11.8.4.2", "M_a includes P–Δ, found by iteration"), aci("11.8.4.3", "Δ_cr = 5 M_cr ℓc²/(48 E_c I_g) ; Δ_n = 5 M_n ℓc²/(48 E_c I_cr)"), aci("11.8.1.1(e)", "Δ_s ≤ ℓc/150")],
            "M_a = M_sa + P_s Δ_s ;  Δ_s = (M_a/M_cr) Δ_cr  for M_a ≤ ⅔M_cr, otherwise Δ_s = ⅔Δ_cr + (M_a − ⅔M_cr)/(M_n − ⅔M_cr) × (Δ_n − ⅔Δ_cr)",
            format!("M_sa = {} kip-ft/ft ;  P_s = {} lb/ft ;  Δ_cr = {} in. ;  Δ_n = {} in. ;  ⅔M_cr = {} kip-ft/ft", f2(msa / 12000.0), f0(ps), f3(d_cr), f3(d_n), f2(mcr / 18000.0)),
            format!("M_a = {} kip-ft/ft ;  Δ_s = {} in. ;  ℓc/{over} = {} in.", f2(ma / 12000.0), f3(ds), f3(d_lim)),
            check_le(ds, d_lim, format!("Δ_s = {} in. ≤ ℓc/{over} = {} in.", f3(ds), f3(d_lim))),
            "Full service soil pressure, surcharge and axial load (D + L + H).",
        );
    }

    // ------------------------------------------------------------------ 5. Shear
    let lam_s = lambda_s(inp, d);
    let rho_w = as_in / (12.0 * d);
    let vc_stress = (8.0 * lam_s * rho_w.powf(1.0 / 3.0) * sqrt_fc).min(5.0 * sqrt_fc);
    let vc = vc_stress * 12.0 * d;
    let phi_v = vl.phi_v;
    let fh = fac(vl.h);
    // At the base of a fixed wall the tension steel is the soil-face layer.
    let (d_vb, as_vb) = if fixed { (d_out, as_out) } else { (d, as_in) };
    let lam_b = lambda_s(inp, d_vb);
    let rho_b = if d_vb > 0.0 {
        as_vb / (12.0 * d_vb)
    } else {
        0.0
    };
    let vc_b =
        (8.0 * lam_b * rho_b.powf(1.0 / 3.0) * sqrt_fc).min(5.0 * sqrt_fc) * 12.0 * d_vb.max(0.0);
    let yb = (d_vb.max(0.0) / 12.0).min(lc);
    let y_top_v = (lc - d / 12.0).max(0.0);
    let v_seis_base = if has_e { e_shear(yb).abs() } else { 0.0 };
    let v_seis_top = if has_e { e_shear(y_top_v).abs() } else { 0.0 };
    let vu_base = combos
        .iter()
        .map(|c| c.fh * beam.shear(yb).abs() + c.fe.abs() * v_seis_base)
        .fold(0.0f64, f64::max);
    let vu_top = combos
        .iter()
        .map(|c| c.fh * beam.shear(y_top_v).abs() + c.fe.abs() * v_seis_top)
        .fold(0.0f64, f64::max);
    b.add(
        Group::WallShear,
        "One-way shear strength of the wall",
        vec![aci("11.5.5.1", "Out-of-plane shear: V_n per 22.5"), aci("Table 22.5.5.1(c)", "V_c for A_v < A_v,min"), aci("22.5.5.1.3", "Size effect factor λ_s"), aci("22.5.5.1.1", "V_c ≤ 5 λ √f′c b_w d"), aci("Table 21.2.1", "φ = 0.75 for shear")],
        "λ_s = √(2/(1 + d/10)) ≤ 1 ;  ρ_w = A_s/(b_w d) ;  V_c = 8 λ_s λ ρ_w^(1/3) √f′c b_w d ≤ 5 λ √f′c b_w d",
        format!("λ_s = min(√(2/(1 + {}/10)), 1) ;  ρ_w = {}/(12 × {}) ;  V_c = 8 × {} × {}^(1/3) × √{} × 12 × {}{}", f2(d), f3(as_in), f2(d), f3(lam_s), f4(rho_w), f0(fc), f2(d), vl.lam()),
        format!("λ_s = {} ;  ρ_w = {} ;  V_c = {} lb/ft ;  φV_c = {} lb/ft", f3(lam_s), f4(rho_w), f0(vc), f0(phi_v * vc)),
        None,
        if fixed { "No shear reinforcement. The beneficial N_u/(6A_g) compression term is neglected (conservative). Values shown are for the interior-face bars; the base check below uses the soil-face bars, which are the tension steel there." } else { "No shear reinforcement. The beneficial N_u/(6A_g) compression term is neglected (conservative)." },
    );
    b.add(
        Group::WallShear,
        "Shear at d from the base",
        vec![aci("Table 5.3.1", "Load combinations: V_u = 1.6 V from H"), aci("5.3.8", "Load factor on lateral earth pressure"), aci("7.4.3.2", "Critical section at d from the face of support"), aci("11.5.1.1", "φV_n ≥ V_u")],
        &say("V_u = 1.6 × V(y = d)", &[("1.6", vl.h)]),
        if fixed {
            format!("V_u = {fh} × V({} ft) = {fh} × {} ;  soil-face bars: d_b = {} in., λ_s = {}, ρ_w = {}, V_c = {} lb/ft", f2(yb), f0(beam.shear(yb).abs()), f2(d_vb), f3(lam_b), f4(rho_b), f0(vc_b))
        } else {
            format!("V_u = {fh} × V({} ft) = {fh} × {}", f2(yb), f0(beam.shear(yb).abs()))
        },
        format!("V_u = {} lb/ft", f0(vu_base)),
        check_le(vu_base, phi_v * vc_b, format!("V_u = {} ≤ φV_c = {} lb/ft", f0(vu_base), f0(phi_v * vc_b))),
        if fixed { "Base fixity raises the base shear. V_c here is from Table 22.5.5.1(c) with the soil-face bars and their effective depth." } else { "" },
    );
    b.add(
        Group::WallShear,
        "Shear at d below the diaphragm",
        vec![
            aci("Table 5.3.1", "Load combinations: V_u = 1.6 V from H"), aci("5.3.8", "Load factor on lateral earth pressure"),
            aci("7.4.3.2", "Critical section at d from the face of support"),
            aci("11.5.1.1", "φV_n ≥ V_u"),
        ],
        &say("V_u = 1.6 × |V(y = ℓc − d)|", &[("1.6", vl.h)]),
        format!(
            "V_u = {fh} × {}",
            f0(beam.shear((lc - d / 12.0).max(0.0)).abs())
        ),
        format!("V_u = {} lb/ft", f0(vu_top)),
        check_le(
            vu_top,
            phi_v * vc,
            format!("V_u = {} ≤ φV_c = {} lb/ft", f0(vu_top), f0(phi_v * vc)),
        ),
        "",
    );

    // ------------------------------------------------------------------ 6. Detailing
    let rho_l_min = crate::own::rho_v(inp);
    let rho_l = if one { as_in } else { as_in + as_out } / ag;
    b.add(
        Group::WallDetailing,
        "Minimum vertical reinforcement",
        vec![aci(
            "Table 11.6.1",
            "Minimum reinforcement for walls with in-plane V_u ≤ 0.5φV_c",
        )],
        if one { "ρ_ℓ = A_s / (12 h) ≥ ρ_ℓ,min" } else { "ρ_ℓ = (A_s,inside + A_s,outside) / (12 h) ≥ ρ_ℓ,min" },
        if one { format!("ρ_ℓ = {} / (12 × {})", f3(as_in), f2(h)) } else { format!("ρ_ℓ = ({} + {}) / (12 × {})", f3(as_in), f3(as_out), f2(h)) },
        format!("ρ_ℓ = {} ;  ρ_ℓ,min = {}", f4(rho_l), f4(rho_l_min)),
        check_le(
            rho_l_min,
            rho_l,
            format!("ρ_ℓ = {} ≥ {}", f4(rho_l), f4(rho_l_min)),
        ),
        "0.0012 for No. 5 and smaller deformed bars with f_y ≥ 60 ksi, otherwise 0.0015.",
    );
    let rho_t_min = crate::own::rho_h(inp, w.horiz.bar);
    let as_h = crate::cantilever::horiz_layers(inp) * w.horiz.as_per_ft();
    let rho_t = as_h / ag;
    b.add(
        Group::WallDetailing,
        "Minimum horizontal reinforcement",
        vec![aci(
            "Table 11.6.1",
            "Minimum reinforcement for walls with in-plane V_u ≤ 0.5φV_c",
        )],
        if one { "ρ_t = A_s,horiz / (12 h) ≥ ρ_t,min   (one layer)" } else { "ρ_t = 2 A_s,horiz / (12 h) ≥ ρ_t,min   (bars each face)" },
        if one { format!("ρ_t = {} / (12 × {})", f3(w.horiz.as_per_ft()), f2(h)) } else { format!("ρ_t = 2 × {} / (12 × {})", f3(w.horiz.as_per_ft()), f2(h)) },
        format!("ρ_t = {} ;  ρ_t,min = {}", f4(rho_t), f4(rho_t_min)),
        check_le(
            rho_t_min,
            rho_t,
            format!("ρ_t = {} ≥ {}", f4(rho_t), f4(rho_t_min)),
        ),
        "0.0020 for No. 5 and smaller deformed bars with f_y ≥ 60 ksi, otherwise 0.0025.",
    );
    let s_max = crate::own::s_wall(inp);
    let s_used = w
        .vert_inside
        .spacing
        .max(w.vert_outside.spacing)
        .max(w.horiz.spacing);
    b.add(
        Group::WallDetailing,
        "Maximum bar spacing",
        vec![
            aci(
                "11.7.2.1",
                "Longitudinal bar spacing ≤ lesser of 3h and 18 in.",
            ),
            aci(
                "11.7.3.1",
                "Transverse bar spacing ≤ lesser of 3h and 18 in.",
            ),
        ],
        if inp.own.s_wall.is_some() { "s ≤ s_max (set by the engineer)" } else { "s ≤ min(3h, 18 in.)" },
        if inp.own.s_wall.is_some() {
            format!("largest spacing used = {} in.", f2(s_used))
        } else {
            format!("s_max = min(3 × {}, 18) ;  largest spacing used = {} in.", f2(h), f2(s_used))
        },
        format!("s_max = {} in.", f2(s_max)),
        check_le(
            s_used,
            s_max,
            format!("s = {} in. ≤ {} in.", f2(s_used), f2(s_max)),
        ),
        "",
    );
    b.add(
        Group::WallDetailing,
        "Concrete cover, soil face",
        vec![aci("Table 20.5.1.3.1", "Specified cover: exposed to weather or in contact with ground")],
        &crate::cantilever::cover_eq(inp, "cover ≥ 2 in. for No. 6 and larger, 1½ in. for No. 5 and smaller (formed surface against backfill)"),
        format!("{} bars, cover provided = {} in.", w.vert_outside.bar.label(), f2(w.cover_outside)),
        String::new(),
        {
            let req = crate::own::face_cover(inp, w.vert_outside.bar);
            check_le(req, w.cover_outside, format!("cover {} in. ≥ {} in.", f2(w.cover_outside), f2(req)))
        },
        "If the wall is cast directly against earth (no form), 3 in. is required.",
    );
    b.add(
        Group::WallDetailing,
        "Two layers of reinforcement",
        vec![aci(
            "11.7.2.3",
            "Walls thicker than 10 in. need two layers, except single-story basement walls",
        )],
        "h > 10 in. → distributed reinforcement in two layers",
        format!("h = {} in. ;  {}", f2(h), if one { "one curtain at mid-thickness" } else { "vertical bars provided at both faces" }),
        String::new(),
        if one {
            check_bool(h <= 10.0 + 1e-9, if h <= 10.0 + 1e-9 { "one layer is enough for a wall of 10 in. or less".into() } else { "a wall thicker than 10 in. needs two layers".into() })
        } else {
            check_bool(true, "two layers provided".into())
        },
        if one { "The code exempts single-story basement walls from two layers at any thickness. The sheet does not know how many stories the wall serves, so it holds one curtain to 10 in." } else { "" },
    );
    b.add(
        Group::WallDetailing,
        "Minimum wall thickness",
        vec![aci(
            "11.3.1.1",
            "Exterior basement and foundation walls: h ≥ 7.5 in.",
        )],
        &(if vl.h_min == MIN_WALL_THICKNESS { "h ≥ 7½ in.".to_string() } else { format!("h ≥ {} in.", num(vl.h_min)) }),
        format!("h = {} in.", f2(h)),
        String::new(),
        check_le(
            vl.h_min,
            h,
            format!("h = {} in. ≥ {} in.", f2(h), f2(vl.h_min)),
        ),
        "",
    );

    crate::empirical::step(&mut b, as_entered);

    // ------------------------------------------------------------------ 7. Footing
    let bw = ft.width;
    let tf = ft.thickness;
    let fs = footing_service(inp, m_base);
    let (heel, toe, geometry_ok) = (fs.heel, fs.toe, fs.geometry_ok);
    if !geometry_ok {
        warnings.push("Footing is narrower than the wall plus the soil-side projection. Increase the footing width.".into());
    }
    let items = &fs.items;
    let (vs, xbar, e, brg) = (fs.vs, fs.xbar, fs.e, fs.brg);
    let q_heel = brg.q(0.0);
    let q_toe = brg.q(bw);
    let mut listing = items
        .iter()
        .filter(|(_, f, _, kind)| *f != 0.0 && fs.service.of(*kind) != 0.0)
        .map(|(l, f, x, _)| format!("{} = {} lb/ft at x = {} ft", l, f0(*f), f2(*x)))
        .collect::<Vec<_>>()
        .join(" ;  ");
    if fixed {
        listing.push_str(&format!(
            " ;  Wall base moment M_b = {} lb-ft/ft (turning the footing toward the interior)",
            f0(m_base)
        ));
    }
    let moment_note = if fixed {
        "The wall base is fixed, so the service fixing moment M_b enters the footing and moves the resultant toward the interior edge. The footing must resist it without rotating for the fixed-base analysis to hold; if this bearing check fails, widen the footing (a longer soil-side projection on a gross basis adds resisting weight) or treat the base as pinned. The horizontal base reaction is carried by the slab-on-grade at the top of footing and adds no overturning."
    } else {
        "The wall base is pinned, so no wall moment enters the footing; the horizontal base reaction is carried by the slab-on-grade at the top of footing and adds no overturning."
    };
    b.add(
        Group::Footing,
        "Service vertical loads and eccentricity",
        vec![bowles("§8-10", "Eccentrically loaded spread footings"), bowles("§8-12", "Wall footings and footings for residential construction"), aci("13.3.1.1", "Base area from unfactored loads and permissible bearing pressure")],
        if fixed { "ΣV ;  x̄ = [Σ(V x) + M_b]/ΣV ;  e = B/2 − x̄   (x from the soil-side edge of footing)" } else { "ΣV ;  x̄ = Σ(V x)/ΣV ;  e = B/2 − x̄   (x from the soil-side edge of footing)" },
        listing,
        format!(
            "ΣV = {} lb/ft ;  x̄ = {} ft ;  e = {} ft ({})   [service: {}]",
            f0(vs),
            f3(xbar),
            f3(e.abs()),
            if e > 1e-6 { "toward the soil side" } else if e < -1e-6 { "toward the interior" } else { "concentric" },
            fs.service_name
        ),
        None,
        &if ft.gross_bearing {
            format!("Gross basis: backfill and surcharge over the soil-side projection are applied as load. {moment_note} Slab and interior fill weight are neglected.")
        } else {
            format!("Net basis: backfill and surcharge over the soil-side projection are treated as overburden (taken as zero here) and q_a is read as a net allowable pressure; confirm that with the geotechnical report. {moment_note} Slab and interior fill weight are neglected.")
        },
    );
    let kern = bw / 6.0;
    b.add(
        Group::Footing,
        "Soil bearing pressure",
        vec![bowles("§8-10", "Eccentrically loaded spread footings (q = V/A (1 ± 6e/B))"), bowles("§12-11", "Allowable bearing capacity (retaining walls)"), aci("13.3.1.1", "Bearing pressure not to exceed permissible value")],
        if brg.full_contact() { "q = (ΣV/B)(1 ± 6e/B)   for e ≤ B/6" } else { "q_max = 2ΣV / [3(B/2 − e)]   for e > B/6 (partial contact)" },
        if brg.off_footing() {
            format!("e = {} ft ≥ B/2 = {} ft: the resultant falls outside the footing", f3(e.abs()), f3(bw / 2.0))
        } else if brg.full_contact() {
            format!("q = ({}/{})(1 ± 6 × {}/{}) ;  B/6 = {} ft", f0(vs), f2(bw), f3(e.abs()), f2(bw), f3(kern))
        } else {
            format!("q_max = 2 × {} / [3({}/2 − {})] ;  B/6 = {} ft", f0(vs), f2(bw), f3(e.abs()), f3(kern))
        },
        if brg.off_footing() {
            format!("No bearing pressure distribution can balance the loads ;  q_a = {} psf ({})", f0(s.q_allow), s.source_of(SoilValue::QAllow).tag())
        } else {
            format!("q at soil-side edge = {} psf ;  q at interior edge = {} psf ;  q_a = {} psf ({})", f0(q_heel), f0(q_toe), f0(s.q_allow), s.source_of(SoilValue::QAllow).tag())
        },
        if brg.off_footing() {
            check_bool(false, "resultant outside the footing: the footing cannot resist the applied moment".into())
        } else {
            check_le(brg.q_max(), s.q_allow, format!("q_max = {} ≤ q_a = {} psf{}", f0(brg.q_max()), f0(s.q_allow), if brg.full_contact() { "" } else { " (resultant outside middle third)" }))
        },
        "Allowable bearing is compared with service (unfactored) pressure. Settlement is not evaluated.",
    );
    if brg.off_footing() {
        warnings.push(if fixed {
            "The service resultant falls outside the footing: this footing cannot develop the fixed-base moment. Enlarge the footing or treat the base as pinned.".to_string()
        } else {
            "The service resultant falls outside the footing. Re-proportion the footing.".to_string()
        });
    } else if e.abs() > fs.e_limit + 1e-12 {
        warnings.push(say("Footing resultant falls outside the middle third (e > B/6). Re-proportion the footing.", &[("6", vl.e_div)]));
    }

    // Strength design of the footing.
    let fst = footing_strength(inp, &fs, fixed);
    let fcap = footing_capacity(inp);
    let (d_f, as_f) = (fcap.d_f, fcap.as_f);
    let fcombos = &fst.combos;
    let fres = &fst.res;
    let fi = fst.governing();
    let any_off = fst.any_off();
    let off_names = fcombos
        .iter()
        .zip(fres)
        .filter(|(_, r)| r.off)
        .map(|(c, _)| c.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let vu_toe = fst.vu_toe();
    let fr_ = &fres[fi];
    let fcb = &fcombos[fi];
    b.add(
        Group::Footing,
        "Factored bearing pressure",
        vec![aci("Table 5.3.1", &format!("{}, load combinations", fcb.loc)), aci("13.2.6.1", "Foundations designed for factored loads and induced reactions")],
        "q_u = (ΣV_u/B)(1 ± 6e_u/B)",
        format!("Governing combination {}", fcb.name),
        if fr_.off { "No factored bearing distribution: the resultant falls outside the footing".to_string() } else { format!("q_u at soil-side edge = {} psf ;  q_u at interior edge = {} psf", f0(fr_.qu0), f0(fr_.qub)) },
        if any_off { check_bool(false, format!("factored resultant outside the footing for {off_names}")) } else if fixed { check_bool(true, "factored resultant within the footing for every combination".into()) } else { None },
        if fixed { say("Soil weight on the footing is treated as dead load. The factored wall base moment 1.6 M_b is included in every combination; the one giving the largest interior-projection moment is shown.", &[("1.6", vl.h)]) } else { "Soil weight on the footing is treated as dead load.".to_string() },
    );
    let (phi_f, mn_f) = (fcap.phi, fcap.mn);
    b.add(
        Group::Footing,
        "Flexure in the interior projection",
        vec![aci("Table 13.2.7.1", "Critical section for M_u at face of concrete wall"), aci("13.3.2.1", "One-way shallow foundations designed per Chapters 7 and 9"), aci("22.2.2.4.1", "Equivalent rectangular stress block"), aci("Table 21.2.2", "φ for flexure")],
        "M_u = ∫ q_u(x)(x − x_face) dx − γ_D w_ftg a²/2 ;  φM_n = φ A_s f_y (d − a/2)",
        format!("projection a = {} ft ;  d = {} − {} − {}/2 = {} in. ;  A_s = {} in²/ft ({}, bottom)", f2(toe), f2(tf), f2(ft.cover), f3(ft.bars.bar.dia()), f2(d_f), f3(as_f), ft.bars.label()),
        format!("M_u = {} kip-ft/ft ;  φM_n = {} × {} = {} kip-ft/ft", f2(fr_.mu_toe / 1000.0), f2(phi_f), f2(mn_f / 12000.0), f2(phi_f * mn_f / 12000.0)),
        if any_off { check_bool(false, "not evaluated: factored resultant outside the footing".into()) } else { check_le(fr_.mu_toe * 12.0, phi_f * mn_f, format!("M_u = {} ≤ φM_n = {} kip-ft/ft", f2(fr_.mu_toe / 1000.0), f2(phi_f * mn_f / 12000.0))) },
        if fixed { "Upward factored bearing pressure less factored footing self-weight. Tension at the bottom. The wall's soil-face bars must be developed into the footing to transfer M_b; that joint detail is not calculated here." } else { "Upward factored bearing pressure less factored footing self-weight. Tension at the bottom." },
    );
    let (rho_f, vc_f) = (fcap.rho, fcap.vc);
    b.add(
        Group::Footing,
        "One-way shear in the interior projection",
        vec![aci("13.2.7.2", "Critical section for one-way shear located per 7.4.3 (d from face of wall)"), aci("Table 22.5.5.1(c)", "V_c for A_v < A_v,min"), aci("13.2.6.2", "λ_s may be neglected for one-way shallow foundations"), aci("Table 21.2.1", "φ = 0.75 for shear")],
        "V_u = ∫ q_u dx − γ_D w_ftg (a − d)  beyond d from the wall face ;  V_c = 8 λ ρ_w^(1/3) √f′c b_w d ≤ 5 λ √f′c b_w d",
        format!("ρ_w = {}/(12 × {}) = {} ;  V_c = 8 × {}^(1/3) × √{} × 12 × {}{}", f3(as_f), f2(d_f), f4(rho_f), f4(rho_f), f0(fc), f2(d_f), vl.lam()),
        format!("V_u = {} lb/ft ;  φV_c = {} × {} = {} lb/ft", f0(vu_toe), num(vl.phi_v), f0(vc_f), f0(vl.phi_v * vc_f)),
        if any_off { check_bool(false, "not evaluated: factored resultant outside the footing".into()) } else { check_le(vu_toe, vl.phi_v * vc_f, format!("V_u = {} ≤ φV_c = {} lb/ft", f0(vu_toe), f0(vl.phi_v * vc_f))) },
        if toe * 12.0 <= d_f { "The critical section falls outside the footing, so V_u = 0." } else { "" },
    );
    if heel > 1e-6 {
        let worst = fst.heel_worst();
        let (sm, phi_mn_plain) = (fcap.sm, fcap.phi_mn_plain);
        if worst >= 0.0 {
            b.add(
                Group::Footing,
                "Flexure in the soil-side projection",
                vec![aci(
                    "Table 13.2.7.1",
                    "Critical section for M_u at face of concrete wall",
                )],
                "M_u = ∫ q_u(x)(a_h − x) dx − (γ_D w_ftg + γ_D γ Hₛ + Σ γ_i q_i) a_h²/2",
                format!("projection a_h = {} ft", f2(heel)),
                format!("M_u = {} kip-ft/ft (bottom tension)", f2(worst / 1000.0)),
                if any_off {
                    check_bool(
                        false,
                        "not evaluated: factored resultant outside the footing".into(),
                    )
                } else {
                    check_le(
                        worst * 12.0,
                        phi_f * mn_f,
                        format!(
                            "M_u = {} ≤ φM_n = {} kip-ft/ft",
                            f2(worst / 1000.0),
                            f2(phi_f * mn_f / 12000.0)
                        ),
                    )
                },
                "Same bottom bars as the interior projection.",
            );
        } else {
            b.add(
                Group::Footing,
                "Flexure in the soil-side projection",
                vec![aci("Table 13.2.7.1", "Critical section for M_u at face of concrete wall"), aci("14.5.2.1(a)", "Plain concrete M_n = 5 λ √f′c S_m"), aci("Table 21.2.1", "φ = 0.60 for plain concrete")],
                &say("M_u = ∫ q_u(x)(a_h − x) dx − (γ_D w_ftg + γ_D γ Hₛ + Σ γ_i q_i) a_h²/2 ;  φM_n = 0.60 × 5 √f′c S_m", &[("0.60", vl.phi_p)]),
                format!("projection a_h = {} ft ;  S_m = 12 × {}²/6 = {} in³/ft", f2(heel), f2(tf), f0(sm)),
                format!("M_u = {} kip-ft/ft (top tension) ;  φM_n,plain = {} kip-ft/ft", f2(worst.abs() / 1000.0), f2(phi_mn_plain / 12000.0)),
                if any_off { check_bool(false, "not evaluated: factored resultant outside the footing".into()) } else { check_le(worst.abs() * 12.0, phi_mn_plain, format!("|M_u| = {} ≤ φM_n,plain = {} kip-ft/ft", f2(worst.abs() / 1000.0), f2(phi_mn_plain / 12000.0))) },
                "The backfill weight on this projection exceeds the bearing pressure, so the top is in tension. With no top bars, it is checked as plain concrete; add top bars if this fails.",
            );
        }
    }
    let as_min_f = fcap.as_min;
    let rho_f_min = crate::own::rho_f(inp);
    b.add(
        Group::Footing,
        "Footing minimum reinforcement and depth",
        vec![
            aci("7.6.1.1", "A_s,min = 0.0018 A_g for one-way slabs/footings"),
            aci(
                "13.3.1.2",
                "Depth so that d of bottom reinforcement ≥ 6 in.",
            ),
            aci(
                "Table 20.5.1.3.1",
                "3 in. cover for concrete cast against earth",
            ),
        ],
        &say("A_s,min = 0.0018 × 12 × h_f ;  d ≥ 6 in. ;  cover ≥ 3 in.", &[("0.0018", rho_f_min), ("6", vl.d_min), ("3", vl.cover_ground)]),
        format!(
            "A_s,min = {} × 12 × {} ;  A_s = {} in²/ft ;  d = {} in. ;  cover = {} in.",
            num(rho_f_min),
            f2(tf),
            f3(as_f),
            f2(d_f),
            f2(ft.cover)
        ),
        format!("A_s,min = {} in²/ft", f3(as_min_f)),
        {
            let ok = as_f >= as_min_f && d_f >= vl.d_min && ft.cover >= vl.cover_ground;
            let mut parts = vec![];
            parts.push(if as_f >= as_min_f {
                "A_s ≥ A_s,min".to_string()
            } else {
                format!("A_s {} < A_s,min {}", f3(as_f), f3(as_min_f))
            });
            parts.push(if d_f >= vl.d_min {
                format!("d ≥ {} in.", num(vl.d_min))
            } else {
                format!("d = {} in. < {} in.", f2(d_f), num(vl.d_min))
            });
            parts.push(if ft.cover >= vl.cover_ground {
                format!("cover ≥ {} in.", num(vl.cover_ground))
            } else {
                format!("cover < {} in.", num(vl.cover_ground))
            });
            check_bool(ok, parts.join("; "))
        },
        "",
    );
    let (proj_soil, proj_int) = projections(inp);
    let b_min = vl.min_width(h);
    b.add(
        Group::Footing,
        "Footing proportions",
        vec![bowles("§8-12", "Wall footings and footings for residential construction"), aci("13.3.1.2", "Depth of footing above bottom reinforcement ≥ 6 in.")],
        &format!("B ≥ max(h + 2 × {p} in., {} in.) ;  each projection past the wall face ≥ {p} in. ;  h_f ≥ {} in.", num(vl.b_min), num(vl.hf_min), p = num(vl.proj_min)),
        format!("B = {} in. ;  projections: soil side {} in., interior {} in. ;  h_f = {} in.", f1(bw * 12.0), f1(proj_soil), f1(proj_int), f1(tf)),
        format!("B_min = {} in.", f1(b_min)),
        {
            let mut parts = vec![];
            parts.push(if bw * 12.0 >= b_min - 1e-9 { format!("B ≥ {} in.", f1(b_min)) } else { format!("B = {} in. < {} in.", f1(bw * 12.0), f1(b_min)) });
            let pmin = proj_soil.min(proj_int);
            parts.push(if pmin >= vl.proj_min - 1e-9 { format!("projections ≥ {} in.", num(vl.proj_min)) } else { format!("projection {} in. < {} in.", f1(pmin), num(vl.proj_min)) });
            parts.push(if tf >= vl.hf_min - 1e-9 { format!("h_f ≥ {} in.", num(vl.hf_min)) } else { format!("h_f = {} in. < {} in.", f1(tf), num(vl.hf_min)) });
            check_bool(proportions_ok(inp), parts.join("; "))
        },
        "Practical minimums for a reinforced wall footing, not code limits: they give room to set the wall dowels and the forms, and keep the footing from being governed by construction tolerance. 10 in. also gives d ≥ 6 in. with 3 in. cover.",
    );
    let (as_long, as_long_req) = long_steel(inp);
    b.add(
        Group::Footing,
        "Footing longitudinal reinforcement",
        vec![aci("24.4.3.2", "Shrinkage and temperature reinforcement ≥ 0.0018 A_g"), aci("13.3.2.1", "One-way shallow foundations designed per Chapters 7 and 9")],
        &format!("n A_b ≥ {} B h_f", num(vl.rho_long)),
        format!("{} {} : n A_b = {} × {} ;  {} × {} × {}", ft.long_count, ft.long_bar.label(), ft.long_count, f2(ft.long_bar.area()), num(vl.rho_long), f1(bw * 12.0), f1(tf)),
        format!("n A_b = {} in² ;  required = {} in²", f3(as_long), f3(as_long_req)),
        check_le(as_long_req, as_long, format!("n A_b = {} ≥ {} in²", f3(as_long), f3(as_long_req))),
        "Bars run along the wall, parallel to its length, and control shrinkage and temperature cracking in that direction.",
    );

    // Diagram samples.
    let n = 120;
    let diagram = (0..=n)
        .map(|i| {
            let y = lc * i as f64 / n as f64;
            (y, beam.shear(y), beam.moment(y))
        })
        .collect();

    // On a gross basis the soil over the soil-side projection is footing
    // load. If that overburden alone reaches q_a, extending the projection
    // only adds pressure, and the search can only centre the load by
    // widening the interior side and thickening the footing.
    let overburden = s.gamma * hs + inp.service(LoadPlace::Backfill);
    if ft.gross_bearing && overburden >= s.q_allow {
        warnings.push(format!(
            "Gross bearing basis: the soil and surcharge over the soil-side projection alone press γHₛ + q = {} psf, at or above qₐ = {} psf, so the footing can only spread the wall load toward the interior and grows wide and thick to keep the resultant in the middle third. qₐ from a geotechnical report is usually net of the overburden: use a net bearing basis unless the report says the value is gross.",
            f0(overburden),
            f0(s.q_allow)
        ));
    }
    let all_ok = geometry_ok
        && b.steps
            .iter()
            .all(|s| s.check.as_ref().map(|c| c.ok).unwrap_or(true));
    Results {
        steps: b.steps,
        warnings,
        k,
        p_soil,
        p_sur: kq,
        r_top: beam.r_top,
        r_bot: beam.r_bot,
        fixed,
        m_base,
        y_max: y0,
        m_max,
        diagram,
        q_heel,
        q_toe,
        d_wall: d,
        all_ok,
        kind: WallType::Propped,
        cant: None,
        delta_pah,
        delta_arm,
        mu_span: g.mu / 12.0,
        magnifier: if g.denom > 0.0 {
            1.0 / g.denom
        } else {
            f64::INFINITY
        },
        base_bar_top,
        r_top_e: if has_e { e_earth.r_top + e_wall.r_top } else { 0.0 },
        r_bot_e: if has_e { e_earth.r_bot + e_wall.r_bot } else { 0.0 },
        flex: combos
            .iter()
            .zip(&flex)
            .map(|(c, f)| FlexRow {
                combo: c.name.clone(),
                pu: f.pu,
                mua: f.mua / 12000.0,
                delta: if f.denom > 0.0 { 1.0 / f.denom } else { f64::INFINITY },
                mu: f.mu / 12000.0,
                phi_mn: f.phi * f.mn / 12000.0,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::SoilSources;

    fn step<'a>(r: &'a Results, title: &str) -> &'a Step {
        r.steps
            .iter()
            .find(|s| s.title == title)
            .unwrap_or_else(|| panic!("no step {title}"))
    }

    /// Hand check of the project sketch: 18 ft wall, silty sand, 40 psf surcharge.
    #[test]
    fn sketch_wall_statics() {
        let r = analyze(&Inputs::default());
        // K0 = 1 - sin 30 = 0.5
        assert!((r.k - 0.5).abs() < 1e-12);
        // p = 0.5*120*18 = 1080 psf ; surcharge 0.5*40 = 20 psf
        assert!((r.p_soil - 1080.0).abs() < 1e-9);
        assert!((r.p_sur - 20.0).abs() < 1e-9);
        // Ps = 9720, Pq = 360 ; Rtop = 9720/3 + 360/2 = 3420 ; Rbase = 6660
        assert!((r.r_top - 3420.0).abs() < 1e-6);
        assert!((r.r_bot - 6660.0).abs() < 1e-6);
        // Equilibrium and end conditions.
        let last = r.diagram.last().unwrap();
        assert!(
            last.2.abs() < 1e-6,
            "moment at top must be zero, got {}",
            last.2
        );
        assert!((last.1 + 3420.0).abs() < 1e-6);
        // Max moment: solve 30y^2 - 1100y + 6660 = 0 -> y = 7.6504 ft
        assert!((r.y_max - 7.6504).abs() < 1e-3, "y0 = {}", r.y_max);
        // M = 6660y - 10y^2 - 60(9y^2 - y^3/6) at y0
        let y = r.y_max;
        let m = 6660.0 * y - 10.0 * y * y - 60.0 * (9.0 * y * y - y * y * y / 6.0);
        assert!((r.m_max - m).abs() < 1e-6);
        assert!((r.m_max - 23235.0).abs() < 30.0, "Mmax = {}", r.m_max);
    }

    /// Pure triangular load must match the textbook 0.1283 W L at 0.4226 L from the base.
    #[test]
    fn triangular_closed_form() {
        let mut i = Inputs::default();
        i.loads.lines.retain(|l| l.place != LoadPlace::Backfill);
        let r = analyze(&i);
        let wtot = 0.5 * 0.5 * 120.0 * 18.0 * 18.0;
        assert!((r.m_max - 0.128300 * wtot * 18.0).abs() / r.m_max < 1e-4);
        assert!((r.y_max / 18.0 - (1.0 - 1.0 / 3f64.sqrt())).abs() < 1e-9);
    }

    #[test]
    fn numeric_integration_matches_closed_form() {
        // Integrate the pressure numerically and compare the moment diagram.
        let beam = Beam::new(14.0, 11.0, 55.0, 35.0, false);
        let n = 20000;
        let y_chk = 6.3;
        let mut m = beam.r_bot * y_chk;
        let dy = y_chk / n as f64;
        for i in 0..n {
            let y = (i as f64 + 0.5) * dy;
            let p = if y <= beam.hs {
                beam.kq + beam.kg * (beam.hs - y)
            } else {
                0.0
            };
            m -= p * dy * (y_chk - y);
        }
        assert!(
            (m - beam.moment(y_chk)).abs() < 0.5,
            "{} vs {}",
            m,
            beam.moment(y_chk)
        );
        // Above the backfill the moment is linear to zero at the top.
        assert!((beam.moment(12.5) - beam.r_top * 1.5).abs() < 1e-9);
        assert!(beam.moment(14.0).abs() < 1e-9);
        // Continuity at the top of backfill.
        assert!((beam.moment(11.0 - 1e-9) - beam.moment(11.0 + 1e-9)).abs() < 1e-3);
    }

    fn fixed_inputs() -> Inputs {
        let mut i = Inputs::default();
        i.wall.base = BaseFixity::Fixed;
        i
    }

    /// Propped cantilever, backfill to the top: M_b = K γ L³/15 + K q L²/8.
    #[test]
    fn fixed_base_closed_form() {
        let r = analyze(&fixed_inputs());
        assert!(r.fixed);
        // 0.5*120*18^3/15 + 0.5*40*18^2/8 = 23,328 + 810
        assert!((r.m_base - 24138.0).abs() < 1e-6, "M_b = {}", r.m_base);
        // R_top = (9720*6 + 360*9 - 24138)/18 = 2079 ; R_base = 10080 - 2079
        assert!((r.r_top - 2079.0).abs() < 1e-6);
        assert!((r.r_bot - 8001.0).abs() < 1e-6);
        let first = r.diagram.first().unwrap();
        let last = r.diagram.last().unwrap();
        assert!(
            (first.2 + 24138.0).abs() < 1e-6,
            "moment at base must be -M_b"
        );
        assert!(
            last.2.abs() < 1e-6,
            "moment at top must be zero, got {}",
            last.2
        );
        // Fixity lowers the span moment below the simple-span value.
        let pinned = analyze(&Inputs::default());
        assert!(r.m_max > 0.0 && r.m_max < pinned.m_max);
        assert_eq!(pinned.m_base, 0.0);
        assert!(!pinned.fixed);
    }

    /// Uniform load only: textbook wL²/8 at the base, 3wL/8 at the prop, 9wL²/128 in the span.
    #[test]
    fn fixed_base_uniform_load() {
        let b = Beam::new(12.0, 12.0, 0.0, 100.0, true);
        assert!((b.m_base - 100.0 * 144.0 / 8.0).abs() < 1e-9);
        assert!((b.r_top - 3.0 * 100.0 * 12.0 / 8.0).abs() < 1e-9);
        let y0 = b.y_zero();
        assert!((y0 - 5.0 * 12.0 / 8.0).abs() < 1e-9);
        assert!((b.moment(y0) - 9.0 * 100.0 * 144.0 / 128.0).abs() < 1e-6);
        // Largest deflection wL⁴/(185 EI) (184.6 exactly).
        let (v, _, _) = b.deflection_unit_ei();
        assert!(
            (v - 100.0 * 12f64.powi(4) / 184.6).abs() / v < 2e-3,
            "v = {v}"
        );
    }

    /// Independent check of M_b for partial-height backfill: with the fixing
    /// moment applied, integrating the curvature from a base with zero slope
    /// and zero deflection must return to zero at the prop.
    #[test]
    fn fixed_base_compatibility_partial_backfill() {
        for (l, hs, kg, kq) in [
            (14.0, 11.0, 55.0, 35.0),
            (18.0, 6.0, 60.0, 0.0),
            (10.0, 10.0, 45.0, 20.0),
        ] {
            let b = Beam::new(l, hs, kg, kq, true);
            let (vmax, _, closure) = b.deflection_unit_ei();
            assert!(
                closure / vmax < 1e-5,
                "closure {closure} vs {vmax} for L={l}, Hs={hs}"
            );
            assert!(b.r_top >= 0.0 && b.moment(l).abs() < 1e-6);
            assert!((b.moment(hs - 1e-9) - b.moment(hs + 1e-9)).abs() < 1e-3);
        }
        // Simple span: 5wL⁴/384 at midheight.
        let b = Beam::new(12.0, 12.0, 0.0, 100.0, false);
        let (v, y, _) = b.deflection_unit_ei();
        assert!((v - 5.0 * 100.0 * 12f64.powi(4) / 384.0).abs() / v < 1e-5);
        assert!((y - 6.0).abs() < 0.01);
    }

    /// The fixing moment must reach the footing, and the base is checked with the soil-face bars.
    #[test]
    fn fixed_base_reaches_footing_and_base_section() {
        let r = analyze(&fixed_inputs());
        // The 3 ft sketch footing cannot hold 24 kip-ft/ft: e = M_b/ΣV is far outside it.
        let brg = step(&r, "Soil bearing pressure");
        assert!(!brg.check.as_ref().unwrap().ok);
        assert!(!r.all_ok);
        // #5 @ 12 on the soil face is not enough for 1.6 M_b.
        assert!(
            !step(&r, "Design flexural strength at the base")
                .check
                .as_ref()
                .unwrap()
                .ok
        );
        for s in &r.steps {
            assert!(!s.refs.is_empty(), "step {} has no reference", s.title);
            assert!(
                !s.result.contains("NaN") && !s.subst.contains("NaN"),
                "NaN in {}",
                s.title
            );
        }
        // A cantilever-type footing on a gross basis brings the resultant back inside.
        let mut i = fixed_inputs();
        i.footing.width = 11.0;
        i.footing.heel = 84.0;
        i.footing.thickness = 24.0;
        i.footing.gross_bearing = true;
        let r = analyze(&i);
        // ΣV = 516+480+2700+3300+15120+280 = 22,396 ; ΣVx + M_b = 123,915 -> x̄ = 5.533
        let s = step(&r, "Service vertical loads and eccentricity");
        assert!(
            s.result.contains("ΣV = 22,396") && s.result.contains("x̄ = 5.533"),
            "{}",
            s.result
        );
    }

    /// Designs saved before the option existed have no `base` key and stay pinned.
    #[test]
    fn missing_base_field_defaults_to_pinned() {
        let mut v = serde_json::to_value(Inputs::default()).unwrap();
        v["wall"].as_object_mut().unwrap().remove("base").unwrap();
        let i: Inputs = serde_json::from_value(v).unwrap();
        assert_eq!(i.wall.base, BaseFixity::Pinned);
        assert_eq!(i, Inputs::default());
    }

    #[test]
    fn bearing_pressure_resultant() {
        let b = Bearing {
            b: 4.0,
            v: 5000.0,
            e: 0.4,
        };
        let (f, m) = b.integrate(0.0, 4.0, 0.0);
        assert!((f - 5000.0).abs() < 1.0);
        assert!((m / f - (2.0 - 0.4)).abs() < 1e-3);
        // Outside the kern.
        let b = Bearing {
            b: 4.0,
            v: 5000.0,
            e: 1.0,
        };
        let (f, m) = b.integrate(0.0, 4.0, 0.0);
        assert!((f - 5000.0).abs() < 2.0);
        assert!((m / f - 1.0).abs() < 2e-3);
        assert!((b.q_max() - 2.0 * 5000.0 / 3.0).abs() < 1e-6);
    }

    #[test]
    fn flexure_hand_check() {
        let r = analyze(&Inputs::default());
        // d = 12 - 1.5 - 0.875/2 = 10.0625
        assert!((r.d_wall - 10.0625).abs() < 1e-9);
        let s = step(&r, "Design flexural strength");
        assert!(s.check.as_ref().unwrap().ok, "{}", s.result);
        assert!(
            r.all_ok,
            "default design should pass: {:?}",
            r.steps
                .iter()
                .filter(|s| s.check.as_ref().map(|c| !c.ok).unwrap_or(false))
                .map(|s| (&s.title, &s.result))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn practical_minimums_are_checked() {
        let ok = |i: &Inputs, title: &str| step(&analyze(i), title).check.as_ref().unwrap().ok;
        let d = Inputs::default();
        for title in [
            "Minimum wall thickness",
            "Footing proportions",
            "Footing longitudinal reinforcement",
        ] {
            assert!(ok(&d, title), "{title} should pass for the sketch");
        }
        let mut narrow = d.clone();
        narrow.footing.width = 1.0;
        narrow.footing.heel = 0.0;
        assert!(!ok(&narrow, "Footing proportions"));
        let mut flush = d.clone();
        flush.footing.heel = 0.0;
        assert!(!ok(&flush, "Footing proportions"));
        let mut shallow = d.clone();
        shallow.footing.thickness = 9.0;
        assert!(!ok(&shallow, "Footing proportions"));
        let mut thin = d.clone();
        thin.wall.thickness = 6.0;
        assert!(!ok(&thin, "Minimum wall thickness"));
        let mut few = d.clone();
        few.footing.long_count = 1;
        assert!(!ok(&few, "Footing longitudinal reinforcement"));
    }

    #[test]
    fn every_step_is_cited() {
        let r = analyze(&Inputs::default());
        assert!(r.steps.len() > 20);
        for s in &r.steps {
            assert!(!s.refs.is_empty(), "step {} has no reference", s.title);
        }
        use crate::refs::Source;
        assert!(
            r.steps
                .iter()
                .any(|s| s.refs.iter().any(|c| c.source == Source::Aci))
        );
        assert!(
            r.steps
                .iter()
                .any(|s| s.refs.iter().any(|c| c.source == Source::Bowles))
        );
    }

    #[test]
    fn beta1_values() {
        assert_eq!(beta1(3000.0), 0.85);
        assert_eq!(beta1(4000.0), 0.85);
        assert!((beta1(5000.0) - 0.80).abs() < 1e-12);
        assert!((beta1(9000.0) - 0.65).abs() < 1e-12);
    }

    #[test]
    fn commas_format() {
        assert_eq!(commas(1234567.891, 1), "1,234,567.9");
        assert_eq!(commas(-0.0001, 2), "0.00");
        assert_eq!(commas(-12.5, 1), "-12.5");
        assert_eq!(commas(999.0, 0), "999");
    }

    #[test]
    fn edited_bearing_is_labelled_estimated_not_report() {
        let mut i = Inputs::default();
        i.soil.edit(SoilValue::QAllow, 1500.0);
        assert_eq!(i.soil.preset, "custom");
        let src = i.soil.sources();
        assert_eq!(src.q_allow, ValueSource::Estimated);
        assert_eq!(src.gamma, ValueSource::General);
        assert_eq!(src.phi, ValueSource::General);
        let r = analyze(&i);
        let soil = r
            .steps
            .iter()
            .find(|st| st.title == "Soil properties")
            .unwrap();
        assert!(
            soil.subst.contains("q_a = 1,500 psf (estimated)"),
            "{}",
            soil.subst
        );
        assert!(
            soil.subst.contains("γ = 120 pcf (general value)"),
            "{}",
            soil.subst
        );
        assert!(
            !soil.result.contains("geotechnical report"),
            "{}",
            soil.result
        );
        assert!(
            r.warnings
                .iter()
                .any(|w| w.contains("estimated") && w.contains("q_a"))
        );
        let brg = r
            .steps
            .iter()
            .find(|st| st.title == "Soil bearing pressure")
            .unwrap();
        assert!(brg.result.contains("(estimated)"), "{}", brg.result);
    }

    #[test]
    fn report_values_keep_report_source_when_edited() {
        let mut i = Inputs::default();
        i.soil.sources = Some(SoilSources::all(ValueSource::Report));
        i.soil.preset = "custom".into();
        i.soil.edit(SoilValue::Phi, 32.0);
        assert!(i.soil.sources().every(ValueSource::Report));
        let r = analyze(&i);
        assert!(
            !r.warnings
                .iter()
                .any(|w| w.contains("estimated by engineering judgment"))
        );
    }

    #[test]
    fn legacy_custom_soil_reads_as_report() {
        let mut i = Inputs::default();
        i.soil.preset = "custom".into();
        i.soil.sources = None;
        assert!(i.soil.sources().every(ValueSource::Report));
        let json = serde_json::to_string(&i)
            .unwrap()
            .replace(",\"sources\":null", "");
        assert!(!json.contains("sources"));
        let back: Inputs = serde_json::from_str(&json).unwrap();
        assert!(back.soil.sources().every(ValueSource::Report));
    }

    #[test]
    fn soil_pressure_cites_bowles_eq_11_9() {
        let r = analyze(&Inputs::default());
        let st = r
            .steps
            .iter()
            .find(|st| st.title == "Soil pressure at base of wall")
            .unwrap();
        assert_eq!(st.n, "2.2");
        assert!(st.refs.iter().any(|c| c.loc == "Eq. (11-9)" && !c.confirm));
    }

    /// The distributed (trapezoid) form of a load equals the sum of many point
    /// loads: checks the superposition used for the seismic increment.
    #[test]
    fn trapezoid_beam_matches_point_loads() {
        for fixed in [false, true] {
            let (l, hs, pt, pb) = (12.0, 10.0, 160.0, 40.0);
            let beam = Beam::new(l, hs, (pb - pt) / hs, pt, fixed);
            let n = 4000;
            let dy = hs / n as f64;
            let (mut r_top, mut m_b, mut m6) = (0.0, 0.0, 0.0);
            for k in 0..n {
                let y = (k as f64 + 0.5) * dy;
                let p = (pb + (pt - pb) * y / hs) * dy;
                let (_, rt, mb) = Beam::point_load(l, y, p, fixed);
                r_top += rt;
                m_b += mb;
                m6 += beam.point_vm(y, p, 6.0, fixed).1;
            }
            assert!((beam.r_top - r_top).abs() < 1e-3 * r_top, "{fixed}: {} vs {r_top}", beam.r_top);
            assert!((beam.m_base - m_b).abs() < 1e-3 * m_b.max(1.0), "{fixed}: {} vs {m_b}", beam.m_base);
            assert!((beam.moment(6.0) - m6).abs() < 1e-3 * m6.abs(), "{fixed}: {} vs {m6}", beam.moment(6.0));
        }
    }

    #[test]
    fn propped_wood_with_wall_inertia() {
        let mut i = Inputs::default();
        i.soil.seismic = SeismicMethod::Wood;
        i.soil.kh = 0.4;
        let r0 = analyze(&i);
        let s0 = step(&r0, "Seismic load on the wall and diaphragm reaction (E, service)");
        assert!(s0.result.contains("w_wall = 0.0 psf"), "{}", s0.result);
        i.soil.inertia = true;
        let r1 = analyze(&i);
        let s1 = step(&r1, "Seismic load on the wall and diaphragm reaction (E, service)");
        assert!(!s1.result.contains("w_wall = 0.0 psf"), "{}", s1.result);
        assert!(s1.refs.iter().any(|c| c.source == crate::refs::Source::Wood));
    }
}

