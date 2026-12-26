//! The floor joist sheet's check (method `floor_joist` 2.0.0).
//!
//! Lumber, LVL and LSL joists run through the wood beam's engine
//! ([`check_beam`]): a joist is a beam that carries its spacing of floor and
//! shares load with its neighbours (Cr). So spans, overhangs, walls that
//! cross the joists and every factor work as they do on the beam sheet, and
//! there is one set of NDS math. A prefabricated I-joist is checked against
//! the maker's moment, shear and end reaction, on a simple span.
//!
//! Added for a floor: the least bearing of IBC 2308.8.1, the load each
//! joist line puts on what holds it (plf by case), the longest span at the
//! usual spacings, and the natural frequency as advice on bounce.

use serde::{Deserialize, Serialize};
use ses_calc::loads::{CaseAmount, TypedLoad};

use crate::beam::{
    BeamItem, BearsOn, MemberKind, PositionsTo, Support, TotalBasis, WoodBeamInput, WoodBeamResult, check_beam, products,
};
use crate::joist::{IJoist, ijoist, ijoists};
use crate::lumber::{Grade, Grading, Species};
use crate::section::Nominal;
use crate::stock::WoodStock;

/// The spacings floor panels are made for, in.
pub const SPACINGS: [f64; 4] = [12.0, 16.0, 19.2, 24.0];
/// Label of the floor's own row in the load list.
pub const FLOOR: &str = "Floor";
/// Acceleration of gravity, in/s².
pub const G_IN_S2: f64 = 386.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoistKind {
    /// 2x lumber.
    #[default]
    Sawn,
    /// LVL or LSL.
    Scl,
    /// A prefabricated wood I-joist.
    IJoist,
}

/// The engineer's own values for an I-joist, for the product they were
/// typed for. Blank: the maker's.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct IJoistOwn {
    /// The product the values go with.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub product: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moment_ft_lb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shear_lb: Option<f64>,
    /// EI, 10⁶ lb·in².
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ei_e6: Option<f64>,
    /// End reaction at the bearing provided, lb.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reaction_lb: Option<f64>,
    /// Coefficient of the maker's shear deflection term.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k: Option<f64>,
}

fn is_blank(o: &IJoistOwn) -> bool {
    *o == IJoistOwn::default()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FloorJoistInput {
    pub kind: JoistKind,
    /// I-joist product key ([`ijoists`]).
    pub ijoist: String,
    #[serde(default, skip_serializing_if = "is_blank")]
    pub ij: IJoistOwn,
    /// Floor dead load, psf, the joists' own weight included.
    pub dead_psf: f64,
    pub live_psf: f64,
    /// Supports, section, factors, limits and any load besides the floor:
    /// the wood beam's inputs. `spacing_in` is there.
    #[serde(flatten)]
    pub beam: WoodBeamInput,
}

impl Default for FloorJoistInput {
    /// A 13 ft clear span at 16 in on 3.5 in plates, 12 + 40 psf.
    fn default() -> Self {
        let plate = |x_ft| Support { x_ft, on: BearsOn::Plate, length_in: 3.5, ..Support::default() };
        Self {
            kind: JoistKind::Sawn,
            ijoist: "tji210-1178".into(),
            ij: IJoistOwn::default(),
            dead_psf: 12.0,
            live_psf: 40.0,
            beam: WoodBeamInput {
                supports: vec![plate(0.0), plate(13.0)],
                plies: 1.0,
                nominal: Nominal::N2x10,
                depth_in: 9.5,
                spacing_in: Some(16.0),
                self_weight: false,
                ..WoodBeamInput::default()
            },
        }
    }
}

impl FloorJoistInput {
    /// The sheet with its project's lumber, unless the lumber is its own.
    /// An LVL or LSL joist is a joist product, not the project's beam LVL.
    pub fn with_stock(&self, w: &WoodStock) -> Self {
        let mut i = self.clone();
        if i.beam.wood_from.follows() {
            i.beam.species = w.species;
            i.beam.grading = Grading::Visual;
            i.beam.grade = w.grade;
        }
        i
    }

    /// What its sizing table tries until the engineer ticks families.
    pub fn usual_tries(&self) -> Vec<JoistTry> {
        if self.beam.wood_from.follows() { JoistTry::of(self.beam.species, self.beam.grade) } else { JoistTry::defaults() }
    }

    pub fn spacing(&self) -> f64 {
        self.beam.spacing_in.unwrap_or(0.0)
    }

    pub fn plies(&self) -> f64 {
        self.beam.plies.round().max(1.0)
    }

    /// The I-joist on the sheet, with the engineer's values in place of the
    /// maker's where they gave them for it.
    pub fn product(&self) -> Result<IJoist, String> {
        let mut j = *ijoist(&self.ijoist).ok_or_else(|| format!("No I-joist {} in the code library", self.ijoist))?;
        if self.ij.product == self.ijoist {
            j.moment_ft_lb = self.ij.moment_ft_lb.unwrap_or(j.moment_ft_lb);
            j.shear_lb = self.ij.shear_lb.unwrap_or(j.shear_lb);
            j.ei = self.ij.ei_e6.map_or(j.ei, |e| e * 1e6);
            j.k = self.ij.k.unwrap_or(j.k);
        }
        Ok(j)
    }

    /// The joist as the beam engine reads it: the floor load is the first
    /// row of the loads, over the whole joist, one spacing wide.
    pub fn to_beam(&self) -> Result<WoodBeamInput, String> {
        let mut b = self.beam.clone();
        let mut floor = TypedLoad::entered(FLOOR);
        floor.width_ft = self.spacing() / 12.0;
        floor.cases = vec![CaseAmount::new("dead", self.dead_psf, "psf"), CaseAmount::new("live", self.live_psf, "psf")];
        b.loads.insert(0, floor);
        match self.kind {
            JoistKind::Sawn => b.member = MemberKind::Sawn,
            JoistKind::Scl => b.member = MemberKind::Scl,
            JoistKind::IJoist => {
                // A rectangle with the I-joist's stiffness, for statics,
                // deflection and the pictures. Its stresses are not used.
                let j = self.product()?;
                let (w, d) = (j.flange_in * self.plies(), j.depth_in);
                b.member = MemberKind::Sawn;
                b.wet = false;
                b.incised = false;
                b.shear_at_d = false;
                b.unbraced_ft = 0.0;
                let (cd_dead, cd_live, kcr) = (b.own.cd_dead, b.own.cd_live, b.own.kcr);
                b.own = Default::default();
                b.own.cd_dead = cd_dead;
                b.own.cd_live = cd_live;
                b.own.kcr = kcr;
                // The maker's 12 w L² / (K d 10⁵) is M / (κGA), M = 1.5 w L² in
                // in·lb, with κGA = K d 10⁵ / 8.
                let kga = j.k * d * 1e5 * self.plies() / 8.0;
                for (name, v) in [
                    ("b_in", w),
                    ("d_in", d),
                    ("e", j.ei * self.plies() / (w * d.powi(3) / 12.0)),
                    ("g_shear", kga / (5.0 / 6.0 * w * d)),
                    ("density_pcf", j.weight_plf * self.plies() * 144.0 / (w * d)),
                ] {
                    if let Some(slot) = b.own.slot(name) {
                        *slot = Some(v);
                    }
                    b.claim(name);
                }
            }
        }
        Ok(b)
    }

    fn simple_floor(&self) -> bool {
        self.beam.supports.len() == 2 && self.beam.overhang_left_ft == 0.0 && self.beam.overhang_right_ft == 0.0 && self.beam.loads.is_empty()
    }
}

/// An I-joist under one combination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IJoistCombo {
    pub name: String,
    pub cd: f64,
    pub m: f64,
    pub m_allow: f64,
    pub v: f64,
    pub v_allow: f64,
    /// Largest end reaction and what the maker allows there.
    pub r: f64,
    pub r_allow: f64,
}

/// The maker's values an I-joist was checked with (all plies).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IJoistCheck {
    pub label: String,
    pub moment_ft_lb: f64,
    pub shear_lb: f64,
    pub ei: f64,
    pub k: f64,
    pub depth_in: f64,
    /// End reaction at the bearing the worse end has.
    pub reaction_lb: f64,
    pub bearing_in: f64,
    pub combos: Vec<IJoistCombo>,
}

/// The longest clear span of the joist on the sheet at one spacing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpanAt {
    pub spacing_in: f64,
    pub clear_ft: f64,
    pub governs: String,
}

/// Bearing at one support against the least the code (or the maker) allows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeastBearing {
    pub end: String,
    pub on: String,
    pub least_in: f64,
    pub provided_in: f64,
}

/// What the row of joists puts on one support, plf by case, unfactored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineLoad {
    pub end: String,
    pub dead_plf: f64,
    pub live_plf: f64,
    pub snow_plf: f64,
    pub roof_live_plf: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FloorJoistResult {
    pub section: String,
    pub spacing_in: f64,
    /// Statics and deflection, and for lumber, LVL and LSL the whole check.
    pub beam: WoodBeamResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ijoist: Option<IJoistCheck>,
    pub least_bearing: Vec<LeastBearing>,
    pub items: Vec<BeamItem>,
    pub line_loads: Vec<LineLoad>,
    /// Empty when the joist has more than one span or other loads.
    pub spans: Vec<SpanAt>,
    /// First natural frequency of a simple span under dead load, Hz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency_hz: Option<f64>,
    pub ratio: f64,
    pub passes: bool,
    pub notes: Vec<String>,
}

/// The bearing a joist end needs whatever its load, in.
fn least_bearing_in(kind: JoistKind, on: BearsOn) -> f64 {
    match (kind, on) {
        (_, BearsOn::Hard) => 3.0,
        (JoistKind::IJoist, _) => 1.75,
        _ => 1.5,
    }
}

/// The maker's end reaction at `lb` in of bearing: straight between the
/// lengths tested, level above, none below.
pub fn end_reaction(j: &IJoist, lb: f64) -> f64 {
    if lb < 1.75 - 1e-9 { 0.0 } else { j.r175_lb + (j.r350_lb - j.r175_lb) * ((lb - 1.75) / 1.75).min(1.0) }
}

/// Check one floor joist.
pub fn check_floor_joist(i: &FloorJoistInput) -> Result<FloorJoistResult, String> {
    let mut r = check_core(i)?;
    r.spans = spans(i);
    Ok(r)
}

/// Everything but the span table, which runs this over and over.
fn check_core(i: &FloorJoistInput) -> Result<FloorJoistResult, String> {
    let s = i.spacing();
    if !(s.is_finite() && s > 0.0) {
        return Err("Joist spacing must be greater than zero".into());
    }
    if ![i.dead_psf, i.live_psf].iter().all(|q| q.is_finite() && *q >= 0.0) {
        return Err("Floor dead and live load must be zero or more".into());
    }
    if i.kind == JoistKind::IJoist {
        if !i.simple_floor() {
            return Err("An I-joist is checked here on one simple span under the floor load alone. For more spans, an overhang or a wall across the joists, use the maker's software, or a lumber or LVL joist.".into());
        }
        if i.beam.wet || i.beam.temperature != Default::default() {
            return Err("I-joists are for dry service at ordinary temperature (ESR-1153 4.8). Use lumber where the floor is wet or hot.".into());
        }
    }
    let b = i.to_beam()?;
    let mut beam = check_beam(&b)?;
    let mut notes = Vec::new();
    let mut ij = None;
    let mut items;
    if i.kind == JoistKind::IJoist {
        let j = i.product()?;
        let n = i.plies();
        let label = if n > 1.0 { format!("({n}) {}", j.label) } else { j.label.to_string() };
        let own = i.ij.product == i.ijoist;
        let lb = beam.geometry.bearing_in.iter().copied().fold(f64::INFINITY, f64::min);
        let reaction = i.ij.reaction_lb.filter(|_| own).unwrap_or_else(|| end_reaction(&j, lb)) * n;
        let combos: Vec<IJoistCombo> = beam
            .combos
            .iter()
            .map(|c| {
                let r = c.r_max.iter().copied().fold(0.0, f64::max);
                IJoistCombo { name: c.name.clone(), cd: c.cd, m: c.m, m_allow: j.moment_ft_lb * n * c.cd, v: r, v_allow: j.shear_lb * n * c.cd, r, r_allow: reaction * c.cd }
            })
            .collect();
        let worst = |name: &str, unit: &str, f: fn(&IJoistCombo) -> (f64, f64)| {
            let c = combos.iter().max_by(|a, b| over(f(a)).total_cmp(&over(f(b)))).expect("D is always checked");
            let (demand, capacity) = f(c);
            BeamItem { name: name.into(), demand, capacity, unit: unit.into(), ratio: over((demand, capacity)), combo: c.name.clone() }
        };
        items = vec![
            worst("Bending", "ft·lb", |c| (c.m, c.m_allow)),
            worst("Shear", "lb", |c| (c.v, c.v_allow)),
            worst("Bearing", "lb", |c| (c.r, c.r_allow)),
        ];
        items.extend(beam.items.iter().filter(|x| x.name.ends_with("deflection")).cloned());
        ij = Some(IJoistCheck {
            label: label.clone(),
            moment_ft_lb: j.moment_ft_lb * n,
            shear_lb: j.shear_lb * n,
            ei: j.ei * n,
            k: j.k,
            depth_in: j.depth_in,
            reaction_lb: reaction,
            bearing_in: lb,
            combos,
        });
        beam.section.label = label;
        beam.steps.clear();
        beam.notes.clear();
        beam.items = items.clone();
        notes.push("The maker's end reactions are for joists with no web stiffeners. Holes, web stiffeners, blocking and squash blocks under walls follow the maker's details.".into());
        if j.verify {
            notes.push(format!("{}: values were read from ICC-ES ESR-1153 (May 2025) and are marked ? in the code library until an engineer checks them against the report.", j.label));
        }
        if i.ij != IJoistOwn::default() && own {
            notes.push(format!("{} is checked with values set by the engineer in place of the maker's.", j.label));
        } else if !i.ij.product.is_empty() {
            notes.push("Your own I-joist values were typed for another product and are not used.".into());
        }
        if b.supports.iter().any(|e| e.on == BearsOn::Hanger) {
            notes.push("A hanger end: pick a hanger made for this I-joist whose rated load is at least the reaction. Many need web stiffeners.".into());
        }
    } else {
        items = beam.items.clone();
        notes.append(&mut beam.notes);
        if i.kind == JoistKind::Sawn && i.beam.nominal == Nominal::N2x12 && i.plies() < 2.0 {
            notes.push("A 2x12 is six times as deep as it is wide: put blocking or bridging at 8 ft or less (NDS 4.4.1).".into());
        }
    }
    let rows = b.in_order();
    let least_bearing: Vec<LeastBearing> = rows
        .iter()
        .enumerate()
        .filter(|(_, (_, e))| e.on != BearsOn::Hanger)
        .map(|(k, (_, e))| LeastBearing { end: beam.geometry.names[k].clone(), on: e.on.label().into(), least_in: least_bearing_in(i.kind, e.on), provided_in: beam.geometry.bearing_in[k] })
        .collect();
    if let Some(w) = least_bearing.iter().max_by(|a, b| over((a.least_in, a.provided_in)).total_cmp(&over((b.least_in, b.provided_in)))) {
        items.push(BeamItem { name: LEAST_BEARING.into(), demand: w.least_in, capacity: w.provided_in, unit: "in".into(), ratio: over((w.least_in, w.provided_in)), combo: format!("at {}", w.end) });
    }
    let line_loads = beam
        .geometry
        .names
        .iter()
        .enumerate()
        .map(|(k, end)| {
            let at = |c: usize| beam.reactions[c].max[k] * 12.0 / s;
            LineLoad { end: end.clone(), dead_plf: at(0), live_plf: at(1), snow_plf: at(2), roof_live_plf: at(3) }
        })
        .collect();
    let frequency_hz = (i.simple_floor() && beam.uniform[0] > 0.0).then(|| frequency(beam.deflection.ei, beam.uniform[0], beam.geometry.span_ft));
    if let Some(f) = frequency_hz.filter(|f| *f < FEW_HZ) {
        notes.push(format!("Natural frequency {f:.1} Hz is under {FEW_HZ:.0} Hz: this floor may feel bouncy though it meets the code's limits. A deeper joist or a closer spacing helps."));
    }
    if s > 24.0 {
        notes.push("Spacing over 24 in: Cr is not taken (NDS 4.3.9). Check the floor sheathing's span rating too.".into());
    }
    let slender = if beam.ratio > beam.items.iter().map(|x| x.ratio).fold(0.0, f64::max) && ij.is_none() { beam.ratio } else { 0.0 };
    let ratio = items.iter().map(|x| x.ratio).fold(slender, f64::max);
    if ij.is_some() {
        beam.ratio = ratio;
        beam.passes = ratio <= 1.0;
    }
    Ok(FloorJoistResult { section: beam.section.label.clone(), spacing_in: s, beam, ijoist: ij, least_bearing, items, line_loads, spans: Vec::new(), frequency_hz, ratio, passes: ratio <= 1.0, notes })
}

pub const LEAST_BEARING: &str = "Least bearing length";
/// Floors under this are commonly felt as bouncy (the limit Eurocode 5
/// 7.3.3 sets for its simple vibration rules).
pub const FEW_HZ: f64 = 8.0;

fn over((demand, capacity): (f64, f64)) -> f64 {
    if capacity > 0.0 { demand / capacity } else { f64::INFINITY }
}

/// First natural frequency of a simple span, Hz: EI in lb·in², w in plf.
pub fn frequency(ei: f64, w_plf: f64, span_ft: f64) -> f64 {
    let l = span_ft * 12.0;
    std::f64::consts::PI / (2.0 * l * l) * (ei * G_IN_S2 / (w_plf / 12.0)).sqrt()
}

/// The longest clear span at each usual spacing, and at the sheet's own.
fn spans(i: &FloorJoistInput) -> Vec<SpanAt> {
    let mut at: Vec<f64> = SPACINGS.to_vec();
    if !at.iter().any(|s| (s - i.spacing()).abs() < 1e-6) {
        at.push(i.spacing());
        at.sort_by(f64::total_cmp);
    }
    at.into_iter()
        .filter_map(|s| {
            let mut t = i.clone();
            t.beam.spacing_in = Some(s);
            longest_span(&t).map(|(clear_ft, governs)| SpanAt { spacing_in: s, clear_ft, governs })
        })
        .collect()
}

/// The longest clear span this joist passes at, ft, and the check that
/// stops it. None for more than one span or loads besides the floor's.
///
/// Each check grows with a known power of the span (moment with L², shear
/// and reaction with L, deflection over its limit with L³), so the span at
/// which each reaches 1.0 is found by scaling, repeated until it settles.
pub fn longest_span(i: &FloorJoistInput) -> Option<(f64, String)> {
    if !i.simple_floor() {
        return None;
    }
    let mut t = i.clone();
    t.beam.supports.sort_by(|a, b| a.x_ft.total_cmp(&b.x_ft));
    t.beam.positions_to = PositionsTo::NearFace;
    t.beam.supports[0].x_ft = 0.0;
    let mut clear = 12.0;
    let mut governs = String::new();
    for _ in 0..40 {
        t.beam.supports[1].x_ft = clear;
        let r = check_core(&t).ok()?;
        let (scale, name) = r
            .items
            .iter()
            .filter(|x| x.name != LEAST_BEARING)
            .map(|x| {
                let power = if x.name == "Bending" { 2.0 } else if x.name.ends_with("deflection") { 3.0 } else { 1.0 };
                (x.ratio.max(1e-6).powf(-1.0 / power), x.name.clone())
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        governs = name;
        clear = (clear * scale.clamp(0.4, 2.5)).clamp(0.5, 80.0);
        if (scale - 1.0).abs() < 1e-7 {
            break;
        }
    }
    Some((clear, governs))
}

/// A family of joists the sizing table tries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum JoistTry {
    Sawn { species: Species, grading: Grading, grade: Grade, msr: String },
    /// Single 1 3/4 in plies.
    Scl { scl: String },
    /// Every I-joist in the code library.
    IJoist,
}

impl JoistTry {
    pub fn label(&self) -> String {
        match self {
            Self::Sawn { species, grading: Grading::Visual, grade, .. } => format!("2x {} {}", species.short(), grade.label()),
            Self::Sawn { msr, .. } => format!("2x MSR {msr}"),
            Self::Scl { scl } => products::scl(scl).map(|p| format!("1 3/4\" {}", p.label)).unwrap_or_else(|| scl.clone()),
            Self::IJoist => "TJI I-joists".into(),
        }
    }

    pub fn sawn(species: Species, grade: Grade) -> Self {
        Self::Sawn { species, grading: Grading::Visual, grade, msr: "2100f-1.8E".into() }
    }

    /// What a new sheet sizes: yard lumber first, then the engineered ones.
    pub fn defaults() -> Vec<Self> {
        Self::of(Species::DougFirLarch, Grade::No2)
    }

    /// The same with a project's lumber.
    pub fn of(species: Species, grade: Grade) -> Vec<Self> {
        let mut out = vec![Self::sawn(species, grade), Self::IJoist];
        out.extend(products::first_of("LSL").map(|p| Self::Scl { scl: p.key.clone() }));
        out
    }

    /// Every joist of the family on this sheet.
    fn each(&self, i: &FloorJoistInput) -> Vec<FloorJoistInput> {
        let base = |kind| FloorJoistInput { kind, ..i.clone() };
        match self {
            Self::Sawn { species, grading, grade, msr } => [Nominal::N2x6, Nominal::N2x8, Nominal::N2x10, Nominal::N2x12]
                .into_iter()
                .map(|nominal| {
                    let mut t = base(JoistKind::Sawn);
                    t.beam.member = MemberKind::Sawn;
                    t.beam.nominal = nominal;
                    t.beam.species = *species;
                    t.beam.grading = *grading;
                    t.beam.grade = *grade;
                    t.beam.msr = msr.clone();
                    t
                })
                .collect(),
            Self::Scl { scl } => [9.25, 9.5, 11.25, 11.875, 14.0, 16.0]
                .into_iter()
                .map(|depth_in| {
                    let mut t = base(JoistKind::Scl);
                    t.beam.member = MemberKind::Scl;
                    t.beam.scl = scl.clone();
                    t.beam.ply_width_in = 1.75;
                    t.beam.depth_in = depth_in;
                    t
                })
                .collect(),
            Self::IJoist => ijoists().iter().map(|j| FloorJoistInput { ijoist: j.key.into(), ..base(JoistKind::IJoist) }).collect(),
        }
    }
}

/// One row of the sizing table: a joist at the sheet's spacing.
#[derive(Debug, Clone, PartialEq)]
pub struct JoistOption {
    pub family: String,
    pub label: String,
    pub weight_plf: f64,
    /// The longest clear span at this spacing, ft.
    pub longest_ft: Option<f64>,
    pub ratio: f64,
    pub governs: String,
    pub passes: bool,
    /// The sheet with this joist on it.
    pub input: FloorJoistInput,
}

/// Every joist of every family in `tries` for this sheet's span, spacing
/// and loads, no deeper than its depth limit. Per family: passing joists
/// lightest first, then failing ones, least overstressed first.
pub fn joist_options(i: &FloorJoistInput, tries: &[JoistTry]) -> Vec<JoistOption> {
    let mut out = Vec::new();
    for t in tries {
        let mut rows: Vec<JoistOption> = t
            .each(i)
            .into_iter()
            .filter_map(|input| {
                let r = check_core(&input).ok()?;
                if i.beam.max_depth_in > 0.0 && r.beam.section.d > i.beam.max_depth_in + 1e-6 {
                    return None;
                }
                let g = r.items.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio))?;
                Some(JoistOption {
                    family: t.label(),
                    label: r.section.clone(),
                    weight_plf: r.beam.section.weight_plf,
                    longest_ft: longest_span(&input).map(|(l, _)| l),
                    ratio: r.ratio,
                    governs: g.name.clone(),
                    passes: r.passes,
                    input,
                })
            })
            .collect();
        rows.sort_by(|a, b| {
            b.passes.cmp(&a.passes).then(if a.passes { a.weight_plf.total_cmp(&b.weight_plf) } else { a.ratio.total_cmp(&b.ratio) })
        });
        out.extend(rows);
    }
    out
}

/// The joist the sheet follows until one is kept.
pub fn suggested(options: &[JoistOption]) -> Option<&JoistOption> {
    options.iter().find(|o| o.passes)
}

/// How much of the dead load deflection the total counts.
pub fn dead_part(i: &FloorJoistInput, kcr: f64) -> f64 {
    match i.beam.total_basis {
        TotalBasis::DeadPlusLive => 1.0,
        TotalBasis::HalfDead => 0.5,
        TotalBasis::Creep => kcr,
    }
}

#[cfg(test)]
mod tests;
