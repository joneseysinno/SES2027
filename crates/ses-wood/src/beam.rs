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

/// What one end of the beam bears on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BearsOn {
    /// Jack studs (and the plates under them) of a wood wall: bearing
    /// length is 1.5 in per stud.
    #[default]
    JackStuds,
    /// A post: its depth along the beam is the bearing length. Only the
    /// beam's own Fc⊥ is checked (the post's end grain is far stronger).
    Post,
    /// A wood plate or sill of a given length (its Fc⊥ is checked too).
    Plate,
    /// Concrete, masonry or steel: only the beam's own Fc⊥ is checked.
    Hard,
    /// A face-mount hanger: the beam ends at the face of the support. The
    /// seat length is checked for the beam's Fc⊥; the hanger's own rating
    /// is the maker's.
    Hanger,
}

impl BearsOn {
    pub fn label(self) -> &'static str {
        match self {
            Self::JackStuds => "jack studs",
            Self::Post => "a post",
            Self::Plate => "a wood plate",
            Self::Hard => "concrete, masonry or steel",
            Self::Hanger => "a hanger",
        }
    }
}

/// One end of the beam: what it bears on and how long the bearing is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EndSupport {
    #[serde(default)]
    pub on: BearsOn,
    /// Jack studs under this end. Zero: as many as bearing needs (Auto).
    #[serde(default)]
    pub studs: f64,
    /// Species of the studs or the plate (softer than the beam, usually).
    #[serde(default = "default_stud_species")]
    pub species: Species,
    /// Bearing length along the beam for a post, plate, wall or hanger, in.
    #[serde(default = "default_seat_in")]
    pub length_in: f64,
}

fn default_stud_species() -> Species {
    Species::Spf
}

fn default_seat_in() -> f64 {
    3.5
}

impl Default for EndSupport {
    fn default() -> Self {
        Self { on: BearsOn::JackStuds, studs: 0.0, species: default_stud_species(), length_in: default_seat_in() }
    }
}

/// How the design span is measured (NDS 3.2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpanRule {
    /// The opening plus half the bearing provided at each end: centre to
    /// centre of bearing, where the reactions act.
    #[default]
    CenterOfBearing,
    /// NDS 3.2.1: the opening plus half the bearing *required* at each end
    /// (shorter, so it can only lower the numbers).
    HalfRequired,
}

/// One family the sizing table tries (the engineer ticks these; ADR 0080).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "family", rename_all = "snake_case")]
pub enum SizeTry {
    /// Built-up plies of 2x6 to 2x12 of one stock, 2 to `max_plies` plies.
    Sawn {
        species: Species,
        #[serde(default)]
        grading: Grading,
        #[serde(default)]
        grade: Grade,
        #[serde(default = "default_msr")]
        msr: String,
        #[serde(default = "three")]
        max_plies: f64,
    },
    /// Solid timbers, 6x8 to 10x16, of one species and grade.
    Timber { species: Species, #[serde(default)] grade: Grade },
    /// Glulam of one combination, the usual widths and depths.
    Glulam { glulam: String },
    /// One maker's LVL, PSL or LSL product.
    Scl { scl: String },
}

fn three() -> f64 {
    3.0
}

impl SizeTry {
    /// What the sizing table calls the family.
    pub fn label(&self) -> String {
        match self {
            Self::Sawn { species, grading, grade, msr, max_plies } => {
                let stock = Stock { species: *species, grading: *grading, grade: *grade, msr };
                format!("Built-up 2x {} (2 to {} plies)", stock.label(), max_plies.round().max(2.0))
            }
            Self::Timber { species, grade } => format!("Timber {} {}", species.short(), grade.label()),
            Self::Glulam { glulam } => products::glulam(glulam).map(|p| format!("Glulam {}", p.label)).unwrap_or_else(|| format!("Glulam {glulam}")),
            Self::Scl { scl } => products::scl(scl).map(|p| format!("{} {}", p.family, p.label)).unwrap_or_else(|| scl.clone()),
        }
    }

    /// The families a new sheet tries: built-up DF-L No.2, the first
    /// LVL in the maker library, and 24F-V4 glulam.
    pub fn defaults() -> Vec<SizeTry> {
        let mut out = vec![SizeTry::Sawn { species: Species::DougFirLarch, grading: Grading::Visual, grade: Grade::No2, msr: default_msr(), max_plies: 3.0 }];
        if let Some(p) = products::first_of("LVL") {
            out.push(SizeTry::Scl { scl: p.key.clone() });
        }
        out.push(SizeTry::Glulam { glulam: "24F-V4".into() });
        out
    }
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

/// What the sheet checks. Flat where it can be, so each field is one row
/// on the form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WoodBeamInput {
    /// Clear opening between the faces of the supports, ft.
    pub opening_ft: f64,
    /// The left end (A), and the right end (B) unless `same_ends`.
    #[serde(default)]
    pub left: EndSupport,
    #[serde(default)]
    pub right: EndSupport,
    /// Both ends bear on the same thing (the right end copies the left).
    #[serde(default = "yes")]
    pub same_ends: bool,
    #[serde(default)]
    pub span_rule: SpanRule,

    /// The section on the sheet. Until `kept` it follows the sizing
    /// table's Suggested section (the lightest that passes in the first
    /// family tried); Use keeps one.
    pub member: MemberKind,
    /// The engineer picked this section (Use); false while it follows
    /// Suggested.
    #[serde(default)]
    pub kept: bool,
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
    /// Deepest section the sizing table may offer, in (the room above a
    /// header). Zero: any depth.
    #[serde(default)]
    pub max_depth_in: f64,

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

    /// Every load on the beam, one list: an area load (psf × LW), a line
    /// load (plf) over the span or from–to, or a point load (lb) at x.
    /// x, from and to are measured from the left reaction.
    #[serde(default)]
    pub loads: Vec<TypedLoad>,
    /// Add the beam's own weight to dead.
    #[serde(default = "yes")]
    pub self_weight: bool,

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
    /// A new sheet: a 6 ft opening on jack studs (Auto), no loads yet, and
    /// a section that follows the sizing table until one is kept.
    fn default() -> Self {
        Self {
            opening_ft: 6.0,
            left: EndSupport::default(),
            right: EndSupport::default(),
            same_ends: true,
            span_rule: SpanRule::CenterOfBearing,
            member: MemberKind::Sawn,
            kept: false,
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
            max_depth_in: 0.0,
            wet: false,
            incised: false,
            repetitive: false,
            unbraced_ft: 0.0,
            loads: Vec::new(),
            self_weight: true,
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

    /// The two ends as checked: the right copies the left when
    /// `same_ends`.
    pub fn ends(&self) -> [EndSupport; 2] {
        if self.same_ends { [self.left.clone(), self.left.clone()] } else { [self.left.clone(), self.right.clone()] }
    }
}

/// Where the beam starts and stops, and the span it is checked over.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Geometry {
    pub opening_ft: f64,
    /// Bearing length provided at each end (A, B), in.
    pub bearing_in: [f64; 2],
    /// Jack studs at each end (0 when the end is not on studs).
    pub studs: [u32; 2],
    /// From the end of the span to the face of each support, in (the
    /// shear check leaves out loads within d of the face).
    pub face_in: [f64; 2],
    /// Opening plus the bearing at each end (a hanger adds none).
    pub beam_length_ft: f64,
    /// Design span: where the reactions act.
    pub span_ft: f64,
}

/// The layout before the check has run (one stud at an Auto end), for a
/// picture drawn while the inputs cannot be checked.
pub fn first_layout(i: &WoodBeamInput) -> Geometry {
    layout(i, [1, 1], [0.0, 0.0])
}

/// The layout with `auto` jack studs at an Auto end and `required` bearing
/// (for the NDS 3.2.1 span rule).
fn layout(i: &WoodBeamInput, auto: [u32; 2], required: [f64; 2]) -> Geometry {
    let ends = i.ends();
    let mut g = Geometry { opening_ft: i.opening_ft, ..Geometry::default() };
    let mut length = i.opening_ft;
    let mut span = i.opening_ft;
    for e in 0..2 {
        let end = &ends[e];
        let lb = match end.on {
            BearsOn::JackStuds => {
                let n = if end.studs >= 1.0 { end.studs.round() as u32 } else { auto[e].max(1) };
                g.studs[e] = n;
                1.5 * n as f64
            }
            _ => end.length_in,
        };
        g.bearing_in[e] = lb;
        if end.on == BearsOn::Hanger {
            continue;
        }
        length += lb / 12.0;
        let half = match i.span_rule {
            SpanRule::CenterOfBearing => lb / 2.0,
            SpanRule::HalfRequired => required[e].min(lb) / 2.0,
        };
        g.face_in[e] = half;
        span += half / 12.0;
    }
    g.beam_length_ft = length;
    g.span_ft = span;
    g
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

/// Bearing at one end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bearing {
    /// "A" (left) or "B" (right).
    #[serde(default)]
    pub end: String,
    /// What the end bears on, in words.
    #[serde(default)]
    pub on: String,
    /// The combination with the largest reaction at this end.
    #[serde(default)]
    pub combo: String,
    /// Largest reaction of any combination, lb.
    pub reaction: f64,
    pub fc_perp_beam: f64,
    pub fc_perp_support: f64,
    /// The smaller of the two, psi.
    pub fc_perp: f64,
    pub required_in: f64,
    pub provided_in: f64,
    /// 1.5 in jack studs needed under this end (when on studs).
    pub jacks: u32,
}

impl Bearing {
    pub fn ratio(&self) -> f64 {
        if self.provided_in > 0.0 { self.required_in / self.provided_in } else { f64::INFINITY }
    }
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
    /// Opening, bearing, beam length and design span.
    #[serde(default)]
    pub geometry: Geometry,
    pub section: Section,
    pub factors: Factors,
    /// Line loads by case from the surfaces, wall, and self-weight, plf.
    pub uniform: [f64; 4],
    pub combos: Vec<ComboCheck>,
    pub reactions: Vec<CaseReaction>,
    /// The end that governs bearing.
    pub bearing: Bearing,
    /// Both ends, A then B.
    #[serde(default)]
    pub bearings: Vec<Bearing>,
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

/// The section the input names (with the product, for glulam and SCL).
pub fn section_of(i: &WoodBeamInput) -> Result<(Section, Option<&'static Product>), String> {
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

/// Reference values and the adjustment factors that do not depend on the
/// load combination, for `sec` over `span_ft`.
pub fn factors(i: &WoodBeamInput, sec: &Section, product: Option<&Product>, span_ft: f64) -> Result<Factors, String> {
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
            let l = span_ft.max(1e-6);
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

/// Loads by case, and the full-span part (plf) of them.
pub fn case_loads(i: &WoodBeamInput, sec: &Section, l: f64) -> Result<([SpanLoads; 4], [f64; 4]), String> {
    let entered = entered_loads(i, l);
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
    for b in entered.bands.iter().filter(|b| !b.full) {
        let (a, e) = (b.from_ft, b.to_ft.min(l));
        if a < 0.0 || a >= l {
            return Err(format!("{} starts off the span (0 to {} ft)", b.label, trim2(l)));
        }
        for (k, w) in b.w.into_iter().enumerate() {
            if w != 0.0 && e > a {
                cases[k].pieces.push(Piece { x0: a, x1: e, w });
            }
        }
    }
    for p in &entered.points {
        if !(p.x_ft >= 0.0 && p.x_ft <= l) {
            return Err(format!("{} is off the span (0 to {} ft)", p.label, trim2(l)));
        }
        for (k, v) in p.p.into_iter().enumerate() {
            if v != 0.0 {
                cases[k].points.push(Point { x: p.x_ft, p: v });
            }
        }
    }
    Ok((cases, uniform))
}

/// The four gravity cases the ASD combinations use, by load type id.
pub const GRAVITY: [&str; 4] = ["dead", "live", "snow", "roof_live"];

/// The short name of a load type ("D", "W", "E").
pub fn short_case(id: &str) -> String {
    match id {
        "dead" => "D",
        "live" => "L",
        "snow" => "S",
        "roof_live" => "Lr",
        "wind" => "W",
        "seismic" => "E",
        "rain" => "R",
        "ice" => "Di",
        "earth" => "H",
        other => other,
    }
    .to_string()
}

/// One amount as entered: its type, value and unit ("D", 12, "psf").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnteredAmount {
    pub case: String,
    pub value: f64,
    pub unit: String,
    /// Not one of D, L, S, Lr: shown, not checked.
    pub not_gravity: bool,
}

/// A distributed load as entered, over its extent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnteredBand {
    /// Its label, or W1, W2 by position.
    pub label: String,
    /// Row in the load list.
    pub row: usize,
    pub from_ft: f64,
    pub to_ft: f64,
    /// Over the whole span.
    pub full: bool,
    /// Load width (tributary), ft; zero for a line load.
    pub width_ft: f64,
    /// plf by case (D, L, S, Lr).
    pub w: [f64; 4],
    pub amounts: Vec<EnteredAmount>,
}

/// One point load as entered, lb by case (D, L, S, Lr).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnteredPoint {
    pub label: String,
    pub row: usize,
    pub x_ft: f64,
    pub p: [f64; 4],
    pub amounts: Vec<EnteredAmount>,
}

/// The loads as the engineer entered them, read the same way the check
/// reads them. Pictures draw from this so they follow every edit, even
/// while the check itself cannot run (a load off the span).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct EnteredLoads {
    /// Full-span line loads by case, plf, without the beam's own weight.
    pub uniform: [f64; 4],
    pub bands: Vec<EnteredBand>,
    pub points: Vec<EnteredPoint>,
}

fn tag(label: &str, letter: char, n: usize) -> String {
    if label.trim().is_empty() { format!("{letter}{}", n + 1) } else { label.trim().to_string() }
}

fn amounts(t: &TypedLoad) -> Vec<EnteredAmount> {
    t.cases
        .iter()
        .filter(|c| c.value != 0.0)
        .map(|c: &CaseAmount| EnteredAmount {
            case: short_case(&c.load),
            value: c.value,
            unit: c.unit.clone(),
            not_gravity: !GRAVITY.contains(&c.load.as_str()),
        })
        .collect()
}

/// What the engineer entered, over a span of `l` ft (see [`EnteredLoads`]).
/// A row with x is a point load; any other row is distributed over from–to
/// (the whole span when both are empty).
pub fn entered_loads(i: &WoodBeamInput, l: f64) -> EnteredLoads {
    let mut out = EnteredLoads::default();
    let (mut nb, mut np) = (0, 0);
    for (row, t) in i.loads.iter().enumerate() {
        if let Some(x) = t.x_ft {
            out.points.push(EnteredPoint {
                label: tag(&t.label, 'P', np),
                row,
                x_ft: x,
                p: GRAVITY.map(|id| t.in_unit(id, "lb", l)),
                amounts: amounts(t),
            });
            np += 1;
            continue;
        }
        let from = t.from_ft.unwrap_or(0.0);
        let to = t.to_ft.unwrap_or(l);
        let (from, to) = (from.min(to), from.max(to));
        let full = from <= 1e-9 && to >= l - 1e-9;
        let extent = if full { l } else { to - from };
        let w = GRAVITY.map(|id| t.in_unit(id, "plf", extent));
        if full {
            for k in 0..4 {
                out.uniform[k] += w[k];
            }
        }
        out.bands.push(EnteredBand {
            label: tag(&t.label, 'W', nb),
            row,
            from_ft: if full { 0.0 } else { from },
            to_ft: if full { l } else { to },
            full,
            width_ft: t.width_ft,
            w,
            amounts: amounts(t),
        });
        nb += 1;
    }
    out
}

/// Shear and moment along the span of `r` under factors `k` on D, L, S,
/// Lr, with the loads within `d` of the support face left out when
/// `near_ends` is false (the shear check's own load). For the detailed
/// results' diagrams.
pub fn combo_stations(i: &WoodBeamInput, r: &WoodBeamResult, k: [f64; 4], near_ends: bool) -> Result<Vec<Station>, String> {
    let (sec, _) = section_of(i)?;
    let l = r.geometry.span_ft;
    let (cases, _) = case_loads(i, &sec, l)?;
    let a = shear_skip_ft(&r.geometry, sec.d);
    let used: Vec<SpanLoads> = if near_ends { cases.to_vec() } else { cases.iter().map(|c| c.without_ends(l, a)).collect() };
    let combo: statics::Combo<'_> = used.iter().zip(k.iter()).map(|(c, f)| (c, *f)).collect();
    Ok(statics::stations(l, &combo))
}

/// From each reaction, the length of span whose loads the shear check
/// leaves out: to the support face plus d (3.4.3.1(a)), the nearer face
/// (so less is left out, conservatively).
fn shear_skip_ft(g: &Geometry, d: f64) -> f64 {
    (g.face_in[0].min(g.face_in[1]) + d) / 12.0
}

/// Fc⊥ of the support itself when it is softer wood (studs or a plate).
fn support_fc_perp(end: &EndSupport) -> Option<(f64, &'static str)> {
    match end.on {
        BearsOn::JackStuds | BearsOn::Plate => Some((values(end.species, Grade::No2).fc_perp, end.species.short())),
        _ => None,
    }
}

/// Feet and inches to the nearest 1/8 in ("6' 3-1/2\"").
pub fn ft_in(ft: f64) -> String {
    let eighths = (ft * 96.0).round() as i64;
    let (f, rest) = (eighths / 96, eighths % 96);
    let (inch, frac) = (rest / 8, rest % 8);
    let frac = match frac {
        0 => String::new(),
        n => {
            let (mut a, mut b) = (n, 8);
            while a % 2 == 0 {
                a /= 2;
                b /= 2;
            }
            format!("-{a}/{b}")
        }
    };
    format!("{f}' {inch}{frac}\"")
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

/// Check the beam. An Auto end gets as many jack studs as its bearing
/// needs: the studs move the reaction (and so the span), so the check runs
/// again until the count settles.
pub fn check_beam(i: &WoodBeamInput) -> Result<WoodBeamResult, String> {
    if !(i.opening_ft.is_finite() && i.opening_ft > 0.0) {
        return Err("Opening must be greater than zero".into());
    }
    for (name, end) in ["A", "B"].iter().zip(i.ends()) {
        match end.on {
            BearsOn::JackStuds if !(end.studs.is_finite() && end.studs >= 0.0) => {
                return Err(format!("End {name}: jack studs must be zero (Auto) or more"));
            }
            BearsOn::JackStuds => {}
            _ if !(end.length_in.is_finite() && end.length_in > 0.0) => {
                return Err(format!("End {name}: bearing length must be greater than zero"));
            }
            _ => {}
        }
    }
    if !(i.live_limit > 0.0 && i.total_limit > 0.0) {
        return Err("Deflection limits must be greater than zero".into());
    }
    let mut auto = [1u32, 1];
    let mut required = [0.0f64; 2];
    let mut last = None;
    for _ in 0..8 {
        let g = layout(i, auto, required);
        let r = check_at(i, &g)?;
        let needed: Vec<u32> = r.bearings.iter().map(|b| b.jacks.max(1)).collect();
        let req: Vec<f64> = r.bearings.iter().map(|b| b.required_in).collect();
        let next_auto = [auto[0].max(needed[0]), auto[1].max(needed[1])];
        let settled = next_auto == auto && (i.span_rule == SpanRule::CenterOfBearing || (0..2).all(|e| (req[e] - required[e]).abs() < 1e-4));
        auto = next_auto;
        required = [req[0], req[1]];
        last = Some(r);
        if settled {
            break;
        }
    }
    last.ok_or_else(|| "The check did not run".into())
}

fn check_at(i: &WoodBeamInput, g: &Geometry) -> Result<WoodBeamResult, String> {
    let l = g.span_ft;
    let (sec, product) = section_of(i)?;
    let f = factors(i, &sec, product, l)?;
    let (cases, uniform) = case_loads(i, &sec, l)?;
    let mut notes = Vec::new();

    let (combos, gi) = combo_checks(i, &sec, &f, g.face_in, l)?;
    let gov_name = combos[gi].name.clone();
    let gov_stations = {
        let combo: statics::Combo<'_> = cases.iter().zip(&combos[gi].k).map(|(c, f)| (c, *f)).collect();
        statics::stations(l, &combo)
    };
    let worst = |key: fn(&ComboCheck) -> f64| -> &ComboCheck {
        combos.iter().max_by(|a, b| key(a).total_cmp(&key(b))).expect("D is always checked")
    };
    let cb = worst(|c| c.bending_ratio).clone();
    let cv_ = worst(|c| c.shear_ratio).clone();

    let bearings = bearings_at(i, &sec, &f, &combos, g)?;
    let bearing = bearings.iter().max_by(|a, b| a.ratio().total_cmp(&b.ratio())).expect("two ends").clone();

    let ei = f.e * f.cm_e * f.ct * f.ci_e * sec.i;
    let (deflection, dead_factor, total_combo) = deflection_of(i, &sec, product, f.kcr, ei, l)?;
    let live_in = deflection.live_in;
    let total_in = deflection.total_in;
    let live_combo = deflection.live_combo.clone();
    let shear_g = product.filter(|p| i.member == MemberKind::Scl && p.g_shear > 0.0).map(|p| p.g_shear);
    let ends = i.ends();
    let item = |name: &str, demand: f64, capacity: f64, unit: &str, combo: &str| {
        let ratio = if capacity > 0.0 { demand / capacity } else { f64::INFINITY };
        BeamItem { name: name.into(), demand, capacity, unit: unit.into(), ratio, combo: combo.into() }
    };
    let items = vec![
        item("Bending", cb.fb_actual, cb.fb_adj, "psi", &cb.name),
        item("Shear", cv_.fv_actual, cv_.fv_adj, "psi", &cv_.name),
        item("Bearing", bearing.required_in, bearing.provided_in, "in", &bearing.combo),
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
    let entered = entered_loads(i, l);
    if entered.bands.iter().any(|b| b.amounts.iter().any(|a| a.case == "L" && a.unit == "psf")) {
        notes.push("Floor live load is not reduced (ASCE 7 4.7 would allow it for large tributary areas).".into());
    }
    if entered.bands.iter().chain([]).any(|b| b.amounts.iter().any(|a| a.not_gravity)) || entered.points.iter().any(|p| p.amounts.iter().any(|a| a.not_gravity)) {
        notes.push("Wind, seismic and other non-gravity loads are shown on the picture but are not in the gravity combinations checked here.".into());
    }
    notes.push("Temperature factor Ct = 1.0: sustained temperatures up to 100 °F.".into());
    if !entered.points.is_empty() {
        notes.push("Point loads need a post or blocking below the beam's support to carry them; check the post and its bearing too.".into());
    }
    if ends.iter().any(|e| e.on == BearsOn::Hanger) {
        notes.push("A hanger end: pick a hanger whose rated load (the maker's catalogue, for the load duration used) is at least the reaction.".into());
    }

    let mut steps = steps(i, g, &sec, &f, &uniform, &cb, &cv_, &bearings, &deflection, dead_factor);
    steps.insert(3, reaction_step(&reactions, &cb));

    Ok(WoodBeamResult {
        geometry: g.clone(),
        section: sec,
        factors: f,
        uniform,
        combos,
        reactions,
        bearing,
        bearings,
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


/// Every ASD gravity combination of the adopted ASCE 7 (2.4.1, gravity
/// rows, each with the load duration of its shortest load), checked for
/// bending and shear; and which one governs bending (the first with the
/// largest ratio). The Rust inside the page's "ASD load combinations"
/// node and inside `check_beam`: one function, so they cannot drift.
pub fn combo_checks(i: &WoodBeamInput, sec: &Section, f: &Factors, face_in: [f64; 2], l: f64) -> Result<(Vec<ComboCheck>, usize), String> {
    // Shear: loads within d of the support face are left out (3.4.3.1(a)).
    let (cases, _) = case_loads(i, sec, l)?;
    let a = (face_in[0].min(face_in[1]) + sec.d) / 12.0;
    let near: Vec<SpanLoads> = cases.iter().map(|c| c.without_ends(l, a)).collect();

    let fv_base = f.fv * f.cm_fv * f.ct * f.ci_fb;
    let mut combos = Vec::new();
    let mut gov_bend = -1.0;
    let mut gov = 0;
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
        let cl = beam_stability(f, fb_star);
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
            gov = combos.len();
        }
        combos.push(ComboCheck {
            name: name.to_string(), k: *k, cd, m, x_m, v_design, r_left: rl, r_right: rr,
            fb_star, cl, fb_adj, fv_adj, fb_actual, fv_actual, bending_ratio, shear_ratio,
        });
    }
    if combos.is_empty() {
        return Err("no load combination to check".into());
    }
    Ok((combos, gov))
}

/// Bearing at each end (NDS 3.10): the largest reaction of any combination
/// there, against the smaller of the beam's and the support's Fc⊥.
pub fn bearings_at(i: &WoodBeamInput, sec: &Section, f: &Factors, combos: &[ComboCheck], g: &Geometry) -> Result<Vec<Bearing>, String> {
    // Bearing (3.10) at each end: Cb = 1 at the end of a member; CD does
    // not apply.
    let fc_beam = f.fc_perp * f.cm_fc_perp * f.ct;
    let cm_support = if i.wet { look("Table 4A", &["Fc_perp"], "CM")? } else { 1.0 };
    let ends = i.ends();
    let mut bearings = Vec::new();
    for e in 0..2 {
        let end = &ends[e];
        let at = |c: &ComboCheck| if e == 0 { c.r_left } else { c.r_right };
        let c = combos.iter().max_by(|a, b| at(a).total_cmp(&at(b))).expect("D is always checked");
        let support = support_fc_perp(end);
        let fc_support = support.map(|(v, _)| v * cm_support * f.ct).unwrap_or(fc_beam);
        let fc_min = fc_beam.min(fc_support);
        let reaction = at(c);
        let required_in = reaction / (fc_min * sec.b);
        let jacks = if end.on == BearsOn::JackStuds { ((required_in / 1.5).ceil() as u32).max(1) } else { 0 };
        let on = match end.on {
            BearsOn::JackStuds => format!("{} {} jack stud(s)", g.studs[e], end.species.short()),
            BearsOn::Plate => format!("a {} plate", end.species.short()),
            other => other.label().to_string(),
        };
        bearings.push(Bearing {
            end: ["A", "B"][e].into(),
            on,
            combo: c.name.clone(),
            reaction,
            fc_perp_beam: fc_beam,
            fc_perp_support: fc_support,
            fc_perp: fc_min,
            required_in,
            provided_in: g.bearing_in[e],
            jacks,
        });
    }
    Ok(bearings)
}

/// Deflection (NDS 3.5): each case's shape superposed along the span, the
/// worst transient combination, and the total on the chosen basis. Returns
/// the deflection, the dead load factor of the total, and the total's
/// combination in words.
pub fn deflection_of(i: &WoodBeamInput, sec: &Section, product: Option<&Product>, kcr: f64, ei: f64, l: f64) -> Result<(Deflection, f64, String), String> {
    // Deflection (3.5): superpose each case's shape.
    let (cases, _) = case_loads(i, sec, l)?;
    let table = crate::combos::asd(&i.asce7, false)?;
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
    for c in table.iter().skip(1) {
        let (name, k) = (&c.name, c.k);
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
        TotalBasis::Creep => kcr,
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

    Ok((deflection, dead_factor, total_combo))
}


/// The largest reaction of any combination at each end (A, B), lb, and
/// the combination: what `bearings_at` bears, without the bending check.
pub fn end_reactions(i: &WoodBeamInput, sec: &Section, l: f64) -> Result<[(f64, String); 2], String> {
    let (cases, _) = case_loads(i, sec, l)?;
    let mut best = [(f64::NEG_INFINITY, String::new()), (f64::NEG_INFINITY, String::new())];
    for c in crate::combos::asd(&i.asce7, false)? {
        let k = c.k;
        let transient = k[1] * cases[1].total().abs() + k[2] * cases[2].total().abs() + k[3] * cases[3].total().abs();
        if c.name != "D" && transient == 0.0 {
            continue;
        }
        let (mut rl, mut rr) = (0.0, 0.0);
        for (case, fk) in cases.iter().zip(k) {
            let (a, b) = case.reactions(l);
            rl += fk * a;
            rr += fk * b;
        }
        // `max_by` keeps the last of equals, as `bearings_at` does.
        for (e, r) in [rl, rr].into_iter().enumerate() {
            if r >= best[e].0 {
                best[e] = (r, c.name.clone());
            }
        }
    }
    Ok(best)
}

/// Fc⊥ of what end `e` (0 = A) bears on, adjusted for wet service and
/// temperature, when it is softer wood (jack studs or a plate).
pub fn support_fc(i: &WoodBeamInput, e: usize, ct: f64) -> Result<Option<f64>, String> {
    let cm = if i.wet { look("Table 4A", &["Fc_perp"], "CM")? } else { 1.0 };
    Ok(support_fc_perp(&i.ends()[e]).map(|(v, _)| v * cm * ct))
}

/// Reactions of the combination that governs bending, from the reactions
/// of each case (superposition), so the free body can be checked by hand.
fn reaction_step(reactions: &[CaseReaction], c: &ComboCheck) -> Step {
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
    g: &Geometry,
    sec: &Section,
    f: &Factors,
    uniform: &[f64; 4],
    cb: &ComboCheck,
    cv: &ComboCheck,
    bearings: &[Bearing],
    d: &Deflection,
    dead_factor: f64,
) -> Vec<Step> {
    let mut out = Vec::new();
    let step = |title: &str, formula: &str, subst: String, result: String, cites: Vec<Cite>| Step {
        title: title.into(), formula: formula.into(), subst, result, cites,
    };
    let ends = i.ends();
    let end_text = |e: usize| -> String {
        match ends[e].on {
            BearsOn::JackStuds => format!("ℓb,{} = {} × 1.5 = {} in", ["A", "B"][e], g.studs[e], trim2(g.bearing_in[e])),
            BearsOn::Hanger => format!("ℓb,{} = {} in (hanger seat, inside the opening)", ["A", "B"][e], trim2(g.bearing_in[e])),
            _ => format!("ℓb,{} = {} in", ["A", "B"][e], trim2(g.bearing_in[e])),
        }
    };
    let (formula, rule) = match i.span_rule {
        SpanRule::CenterOfBearing => ("L = opening + ℓb,A/2 + ℓb,B/2;  beam = opening + ℓb,A + ℓb,B", "centre to centre of bearing"),
        SpanRule::HalfRequired => ("L = opening + ℓb,A,req/2 + ℓb,B,req/2 (NDS 3.2.1);  beam = opening + ℓb,A + ℓb,B", "NDS 3.2.1, half the bearing required"),
    };
    out.push(step(
        "Span and bearing",
        formula,
        format!("opening = {} ft;  {};  {}", trim2(g.opening_ft), end_text(0), end_text(1)),
        format!("L = {:.3} ft ({rule});  beam length = {:.3} ft ({})", g.span_ft, g.beam_length_ft, ft_in(g.beam_length_ft)),
        vec![nds("3.2.1", "Span of bending members")],
    ));
    out.push(step(
        "Section",
        "A = b·d;  S = b·d²/6;  I = b·d³/12",
        format!("b = {:.3} in, d = {:.3} in", sec.b, sec.d),
        format!("A = {:.2} in², S = {:.1} in³, I = {:.1} in⁴, self-weight {:.1} plf", sec.area, sec.s, sec.i, sec.weight_plf),
        vec![],
    ));
    let entered = entered_loads(i, g.span_ft);
    let mut parts: Vec<String> = entered
        .bands
        .iter()
        .filter(|b| b.full)
        .map(|b| {
            let cases: Vec<String> = b
                .amounts
                .iter()
                .filter(|a| !a.not_gravity)
                .map(|a| if a.unit == "psf" { format!("{} {}×{}", a.case, trim2(b.width_ft), trim2(a.value)) } else { format!("{} {}", a.case, trim2(a.value)) })
                .collect();
            format!("{}: {}", b.label, if cases.is_empty() { "0".into() } else { cases.join(", ") })
        })
        .collect();
    if i.self_weight {
        parts.push(format!("self-weight D {:.1}", sec.weight_plf));
    }
    let partial = entered.bands.iter().filter(|b| !b.full).count();
    let extra = match (partial, entered.points.len()) {
        (0, 0) => String::new(),
        (a, b) => format!(" plus {a} partial and {b} point load(s), drawn on the elevation"),
    };
    out.push(step(
        "Uniform loads by case",
        "w = LW × psf, or plf as entered (+ self-weight for dead)",
        if parts.is_empty() { "no full-span loads".into() } else { parts.join(";  ") },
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
    let support_text: Vec<String> = bearings
        .iter()
        .filter(|b| b.fc_perp_support != b.fc_perp_beam || b.on.contains("stud") || b.on.contains("plate"))
        .map(|b| format!("end {} on {} = {} psi", b.end, b.on, n0(b.fc_perp_support)))
        .collect();
    let per_end: Vec<String> = bearings
        .iter()
        .map(|b| {
            let jacks = if b.jacks > 0 { format!(", {} jack stud(s) needed", b.jacks) } else { String::new() };
            format!("{}: R = {} lb ({}) → ℓb,req = {:.2} in ≤ {:.2} in provided{jacks}", b.end, n0(b.reaction), b.combo, b.required_in, b.provided_in)
        })
        .collect();
    out.push(step(
        "Bearing",
        "ℓb,req = R / (Fc⊥′ · b);  Fc⊥′ = Fc⊥·CM·Ct·Cb, Cb = 1 at a member end",
        format!(
            "Fc⊥′ beam = {} psi{}",
            n0(bearings.first().map(|b| b.fc_perp_beam).unwrap_or(0.0)),
            if support_text.is_empty() { String::new() } else { format!(";  {}", support_text.join(";  ")) }
        ),
        per_end.join(";  "),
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
    /// The family tried ([`SizeTry::label`]).
    pub family: String,
    /// Which of the sheet's tries it came from (0 first).
    pub try_index: usize,
    pub label: String,
    pub pick: SectionPick,
    /// The stock the section is cut from, as the sheet stores it.
    pub stock: StockPick,
    pub ratio: f64,
    /// What governs ("Bending", "Live deflection", ...).
    pub governs: String,
    pub weight_plf: f64,
    /// Jack studs needed at each end (0 when that end is not on studs).
    pub studs: [u32; 2],
    pub passes: bool,
}

/// The stock fields of a section (species, grade, grading, MSR grade).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StockPick {
    pub species: Species,
    pub grading: Grading,
    pub grade: Grade,
    pub msr: String,
}

impl WoodBeamInput {
    /// This sheet with `o`'s section and stock on it.
    pub fn with_option(&self, o: &SizeOption) -> Self {
        let mut i = self.with_pick(&o.pick);
        i.species = o.stock.species;
        i.grading = o.stock.grading;
        i.grade = o.stock.grade;
        i.msr = o.stock.msr.clone();
        i
    }

    /// Whether `o` is the section on the sheet now.
    pub fn is_on_sheet(&self, o: &SizeOption) -> bool {
        let sawn_like = matches!(o.pick.member, MemberKind::Sawn | MemberKind::Timber);
        self.pick() == o.pick
            && (!sawn_like || (self.species == o.stock.species && self.grading == o.stock.grading && self.grade == o.stock.grade && (self.grading == Grading::Visual || self.msr == o.stock.msr)))
    }
}

/// Glulam sizes the table tries: the common western widths and depths in
/// 1-1/2 in laminations.
const GLULAM_WIDTHS: [f64; 5] = [3.125, 3.5, 5.125, 5.5, 6.75];

fn picks_of(t: &SizeTry, base: &SectionPick) -> Vec<SectionPick> {
    let mut out = Vec::new();
    match t {
        SizeTry::Sawn { max_plies, .. } => {
            let top = max_plies.round().clamp(2.0, 5.0) as u32;
            for plies in 2..=top {
                for nom in [Nominal::N2x6, Nominal::N2x8, Nominal::N2x10, Nominal::N2x12] {
                    out.push(SectionPick { member: MemberKind::Sawn, plies: plies as f64, nominal: nom, ..base.clone() });
                }
            }
        }
        SizeTry::Timber { .. } => {
            for t in TIMBERS {
                out.push(SectionPick { member: MemberKind::Timber, timber: (*t).into(), ..base.clone() });
            }
        }
        SizeTry::Glulam { glulam } => {
            for w in GLULAM_WIDTHS {
                let mut d = 7.5;
                while d <= 24.0 + 1e-9 {
                    out.push(SectionPick { member: MemberKind::Glulam, glulam: glulam.clone(), width_in: w, depth_in: d, ..base.clone() });
                    d += 1.5;
                }
            }
        }
        SizeTry::Scl { scl } => {
            let fam = products::scl(scl).map(|p| p.family.clone()).unwrap_or_default();
            let (plies_w, depths): (Vec<(f64, f64)>, &[f64]) = match fam.as_str() {
                "PSL" => (vec![(1.0, 3.5), (1.0, 5.25), (1.0, 7.0)], &[9.25, 9.5, 11.25, 11.875, 14.0, 16.0, 18.0]),
                "LSL" => (vec![(2.0, 1.75), (3.0, 1.75), (1.0, 3.5)], &[7.25, 9.25, 9.5, 11.25, 11.875, 14.0, 16.0]),
                _ => (vec![(2.0, 1.75), (3.0, 1.75), (4.0, 1.75)], &[7.25, 9.25, 9.5, 11.25, 11.875, 14.0, 16.0, 18.0]),
            };
            for (plies, w) in plies_w {
                for d in depths {
                    out.push(SectionPick { member: MemberKind::Scl, plies, scl: scl.clone(), ply_width_in: w, depth_in: *d, ..base.clone() });
                }
            }
        }
    }
    out
}

fn stock_of(t: &SizeTry, i: &WoodBeamInput) -> StockPick {
    match t {
        SizeTry::Sawn { species, grading, grade, msr, .. } => StockPick { species: *species, grading: *grading, grade: *grade, msr: msr.clone() },
        SizeTry::Timber { species, grade } => StockPick { species: *species, grading: Grading::Visual, grade: *grade, msr: i.msr.clone() },
        _ => StockPick { species: i.species, grading: i.grading, grade: i.grade, msr: i.msr.clone() },
    }
}

/// Every section of every family in `tries` for this sheet's opening,
/// supports, loads and conditions, within its fit limits. Per family:
/// passing sections lightest first, then failing ones, least overstressed
/// first.
pub fn size_options(i: &WoodBeamInput, tries: &[SizeTry]) -> Vec<SizeOption> {
    let base = i.pick();
    let mut out = Vec::new();
    for (try_index, t) in tries.iter().enumerate() {
        let family = t.label();
        let stock = stock_of(t, i);
        // Within one width (or ply count) the picks come shallow to deep:
        // after two that pass, deeper ones only weigh more, so they are
        // not checked (this keeps the table quick enough to follow typing).
        let mut passed: Vec<(String, u32)> = Vec::new();
        let mut rows: Vec<SizeOption> = picks_of(t, &base)
            .into_iter()
            .filter_map(|pick| {
                let series = match pick.member {
                    MemberKind::Sawn => format!("{}", pick.plies),
                    MemberKind::Glulam => format!("{}", pick.width_in),
                    MemberKind::Scl => format!("{}x{}", pick.plies, pick.ply_width_in),
                    MemberKind::Timber => pick.timber.clone(),
                };
                if passed.iter().any(|(k, n)| *k == series && *n >= 2) {
                    return None;
                }
                let mut trial = i.with_pick(&pick);
                trial.species = stock.species;
                trial.grading = stock.grading;
                trial.grade = stock.grade;
                trial.msr = stock.msr.clone();
                let (sec, _) = section_of(&trial).ok()?;
                if i.max_width_in > 0.0 && sec.b > i.max_width_in + 1e-6 {
                    return None;
                }
                if i.max_depth_in > 0.0 && sec.d > i.max_depth_in + 1e-6 {
                    return None;
                }
                let r = check_beam(&trial).ok()?;
                let gov = r.items.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio))?;
                let studs = [0, 1].map(|e| r.bearings.get(e).map(|b| b.jacks).unwrap_or(0));
                if r.passes {
                    match passed.iter_mut().find(|(k, _)| *k == series) {
                        Some((_, n)) => *n += 1,
                        None => passed.push((series.clone(), 1)),
                    }
                }
                Some(SizeOption {
                    family: family.clone(),
                    try_index,
                    label: r.section.label.clone(),
                    pick,
                    stock: stock.clone(),
                    ratio: r.ratio,
                    governs: gov.name.clone(),
                    weight_plf: r.section.weight_plf,
                    studs,
                    passes: r.passes,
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

/// The section the sheet follows until one is kept: the lightest that
/// passes in the first family that has one.
pub fn suggested(options: &[SizeOption]) -> Option<&SizeOption> {
    options.iter().find(|o| o.passes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `span` ft centre to centre of 3 in of hard bearing at each end.
    fn simple(span: f64, w_dead: f64, w_live: f64) -> WoodBeamInput {
        WoodBeamInput {
            opening_ft: span - 0.25,
            left: EndSupport { on: BearsOn::Hard, length_in: 3.0, ..EndSupport::default() },
            loads: vec![plf("Floor", &[("dead", w_dead), ("live", w_live)])],
            self_weight: false,
            nominal: Nominal::N2x10,
            kept: true,
            ..WoodBeamInput::default()
        }
    }

    fn plf(label: &str, cases: &[(&str, f64)]) -> TypedLoad {
        TypedLoad { label: label.into(), cases: cases.iter().map(|(c, v)| CaseAmount::new(c, *v, "plf")).collect(), ..TypedLoad::default() }
    }

    fn area(label: &str, width: f64, cases: &[(&str, f64)]) -> TypedLoad {
        TypedLoad { label: label.into(), width_ft: width, cases: cases.iter().map(|(c, v)| CaseAmount::new(c, *v, "psf")).collect(), ..TypedLoad::default() }
    }

    fn point(label: &str, x: f64, cases: &[(&str, f64)]) -> TypedLoad {
        TypedLoad { label: label.into(), x_ft: Some(x), cases: cases.iter().map(|(c, v)| CaseAmount::new(c, *v, "lb")).collect(), ..TypedLoad::default() }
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
        i.loads = vec![area("Roof", 10.0, &[("dead", 15.0), ("snow", 40.0), ("roof_live", 20.0)])];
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
        i.left = EndSupport { on: BearsOn::JackStuds, studs: 2.0, ..EndSupport::default() };
        let r = check_beam(&i).unwrap();
        assert_eq!(r.bearing.fc_perp, 425.0);
        let need = 3200.0 / (425.0 * 3.0);
        assert!((r.bearing.required_in - need).abs() < 1e-6);
        assert_eq!(r.bearing.jacks, 2);
        assert_eq!(r.bearings.len(), 2);
    }

    #[test]
    fn opening_bearing_and_span() {
        // 6 ft opening on 2 jack studs at A and a 5-1/2 in post at B.
        let mut i = simple(8.0, 100.0, 200.0);
        i.opening_ft = 6.0;
        i.same_ends = false;
        i.left = EndSupport { on: BearsOn::JackStuds, studs: 2.0, ..EndSupport::default() };
        i.right = EndSupport { on: BearsOn::Post, length_in: 5.5, ..EndSupport::default() };
        let g = check_beam(&i).unwrap().geometry;
        assert_eq!(g.bearing_in, [3.0, 5.5]);
        assert!((g.beam_length_ft - (6.0 + 8.5 / 12.0)).abs() < 1e-12);
        assert!((g.span_ft - (6.0 + 4.25 / 12.0)).abs() < 1e-12);
        // A hanger adds nothing to the length or the span.
        i.right.on = BearsOn::Hanger;
        let g = check_beam(&i).unwrap().geometry;
        assert!((g.beam_length_ft - 6.25).abs() < 1e-12 && (g.span_ft - 6.125).abs() < 1e-12);
        // NDS 3.2.1: half the bearing required, so never longer.
        i.right.on = BearsOn::Post;
        i.span_rule = SpanRule::HalfRequired;
        let r = check_beam(&i).unwrap();
        assert!(r.geometry.span_ft < 6.0 + 4.25 / 12.0);
        let want = 6.0 + (r.bearings[0].required_in + r.bearings[1].required_in) / 24.0;
        assert!((r.geometry.span_ft - want).abs() < 1e-3, "{} vs {want}", r.geometry.span_ft);
    }

    #[test]
    fn auto_studs_settle_on_what_bearing_needs() {
        let mut i = simple(10.0, 600.0, 1200.0);
        i.opening_ft = 10.0;
        i.left = EndSupport::default();
        assert_eq!(i.left.on, BearsOn::JackStuds);
        let r = check_beam(&i).unwrap();
        let n = r.geometry.studs[0];
        assert!(n >= 2, "{n}");
        assert!(r.bearings.iter().all(|b| b.required_in <= b.provided_in + 1e-9), "{:?}", r.bearings);
        // One stud fewer would not do.
        assert!(r.bearing.required_in > 1.5 * (n - 1) as f64);
        assert!((r.geometry.span_ft - (10.0 + 1.5 * n as f64 / 12.0)).abs() < 1e-12);
    }

    #[test]
    fn the_picture_reads_the_list_as_the_check_does() {
        let mut i = simple(12.0, 0.0, 0.0);
        i.loads = vec![
            area("Roof", 4.0, &[("dead", 15.0), ("snow", 30.0), ("wind", 10.0)]),
            TypedLoad { from_ft: Some(2.0), to_ft: Some(5.0), ..plf("Wall", &[("dead", 120.0)]) },
            point("Post", 3.0, &[("dead", 500.0), ("live", 800.0)]),
        ];
        let e = entered_loads(&i, 12.0);
        assert_eq!(e.uniform, [60.0, 0.0, 120.0, 0.0]);
        assert_eq!(e.bands.len(), 2);
        assert!(e.bands[0].full && !e.bands[1].full);
        assert!(e.bands[0].amounts.iter().any(|a| a.case == "W" && a.not_gravity));
        assert_eq!(e.points[0].p, [500.0, 800.0, 0.0, 0.0]);
        let r = check_beam(&i).unwrap();
        let d = &r.reactions[0];
        let want = 60.0 * 12.0 + 120.0 * 3.0 + 500.0;
        assert!((d.left + d.right - want).abs() < 1e-6);
        assert!(r.notes.iter().any(|n| n.contains("not in the gravity combinations")));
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
        i.loads = vec![point("P1", 4.0, &[("dead", 1500.0), ("live", 3000.0)])];
        let r = check_beam(&i).unwrap();
        let d = &r.reactions[0];
        assert!((d.left - 1000.0).abs() < 1e-9 && (d.right - 500.0).abs() < 1e-9);
        assert_eq!(r.link_left.axial(LoadCase::Live), 2000.0);
        let dl = r.combos.iter().find(|c| c.name == "D + L").unwrap();
        assert!((dl.m - 4500.0 * 4.0 * 8.0 / 12.0).abs() < 1e-6);
    }

    fn header() -> WoodBeamInput {
        WoodBeamInput {
            loads: vec![area("Floor", 7.0, &[("dead", 15.0), ("live", 40.0)]), area("Roof", 14.0, &[("dead", 15.0), ("snow", 30.0), ("roof_live", 20.0)]), plf("Wall", &[("dead", 100.0)])],
            ..WoodBeamInput::default()
        }
    }

    #[test]
    fn the_sizing_table_offers_passing_sections() {
        let tries = SizeTry::defaults();
        let rows = size_options(&header(), &tries);
        for (k, t) in tries.iter().enumerate() {
            let fam: Vec<&SizeOption> = rows.iter().filter(|r| r.try_index == k).collect();
            assert!(fam.iter().any(|r| r.passes), "{}", t.label());
            let w: Vec<f64> = fam.iter().filter(|r| r.passes).map(|r| r.weight_plf).collect();
            assert!(w.windows(2).all(|p| p[0] <= p[1]), "{w:?}");
        }
        let s = suggested(&rows).unwrap();
        assert_eq!(s.try_index, 0);
        assert!(s.passes);
        // On the sheet, it checks the same.
        let on = header().with_option(s);
        assert!(on.is_on_sheet(s));
        assert!((check_beam(&on).unwrap().ratio - s.ratio).abs() < 1e-12);
    }

    #[test]
    fn the_sizing_table_keeps_to_the_wall_and_the_room_above() {
        let i = WoodBeamInput { max_width_in: 3.5, max_depth_in: 11.25, ..header() };
        let rows = size_options(&i, &SizeTry::defaults());
        assert!(!rows.is_empty());
        for r in &rows {
            let (sec, _) = section_of(&i.with_option(r)).unwrap();
            assert!(sec.b <= 3.5 + 1e-9 && sec.d <= 11.25 + 1e-9, "{}", r.label);
        }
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
