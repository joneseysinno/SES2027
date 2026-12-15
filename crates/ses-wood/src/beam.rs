//! Wood beam and header: one simple span checked to NDS (ASD) for bending,
//! shear, bearing and deflection.
//!
//! The member is built-up sawn lumber (plies of 2x), glulam, or structural
//! composite lumber (LVL, PSL, LSL). Loads come in by case (dead, floor
//! live, roof live, snow) as tributary surfaces, a wall above, partial
//! line loads and point loads (posts from above). Each ASD combination of
//! ASCE 7 2.4.1 that has gravity loads is checked with its own load
//! duration factor CD, so a snow combination gets 1.15 and a dead-only
//! combination 0.9, exactly as the NDS intends.
//!
//! Factors are read from the code library (NDS 2024): CD (Table 2.3.2),
//! CF and CM for sawn (Supplement Table 4A), CM for glulam (Table 5A), Ci
//! (4.3.8), Cr (4.3.9 sawn, 8.3.7 SCL), Kcr (3.5.2). The beam stability
//! factor CL (3.3.3) and the glulam volume factor CV (5.3.6) are our own
//! encoding of the NDS equations, which the library pins with goldens.

pub mod products;
pub mod statics;

use serde::{Deserialize, Serialize};
use ses_calc::loads::{CaseAmount, TypedLoad};
use ses_check::{CaseLoad, CaseLoads, LoadCase};

use crate::lumber::{Grade, Grading, Species, Stock, TimberUse, lumber, size_factors, timber, timber_cm, timber_size_factor, values};
use crate::section::{Nominal, SawnSection};
use products::Product;
use statics::{Piece, Point, SpanLoads, Station};

pub use crate::joist::NDS;
const NDS_KEY: &str = "nds-2024";

/// What the beam is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberKind {
    /// Plies of 2x dimension lumber nailed together (or one ply).
    #[default]
    Sawn,
    Glulam,
    /// LVL, PSL or LSL.
    Scl,
    /// A solid sawn timber, 5 in. and thicker (Supplement Table 4D).
    Timber,
}

/// What carries the beam at each end, for bearing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Support {
    /// Only the beam's own Fc⊥ is checked (steel, concrete, or a post of
    /// harder wood).
    #[default]
    Beam,
    /// Jack studs and plates of this species (usually the softer side).
    SpfStuds,
    HemFirStuds,
    DfStuds,
}

/// Which deflection the total limit is checked against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TotalBasis {
    /// Dead + transient, the plain reading of IBC Table 1604.3.
    #[default]
    DeadPlusLive,
    /// 0.5 dead + transient (IBC Table 1604.3 note d: dry wood).
    HalfDead,
    /// Kcr × dead + transient (NDS 3.5.2 creep).
    Creep,
}

/// A partial uniform load, plf by case, from `from_ft` to `to_ft`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LineLoad {
    #[serde(default)]
    pub label: String,
    pub from_ft: f64,
    pub to_ft: f64,
    #[serde(default)]
    pub dead: f64,
    #[serde(default)]
    pub live: f64,
    #[serde(default)]
    pub snow: f64,
    #[serde(default)]
    pub roof_live: f64,
    /// Building surface, diaphragm line, or entered. Empty cases keep the
    /// four numbers above.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub surface_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub diaphragm_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub width_ft: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<CaseAmount>,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// A point load, lb by case (a post or girder truss from above).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PointLoad {
    #[serde(default)]
    pub label: String,
    pub x_ft: f64,
    #[serde(default)]
    pub dead: f64,
    #[serde(default)]
    pub live: f64,
    #[serde(default)]
    pub snow: f64,
    #[serde(default)]
    pub roof_live: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub surface_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub diaphragm_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub width_ft: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<CaseAmount>,
}

/// What the sheet checks. Flat, so each field is one row on the form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WoodBeamInput {
    /// Center to center of bearing, ft.
    pub span_ft: f64,
    /// Bearing length at each end, in.
    pub bearing_in: f64,
    #[serde(default)]
    pub support: Support,

    pub member: MemberKind,
    /// Plies (sawn and SCL).
    pub plies: f64,
    pub nominal: Nominal,
    pub species: Species,
    #[serde(default)]
    pub grade: Grade,
    /// Visually graded or machine stress rated (sawn plies).
    #[serde(default)]
    pub grading: Grading,
    /// MSR grade ("2400f-2.0E", Table 4C) when `grading` is MSR.
    #[serde(default = "default_msr")]
    pub msr: String,
    /// Timber nominal size ("6x12"), Table 4D.
    #[serde(default = "default_timber")]
    pub timber: String,
    /// Glulam combination key.
    pub glulam: String,
    /// Glulam width, in.
    pub width_in: f64,
    /// SCL product key.
    pub scl: String,
    /// SCL ply width, in (1.75 LVL; 3.5, 5.25, 7 PSL).
    pub ply_width_in: f64,
    /// Glulam and SCL depth, in.
    pub depth_in: f64,
    /// Widest section the sizing table may offer, in (the wall's
    /// thickness for a header). Zero: any width.
    #[serde(default)]
    pub max_width_in: f64,

    /// Moisture content over 19% in service (16% for glulam).
    #[serde(default)]
    pub wet: bool,
    /// Incised for preservative treatment (sawn only).
    #[serde(default)]
    pub incised: bool,
    /// Three or more plies in contact, nailed, sharing the load (4.3.9).
    #[serde(default)]
    pub repetitive: bool,
    /// Unbraced length of the compression edge, ft. Zero: braced along
    /// its length (joists or sheathing on top).
    #[serde(default)]
    pub unbraced_ft: f64,

    /// Floor width carried, ft.
    #[serde(default)]
    pub floor_trib_ft: f64,
    #[serde(default)]
    pub floor_dead_psf: f64,
    #[serde(default)]
    pub floor_live_psf: f64,
    /// Roof width carried, ft (horizontal projection).
    #[serde(default)]
    pub roof_trib_ft: f64,
    #[serde(default)]
    pub roof_dead_psf: f64,
    #[serde(default)]
    pub roof_snow_psf: f64,
    #[serde(default)]
    pub roof_live_psf: f64,
    /// Wall above, dead, plf. Used when [`Self::strips`] is absent.
    #[serde(default)]
    pub wall_plf: f64,
    /// Named tributary loads. `None` keeps the floor, roof, and wall fields.
    /// `Some` replaces them, including an empty list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strips: Option<Vec<TypedLoad>>,
    /// Add the beam's own weight to dead.
    #[serde(default = "yes")]
    pub self_weight: bool,
    #[serde(default)]
    pub line_loads: Vec<LineLoad>,
    #[serde(default)]
    pub point_loads: Vec<PointLoad>,

    /// Transient (live, snow, roof live) deflection limit, as L/n.
    pub live_limit: f64,
    /// Total deflection limit, as L/n.
    pub total_limit: f64,
    #[serde(default)]
    pub total_basis: TotalBasis,
    /// ASCE 7 edition of the load combinations (`asce-7-22`): the
    /// project's, set by the sheet from its criteria.
    #[serde(default = "default_asce7")]
    pub asce7: String,
}

fn default_asce7() -> String {
    crate::combos::DEFAULT_ASCE7.into()
}

fn yes() -> bool {
    true
}

fn default_msr() -> String {
    "2100f-1.8E".into()
}

fn default_timber() -> String {
    "6x12".into()
}

/// Nominal (b, d) of a timber size like "6x12".
pub fn timber_nominal(s: &str) -> Option<(f64, f64)> {
    let (b, d) = s.trim().split_once(['x', 'X'])?;
    let (b, d): (f64, f64) = (b.trim().parse().ok()?, d.trim().parse().ok()?);
    (b >= 5.0 && d >= 5.0).then_some((b, d))
}

/// Timber sizes offered (beams and stringers, and squarer posts and timbers).
pub const TIMBERS: &[&str] = &["6x8", "6x10", "6x12", "6x14", "6x16", "8x10", "8x12", "8x14", "8x16", "8x18", "10x12", "10x14", "10x16"];

impl Default for WoodBeamInput {
    /// A 6 ft door header in an exterior wall under a floor and a roof.
    fn default() -> Self {
        Self {
            span_ft: 6.5,
            bearing_in: 3.0,
            support: Support::SpfStuds,
            member: MemberKind::Sawn,
            plies: 2.0,
            nominal: Nominal::N2x12,
            species: Species::DougFirLarch,
            grade: Grade::No2,
            grading: Grading::Visual,
            msr: default_msr(),
            timber: default_timber(),
            glulam: "24F-V4".into(),
            width_in: 3.5,
            scl: products::default_beam_scl(),
            ply_width_in: 1.75,
            depth_in: 11.875,
            max_width_in: 0.0,
            wet: false,
            incised: false,
            repetitive: false,
            unbraced_ft: 0.0,
            floor_trib_ft: 7.0,
            floor_dead_psf: 15.0,
            floor_live_psf: 40.0,
            roof_trib_ft: 14.0,
            roof_dead_psf: 15.0,
            roof_snow_psf: 30.0,
            roof_live_psf: 20.0,
            wall_plf: 100.0,
            strips: None,
            self_weight: true,
            line_loads: Vec::new(),
            point_loads: Vec::new(),
            live_limit: 360.0,
            total_limit: 240.0,
            total_basis: TotalBasis::DeadPlusLive,
            asce7: default_asce7(),
        }
    }
}

/// A section the sizing table can put back on the sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionPick {
    pub member: MemberKind,
    pub plies: f64,
    pub nominal: Nominal,
    pub glulam: String,
    pub width_in: f64,
    pub scl: String,
    pub ply_width_in: f64,
    pub depth_in: f64,
    #[serde(default = "default_timber")]
    pub timber: String,
}

impl WoodBeamInput {
    pub fn pick(&self) -> SectionPick {
        SectionPick {
            member: self.member,
            plies: self.plies,
            nominal: self.nominal,
            glulam: self.glulam.clone(),
            width_in: self.width_in,
            scl: self.scl.clone(),
            ply_width_in: self.ply_width_in,
            depth_in: self.depth_in,
            timber: self.timber.clone(),
        }
    }

    pub fn with_pick(&self, p: &SectionPick) -> Self {
        let mut i = self.clone();
        i.member = p.member;
        i.plies = p.plies;
        i.nominal = p.nominal;
        i.glulam = p.glulam.clone();
        i.width_in = p.width_in;
        i.scl = p.scl.clone();
        i.ply_width_in = p.ply_width_in;
        i.depth_in = p.depth_in;
        i.timber = p.timber.clone();
        i
    }

    fn plies_n(&self) -> f64 {
        self.plies.round().max(1.0)
    }

    /// The lumber the plies are cut from.
    pub fn stock(&self) -> Stock<'_> {
        Stock { species: self.species, grading: self.grading, grade: self.grade, msr: &self.msr }
    }
}

/// A code library address the sheet cites. Serialized as `code` + `loc` so
/// the citation check finds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cite {
    pub code: String,
    pub loc: String,
    pub title: String,
}

fn nds(loc: &str, title: &str) -> Cite {
    Cite { code: NDS_KEY.into(), loc: loc.into(), title: title.into() }
}

/// The section as built.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub label: String,
    /// Total width, in.
    pub b: f64,
    pub d: f64,
    pub area: f64,
    pub s: f64,
    pub i: f64,
    pub weight_plf: f64,
}

/// Reference values and every adjustment factor that does not depend on
/// the load combination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Factors {
    pub fb: f64,
    pub fv: f64,
    pub fc_perp: f64,
    pub e: f64,
    pub e_min: f64,
    pub cm_fb: f64,
    pub cm_fv: f64,
    pub cm_fc_perp: f64,
    pub cm_e: f64,
    pub ct: f64,
    pub ci_fb: f64,
    pub ci_e: f64,
    /// Size factor (sawn), 1 otherwise.
    pub cf: f64,
    /// Volume factor (glulam) or the maker's depth factor (SCL), 1 for sawn.
    pub cv: f64,
    pub cr: f64,
    /// Effective length, in (0: braced).
    pub le_in: f64,
    pub rb: f64,
    pub e_min_adj: f64,
    pub fbe: f64,
    pub kcr: f64,
    pub cites: Vec<Cite>,
}

/// One ASD load combination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComboCheck {
    pub name: String,
    /// Load factors on D, L, S, Lr (ASCE 7 2.4.1 in the project's edition).
    #[serde(default)]
    pub k: [f64; 4],
    pub cd: f64,
    /// Largest moment, ft·lb, and where, ft.
    pub m: f64,
    pub x_m: f64,
    /// Largest shear with loads within d of the supports left out, lb.
    pub v_design: f64,
    /// Reactions, lb.
    pub r_left: f64,
    pub r_right: f64,
    pub fb_star: f64,
    pub cl: f64,
    pub fb_adj: f64,
    pub fv_adj: f64,
    pub fb_actual: f64,
    pub fv_actual: f64,
    pub bending_ratio: f64,
    pub shear_ratio: f64,
}

/// One governing line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BeamItem {
    pub name: String,
    pub demand: f64,
    pub capacity: f64,
    pub unit: String,
    pub ratio: f64,
    /// The combination that governs it.
    pub combo: String,
}

/// Reactions of one case, lb.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseReaction {
    pub case: String,
    pub left: f64,
    pub right: f64,
}

/// One worked step for the sheet ("show your work").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub title: String,
    pub formula: String,
    pub subst: String,
    pub result: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cites: Vec<Cite>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bearing {
    /// Largest reaction of any combination, lb.
    pub reaction: f64,
    pub fc_perp_beam: f64,
    pub fc_perp_support: f64,
    /// The smaller of the two, psi.
    pub fc_perp: f64,
    pub required_in: f64,
    pub provided_in: f64,
    /// 1.5 in jack studs needed under each end (when on studs).
    pub jacks: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Deflection {
    pub ei: f64,
    pub live_in: f64,
    pub live_limit_in: f64,
    pub live_combo: String,
    pub dead_in: f64,
    pub total_in: f64,
    pub total_limit_in: f64,
    /// Deflected shape of the total, `(x ft, Δ in)`, for the picture.
    pub shape: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WoodBeamResult {
    pub section: Section,
    pub factors: Factors,
    /// Line loads by case from the surfaces, wall, and self-weight, plf.
    pub uniform: [f64; 4],
    pub combos: Vec<ComboCheck>,
    pub reactions: Vec<CaseReaction>,
    pub bearing: Bearing,
    pub deflection: Deflection,
    pub items: Vec<BeamItem>,
    /// Shear and moment of the combination that governs bending.
    pub governing_combo: String,
    pub stations: Vec<Station>,
    pub steps: Vec<Step>,
    /// Unfactored reactions for a post or footing below.
    pub link_left: CaseLoads,
    pub link_right: CaseLoads,
    /// The larger end, case by case: what the beam passes down a force flow
    /// to the post, trimmer or footing under either end.
    #[serde(default)]
    pub link: CaseLoads,
    pub ratio: f64,
    pub passes: bool,
    pub notes: Vec<String>,
}

pub const CASES: [&str; 4] = ["Dead", "Live", "Snow", "Roof live"];

/// A value from the code library: the first lookup of `loc` with output `out`.
fn look(loc: &str, keys: &[&str], out: &str) -> Result<f64, String> {
    ses_codes::catalog()
        .edition(NDS)
        .and_then(|e| e.provision(loc))
        .and_then(|p| p.lookups.iter().find_map(|l| l.value(keys, out)))
        .ok_or_else(|| format!("{NDS} {loc} has no {out} for {}", keys.join(" ")))
}

fn section_of(i: &WoodBeamInput) -> Result<(Section, Option<&'static Product>), String> {
    let n = i.plies_n();
    let (label, b, d, product, density) = match i.member {
        MemberKind::Sawn => {
            let s = SawnSection::from_nominal(i.nominal);
            if matches!(i.nominal, Nominal::N4x4) {
                return Err("A 4x4 is not a beam section here; pick 2x6 to 2x12 plies".into());
            }
            let base = format!("{} {}", i.nominal.label(), i.stock().label());
            let label = if n > 1.0 { format!("({n}) {base}") } else { base };
            (label, s.b * n, s.d, None, 35.0)
        }
        MemberKind::Timber => {
            if i.grading == Grading::Msr {
                return Err("Timbers are visually graded (Table 4D); set grading to visually graded".into());
            }
            let (bn, dn) = timber_nominal(&i.timber).ok_or_else(|| format!("{} is not a timber size (5x5 and larger, like 6x12)", i.timber))?;
            let (b, d) = (bn.min(dn) - 0.5, bn.max(dn) - 0.5);
            (format!("{} {} {}", i.timber, i.species.short(), i.grade.label()), b, d, None, if i.species == Species::SouthernPine { 40.0 } else { 35.0 })
        }
        MemberKind::Glulam => {
            let p = products::glulam(&i.glulam).ok_or_else(|| format!("No glulam {}", i.glulam))?;
            if !(i.width_in > 0.0 && i.depth_in > 0.0) {
                return Err("Glulam width and depth must be greater than zero".into());
            }
            (format!("{} x {} {}", fmt_in(i.width_in), fmt_in(i.depth_in), p.label), i.width_in, i.depth_in, Some(p), p.density_pcf)
        }
        MemberKind::Scl => {
            let p = products::scl(&i.scl).ok_or_else(|| format!("No SCL product {}", i.scl))?;
            if !(i.ply_width_in > 0.0 && i.depth_in > 0.0) {
                return Err("SCL ply width and depth must be greater than zero".into());
            }
            let base = format!("{} x {} {}", fmt_in(i.ply_width_in), fmt_in(i.depth_in), p.label);
            let label = if n > 1.0 { format!("({n}) {base}") } else { base };
            (label, i.ply_width_in * n, i.depth_in, Some(p), p.density_pcf)
        }
    };
    let area = b * d;
    Ok((
        Section { label, b, d, area, s: b * d * d / 6.0, i: b * d.powi(3) / 12.0, weight_plf: area / 144.0 * density },
        product,
    ))
}

fn fmt_in(x: f64) -> String {
    let n = (x * 16.0).round() as i64;
    let (whole, mut num) = (n / 16, n % 16);
    if num == 0 {
        return whole.to_string();
    }
    let mut den = 16;
    while num % 2 == 0 {
        num /= 2;
        den /= 2;
    }
    if whole == 0 { format!("{num}/{den}") } else { format!("{whole} {num}/{den}") }
}

fn factors(i: &WoodBeamInput, sec: &Section, product: Option<&Product>) -> Result<Factors, String> {
    let mut cites = vec![nds("4.3", "Adjustment of reference design values")];
    let ct = 1.0;
    let kcr = look("3.5.2", &[if i.wet { "wet" } else { "dry" }], "Kcr")?;
    cites.push(nds("3.5.2", "Long-term loading"));
    let mut f = match i.member {
        MemberKind::Sawn => {
            let wk = crate::joist::width_key(i.nominal);
            let stock = i.stock();
            let v = lumber(&stock, wk)?;
            let cf = size_factors(&stock, wk, false)?.fb;
            cites.push(match (i.grading, i.species) {
                (Grading::Msr, _) => nds("Table 4C", "Mechanically graded lumber"),
                (_, Species::SouthernPine) => nds("Table 4B", "Southern Pine dimension lumber"),
                _ => nds("Table 4A", "Size and wet service factors"),
            });
            let (mut cm_fb, mut cm_fv, mut cm_fc, mut cm_e) = (1.0, 1.0, 1.0, 1.0);
            if i.wet {
                // Fb keeps CM = 1 when Fb·CF ≤ 1150 psi (Table 4A note).
                // (Table 4B for Southern Pine and 4C for MSR use the same factors.)
                cm_fb = if v.fb * cf <= 1150.0 { 1.0 } else { look("Table 4A", &["Fb"], "CM")? };
                cm_fv = look("Table 4A", &["Fv"], "CM")?;
                cm_fc = look("Table 4A", &["Fc_perp"], "CM")?;
                cm_e = look("Table 4A", &["E"], "CM")?;
            }
            let (ci_fb, ci_e) = if i.incised {
                cites.push(nds("4.3.8", "Incising factor"));
                (look("4.3.8", &["Fb"], "Ci")?, look("4.3.8", &["E"], "Ci")?)
            } else {
                (1.0, 1.0)
            };
            let cr = look("4.3.9", &[if i.repetitive && i.plies_n() >= 3.0 { "repetitive" } else { "other" }], "Cr")?;
            cites.push(nds("4.3.9", "Repetitive member factor"));
            Factors {
                fb: v.fb, fv: v.fv, fc_perp: v.fc_perp, e: v.e, e_min: v.e_min,
                cm_fb, cm_fv, cm_fc_perp: cm_fc, cm_e, ct, ci_fb, ci_e, cf, cv: 1.0, cr,
                le_in: 0.0, rb: 0.0, e_min_adj: 0.0, fbe: 0.0, kcr, cites,
            }
        }
        MemberKind::Timber => {
            let (bn, dn) = timber_nominal(&i.timber).ok_or("not a timber size")?;
            let use_ = TimberUse::of_nominal(bn, dn);
            let v = timber(i.species, i.grade, use_)?;
            cites.push(nds("Table 4D", "Timbers"));
            let cf = if use_ == TimberUse::BeamsStringers { timber_size_factor(sec.d) } else { 1.0 };
            let (mut cm_fb, mut cm_fv, mut cm_fc, mut cm_e) = (1.0, 1.0, 1.0, 1.0);
            if i.wet {
                cm_fb = timber_cm(i.species, "Fb");
                cm_fv = timber_cm(i.species, "Fv");
                cm_fc = timber_cm(i.species, "Fc_perp");
                cm_e = timber_cm(i.species, "E");
            }
            let (ci_fb, ci_e) = if i.incised {
                cites.push(nds("4.3.8", "Incising factor"));
                (look("4.3.8", &["Fb"], "Ci")?, look("4.3.8", &["E"], "Ci")?)
            } else {
                (1.0, 1.0)
            };
            Factors {
                fb: v.fb, fv: v.fv, fc_perp: v.fc_perp, e: v.e, e_min: v.e_min,
                cm_fb, cm_fv, cm_fc_perp: cm_fc, cm_e, ct, ci_fb, ci_e, cf, cv: 1.0, cr: 1.0,
                le_in: 0.0, rb: 0.0, e_min_adj: 0.0, fbe: 0.0, kcr, cites,
            }
        }
        MemberKind::Glulam => {
            let p = product.ok_or("no glulam product")?;
            let (mut cm_fb, mut cm_fv, mut cm_fc, mut cm_e) = (1.0, 1.0, 1.0, 1.0);
            if i.wet {
                cm_fb = look("Table 5A", &["Fb"], "CM")?;
                cm_fv = look("Table 5A", &["Fv"], "CM")?;
                cm_fc = look("Table 5A", &["Fc_perp"], "CM")?;
                cm_e = look("Table 5A", &["E"], "CM")?;
            }
            cites.push(nds("Table 5A", "Glulam reference values and wet service"));
            // CV = (21/L)^(1/x) (12/d)^(1/x) (5.125/b)^(1/x) ≤ 1, x = 10.
            let x = 10.0;
            let l = i.span_ft.max(1e-6);
            let cv = ((21.0 / l).powf(1.0 / x) * (12.0 / sec.d).powf(1.0 / x) * (5.125 / sec.b).powf(1.0 / x)).min(1.0);
            cites.push(nds("5.3.6", "Volume factor"));
            Factors {
                fb: p.fb, fv: p.fv, fc_perp: p.fc_perp, e: p.e, e_min: p.e_min,
                cm_fb, cm_fv, cm_fc_perp: cm_fc, cm_e, ct, ci_fb: 1.0, ci_e: 1.0, cf: 1.0, cv, cr: 1.0,
                le_in: 0.0, rb: 0.0, e_min_adj: 0.0, fbe: 0.0, kcr, cites,
            }
        }
        MemberKind::Scl => {
            let p = product.ok_or("no SCL product")?;
            if i.wet {
                return Err("SCL makers publish no wet service values. Use treated sawn lumber or glulam, or keep the member dry.".into());
            }
            let cv = (12.0 / sec.d).powf(p.depth_exp);
            let cr = if i.repetitive && i.plies_n() >= 3.0 { look("8.3.7", &["repetitive"], "Cr")? } else { 1.0 };
            cites.push(nds("8.3.6", "Volume factor (maker's depth factor)"));
            if !p.legacy {
                cites.push(Cite { code: p.key.split('/').next().unwrap_or("").into(), loc: format!("Table {}", p.family), title: format!("{} design stresses", p.family) });
            }
            cites.push(nds("8.3.7", "Repetitive member factor"));
            Factors {
                fb: p.fb, fv: p.fv, fc_perp: p.fc_perp, e: p.e, e_min: p.e_min,
                cm_fb: 1.0, cm_fv: 1.0, cm_fc_perp: 1.0, cm_e: 1.0, ct, ci_fb: 1.0, ci_e: 1.0, cf: 1.0, cv, cr,
                le_in: 0.0, rb: 0.0, e_min_adj: 0.0, fbe: 0.0, kcr, cites,
            }
        }
    };
    // Beam stability (3.3.3): le from Table 3.3.3 for a single span, any load.
    f.e_min_adj = f.e_min * f.cm_e * f.ct * f.ci_e;
    let lu = i.unbraced_ft.max(0.0) * 12.0;
    if lu > 0.0 {
        let r = lu / sec.d;
        f.le_in = if r < 7.0 { 2.06 * lu } else if r <= 14.3 { 1.63 * lu + 3.0 * sec.d } else { 1.84 * lu };
        f.rb = (f.le_in * sec.d / (sec.b * sec.b)).sqrt();
        f.fbe = 1.20 * f.e_min_adj / (f.rb * f.rb);
        f.cites.push(nds("3.3.3", "Beam stability factor"));
        f.cites.push(nds("Table 3.3.3", "Effective length for bending members"));
    }
    Ok(f)
}

/// CL from Eq. 3.3-6 for Fb* (1 when braced).
fn beam_stability(f: &Factors, fb_star: f64) -> f64 {
    if f.le_in <= 0.0 || fb_star <= 0.0 {
        return 1.0;
    }
    let a = f.fbe / fb_star;
    let t = (1.0 + a) / 1.9;
    (t - (t * t - a / 0.95).max(0.0).sqrt()).clamp(0.0, 1.0)
}

fn typed(cases: &[CaseAmount], id: &str, unit: &str, width_ft: f64, span_ft: f64) -> f64 {
    cases
        .iter()
        .find(|c| c.load == id)
        .map(|c| ses_calc::loads::in_unit(c.value, &c.unit, unit, width_ft, span_ft))
        .unwrap_or(0.0)
}

/// Loads by case, and the uniform part (plf) that came from the surfaces.
fn case_loads(i: &WoodBeamInput, sec: &Section) -> Result<([SpanLoads; 4], [f64; 4]), String> {
    let l = i.span_ft;
    let entered = entered_loads(i);
    let mut uniform = entered.uniform;
    if i.self_weight {
        uniform[0] += sec.weight_plf;
    }
    let mut cases: [SpanLoads; 4] = Default::default();
    for (k, w) in uniform.iter().enumerate() {
        if *w != 0.0 {
            cases[k].pieces.push(Piece { x0: 0.0, x1: l, w: *w });
        }
    }
    for (n, ll) in entered.lines.iter().enumerate() {
        let (a, b) = (ll.from_ft, ll.to_ft.min(l));
        if a < 0.0 || a >= l {
            return Err(format!("Line load {} starts off the span (0 to {l} ft)", n + 1));
        }
        for (k, w) in ll.w.into_iter().enumerate() {
            if w != 0.0 && b > a {
                cases[k].pieces.push(Piece { x0: a, x1: b, w });
            }
        }
    }
    for (n, p) in entered.points.iter().enumerate() {
        if !(p.x_ft >= 0.0 && p.x_ft <= l) {
            return Err(format!("Point load {} is off the span (0 to {l} ft)", n + 1));
        }
        for (k, v) in p.p.into_iter().enumerate() {
            if v != 0.0 {
                cases[k].points.push(Point { x: p.x_ft, p: v });
            }
        }
    }
    Ok((cases, uniform))
}

/// One partial line load as entered, plf by case (D, L, S, Lr).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnteredLine {
    pub label: String,
    pub from_ft: f64,
    pub to_ft: f64,
    pub w: [f64; 4],
}

/// One point load as entered, lb by case (D, L, S, Lr).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnteredPoint {
    pub label: String,
    pub x_ft: f64,
    pub p: [f64; 4],
}

/// The loads as the engineer entered them, by case, read the same way the
/// check reads them (typed cases first, the four legacy numbers when a row
/// has none). Pictures draw from this so they follow every edit, even
/// while the check itself cannot run (a load off the span).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct EnteredLoads {
    /// Full-span line loads by case, plf, without the beam's own weight.
    pub uniform: [f64; 4],
    pub lines: Vec<EnteredLine>,
    pub points: Vec<EnteredPoint>,
}

impl EnteredLoads {
    /// The tag a load carries on the drawing: its label, or W1 / P1.
    pub fn line_tag(&self, n: usize) -> String {
        tag(&self.lines[n].label, 'W', n)
    }

    pub fn point_tag(&self, n: usize) -> String {
        tag(&self.points[n].label, 'P', n)
    }
}

fn tag(label: &str, letter: char, n: usize) -> String {
    if label.trim().is_empty() { format!("{letter}{}", n + 1) } else { label.trim().to_string() }
}

/// What the engineer entered, by case (see [`EnteredLoads`]).
pub fn entered_loads(i: &WoodBeamInput) -> EnteredLoads {
    let l = i.span_ft;
    let uniform = if let Some(strips) = &i.strips {
        let mut u = [0.0; 4];
        for s in strips {
            u[0] += s.in_unit("dead", "plf", l);
            u[1] += s.in_unit("live", "plf", l);
            u[2] += s.in_unit("snow", "plf", l);
            u[3] += s.in_unit("roof_live", "plf", l);
        }
        u
    } else {
        [
            i.floor_trib_ft * i.floor_dead_psf + i.roof_trib_ft * i.roof_dead_psf + i.wall_plf,
            i.floor_trib_ft * i.floor_live_psf,
            i.roof_trib_ft * i.roof_snow_psf,
            i.roof_trib_ft * i.roof_live_psf,
        ]
    };
    let lines = i
        .line_loads
        .iter()
        .map(|ll| EnteredLine {
            label: ll.label.clone(),
            from_ft: ll.from_ft.min(ll.to_ft),
            to_ft: ll.from_ft.max(ll.to_ft),
            w: if ll.cases.is_empty() {
                [ll.dead, ll.live, ll.snow, ll.roof_live]
            } else {
                ["dead", "live", "snow", "roof_live"].map(|id| typed(&ll.cases, id, "plf", ll.width_ft, l))
            },
        })
        .collect();
    let points = i
        .point_loads
        .iter()
        .map(|p| EnteredPoint {
            label: p.label.clone(),
            x_ft: p.x_ft,
            p: if p.cases.is_empty() {
                [p.dead, p.live, p.snow, p.roof_live]
            } else {
                ["dead", "live", "snow", "roof_live"].map(|id| typed(&p.cases, id, "lb", p.width_ft, l))
            },
        })
        .collect();
    EnteredLoads { uniform, lines, points }
}

/// Shear and moment along the span under factors `k` on D, L, S, Lr, with
/// the loads within `d` of the support face left out when `near_ends` is
/// false (the shear check's own load). For the detailed results' diagrams.
pub fn combo_stations(i: &WoodBeamInput, k: [f64; 4], near_ends: bool) -> Result<Vec<Station>, String> {
    let (sec, _) = section_of(i)?;
    let (cases, _) = case_loads(i, &sec)?;
    let l = i.span_ft;
    let a = (i.bearing_in / 2.0 + sec.d) / 12.0;
    let used: Vec<SpanLoads> = if near_ends { cases.to_vec() } else { cases.iter().map(|c| c.without_ends(l, a)).collect() };
    let combo: statics::Combo<'_> = used.iter().zip(k.iter()).map(|(c, f)| (c, *f)).collect();
    Ok(statics::stations(l, &combo))
}

fn support_fc_perp(s: Support) -> Option<(f64, &'static str)> {
    let fc = |sp| values(sp, Grade::No2).fc_perp;
    match s {
        Support::Beam => None,
        Support::SpfStuds => Some((fc(Species::Spf), "SPF")),
        Support::HemFirStuds => Some((fc(Species::HemFir), "Hem-Fir")),
        Support::DfStuds => Some((fc(Species::DougFirLarch), "DF-L")),
    }
}

fn trim2(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 { format!("{x:.0}") } else { format!("{x:.2}") }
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

/// Check the beam.
pub fn check_beam(i: &WoodBeamInput) -> Result<WoodBeamResult, String> {
    if !(i.span_ft.is_finite() && i.span_ft > 0.0) {
        return Err("Span must be greater than zero".into());
    }
    if !(i.bearing_in.is_finite() && i.bearing_in > 0.0) {
        return Err("Bearing length must be greater than zero".into());
    }
    if !(i.live_limit > 0.0 && i.total_limit > 0.0) {
        return Err("Deflection limits must be greater than zero".into());
    }
    let l = i.span_ft;
    let (sec, product) = section_of(i)?;
    let f = factors(i, &sec, product)?;
    let (cases, uniform) = case_loads(i, &sec)?;
    let mut notes = Vec::new();

    // Shear: loads within d of the support face are left out (3.4.3.1(a)).
    let a = (i.bearing_in / 2.0 + sec.d) / 12.0;
    let near: Vec<SpanLoads> = cases.iter().map(|c| c.without_ends(l, a)).collect();

    let fv_base = f.fv * f.cm_fv * f.ct * f.ci_fb;
    let mut combos = Vec::new();
    let mut gov_stations = Vec::new();
    let mut gov_bend = -1.0;
    let mut gov_name = String::new();
    // ASCE 7 2.4.1 in the project's edition, gravity rows only, each with
    // the load duration of its shortest load (NDS 2.3.2).
    let table: Vec<(String, [f64; 4], &str)> = crate::combos::asd(&i.asce7, false)?
        .into_iter()
        .map(|c| (c.name, [c.k[0], c.k[1], c.k[2], c.k[3]], c.duration))
        .collect();
    for (name, k, dur) in &table {
        let transient = k[1] * cases[1].total().abs() + k[2] * cases[2].total().abs() + k[3] * cases[3].total().abs();
        if name != "D" && transient == 0.0 {
            continue;
        }
        let combo: statics::Combo<'_> = cases.iter().zip(k).map(|(c, f)| (c, *f)).collect();
        let st = statics::stations(l, &combo);
        let (m, x_m) = statics::max_moment(&st);
        let combo_near: statics::Combo<'_> = near.iter().zip(k).map(|(c, f)| (c, *f)).collect();
        let v_design = statics::max_shear(&statics::stations(l, &combo_near));
        let (mut rl, mut rr) = (0.0, 0.0);
        for (c, fk) in cases.iter().zip(k) {
            let (a, b) = c.reactions(l);
            rl += fk * a;
            rr += fk * b;
        }
        let cd = look("Table 2.3.2", &[dur], "CD")?;
        let fb_star = f.fb * cd * f.cm_fb * f.ct * f.cf * f.ci_fb * f.cr;
        let cl = beam_stability(&f, fb_star);
        // Sawn: CL applies with CF. Glulam and SCL: the lesser of CL and CV.
        let fb_adj = match i.member {
            MemberKind::Sawn | MemberKind::Timber => fb_star * cl,
            _ => fb_star * cl.min(f.cv),
        };
        let fv_adj = fv_base * cd;
        let fb_actual = m * 12.0 / sec.s;
        let fv_actual = 1.5 * v_design / sec.area;
        let bending_ratio = if fb_adj > 0.0 { fb_actual / fb_adj } else { f64::INFINITY };
        let shear_ratio = if fv_adj > 0.0 { fv_actual / fv_adj } else { f64::INFINITY };
        if bending_ratio > gov_bend {
            gov_bend = bending_ratio;
            gov_stations = st;
            gov_name = name.to_string();
        }
        combos.push(ComboCheck {
            name: name.to_string(), k: *k, cd, m, x_m, v_design, r_left: rl, r_right: rr,
            fb_star, cl, fb_adj, fv_adj, fb_actual, fv_actual, bending_ratio, shear_ratio,
        });
    }
    let worst = |key: fn(&ComboCheck) -> f64| -> &ComboCheck {
        combos.iter().max_by(|a, b| key(a).total_cmp(&key(b))).expect("D is always checked")
    };
    let cb = worst(|c| c.bending_ratio).clone();
    let cv_ = worst(|c| c.shear_ratio).clone();
    let cr_ = worst(|c| c.r_left.max(c.r_right)).clone();

    // Bearing (3.10): Cb = 1 at the end of a member; CD does not apply.
    let fc_beam = f.fc_perp * f.cm_fc_perp * f.ct;
    let support = support_fc_perp(i.support);
    let cm_support = if i.wet { look("Table 4A", &["Fc_perp"], "CM")? } else { 1.0 };
    let fc_support = support.map(|(v, _)| v * cm_support * f.ct).unwrap_or(fc_beam);
    let fc_min = fc_beam.min(fc_support);
    let reaction = cr_.r_left.max(cr_.r_right);
    let required_in = reaction / (fc_min * sec.b);
    let jacks = if support.is_some() { ((required_in / 1.5).ceil() as u32).max(1) } else { 0 };
    let bearing = Bearing { reaction, fc_perp_beam: fc_beam, fc_perp_support: fc_support, fc_perp: fc_min, required_in, provided_in: i.bearing_in, jacks };

    // Deflection (3.5): superpose each case's shape.
    let ei = f.e * f.cm_e * f.ct * f.ci_e * sec.i;
    let mut shapes: Vec<Vec<(f64, f64)>> = cases.iter().map(|c| statics::unit_deflection(l, c)).collect();
    // SCL with a published shear modulus: E is the bending E, so add shear
    // deflection. For a simple span the shear deflection at x is
    // M(x) / (κ G A) (unit-load method), κ = 5/6 for a rectangle.
    let shear_g = product.filter(|p| i.member == MemberKind::Scl && p.g_shear > 0.0).map(|p| p.g_shear);
    if let Some(g) = shear_g {
        let kga = 5.0 / 6.0 * g * sec.area;
        for (c, shape) in cases.iter().zip(shapes.iter_mut()) {
            for pt in shape.iter_mut() {
                pt.1 += c.moment(l, pt.0) * 12.0 * ei / kga;
            }
        }
    }
    let peak = |k: [f64; 4]| -> f64 {
        (0..shapes[0].len())
            .map(|j| (0..4).map(|c| k[c] * shapes[c][j].1).sum::<f64>() / ei)
            .fold(0.0, f64::max)
    };
    let mut live_in = 0.0;
    let mut live_combo = "none".to_string();
    let mut live_k = [0.0; 4];
    for (name, k, _) in table.iter().skip(1) {
        let kt = [0.0, k[1], k[2], k[3]];
        let d = peak(kt);
        if d > live_in {
            live_in = d;
            live_combo = name.replace("D + ", "");
            live_k = kt;
        }
    }
    let dead_in = peak([1.0, 0.0, 0.0, 0.0]);
    let dead_factor = match i.total_basis {
        TotalBasis::DeadPlusLive => 1.0,
        TotalBasis::HalfDead => 0.5,
        TotalBasis::Creep => f.kcr,
    };
    let total_k = [dead_factor, live_k[1], live_k[2], live_k[3]];
    let total_in = peak(total_k);
    let total_combo = format!("{}D + {live_combo}", if dead_factor == 1.0 { String::new() } else { format!("{dead_factor}") });
    let shape = (0..shapes[0].len())
        .step_by(10)
        .map(|j| (shapes[0][j].0, (0..4).map(|c| total_k[c] * shapes[c][j].1).sum::<f64>() / ei))
        .collect();
    let deflection = Deflection {
        ei, live_in, live_limit_in: l * 12.0 / i.live_limit, live_combo: live_combo.clone(),
        dead_in, total_in, total_limit_in: l * 12.0 / i.total_limit, shape,
    };

    let item = |name: &str, demand: f64, capacity: f64, unit: &str, combo: &str| {
        let ratio = if capacity > 0.0 { demand / capacity } else { f64::INFINITY };
        BeamItem { name: name.into(), demand, capacity, unit: unit.into(), ratio, combo: combo.into() }
    };
    let items = vec![
        item("Bending", cb.fb_actual, cb.fb_adj, "psi", &cb.name),
        item("Shear", cv_.fv_actual, cv_.fv_adj, "psi", &cv_.name),
        item("Bearing", required_in, i.bearing_in, "in", &cr_.name),
        item("Live deflection", live_in, deflection.live_limit_in, "in", &live_combo),
        item("Total deflection", total_in, deflection.total_limit_in, "in", &total_combo),
    ];
    let mut ratio = items.iter().map(|x| x.ratio).fold(0.0, f64::max);
    if f.rb > 50.0 {
        notes.push(format!("RB = {:.1} is over 50 (3.3.3.7): brace the compression edge closer.", f.rb));
        ratio = ratio.max(f.rb / 50.0);
    }

    let reactions: Vec<CaseReaction> = cases
        .iter()
        .zip(CASES)
        .map(|(c, name)| {
            let (a, b) = c.reactions(l);
            CaseReaction { case: name.into(), left: a, right: b }
        })
        .collect();
    let lc = [LoadCase::Dead, LoadCase::Live, LoadCase::Snow, LoadCase::RoofLive];
    let link_left = CaseLoads::new(reactions.iter().zip(lc).map(|(r, c)| CaseLoad::new(c, r.left, 0.0, 0.0)).collect());
    let link_right = CaseLoads::new(reactions.iter().zip(lc).map(|(r, c)| CaseLoad::new(c, r.right, 0.0, 0.0)).collect());
    let link = CaseLoads::new(reactions.iter().zip(lc).map(|(r, c)| CaseLoad::new(c, if r.left.abs() >= r.right.abs() { r.left } else { r.right }, 0.0, 0.0)).collect());

    // Notes an engineer should see.
    if let Some(p) = product
        && p.legacy
    {
        notes.push(format!("{} is a generic grade from before the maker library; pick the product specified (Weyerhaeuser or Boise Cascade).", p.label));
    } else if let Some(p) = product
        && p.verify
    {
        notes.push(format!("{}: some numbers are still marked ? in the code library ({}); check them against the maker's current literature.", p.label, p.source));
    }
    if shear_g.is_some() {
        notes.push("Deflection uses the maker's true E and adds shear deflection, M/(κGA) with κ = 5/6 and the maker's G.".into());
    }
    if i.member == MemberKind::Sawn && i.plies_n() > 1.0 {
        notes.push("Plies must be fastened to act together (nailing per IBC 2304.10 or the NDS built-up rules). A point load or a hanger on one side ply needs its own fastening to the other plies.".into());
    }
    if i.repetitive && i.plies_n() < 3.0 {
        notes.push("Cr needs three or more plies; it is not applied.".into());
    }
    if i.floor_live_psf > 0.0 && i.floor_trib_ft > 0.0 {
        notes.push("Floor live load is not reduced (ASCE 7 4.7 would allow it for large tributary areas).".into());
    }
    notes.push("Temperature factor Ct = 1.0: sustained temperatures up to 100 °F.".into());
    if !i.point_loads.is_empty() {
        notes.push("Point loads need a post or blocking below the beam's support to carry them; check the post and its bearing too.".into());
    }

    let mut steps = steps(i, &sec, &f, &uniform, &cb, &cv_, &bearing, &deflection, support.map(|s| s.1), dead_factor);
    steps.insert(2, reaction_step(l, &reactions, &cb));

    Ok(WoodBeamResult {
        section: sec,
        factors: f,
        uniform,
        combos,
        reactions,
        bearing,
        deflection,
        items,
        governing_combo: gov_name,
        stations: gov_stations,
        steps,
        link_left,
        link_right,
        link,
        ratio,
        passes: ratio <= 1.0,
        notes,
    })
}

/// Reactions of the combination that governs bending, from the reactions
/// of each case (superposition), so the free body can be checked by hand.
fn reaction_step(l: f64, reactions: &[CaseReaction], c: &ComboCheck) -> Step {
    let names = ["D", "L", "S", "Lr"];
    let mut left = Vec::new();
    let mut right = Vec::new();
    let mut total = 0.0;
    for (k, r) in reactions.iter().enumerate() {
        let f = c.k[k];
        if f == 0.0 || (r.left == 0.0 && r.right == 0.0) {
            continue;
        }
        total += f * (r.left + r.right);
        let fk = if f == 1.0 { String::new() } else { format!("{}×", trim2(f)) };
        left.push(format!("{fk}{} ({})", n0(r.left), names[k]));
        right.push(format!("{fk}{} ({})", n0(r.right), names[k]));
    }
    let join = |v: &[String]| if v.is_empty() { "0".to_string() } else { v.join(" + ") };
    Step {
        title: format!("Reactions, {}", c.name),
        formula: "R_A = Σ P_i (L − a_i) / L;  R_B = Σ P_i − R_A".into(),
        subst: format!("R_A = {};  R_B = {}", join(&left), join(&right)),
        result: format!("R_A = {} lb;  R_B = {} lb;  R_A + R_B = {} lb, the whole factored load", n0(c.r_left), n0(c.r_right), n0(total)),
        cites: vec![],
    }
}

#[allow(clippy::too_many_arguments)]
fn steps(
    i: &WoodBeamInput,
    sec: &Section,
    f: &Factors,
    uniform: &[f64; 4],
    cb: &ComboCheck,
    cv: &ComboCheck,
    b: &Bearing,
    d: &Deflection,
    support: Option<&str>,
    dead_factor: f64,
) -> Vec<Step> {
    let mut out = Vec::new();
    let step = |title: &str, formula: &str, subst: String, result: String, cites: Vec<Cite>| Step {
        title: title.into(), formula: formula.into(), subst, result, cites,
    };
    out.push(step(
        "Section",
        "A = b·d;  S = b·d²/6;  I = b·d³/12",
        format!("b = {:.3} in, d = {:.3} in", sec.b, sec.d),
        format!("A = {:.2} in², S = {:.1} in³, I = {:.1} in⁴, self-weight {:.1} plf", sec.area, sec.s, sec.i, sec.weight_plf),
        vec![],
    ));
    let entered = entered_loads(i);
    let self_wt = if i.self_weight { format!(" + {:.1} self", sec.weight_plf) } else { String::new() };
    let subst = match &i.strips {
        Some(strips) if !strips.is_empty() => {
            let mut parts: Vec<String> = strips
                .iter()
                .map(|s| {
                    let name = if s.label.is_empty() { "strip".to_string() } else { s.label.clone() };
                    let cases: Vec<String> = ["dead", "live", "snow", "roof_live"]
                        .iter()
                        .zip(["D", "L", "S", "Lr"])
                        .filter_map(|(id, c)| {
                            let a = s.amount(id)?;
                            (a.value != 0.0).then(|| {
                                if a.unit == "psf" {
                                    format!("{c} {}×{}", trim2(s.width_ft), trim2(a.value))
                                } else {
                                    format!("{c} {}", trim2(s.in_unit(id, "plf", i.span_ft)))
                                }
                            })
                        })
                        .collect();
                    format!("{name}: {}", if cases.is_empty() { "0".into() } else { cases.join(", ") })
                })
                .collect();
            if i.self_weight {
                parts.push(format!("self-weight D {:.1}", sec.weight_plf));
            }
            parts.join(";  ")
        }
        _ => format!(
            "D = {}×{} + {}×{} + {} wall{self_wt};  L = {}×{};  S = {}×{};  Lr = {}×{}",
            i.floor_trib_ft, i.floor_dead_psf, i.roof_trib_ft, i.roof_dead_psf, i.wall_plf,
            i.floor_trib_ft, i.floor_live_psf, i.roof_trib_ft, i.roof_snow_psf, i.roof_trib_ft, i.roof_live_psf
        ),
    };
    let extra = match (entered.lines.len(), entered.points.len()) {
        (0, 0) => String::new(),
        (a, b) => format!(" plus {a} partial and {b} point load(s), drawn on the elevation"),
    };
    out.push(step(
        "Uniform loads by case",
        "w = trib × psf (+ wall, self-weight for dead)",
        subst,
        format!("D {} plf, L {} plf, S {} plf, Lr {} plf{extra}", n0(uniform[0]), n0(uniform[1]), n0(uniform[2]), n0(uniform[3])),
        vec![],
    ));
    let mut fac = vec![nds("Table 2.3.2", "Load duration factor"), nds("4.3", "Adjustment of reference design values")];
    fac.extend(f.cites.iter().filter(|c| c.loc != "4.3").cloned());
    let size = match i.member {
        MemberKind::Sawn => format!("CF = {:.2} (size)", f.cf),
        MemberKind::Glulam => format!("CV = {:.3} (volume)", f.cv),
        MemberKind::Scl => format!("CV = (12/d)^n = {:.3} (maker's depth factor)", f.cv),
        MemberKind::Timber => format!("CF = {:.3} (beams and stringers over 12 in.: (12/d)^(1/9))", f.cf),
    };
    out.push(step(
        "Adjustment factors",
        "Fb′ = Fb·CD·CM·Ct·CL·CF·CV·Ci·Cr  (CL and CV: lesser governs)",
        format!(
            "Fb = {} psi, Fv = {} psi, Fc⊥ = {} psi, E = {} psi;  CM = {:.2}/{:.2}/{:.2}/{:.2} (Fb/Fv/Fc⊥/E), Ct = {:.2}, Ci = {:.2}, Cr = {:.2}, {size}",
            n0(f.fb), n0(f.fv), n0(f.fc_perp), n0(f.e), f.cm_fb, f.cm_fv, f.cm_fc_perp, f.cm_e, f.ct, f.ci_fb, f.cr
        ),
        format!(
            "CD is per combination: 0.9 D, 1.0 D+L, 1.15 snow, 1.25 roof live; combinations from {} 2.4.1",
            ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone())
        ),
        fac,
    ));
    if f.le_in > 0.0 {
        out.push(step(
            "Beam stability",
            "RB = √(ℓe·d/b²);  FbE = 1.20·Emin′/RB²;  CL from Eq. 3.3-6",
            format!("ℓu = {:.1} in → ℓe = {:.1} in;  Emin′ = {} psi", i.unbraced_ft * 12.0, f.le_in, n0(f.e_min_adj)),
            format!("RB = {:.2}, FbE = {} psi, CL = {:.3} ({})", f.rb, n0(f.fbe), cb.cl, cb.name),
            vec![nds("3.3.3", "Beam stability factor"), nds("Table 3.3.3", "Effective length for bending members"), nds("Eq. 3.3-5", "Slenderness ratio for bending members"), nds("Eq. 3.3-6", "Beam stability factor")],
        ));
    } else {
        out.push(step(
            "Beam stability",
            "CL = 1.0 when the compression edge is braced along its length",
            "ℓu = 0 (joists, rafters or sheathing hold the top edge)".into(),
            "CL = 1.0".into(),
            vec![nds("3.3.3", "Beam stability factor")],
        ));
    }
    out.push(step(
        &format!("Bending, {}", cb.name),
        "fb = M/S ≤ Fb′",
        format!("M = {} ft·lb at {:.2} ft;  CD = {};  Fb* = {} psi", n0(cb.m), cb.x_m, cb.cd, n0(cb.fb_star)),
        format!("fb = {} psi ≤ Fb′ = {} psi → {:.0}%", n0(cb.fb_actual), n0(cb.fb_adj), cb.bending_ratio * 100.0),
        vec![nds("3.3", "Bending members: flexure")],
    ));
    out.push(step(
        &format!("Shear, {}", cv.name),
        "fv = 3V/(2bd) ≤ Fv′ = Fv·CD·CM·Ct·Ci",
        format!("V = {} lb with loads within d = {:.2} in of the support face left out", n0(cv.v_design), sec.d),
        format!("fv = {} psi ≤ Fv′ = {} psi → {:.0}%", n0(cv.fv_actual), n0(cv.fv_adj), cv.shear_ratio * 100.0),
        vec![nds("3.4.2", "Actual shear stress parallel to grain"), nds("Eq. 3.4-2", "Shear stress in a rectangular bending member"), nds("3.4.3", "Shear design at supports")],
    ));
    out.push(step(
        "Bearing",
        "ℓb,req = R / (Fc⊥′ · b);  Fc⊥′ = Fc⊥·CM·Ct·Cb, Cb = 1 at a member end",
        format!(
            "R = {} lb;  Fc⊥′ beam = {} psi{}",
            n0(b.reaction), n0(b.fc_perp_beam),
            support.map(|s| format!(", {s} studs/plate = {} psi", n0(b.fc_perp_support))).unwrap_or_default()
        ),
        format!(
            "ℓb,req = {:.2} in ≤ {:.2} in provided{}",
            b.required_in, b.provided_in,
            if b.jacks > 0 { format!(";  {} jack stud(s) of 1.5 in each end", b.jacks) } else { String::new() }
        ),
        vec![nds("3.10", "Design for bearing")],
    ));
    out.push(step(
        "Deflection",
        "Δ by superposition of each case, EI = E′·I",
        format!("E′I = {:.3}×10⁶ lb·in²;  dead Δ = {:.3} in;  total uses {}×D + {}", d.ei / 1e6, d.dead_in, dead_factor, d.live_combo),
        format!(
            "Δ transient = {:.3} in ≤ L/{} = {:.3} in;  Δ total = {:.3} in ≤ L/{} = {:.3} in",
            d.live_in, i.live_limit, d.live_limit_in, d.total_in, i.total_limit, d.total_limit_in
        ),
        vec![nds("3.5", "Bending members: deflection"), nds("3.5.2", "Long-term loading")],
    ));
    out
}

/// One row of the sizing table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SizeOption {
    pub family: String,
    pub label: String,
    pub pick: SectionPick,
    pub ratio: f64,
    /// What governs ("Bending", "Live deflection", ...).
    pub governs: String,
    pub weight_plf: f64,
    pub passes: bool,
}

/// Every common section for the same span and loads, lightest passing
/// first within each family. The sheet's own species, grade and
/// conditions carry over.
pub fn size_options(i: &WoodBeamInput) -> Vec<SizeOption> {
    let mut picks: Vec<(String, SectionPick)> = Vec::new();
    let base = i.pick();
    for plies in [2.0, 3.0, 4.0] {
        for nom in [Nominal::N2x6, Nominal::N2x8, Nominal::N2x10, Nominal::N2x12] {
            picks.push(("Sawn".into(), SectionPick { member: MemberKind::Sawn, plies, nominal: nom, ..base.clone() }));
        }
    }
    // SCL families use the sheet's own product when it is of that family,
    // else the first the maker library lists.
    let scl_of = |fam: &str| -> Option<String> {
        products::scl(&i.scl).filter(|p| p.family == fam && p.beam).or_else(|| products::first_of(fam)).map(|p| p.key.clone())
    };
    if let Some(key) = scl_of("LVL") {
        for plies in [2.0, 3.0] {
            for d in [7.25, 9.25, 9.5, 11.25, 11.875, 14.0, 16.0, 18.0] {
                picks.push(("LVL".into(), SectionPick { member: MemberKind::Scl, plies, scl: key.clone(), ply_width_in: 1.75, depth_in: d, ..base.clone() }));
            }
        }
    }
    if let Some(key) = scl_of("PSL") {
        for w in [3.5, 5.25] {
            for d in [9.25, 11.25, 11.875, 14.0, 16.0, 18.0] {
                picks.push(("PSL".into(), SectionPick { member: MemberKind::Scl, plies: 1.0, scl: key.clone(), ply_width_in: w, depth_in: d, ..base.clone() }));
            }
        }
    }
    if let Some(key) = scl_of("LSL") {
        for w in [1.75, 3.5] {
            for d in [7.25, 9.25, 9.5, 11.25, 11.875, 14.0, 16.0] {
                picks.push(("LSL".into(), SectionPick { member: MemberKind::Scl, plies: if w < 2.0 { 2.0 } else { 1.0 }, scl: key.clone(), ply_width_in: w, depth_in: d, ..base.clone() }));
            }
        }
    }
    for t in TIMBERS {
        picks.push(("Timber".into(), SectionPick { member: MemberKind::Timber, timber: (*t).into(), ..base.clone() }));
    }
    let mut out: Vec<SizeOption> = picks
        .into_iter()
        .filter_map(|(family, pick)| {
            let trial = i.with_pick(&pick);
            let r = check_beam(&trial).ok()?;
            if i.max_width_in > 0.0 && r.section.b > i.max_width_in + 1e-6 {
                return None;
            }
            let gov = r.items.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio))?;
            Some(SizeOption {
                family,
                label: r.section.label.clone(),
                pick,
                ratio: r.ratio,
                governs: gov.name.clone(),
                weight_plf: r.section.weight_plf,
                passes: r.passes,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        a.family
            .cmp(&b.family)
            .then(b.passes.cmp(&a.passes))
            .then(a.weight_plf.total_cmp(&b.weight_plf))
    });
    // Per family: the lightest few that pass, then the strongest that fails.
    let mut kept = Vec::new();
    for fam in ["Sawn", "LVL", "PSL", "LSL", "Glulam", "Timber"] {
        let rows: Vec<&SizeOption> = out.iter().filter(|o| o.family == fam).collect();
        let passing: Vec<&SizeOption> = rows.iter().copied().filter(|o| o.passes).take(3).collect();
        if passing.is_empty() {
            if let Some(best) = rows.iter().min_by(|a, b| a.ratio.total_cmp(&b.ratio)) {
                kept.push((*best).clone());
            }
        } else {
            kept.extend(passing.into_iter().cloned());
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simple(span: f64, w_dead: f64, w_live: f64) -> WoodBeamInput {
        WoodBeamInput {
            span_ft: span,
            bearing_in: 3.0,
            support: Support::Beam,
            floor_trib_ft: 1.0,
            floor_dead_psf: w_dead,
            floor_live_psf: w_live,
            roof_trib_ft: 0.0,
            wall_plf: 0.0,
            self_weight: false,
            nominal: Nominal::N2x10,
            ..WoodBeamInput::default()
        }
    }

    #[test]
    fn a_2_ply_2x10_by_hand() {
        // (2) 2x10 DF-L No.2, 10 ft, 100 plf D + 200 plf L.
        let r = check_beam(&simple(10.0, 100.0, 200.0)).unwrap();
        assert_eq!(r.section.label, "(2) 2x10 DF-L No.2");
        let s = 3.0 * 9.25 * 9.25 / 6.0;
        let dl = r.combos.iter().find(|c| c.name == "D + L").unwrap();
        assert!((dl.m - 300.0 * 100.0 / 8.0).abs() < 1e-6);
        // Fb' = 900 × CD 1.0 × CF 1.1 = 990 psi.
        assert!((dl.fb_adj - 990.0).abs() < 1e-9);
        assert!((dl.fb_actual - 3750.0 * 12.0 / s).abs() < 1e-6);
        // Shear at d + half bearing from the support: V = w(L/2 − a).
        let a = (1.5 + 9.25) / 12.0;
        assert!((dl.v_design - 300.0 * (5.0 - a)).abs() < 1.0, "{}", dl.v_design);
        // 5wL⁴/384EI for the live load.
        let ei = 1.6e6 * 3.0 * 9.25f64.powi(3) / 12.0;
        let exact = 5.0 * (200.0 / 12.0) * 120f64.powi(4) / (384.0 * ei);
        assert!((r.deflection.live_in / exact - 1.0).abs() < 1e-3);
        // fb = 1,052 psi over 990 psi: two plies are not enough, three are.
        assert!((r.items[0].ratio - 1.0625).abs() < 1e-3, "{:?}", r.items);
        let three = check_beam(&WoodBeamInput { plies: 3.0, ..simple(10.0, 100.0, 200.0) }).unwrap();
        assert!(three.passes, "{:?}", three.items);
    }

    #[test]
    fn maker_scl_adds_shear_deflection() {
        // The makers' uniform-load formula: Δ = 270wL⁴/(Ebd³) + 28.8wL²/(Ebd)
        // (w plf, L ft, in.), which is 5wL⁴/384EI + wL²/(8κGA) with G = E/16.
        let mut i = simple(16.0, 0.0, 400.0);
        i.member = MemberKind::Scl;
        i.scl = "wy-tj-9020-2024/Microllam-2.0E".into();
        i.plies = 2.0;
        i.ply_width_in = 1.75;
        i.depth_in = 14.0;
        let r = check_beam(&i).unwrap();
        let (w, l, e, b, d): (f64, f64, f64, f64, f64) = (400.0, 16.0, 2.0e6, 3.5, 14.0);
        let tj = 270.0 * w * l.powi(4) / (e * b * d.powi(3)) + 28.8 * w * l * l / (e * b * d);
        assert!((r.deflection.live_in / tj - 1.0).abs() < 2e-3, "{} vs {tj}", r.deflection.live_in);
        // CV = (12/14)^0.136 on Fb.
        assert!((r.factors.cv - (12.0f64 / 14.0).powf(0.136)).abs() < 1e-9);
    }

    #[test]
    fn timber_beam_reads_table_4d() {
        let mut i = simple(12.0, 100.0, 200.0);
        i.member = MemberKind::Timber;
        i.timber = "6x16".into();
        i.grade = Grade::No1;
        let r = check_beam(&i).unwrap();
        // Beams and stringers DF-L No.1: Fb 1350; 15.5 in deep: CF = (12/15.5)^(1/9).
        assert_eq!(r.factors.fb, 1350.0);
        assert!((r.factors.cf - (12.0f64 / 15.5).powf(1.0 / 9.0)).abs() < 1e-9);
        assert_eq!((r.section.b, r.section.d), (5.5, 15.5));
        i.grading = Grading::Msr;
        assert!(check_beam(&i).is_err());
    }

    #[test]
    fn southern_pine_has_no_size_factor() {
        let mut i = simple(10.0, 100.0, 200.0);
        i.species = Species::SouthernPine;
        let r = check_beam(&i).unwrap();
        assert_eq!((r.factors.fb, r.factors.cf), (800.0, 1.0));
        assert_eq!(r.section.label, "(2) 2x10 SP No.2");
    }

    #[test]
    fn snow_gets_its_load_duration() {
        let mut i = simple(12.0, 0.0, 0.0);
        i.floor_trib_ft = 0.0;
        i.roof_trib_ft = 10.0;
        i.roof_dead_psf = 15.0;
        i.roof_snow_psf = 40.0;
        i.roof_live_psf = 20.0;
        let r = check_beam(&i).unwrap();
        // ASCE 7-22 (the default): strength-level snow enters ASD as 0.7S.
        let ds = r.combos.iter().find(|c| c.name == "D + 0.7S").unwrap();
        assert_eq!(ds.cd, 1.15);
        let dlr = r.combos.iter().find(|c| c.name == "D + Lr").unwrap();
        assert_eq!(dlr.cd, 1.25);
        assert_eq!(r.items[0].combo, "D + 0.7S");
        // No floor live: no D + L combination.
        assert!(r.combos.iter().all(|c| c.name != "D + L"));
        // ASCE 7-16: service-level snow at 1.0S, so the moment is larger.
        i.asce7 = "asce-7-16".into();
        let r16 = check_beam(&i).unwrap();
        let ds16 = r16.combos.iter().find(|c| c.name == "D + S").unwrap();
        assert!(ds16.m > ds.m * 1.2, "{} vs {}", ds16.m, ds.m);
    }

    #[test]
    fn an_unbraced_beam_loses_bending_strength() {
        let mut i = simple(16.0, 50.0, 100.0);
        i.member = MemberKind::Scl;
        i.plies = 2.0;
        i.depth_in = 14.0;
        let braced = check_beam(&i).unwrap();
        i.unbraced_ft = 16.0;
        let free = check_beam(&i).unwrap();
        let cl = free.combos.iter().find(|c| c.name == "D + L").unwrap().cl;
        assert!(cl < 1.0, "{cl}");
        assert!(free.items[0].ratio > braced.items[0].ratio);
        // ℓu/d = 13.7: ℓe = 1.63ℓu + 3d.
        assert!((free.factors.le_in - (1.63 * 192.0 + 42.0)).abs() < 1e-9);
    }

    #[test]
    fn glulam_takes_the_lesser_of_cl_and_cv() {
        let mut i = simple(30.0, 200.0, 400.0);
        i.member = MemberKind::Glulam;
        i.width_in = 5.5;
        i.depth_in = 24.0;
        let r = check_beam(&i).unwrap();
        let cv = (21.0f64 / 30.0).powf(0.1) * (12.0f64 / 24.0).powf(0.1) * (5.125f64 / 5.5).powf(0.1);
        assert!((r.factors.cv - cv).abs() < 1e-12);
        let dl = r.combos.iter().find(|c| c.name == "D + L").unwrap();
        assert!((dl.fb_adj - 2400.0 * cv).abs() < 1e-6);
    }

    #[test]
    fn soft_jack_studs_govern_bearing() {
        let mut i = simple(8.0, 300.0, 500.0);
        i.support = Support::SpfStuds;
        let r = check_beam(&i).unwrap();
        assert_eq!(r.bearing.fc_perp, 425.0);
        let need = 3200.0 / (425.0 * 3.0);
        assert!((r.bearing.required_in - need).abs() < 1e-6);
        assert_eq!(r.bearing.jacks, 2);
    }

    #[test]
    fn wet_scl_is_refused_and_wet_sawn_is_reduced() {
        let mut i = simple(10.0, 100.0, 200.0);
        i.wet = true;
        let r = check_beam(&i).unwrap();
        // 900 × 1.1 = 990 ≤ 1150: CM for Fb stays 1.0; Fv 0.97, E 0.9.
        assert_eq!((r.factors.cm_fb, r.factors.cm_fv, r.factors.cm_e), (1.0, 0.97, 0.9));
        i.member = MemberKind::Scl;
        assert!(check_beam(&i).is_err());
    }

    #[test]
    fn a_post_from_above_and_its_reactions() {
        let mut i = simple(12.0, 0.0, 0.0);
        i.floor_trib_ft = 0.0;
        i.point_loads.push(PointLoad { label: "P1".into(), x_ft: 4.0, dead: 1500.0, live: 3000.0, ..Default::default() });
        let r = check_beam(&i).unwrap();
        let d = &r.reactions[0];
        assert!((d.left - 1000.0).abs() < 1e-9 && (d.right - 500.0).abs() < 1e-9);
        assert_eq!(r.link_left.axial(LoadCase::Live), 2000.0);
        let dl = r.combos.iter().find(|c| c.name == "D + L").unwrap();
        assert!((dl.m - 4500.0 * 4.0 * 8.0 / 12.0).abs() < 1e-6);
    }

    #[test]
    fn the_sizing_table_offers_passing_sections() {
        let rows = size_options(&WoodBeamInput::default());
        assert!(rows.iter().any(|r| r.family == "Sawn" && r.passes));
        assert!(rows.iter().any(|r| r.family == "LVL" && r.passes));
        for fam in ["Sawn", "LVL", "PSL", "LSL", "Glulam", "Timber"] {
            let w: Vec<f64> = rows.iter().filter(|r| r.family == fam && r.passes).map(|r| r.weight_plf).collect();
            assert!(w.windows(2).all(|p| p[0] <= p[1]), "{fam} {w:?}");
        }
    }

    #[test]
    fn the_sizing_table_keeps_to_the_wall() {
        let i = WoodBeamInput { max_width_in: 3.5, ..WoodBeamInput::default() };
        let rows = size_options(&i);
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|r| !r.label.starts_with("(3)") && !r.label.starts_with("(4)") && !r.label.contains("5 1/")));
    }

    #[test]
    fn inch_labels() {
        assert_eq!(fmt_in(1.75), "1 3/4");
        assert_eq!(fmt_in(11.875), "11 7/8");
        assert_eq!(fmt_in(3.5), "3 1/2");
        assert_eq!(fmt_in(5.125), "5 1/8");
        assert_eq!(fmt_in(12.0), "12");
    }
}
