//! Wood beam and header on two or more supports, checked to NDS (ASD) for
//! bending, shear, bearing and deflection.
//!
//! Supports are one list (ADR 0127). Two are a simple span; each one more
//! adds a span, and the beam may run past either end support. With more
//! than one length of beam, live load is put on the lengths that make each
//! effect worst (ASCE 7 4.3.3) and snow is run through its partial loading
//! cases (ASCE 7 7.5); the moment over a support bends the beam the other
//! way, so it is checked with the bottom edge in compression.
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

pub mod own;
pub mod products;
pub mod wind;

use serde::{Deserialize, Serialize};
use ses_calc::loads::{CaseAmount, TAPER_LOAD, TypedLoad, taper_of};
use ses_check::{CaseLoad, CaseLoads, LoadCase};

use crate::lumber::{Grade, Grading, Species, Stock, TimberUse, lumber, size_factors, timber, timber_cm, timber_size_factor, values};
use crate::section::{Nominal, SawnSection};
use crate::stock::{StockFrom, WoodStock};
pub use crate::own::Temperature;
use crate::own::{own_note, own_step};
use own::{OwnValues, is_blank};
use products::Product;
use ses_calc::continuous::{Line, Piece, Point, Segment, Solved, SpanLoads, Station, shape_grid, spots};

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

/// One support under the beam: where it is, what the beam bears on there
/// and how long the bearing is. A row of the bearing support table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Support {
    /// The engineer's name for it ("Grid 2", "P3"); empty: A, B, C by
    /// position.
    #[serde(default)]
    pub label: String,
    /// Position along the beam, ft, measured as [`PositionsTo`] says.
    #[serde(default, deserialize_with = "blank_is_zero")]
    pub x_ft: f64,
    #[serde(default)]
    pub on: BearsOn,
    /// Jack studs under it. Zero: as many as bearing needs (Auto).
    #[serde(default, deserialize_with = "blank_is_zero")]
    pub studs: f64,
    /// Species of the studs or the plate (softer than the beam, usually).
    #[serde(default = "default_stud_species")]
    pub species: Species,
    /// Bearing length along the beam for a post, plate, wall or hanger, in.
    #[serde(default = "default_seat_in", deserialize_with = "blank_is_zero")]
    pub length_in: f64,
}

/// A cleared table cell is stored as null.
fn blank_is_zero<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(0.0))
}

/// What a support's position is measured to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PositionsTo {
    /// From the inside face of the first support to the near face of each
    /// other one: the clear opening of a header.
    #[default]
    NearFace,
    /// Centre to centre of the bearings, as a framing plan is dimensioned.
    Center,
}

fn default_stud_species() -> Species {
    Species::Spf
}

fn default_seat_in() -> f64 {
    3.5
}

impl Default for Support {
    fn default() -> Self {
        Self { label: String::new(), x_ft: 0.0, on: BearsOn::JackStuds, studs: 0.0, species: default_stud_species(), length_in: default_seat_in() }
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

    /// The families a new sheet tries in a project that keeps SES's own
    /// wood: built-up DF-L No.2, the first LVL in the maker library, and
    /// 24F-V4 glulam.
    pub fn defaults() -> Vec<SizeTry> {
        Self::of(&WoodStock::default())
    }

    /// The families a sheet tries with the wood of its project.
    pub fn of(w: &WoodStock) -> Vec<SizeTry> {
        let mut out = vec![SizeTry::Sawn { species: w.species, grading: Grading::Visual, grade: w.grade, msr: default_msr(), max_plies: 3.0 }];
        if products::scl(&w.lvl).is_some() {
            out.push(SizeTry::Scl { scl: w.lvl.clone() });
        }
        out.push(SizeTry::Glulam { glulam: w.glulam.clone() });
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
    /// Every support, in any order; the check sorts them by position. Two
    /// are a simple span.
    pub supports: Vec<Support>,
    #[serde(default)]
    pub positions_to: PositionsTo,
    /// Beam past the first and the last support, ft from the reaction to
    /// the end of the beam. Zero: the beam stops at the support.
    #[serde(default)]
    pub overhang_left_ft: f64,
    #[serde(default)]
    pub overhang_right_ft: f64,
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
    /// The species, grade, glulam and LVL are the project's, or this
    /// sheet's own (ADR 0215).
    #[serde(default = "StockFrom::sheet")]
    pub wood_from: StockFrom,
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

    /// The engineer's own reference values and factors (ADR 0138).
    #[serde(default, skip_serializing_if = "is_blank")]
    pub own: OwnValues,

    #[serde(default)]
    pub temperature: Temperature,
    /// Leave out of the design shear the uniform load within d of a support
    /// face, and count a point load there at x/d (3.4.3.1(a)).
    #[serde(default = "yes")]
    pub shear_at_d: bool,
    /// Put live and roof live load on the spans that make each result worst.
    #[serde(default = "yes")]
    pub pattern_live: bool,
    /// Run snow through the partial loading cases of ASCE 7 7.5.
    #[serde(default = "yes")]
    pub pattern_snow: bool,
    /// An overhang's deflection limit is taken over this many times its
    /// length (IBC Table 1604.3: 2).
    #[serde(default = "two")]
    pub overhang_limit: f64,

    /// Moisture content over 19% in service (16% for glulam).
    #[serde(default)]
    pub wet: bool,
    /// Incised for preservative treatment (sawn only).
    #[serde(default)]
    pub incised: bool,
    /// Three or more plies in contact, nailed, sharing the load (4.3.9).
    #[serde(default)]
    pub repetitive: bool,
    /// Set when the member is one of a row, in on center (a floor joist).
    /// Three or more at 24 in or less, joined by sheathing, share load and
    /// take Cr (4.3.9) whatever the plies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing_in: Option<f64>,
    /// Unbraced length of the compression edge, ft. Zero: braced along
    /// its length (joists or sheathing on top).
    #[serde(default)]
    pub unbraced_ft: f64,
    /// Unbraced length of the bottom edge, ft, which is in compression over
    /// an interior support and along an overhang. None: the longest span or
    /// overhang (nothing holds it between supports). Zero: braced.
    #[serde(default)]
    pub bottom_unbraced_ft: Option<f64>,

    /// Every load on the beam, one list: an area load (psf × LW), a line
    /// load (plf) over the span or from–to, or a point load (lb) at x.
    /// x, from and to are measured from support A (its reaction), on the
    /// axis its position is given on.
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

fn two() -> f64 {
    2.0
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
            supports: vec![Support::default(), Support { x_ft: 6.0, ..Support::default() }],
            positions_to: PositionsTo::NearFace,
            overhang_left_ft: 0.0,
            overhang_right_ft: 0.0,
            span_rule: SpanRule::CenterOfBearing,
            member: MemberKind::Sawn,
            kept: false,
            wood_from: StockFrom::Project,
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
            own: OwnValues::default(),
            temperature: Temperature::To100,
            shear_at_d: true,
            pattern_live: true,
            pattern_snow: true,
            overhang_limit: 2.0,
            wet: false,
            incised: false,
            repetitive: false,
            spacing_in: None,
            unbraced_ft: 0.0,
            bottom_unbraced_ft: None,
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

    /// The sheet with its project's wood, unless the wood is the sheet's own.
    pub fn with_stock(&self, w: &WoodStock) -> Self {
        let mut i = self.clone();
        if i.wood_from.follows() {
            i.species = w.species;
            i.grading = Grading::Visual;
            i.grade = w.grade;
            i.glulam = w.glulam.clone();
            i.scl = w.lvl.clone();
        }
        i
    }

    /// What its sizing table tries until the engineer ticks families.
    pub fn usual_tries(&self) -> Vec<SizeTry> {
        if !self.wood_from.follows() {
            return SizeTry::defaults();
        }
        SizeTry::of(&WoodStock { species: self.species, grade: self.grade, glulam: self.glulam.clone(), lvl: self.scl.clone() })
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

    /// Cr applies: three plies that share the load, or one of a row of
    /// members 24 in or less apart.
    pub fn shares_load(&self) -> bool {
        (self.repetitive && self.plies_n() >= 3.0) || self.spacing_in.is_some_and(|s| s <= 24.0)
    }

    /// The lumber the plies are cut from.
    pub fn stock(&self) -> Stock<'_> {
        Stock { species: self.species, grading: self.grading, grade: self.grade, msr: &self.msr }
    }

    /// One simple span: a clear opening with what each end bears on.
    pub fn simple(opening_ft: f64, left: Support, right: Support) -> Self {
        WoodBeamInput {
            supports: vec![Support { x_ft: 0.0, ..left }, Support { x_ft: opening_ft, ..right }],
            ..WoodBeamInput::default()
        }
    }

    /// The supports from left to right, each with its row in the list.
    pub fn in_order(&self) -> Vec<(usize, &Support)> {
        let mut out: Vec<(usize, &Support)> = self.supports.iter().enumerate().collect();
        out.sort_by(|a, b| a.1.x_ft.total_cmp(&b.1.x_ft));
        out
    }

    /// What each support is called, left to right: its label, else A, B, C.
    pub fn support_names(&self) -> Vec<String> {
        self.in_order()
            .iter()
            .enumerate()
            .map(|(k, (_, s))| if s.label.trim().is_empty() { letter(k) } else { s.label.trim().to_string() })
            .collect()
    }

    /// What the picture calls the support in each row of the list.
    pub fn support_tags(&self) -> Vec<String> {
        let mut out = vec![String::new(); self.supports.len()];
        for (k, (row, _)) in self.in_order().into_iter().enumerate() {
            out[row] = letter(k);
        }
        out
    }
}

/// A, B, ... Z, then S27.
pub fn letter(k: usize) -> String {
    u8::try_from(k).ok().filter(|k| *k < 26).map(|k| ((b'A' + k) as char).to_string()).unwrap_or_else(|| format!("S{}", k + 1))
}

/// Where the beam starts and stops, and the spans it is checked over. Lists
/// run left to right, one entry per support.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Geometry {
    /// Clear length of the first span, ft (the opening of a header).
    pub opening_ft: f64,
    /// What each support is called.
    pub names: Vec<String>,
    /// Bearing length provided, in.
    pub bearing_in: Vec<f64>,
    /// Jack studs (0 when the support is not on studs).
    pub studs: Vec<u32>,
    /// From the reaction to the face of each support, in (the shear check
    /// leaves out loads within d of the face).
    pub face_in: Vec<f64>,
    /// The whole beam, end to end (a hanger adds none).
    pub beam_length_ft: f64,
    /// The longest span between two reactions, ft: the span of a simple
    /// beam.
    pub span_ft: f64,
    /// Where the reactions act and where the loaded length starts and
    /// stops, on the axis the loads are measured on.
    pub line: Line,
}

impl Geometry {
    /// Clear length of each span, ft.
    pub fn clear_ft(&self) -> Vec<f64> {
        self.line
            .supports
            .windows(2)
            .zip(self.face_in.windows(2))
            .map(|(x, f)| x[1] - x[0] - (f[0] + f[1]) / 12.0)
            .collect()
    }

    /// More than one length of beam: loads are patterned and the bottom
    /// edge can be in compression.
    pub fn is_continuous(&self) -> bool {
        self.line.segments().len() > 1
    }

    /// What a length of the beam is called: "span A–B", "overhang past C".
    pub fn segment_name(&self, k: usize) -> String {
        let segs = self.line.segments();
        let Some(s) = segs.get(k) else { return String::new() };
        let name = |x: f64| self.line.supports.iter().position(|p| (p - x).abs() < 1e-9).and_then(|j| self.names.get(j)).cloned().unwrap_or_default();
        if !s.overhang {
            format!("span {}–{}", name(s.x0), name(s.x1))
        } else if k == 0 {
            format!("overhang past {}", name(s.x1))
        } else {
            format!("overhang past {}", name(s.x0))
        }
    }

    /// The length a deflection limit L/n is taken over: the span, or twice
    /// an overhang (IBC Table 1604.3, cantilevers), or as the engineer set
    /// it (`overhang`).
    pub fn limit_length_ft(&self, k: usize, overhang: f64) -> f64 {
        self.line.segments().get(k).map(|s| if s.overhang { overhang * s.length() } else { s.length() }).unwrap_or(0.0)
    }
}

/// The layout before the check has run (one stud at an Auto support), for a
/// picture drawn while the inputs cannot be checked.
pub fn first_layout(i: &WoodBeamInput) -> Geometry {
    let n = i.supports.len();
    layout(i, &vec![1; n], &vec![0.0; n])
}

/// The layout with `auto` jack studs at an Auto support and `required`
/// bearing (for the NDS 3.2.1 span rule), both left to right.
fn layout(i: &WoodBeamInput, auto: &[u32], required: &[f64]) -> Geometry {
    let rows = i.in_order();
    let n = rows.len();
    let mut g = Geometry { names: i.support_names(), ..Geometry::default() };
    for (k, (_, s)) in rows.iter().enumerate() {
        let (lb, studs) = match s.on {
            BearsOn::JackStuds => {
                let c = if s.studs >= 1.0 { s.studs.round() as u32 } else { auto[k].max(1) };
                (1.5 * c as f64, c)
            }
            _ => (s.length_in, 0),
        };
        let end = k == 0 || k + 1 == n;
        g.bearing_in.push(lb);
        g.studs.push(studs);
        g.face_in.push(match (s.on, i.span_rule) {
            (BearsOn::Hanger, _) => 0.0,
            // Half the bearing required is a rule for the ends; a support the
            // beam runs over always takes the centre of its bearing.
            (_, SpanRule::HalfRequired) if end && i.positions_to == PositionsTo::NearFace => required[k].min(lb) / 2.0,
            _ => lb / 2.0,
        });
    }
    // Where each reaction acts, from the first one.
    let mut x = rows.first().map(|(_, s)| s.x_ft).unwrap_or(0.0);
    for k in 0..n {
        if k > 0 {
            let run = rows[k].1.x_ft - rows[k - 1].1.x_ft;
            x += match i.positions_to {
                PositionsTo::Center => run,
                PositionsTo::NearFace => {
                    // Positions run to near faces, so past an interior
                    // support its own width comes off the clear length.
                    let clear = if k > 1 { run - g.bearing_in[k - 1] / 12.0 } else { run };
                    clear + g.face_in[k - 1] / 12.0 + g.face_in[k] / 12.0
                }
            };
        }
        g.line.supports.push(x);
    }
    let (first, last) = (g.line.supports.first().copied().unwrap_or(0.0), g.line.supports.last().copied().unwrap_or(0.0));
    g.line.start = first - i.overhang_left_ft.max(0.0);
    g.line.end = last + i.overhang_right_ft.max(0.0);
    // The beam stops at the outer edge of a bearing it does not run past.
    let outer = |k: usize, over: f64| -> f64 {
        if over > 0.0 {
            over
        } else if rows.get(k).is_some_and(|(_, s)| s.on == BearsOn::Hanger) {
            0.0
        } else {
            g.bearing_in.get(k).copied().unwrap_or(0.0) / 12.0 - g.face_in.get(k).copied().unwrap_or(0.0) / 12.0
        }
    };
    g.beam_length_ft = last - first + outer(0, i.overhang_left_ft) + outer(n.saturating_sub(1), i.overhang_right_ft);
    g.span_ft = g.line.supports.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
    g.opening_ft = g.clear_ft().first().copied().unwrap_or(0.0);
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
    /// Ct on E and Emin where it is not `ct`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ct_e: Option<f64>,
    /// Set by the engineer: CL for the top edge, Cb, and any other factor on
    /// Fb or Fv.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cl_set: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_fb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_fv: Option<f64>,
    /// What changes when the beam bends the other way (over an interior
    /// support, along an overhang). None on a simple span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hogging: Option<Hogging>,
    pub cites: Vec<Cite>,
}

/// Bending with the bottom edge in compression.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Hogging {
    /// Reference Fb with the top edge in tension (Fbx− of an unbalanced
    /// glulam; the same Fb for sawn lumber and SCL).
    pub fb: f64,
    /// Unbraced length of the bottom edge, ft.
    pub lu_ft: f64,
    pub le_in: f64,
    pub rb: f64,
    pub fbe: f64,
    /// CL for the bottom edge, set by the engineer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cl_set: Option<f64>,
}

impl Factors {
    /// Ct on E and Emin.
    pub fn ct_for_e(&self) -> f64 {
        self.ct_e.unwrap_or(self.ct)
    }

    /// Fb, ℓe, RB and FbE for one way of bending.
    pub fn bent(&self, hogging: bool) -> (f64, f64, f64, f64) {
        match (hogging, &self.hogging) {
            (true, Some(h)) => (h.fb, h.le_in, h.rb, h.fbe),
            _ => (self.fb, self.le_in, self.rb, self.fbe),
        }
    }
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
    /// The governing moment is over a support or on an overhang: the top
    /// edge is in tension.
    #[serde(default)]
    pub hogging: bool,
    /// Reactions with the loads placed as they are for `m`, lb, left to
    /// right.
    pub r: Vec<f64>,
    /// The largest and the smallest reaction of any placing of the loads.
    pub r_max: Vec<f64>,
    pub r_min: Vec<f64>,
    /// The part of each length of beam's load that `m` is worked with, by
    /// case (D, L, S, Lr): 1 full, 0.5 half, 0 none.
    #[serde(default)]
    pub on: Vec<[f64; 4]>,
    /// The same, for the design shear.
    #[serde(default)]
    pub on_v: Vec<[f64; 4]>,
    /// Where the design shear is, ft.
    #[serde(default)]
    pub x_v: f64,
    /// Both ways of bending: sagging, then hogging when the beam has more
    /// than one length.
    #[serde(default)]
    pub bends: Vec<Bend>,
    pub fb_star: f64,
    pub cl: f64,
    pub fb_adj: f64,
    pub fv_adj: f64,
    pub fb_actual: f64,
    pub fv_actual: f64,
    pub bending_ratio: f64,
    pub shear_ratio: f64,
}

/// One way of bending under one combination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bend {
    pub hogging: bool,
    /// Size of the moment, ft·lb, and where, ft.
    pub m: f64,
    pub x: f64,
    pub cl: f64,
    pub fb_star: f64,
    pub fb_adj: f64,
    pub fb_actual: f64,
    pub ratio: f64,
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
    /// With the case on the whole beam, left to right.
    pub all: Vec<f64>,
    /// The largest and smallest with the case placed for each support.
    pub max: Vec<f64>,
    pub min: Vec<f64>,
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

/// Bearing at one support.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bearing {
    /// What the support is called ("A").
    #[serde(default)]
    pub end: String,
    /// What the beam bears on there, in words.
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
    /// The total deflection along the beam, `(x ft, Δ in)`, down positive,
    /// for the picture. On several spans it is the most the beam goes down
    /// at each `x` under any placing of the live and snow load, not the
    /// shape of one placing.
    pub shape: Vec<(f64, f64)>,
    /// The least it goes down (or the most up) at the same stations. Empty
    /// for a single span.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shape_up: Vec<(f64, f64)>,
    /// Every span and overhang, left to right.
    #[serde(default)]
    pub spans: Vec<SpanDeflection>,
    /// Which of `spans` the transient and the total numbers above are from.
    #[serde(default)]
    pub live_at: usize,
    #[serde(default)]
    pub total_at: usize,
}

/// Deflection of one span or overhang.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpanDeflection {
    pub name: String,
    /// The length its limits are taken over, ft (twice an overhang).
    pub limit_ft: f64,
    pub live_in: f64,
    pub live_limit_in: f64,
    pub live_combo: String,
    pub total_in: f64,
    pub total_limit_in: f64,
    pub total_combo: String,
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
    /// The support that governs bearing.
    pub bearing: Bearing,
    /// Every support, left to right.
    #[serde(default)]
    pub bearings: Vec<Bearing>,
    pub deflection: Deflection,
    pub items: Vec<BeamItem>,
    /// Shear and moment of the combination that governs bending.
    pub governing_combo: String,
    pub stations: Vec<Station>,
    pub steps: Vec<Step>,
    /// Largest unfactored reactions by case at each support, left to
    /// right, for the post or footing below.
    #[serde(default)]
    pub links: Vec<CaseLoads>,
    /// The largest support, case by case: what the beam passes down a force
    /// flow to the post, trimmer or footing under any of them.
    #[serde(default)]
    pub link: CaseLoads,
    /// The combinations with wind, on a beam that has a wind load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind: Option<wind::WindCheck>,
    pub ratio: f64,
    pub passes: bool,
    pub notes: Vec<String>,
}

pub const CASES: [&str; 4] = ["Dead", "Live", "Snow", "Roof live"];

/// A value from the code library: the first lookup of `loc` with output `out`.
pub(crate) fn look(loc: &str, keys: &[&str], out: &str) -> Result<f64, String> {
    ses_codes::catalog()
        .edition(NDS)
        .and_then(|e| e.provision(loc))
        .and_then(|p| p.lookups.iter().find_map(|l| l.value(keys, out)))
        .ok_or_else(|| format!("{NDS} {loc} has no {out} for {}", keys.join(" ")))
}

/// The section the check works with: the one the input names, at the
/// engineer's own width, depth and density where they gave them.
pub fn section_of(i: &WoodBeamInput) -> Result<(Section, Option<&'static Product>), String> {
    let (mut s, p) = named_section(i)?;
    let own = i.own_now();
    if own.b_in.is_none() && own.d_in.is_none() && own.density_pcf.is_none() {
        return Ok((s, p));
    }
    let density = own.density_pcf.unwrap_or(s.weight_plf * 144.0 / s.area);
    s.b = own.b_in.unwrap_or(s.b);
    s.d = own.d_in.unwrap_or(s.d);
    if !(s.b > 0.0 && s.d > 0.0) {
        return Err("Your own width and depth must be greater than zero".into());
    }
    s.area = s.b * s.d;
    s.s = s.b * s.d * s.d / 6.0;
    s.i = s.b * s.d.powi(3) / 12.0;
    s.weight_plf = s.area / 144.0 * density;
    Ok((s, p))
}

/// The section the input names, at its dressed or listed size (with the
/// product, for glulam and SCL).
fn named_section(i: &WoodBeamInput) -> Result<(Section, Option<&'static Product>), String> {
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
/// load combination, for `sec` over `span_ft` (the longest span or
/// overhang, for the glulam volume factor). `longest_ft` is the longest
/// length of a beam that has more than one, whose bottom edge is then
/// checked too; zero for a simple span.
pub fn factors(i: &WoodBeamInput, sec: &Section, product: Option<&Product>, span_ft: f64, longest_ft: f64) -> Result<Factors, String> {
    let mut cites = vec![nds("4.3", "Adjustment of reference design values")];
    let own = i.own_now();
    let (ct, ct_e) = i.temperature.ct(i.wet)?;
    let ct_e = (ct_e != ct).then_some(ct_e);
    if i.temperature != Temperature::To100 {
        cites.push(nds("Table 2.3.3", "Temperature factor"));
    }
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
            let cr = look("4.3.9", &[if i.shares_load() { "repetitive" } else { "other" }], "Cr")?;
            cites.push(nds("4.3.9", "Repetitive member factor"));
            Factors {
                fb: v.fb, fv: v.fv, fc_perp: v.fc_perp, e: v.e, e_min: v.e_min,
                cm_fb, cm_fv, cm_fc_perp: cm_fc, cm_e, ct, ci_fb, ci_e, cf, cv: 1.0, cr,
                le_in: 0.0, rb: 0.0, e_min_adj: 0.0, fbe: 0.0, kcr, ct_e, cl_set: None, cb: None, other_fb: None, other_fv: None, hogging: None, cites,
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
                le_in: 0.0, rb: 0.0, e_min_adj: 0.0, fbe: 0.0, kcr, ct_e, cl_set: None, cb: None, other_fb: None, other_fv: None, hogging: None, cites,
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
                le_in: 0.0, rb: 0.0, e_min_adj: 0.0, fbe: 0.0, kcr, ct_e, cl_set: None, cb: None, other_fb: None, other_fv: None, hogging: None, cites,
            }
        }
        MemberKind::Scl => {
            let p = product.ok_or("no SCL product")?;
            if i.wet && [own.cm_fb, own.cm_fv, own.cm_fc_perp, own.cm_e].contains(&None) {
                return Err("SCL makers publish no wet service values. Use treated sawn lumber or glulam, keep the member dry, or enter all four CM factors yourself.".into());
            }
            let cv = (12.0 / sec.d).powf(p.depth_exp);
            let cr = if i.shares_load() { look("8.3.7", &["repetitive"], "Cr")? } else { 1.0 };
            cites.push(nds("8.3.6", "Volume factor (maker's depth factor)"));
            if !p.legacy {
                cites.push(Cite { code: p.key.split('/').next().unwrap_or("").into(), loc: format!("Table {}", p.family), title: format!("{} design stresses", p.family) });
            }
            cites.push(nds("8.3.7", "Repetitive member factor"));
            Factors {
                fb: p.fb, fv: p.fv, fc_perp: p.fc_perp, e: p.e, e_min: p.e_min,
                cm_fb: 1.0, cm_fv: 1.0, cm_fc_perp: 1.0, cm_e: 1.0, ct, ci_fb: 1.0, ci_e: 1.0, cf: 1.0, cv, cr,
                le_in: 0.0, rb: 0.0, e_min_adj: 0.0, fbe: 0.0, kcr, ct_e, cl_set: None, cb: None, other_fb: None, other_fv: None, hogging: None, cites,
            }
        }
    };
    // The engineer's own values, where they gave them.
    for (v, own) in [
        (&mut f.fb, own.fb), (&mut f.fv, own.fv), (&mut f.fc_perp, own.fc_perp), (&mut f.e, own.e), (&mut f.e_min, own.e_min),
        (&mut f.cf, own.cf), (&mut f.cv, own.cv), (&mut f.cr, own.cr), (&mut f.kcr, own.kcr),
        (&mut f.ci_fb, own.ci), (&mut f.ci_e, own.ci_e),
        (&mut f.cm_fv, own.cm_fv), (&mut f.cm_fc_perp, own.cm_fc_perp), (&mut f.cm_e, own.cm_e),
    ] {
        if let Some(x) = own {
            if !(x.is_finite() && x > 0.0) {
                return Err("A design value or factor of your own must be greater than zero".into());
            }
            *v = x;
        }
    }
    if i.wet && i.member == MemberKind::Sawn {
        // The table's 1150 psi rule, on the values in use.
        f.cm_fb = if f.fb * f.cf <= 1150.0 { 1.0 } else { look("Table 4A", &["Fb"], "CM")? };
    }
    f.cm_fb = own.cm_fb.unwrap_or(f.cm_fb);
    if own.ct.is_some() || own.ct_e.is_some() {
        let e = own.ct_e.unwrap_or(f.ct_for_e());
        f.ct = own.ct.unwrap_or(f.ct);
        f.ct_e = (e != f.ct).then_some(e);
    }
    (f.cl_set, f.cb, f.other_fb, f.other_fv) = (own.cl, own.cb, own.other_fb, own.other_fv);
    // Beam stability (3.3.3): le from Table 3.3.3, single span or
    // cantilever, any load.
    f.e_min_adj = f.e_min * f.cm_e * f.ct_for_e() * f.ci_e;
    let slender = |lu_ft: f64, le_ft: Option<f64>, e_min_adj: f64| -> (f64, f64, f64) {
        let lu = lu_ft.max(0.0) * 12.0;
        let r = lu / sec.d;
        let le = match le_ft {
            Some(le) => le.max(0.0) * 12.0,
            None if r < 7.0 => 2.06 * lu,
            None if r <= 14.3 => 1.63 * lu + 3.0 * sec.d,
            None => 1.84 * lu,
        };
        if le <= 0.0 {
            return (0.0, 0.0, 0.0);
        }
        let rb = (le * sec.d / (sec.b * sec.b)).sqrt();
        (le, rb, 1.20 * e_min_adj / (rb * rb))
    };
    (f.le_in, f.rb, f.fbe) = slender(i.unbraced_ft, own.le_ft, f.e_min_adj);
    if longest_ft > 0.0 {
        let lu_ft = i.bottom_unbraced_ft.unwrap_or(longest_ft).max(0.0);
        let (le_in, rb, fbe) = slender(lu_ft, own.le_bottom_ft, f.e_min_adj);
        let fb = product.map(|p| p.fb_neg).filter(|_| i.member == MemberKind::Glulam).unwrap_or(f.fb);
        let fb = own.fb_neg.unwrap_or(fb);
        f.hogging = Some(Hogging { fb, lu_ft, le_in, rb, fbe, cl_set: own.cl_bottom });
    }
    if f.le_in > 0.0 || f.hogging.is_some_and(|h| h.le_in > 0.0) {
        f.cites.push(nds("3.3.3", "Beam stability factor"));
        f.cites.push(nds("Table 3.3.3", "Effective length for bending members"));
    }
    Ok(f)
}

/// CL from Eq. 3.3-6 for Fb* (1 when braced).
pub(crate) fn beam_stability(le_in: f64, fbe: f64, fb_star: f64) -> f64 {
    if le_in <= 0.0 || fb_star <= 0.0 {
        return 1.0;
    }
    let a = fbe / fb_star;
    let t = (1.0 + a) / 1.9;
    (t - (t * t - a / 0.95).max(0.0).sqrt()).clamp(0.0, 1.0)
}

/// Loads by case, and the part over the whole beam (plf) of them.
pub fn case_loads(i: &WoodBeamInput, sec: &Section, line: &Line) -> Result<([SpanLoads; 4], [f64; 4]), String> {
    let entered = entered_loads(i, line);
    let mut uniform = entered.uniform;
    if i.self_weight {
        uniform[0] += sec.weight_plf;
    }
    let (lo, hi) = (line.start, line.end);
    let range = format!("{} to {} ft", trim2(lo), trim2(hi));
    let what = if line.segments().len() > 1 { "beam" } else { "span" };
    let mut cases: [SpanLoads; 4] = Default::default();
    for (k, w) in uniform.iter().enumerate() {
        if *w != 0.0 {
            cases[k].pieces.push(Piece::uniform(lo, hi, *w));
        }
    }
    for b in entered.bands.iter().filter(|b| !b.full || b.is_tapered()) {
        let a = b.from_ft;
        if (a < lo - 1e-9 && !b.full) || a >= hi {
            return Err(format!("{} starts off the {what} ({range})", b.label));
        }
        for (k, case) in cases.iter_mut().enumerate() {
            let p = b.piece(k);
            if p.w != 0.0 || p.w1 != 0.0 {
                // The part past the beam's end is not on it; the taper keeps
                // its slope.
                case.pieces.extend(p.clip(lo, hi));
            }
        }
    }
    for p in &entered.points {
        if !(p.x_ft >= lo - 1e-9 && p.x_ft <= hi + 1e-9) {
            return Err(format!("{} is off the {what} ({range})", p.label));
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
    /// At the To end, where the amount itself tapers.
    #[serde(default)]
    pub to: Option<f64>,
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
    /// Over the whole beam.
    pub full: bool,
    /// Load width (tributary), ft; zero for a line load.
    pub width_ft: f64,
    /// Load width at `to_ft`: the same unless it tapers.
    pub width_to_ft: f64,
    /// plf by case (D, L, S, Lr), at `from_ft`.
    pub w: [f64; 4],
    /// The same at `to_ft`.
    pub w_to: [f64; 4],
    pub amounts: Vec<EnteredAmount>,
}

impl EnteredBand {
    /// Not the same load along its length.
    pub fn is_tapered(&self) -> bool {
        self.w != self.w_to || self.width_ft != self.width_to_ft || self.amounts.iter().any(|a| a.to.is_some_and(|v| v != a.value))
    }

    /// Its line load of case `k` (D, L, S, Lr).
    pub fn piece(&self, k: usize) -> Piece {
        Piece::tapered(self.from_ft, self.to_ft, self.w[k], self.w_to[k])
    }

    /// plf by case at `x`.
    pub fn w_at(&self, x: f64) -> [f64; 4] {
        [0, 1, 2, 3].map(|k| self.piece(k).at(x))
    }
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
    /// Uniform full-span line loads by case, plf, without the beam's own weight.
    pub uniform: [f64; 4],
    pub bands: Vec<EnteredBand>,
    pub points: Vec<EnteredPoint>,
}

fn tag(label: &str, letter: char, n: usize) -> String {
    if label.trim().is_empty() { format!("{letter}{}", n + 1) } else { label.trim().to_string() }
}

fn amounts(t: &TypedLoad) -> Vec<EnteredAmount> {
    let tapers = taper_of(t) == TAPER_LOAD;
    t.cases
        .iter()
        .map(|c| (c, c.to.filter(|_| tapers)))
        .filter(|(c, to)| c.value != 0.0 || to.is_some_and(|v| v != 0.0))
        .map(|(c, to): (&CaseAmount, _)| EnteredAmount {
            case: short_case(&c.load),
            value: c.value,
            to,
            unit: c.unit.clone(),
            not_gravity: !GRAVITY.contains(&c.load.as_str()),
        })
        .collect()
}

/// What the engineer entered, on the beam `line` (see [`EnteredLoads`]).
/// A row with x is a point load; any other row is distributed over from–to
/// (the whole beam, overhangs too, when both are empty).
pub fn entered_loads(i: &WoodBeamInput, line: &Line) -> EnteredLoads {
    let (lo, hi, l) = (line.start, line.end, line.length());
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
        let from = t.from_ft.unwrap_or(lo);
        let to = t.to_ft.unwrap_or(hi);
        // From and To typed the other way round: the ends go with them.
        let turned = from > to;
        let (from, to) = (from.min(to), from.max(to));
        let full = from <= lo + 1e-9 && to >= hi - 1e-9;
        let extent = if full { l } else { to - from };
        let w = GRAVITY.map(|id| t.in_unit(id, "plf", extent));
        let w_to = GRAVITY.map(|id| t.in_unit_at_to(id, "plf", extent));
        let mut band = EnteredBand {
            label: tag(&t.label, 'W', nb),
            row,
            from_ft: if full { lo } else { from },
            to_ft: if full { hi } else { to },
            full,
            width_ft: t.width_ft,
            width_to_ft: t.width_at_to(),
            w,
            w_to,
            amounts: amounts(t),
        };
        if band.is_tapered() {
            if full {
                // Typed from–to past the beam: keep the slope, cut the ends.
                band = EnteredBand { from_ft: from, to_ft: to, ..band };
            }
            if turned {
                std::mem::swap(&mut band.w, &mut band.w_to);
                std::mem::swap(&mut band.width_ft, &mut band.width_to_ft);
                for a in &mut band.amounts {
                    if let Some(v) = &mut a.to {
                        std::mem::swap(v, &mut a.value);
                    }
                }
            }
        } else if full {
            for k in 0..4 {
                out.uniform[k] += w[k];
            }
        }
        out.bands.push(band);
        nb += 1;
    }
    out
}

/// Shear and moment along the beam of `r` under combination `c`, with the
/// loads placed as they are for its largest moment (`for_shear` false) or
/// for its design shear, with the loads near the supports left out (true).
/// For the detailed results' diagrams.
pub fn combo_stations(i: &WoodBeamInput, r: &WoodBeamResult, c: &ComboCheck, for_shear: bool) -> Result<Vec<Station>, String> {
    let b = Blocks::of(i, &r.section, &r.geometry)?;
    let (on, blocks) = if for_shear { (&c.on_v, &b.near) } else { (&c.on, &b.all) };
    Ok(b.stations(blocks, &c.k, on))
}

/// The reactions under the factors `k` with the loads placed as `on` says,
/// lb, left to right.
pub fn reactions_under(i: &WoodBeamInput, r: &WoodBeamResult, k: &[f64; 4], on: &[[f64; 4]]) -> Result<Vec<f64>, String> {
    let b = Blocks::of(i, &r.section, &r.geometry)?;
    Ok((0..b.supports()).map(|s| (0..4).map(|c| k[c] * b.all[c].iter().zip(on).map(|(p, o)| o[c] * p.reactions[s]).sum::<f64>()).sum()).collect())
}

/// From each reaction, the length of beam whose uniform load the shear
/// check leaves out: to the support face plus d (3.4.3.1(a)), taking the
/// nearest face of any support (so less is left out, conservatively).
pub fn shear_face_ft(g: &Geometry) -> f64 {
    g.face_in.iter().copied().fold(f64::INFINITY, f64::min) / 12.0
}

/// Every load case split by length of beam, each part solved on its own,
/// so any placing of the loads is a sum.
struct Blocks {
    line: Line,
    segs: Vec<Segment>,
    /// `[case][length]`, every load.
    all: [Vec<Solved>; 4],
    /// The same with the loads near the supports left out, for shear.
    near: [Vec<Solved>; 4],
    totals: [f64; 4],
    uniform: [f64; 4],
    /// Loads are placed for the worst effect: live, and snow.
    pattern: [bool; 2],
}

impl Blocks {
    fn of(i: &WoodBeamInput, sec: &Section, g: &Geometry) -> Result<Blocks, String> {
        let line = g.line.clone();
        let (cases, uniform) = case_loads(i, sec, &line)?;
        let segs = line.segments();
        let split = |c: &SpanLoads| -> Vec<Solved> {
            let n = segs.len();
            if n == 1 {
                return vec![c.solve(&line)];
            }
            segs.iter().enumerate().map(|(k, s)| c.on(s, k + 1 == n).solve(&line)).collect()
        };
        let face = shear_face_ft(g);
        let totals = [0, 1, 2, 3].map(|k: usize| cases[k].total().abs());
        let all = [0, 1, 2, 3].map(|k: usize| split(&cases[k]));
        let near = if i.shear_at_d { [0, 1, 2, 3].map(|k: usize| split(&cases[k].for_shear(&line, face, sec.d / 12.0))) } else { all.clone() };
        Ok(Blocks { line, segs, all, near, totals, uniform, pattern: [i.pattern_live, i.pattern_snow] })
    }

    /// The parts of each length's snow that ASCE 7 7.5 has a continuous
    /// beam checked for: all of it; full on one end length and half on the
    /// others; half on one end length and full on the others; full on two
    /// neighbours and half on the others. An overhang counts as a length.
    fn snow(&self) -> Vec<Vec<f64>> {
        let n = self.segs.len();
        let mut out = vec![vec![1.0; n]];
        if n < 2 || !self.pattern[1] {
            return out;
        }
        for end in [0, n - 1] {
            out.push((0..n).map(|k| if k == end { 1.0 } else { 0.5 }).collect());
            out.push((0..n).map(|k| if k == end { 0.5 } else { 1.0 }).collect());
        }
        for j in 0..n - 1 {
            out.push((0..n).map(|k| if k == j || k == j + 1 { 1.0 } else { 0.5 }).collect());
        }
        out.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        out.dedup();
        out
    }

    /// Where each case's load is put to make an effect as large (`up`) or
    /// as small as it can be, given the effect of each part at full load.
    /// Dead load is always all there. Live and roof live load are on or off
    /// each length (ASCE 7 4.3.3); snow follows [`Blocks::snow`]. A single
    /// span is simply loaded. The effect is a sum over the parts, so this
    /// finds the worst of every pattern without trying them one by one.
    fn place(&self, snow: &[Vec<f64>], k: &[f64; 4], up: bool, effect: impl Fn(usize, usize) -> f64) -> (f64, Vec<[f64; 4]>) {
        let n = self.segs.len();
        let mut on = vec![[1.0; 4]; n];
        if n > 1 {
            let helps = |x: f64| if up { x > 0.0 } else { x < 0.0 };
            for (s, row) in on.iter_mut().enumerate() {
                for case in [1, 3] {
                    if self.pattern[0] && k[case] != 0.0 && !helps(effect(case, s)) {
                        row[case] = 0.0;
                    }
                }
            }
            if k[2] != 0.0 {
                let sum = |a: &Vec<f64>| -> f64 { a.iter().enumerate().map(|(s, f)| f * effect(2, s)).sum::<f64>() * if up { 1.0 } else { -1.0 } };
                // The first of equals: the whole beam loaded.
                let mut best = &snow[0];
                for a in snow {
                    if sum(a) > sum(best) + 1e-9 {
                        best = a;
                    }
                }
                for (s, row) in on.iter_mut().enumerate() {
                    row[2] = best[s];
                }
            }
        }
        let total = (0..4).filter(|c| k[*c] != 0.0).map(|c| k[c] * (0..n).map(|s| on[s][c] * effect(c, s)).sum::<f64>()).sum();
        (total, on)
    }

    fn stations(&self, blocks: &[Vec<Solved>; 4], k: &[f64; 4], on: &[[f64; 4]]) -> Vec<Station> {
        let combo: ses_calc::continuous::Combo<'_> = (0..4)
            .flat_map(|c| blocks[c].iter().enumerate().map(move |(s, b)| (b, k[c] * on.get(s).map(|r| r[c]).unwrap_or(1.0))))
            .collect();
        ses_calc::continuous::stations(&self.line, &combo)
    }

    fn supports(&self) -> usize {
        self.line.supports.len()
    }
}

/// Fc⊥ of the support itself when it is softer wood (studs or a plate).
fn support_fc_perp(end: &Support) -> Option<(f64, &'static str)> {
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

/// Check the beam. An Auto support gets as many jack studs as its bearing
/// needs: the studs move the reaction (and so the span), so the check runs
/// again until the count settles.
pub fn check_beam(i: &WoodBeamInput) -> Result<WoodBeamResult, String> {
    let rows = i.in_order();
    let n = rows.len();
    if n < 2 {
        return Err("A beam needs two supports or more".into());
    }
    let names = i.support_names();
    for (k, (_, s)) in rows.iter().enumerate() {
        let name = &names[k];
        if !s.x_ft.is_finite() {
            return Err(format!("Support {name}: give its position"));
        }
        match s.on {
            BearsOn::JackStuds if !(s.studs.is_finite() && s.studs >= 0.0) => {
                return Err(format!("Support {name}: jack studs must be zero (Auto) or more"));
            }
            BearsOn::JackStuds => {}
            _ if !(s.length_in.is_finite() && s.length_in > 0.0) => {
                return Err(format!("Support {name}: bearing length must be greater than zero"));
            }
            _ => {}
        }
        let runs_past = (k > 0 || i.overhang_left_ft > 0.0) && (k + 1 < n || i.overhang_right_ft > 0.0);
        if s.on == BearsOn::Hanger && runs_past {
            return Err(format!("Support {name}: the beam ends at a hanger, so it cannot run past one"));
        }
        if k > 0 && s.x_ft - rows[k - 1].1.x_ft <= 1e-9 {
            return Err(if n == 2 { "Opening must be greater than zero: give support B its position".into() } else { format!("Supports {} and {name} are at the same position", names[k - 1]) });
        }
    }
    for (side, v) in [("left", i.overhang_left_ft), ("right", i.overhang_right_ft)] {
        if !(v.is_finite() && v >= 0.0) {
            return Err(format!("The {side} overhang must be zero or more"));
        }
    }
    if i.bottom_unbraced_ft.is_some_and(|v| !(v.is_finite() && v >= 0.0)) {
        return Err("Unbraced length of the bottom edge must be zero (braced) or more".into());
    }
    if !(i.live_limit > 0.0 && i.total_limit > 0.0) {
        return Err("Deflection limits must be greater than zero".into());
    }
    let mut auto = vec![1u32; n];
    let mut required = vec![0.0f64; n];
    let mut last = None;
    for _ in 0..8 {
        let g = layout(i, &auto, &required);
        if let Some(k) = g.clear_ft().iter().position(|c| *c <= 0.0) {
            return Err(format!("No clear length between supports {} and {}: their bearings overlap", names[k], names[k + 1]));
        }
        let r = check_at(i, &g)?;
        let next_auto: Vec<u32> = r.bearings.iter().zip(&auto).map(|(b, a)| b.jacks.max(1).max(*a)).collect();
        let req: Vec<f64> = r.bearings.iter().map(|b| b.required_in).collect();
        let settled = next_auto == auto && (i.span_rule == SpanRule::CenterOfBearing || req.iter().zip(&required).all(|(a, b)| (a - b).abs() < 1e-4));
        auto = next_auto;
        required = req;
        last = Some(r);
        if settled {
            break;
        }
    }
    last.ok_or_else(|| "The check did not run".into())
}

/// The span the volume factor is taken over, and the longest length of a
/// beam that has more than one (zero for a simple span).
pub fn factor_lengths(line: &Line) -> (f64, f64) {
    let segs = line.segments();
    let longest = segs.iter().map(|s| s.length()).fold(0.0, f64::max);
    (longest, if segs.len() > 1 { longest } else { 0.0 })
}

fn check_at(i: &WoodBeamInput, g: &Geometry) -> Result<WoodBeamResult, String> {
    let (sec, product) = section_of(i)?;
    let (cv_len, longest) = factor_lengths(&g.line);
    let f = factors(i, &sec, product, cv_len, longest)?;
    let blocks = Blocks::of(i, &sec, g)?;
    let uniform = blocks.uniform;
    let continuous = g.is_continuous();
    let mut notes = Vec::new();

    let (combos, gi) = combos_of(i, &sec, &f, &blocks)?;
    let gov_name = combos[gi].name.clone();
    let gov_stations = blocks.stations(&blocks.all, &combos[gi].k, &combos[gi].on);
    let worst = |key: fn(&ComboCheck) -> f64| -> &ComboCheck {
        combos.iter().max_by(|a, b| key(a).total_cmp(&key(b))).expect("D is always checked")
    };
    let cb = worst(|c| c.bending_ratio).clone();
    let cv_ = worst(|c| c.shear_ratio).clone();

    let bearings = bearings_at(i, &sec, &f, &combos, g)?;
    let bearing = bearings.iter().max_by(|a, b| a.ratio().total_cmp(&b.ratio())).expect("two supports").clone();

    let ei = f.e * f.cm_e * f.ct_for_e() * f.ci_e * sec.i;
    let (deflection, dead_factor, total_combo) = deflection_of(i, &sec, product, f.kcr, ei, g)?;
    let live_in = deflection.live_in;
    let total_in = deflection.total_in;
    let live_combo = deflection.live_combo.clone();
    let own = own::replaced(i);
    let item = |name: &str, demand: f64, capacity: f64, unit: &str, combo: &str| {
        let ratio = if capacity > 0.0 { demand / capacity } else { f64::INFINITY };
        BeamItem { name: name.into(), demand, capacity, unit: unit.into(), ratio, combo: combo.into() }
    };
    let wind = wind::wind_check(i, &sec, product, &f, g, &bearings)?;
    let mut items = vec![
        item("Bending", cb.fb_actual, cb.fb_adj, "psi", &cb.name),
        item("Shear", cv_.fv_actual, cv_.fv_adj, "psi", &cv_.name),
        item("Bearing", bearing.required_in, bearing.provided_in, "in", &bearing.combo),
        item("Live deflection", live_in, deflection.live_limit_in, "in", &live_combo),
        item("Total deflection", total_in, deflection.total_limit_in, "in", &total_combo),
    ];
    if let Some(w) = &wind {
        let (m, v, b) = (w.bending(), w.shear(), &w.bearing);
        items.push(item("Bending with wind", m.fb_actual, m.fb_adj, "psi", &m.name));
        items.push(item("Shear with wind", v.fv_actual, v.fv_adj, "psi", &v.name));
        items.push(item("Bearing with wind", b.required_in, b.provided_in, "in", &b.combo));
    }
    let mut ratio = items.iter().map(|x| x.ratio).fold(0.0, f64::max);
    if let Some(w) = wind.as_ref().filter(|w| w.rb > 50.0 && w.combos.iter().any(|c| c.hogging)) {
        notes.push(format!("RB = {:.1} of the bottom edge is over 50 (3.3.3.7) where wind lifts the beam: brace the bottom edge.", w.rb));
        ratio = ratio.max(w.rb / 50.0);
    }
    if f.rb > 50.0 {
        notes.push(format!("RB = {:.1} is over 50 (3.3.3.7): brace the compression edge closer.", f.rb));
        ratio = ratio.max(f.rb / 50.0);
    }
    if let Some(h) = f.hogging
        && h.rb > 50.0
    {
        notes.push(format!("RB = {:.1} of the bottom edge is over 50 (3.3.3.7): brace the bottom edge near the supports the beam runs over.", h.rb));
        ratio = ratio.max(h.rb / 50.0);
    }

    let mut reactions = case_reactions(&blocks);
    if let Some(w) = &wind {
        // Wind is on the whole beam: one placing.
        reactions.push(CaseReaction { case: "Wind".into(), all: w.reactions.clone(), max: w.reactions.clone(), min: w.reactions.clone() });
    }
    let lc = [LoadCase::Dead, LoadCase::Live, LoadCase::Snow, LoadCase::RoofLive, LoadCase::Wind];
    let links: Vec<CaseLoads> = (0..blocks.supports())
        .map(|s| CaseLoads::new(reactions.iter().zip(lc).map(|(r, c)| CaseLoad::new(c, r.max[s], 0.0, 0.0)).collect()))
        .collect();
    let link = CaseLoads::new(
        reactions
            .iter()
            .zip(lc)
            .map(|(r, c)| {
                let worst = r.max.iter().copied().reduce(|a, b| if a.abs() >= b.abs() { a } else { b }).unwrap_or(0.0);
                CaseLoad::new(c, worst, 0.0, 0.0)
            })
            .collect(),
    );

    // Notes an engineer should see.
    for s in 0..blocks.supports() {
        let low = combos.iter().min_by(|a, b| a.r_min[s].total_cmp(&b.r_min[s])).expect("D is always checked");
        if low.r_min[s] < -0.5 {
            notes.push(format!(
                "Support {} can lift: {} lb up under {} with the loads placed for it. Tie the beam down there for at least that; the check assumes the support holds it.",
                g.names[s],
                n0(-low.r_min[s]),
                low.name
            ));
        }
    }
    if let Some(w) = &wind {
        for (name, (up, combo)) in g.names.iter().zip(&w.uplift).filter(|(_, u)| u.0 > 0.5) {
            notes.push(format!("Wind lifts the beam off support {name}: {} lb net under {combo}. Tie it down for at least that, with a connector rated for wind.", n0(*up)));
        }
        if w.combos.iter().any(|c| c.hogging) && i.bottom_unbraced_ft.is_none() && w.lu_ft > 0.0 {
            notes.push(format!("Where wind bends the beam upward the bottom edge is taken as unbraced for {} ft; enter its real unbraced length if something holds it.", trim2(w.lu_ft)));
        }
        if continuous {
            notes.push("The combinations with wind have every load on the whole beam; live and snow load are placed for the worst effect in the gravity combinations only.".into());
        }
    }
    notes.extend(crate::own::left_out_notes(&i.left_out(), &sec.label));
    if !own.is_empty() {
        notes.push(own_note(&own, &i.own.why));
    }
    if !i.shear_at_d {
        notes.push("Design shear counts every load, at the support: the reduction of NDS 3.4.3.1(a) is turned off.".into());
    }
    if continuous && !(i.pattern_live && i.pattern_snow) {
        let what = match (i.pattern_live, i.pattern_snow) {
            (false, false) => "Live, roof live and snow load are",
            (false, true) => "Live and roof live load are",
            _ => "Snow load is",
        };
        notes.push(format!("{what} on every span at once: loads are not placed for the worst effect (ASCE 7 4.3.3 and 7.5 ask for it)."));
    }
    if continuous && i.pattern_live && i.pattern_snow {
        notes.push("Live and roof live load are put on the spans that make each result worst (ASCE 7 4.3.3), and snow is run through the partial loading cases of ASCE 7 7.5. Supports are taken as level and unyielding.".into());
    }
    if continuous {
        if i.bottom_unbraced_ft.is_none() {
            notes.push(format!("The bottom edge is in compression where the beam bends over a support. It is taken as unbraced for the longest span or overhang, {} ft; enter its real unbraced length if something holds it.", trim2(longest)));
        }
        if i.member == MemberKind::Sawn && i.plies_n() > 1.0 {
            notes.push("Each ply must run the whole length: a butt joint in a ply is not part of this check.".into());
        }
    }
    if let Some(p) = product
        && p.legacy
    {
        notes.push(format!("{} is a generic grade from before the maker library; pick the product specified (Weyerhaeuser or Boise Cascade).", p.label));
    } else if let Some(p) = product
        && p.verify
    {
        notes.push(format!("{}: some numbers are still marked ? in the code library ({}); check them against the maker's current literature.", p.label, p.source));
    }
    if i.own_now().g_shear.is_some() {
        notes.push("Deflection adds shear deflection, M/(κGA) with κ = 5/6 and the G you entered. Enter the true (shear-free) E with it.".into());
    } else if shear_modulus(i, product).is_some() {
        notes.push("Deflection uses the maker's true E and adds shear deflection, M/(κGA) with κ = 5/6 and the maker's G.".into());
    }
    if i.member == MemberKind::Sawn && i.plies_n() > 1.0 {
        notes.push("Plies must be fastened to act together (nailing per IBC 2304.10 or the NDS built-up rules). A point load or a hanger on one side ply needs its own fastening to the other plies.".into());
    }
    if i.repetitive && i.plies_n() < 3.0 {
        notes.push("Cr needs three or more plies; it is not applied.".into());
    }
    let entered = entered_loads(i, &g.line);
    if entered.bands.iter().any(|b| b.amounts.iter().any(|a| a.case == "L" && a.unit == "psf")) {
        notes.push("Floor live load is not reduced (ASCE 7 4.7 would allow it for large tributary areas).".into());
    }
    let other = |a: &EnteredAmount| a.not_gravity && a.case != "W";
    if entered.bands.iter().any(|b| b.amounts.iter().any(other)) || entered.points.iter().any(|p| p.amounts.iter().any(other)) {
        notes.push("Seismic and other loads that are neither gravity nor wind are shown on the picture but are not checked here.".into());
    }
    if i.temperature == Temperature::To100 && i.own.ct.is_none() {
        notes.push("Temperature factor Ct = 1.0: sustained temperatures up to 100 °F.".into());
    }
    if !entered.points.is_empty() {
        notes.push("Point loads need a post or blocking below the beam's support to carry them; check the post and its bearing too.".into());
    }
    if i.supports.iter().any(|e| e.on == BearsOn::Hanger) {
        notes.push("A hanger end: pick a hanger whose rated load (the maker's catalogue, for the load duration used) is at least the reaction.".into());
    }

    let mut steps = steps(i, g, &sec, &f, &uniform, &cb, &cv_, &bearings, &deflection, dead_factor);
    // After the loads: the uniform ones, and the tapered ones when there are any.
    let at = steps.iter().rposition(|s| s.title.ends_with("loads by case") || s.title == TAPERED_STEP).map_or(3, |k| k + 1);
    steps.insert(at, reaction_step(g, &blocks, &cb));
    if !own.is_empty() {
        let at = steps.iter().position(|s| s.title == "Adjustment factors").unwrap_or(0);
        let (title, formula, subst, result) = own_step(&own, &i.own.why);
        steps.insert(at, Step { title, formula, subst, result, cites: vec![] });
    }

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
        links,
        link,
        wind,
        ratio,
        passes: ratio <= 1.0,
        notes,
    })
}


const TAPERED_STEP: &str = "Tapered loads";

/// Each tapered load: how it was entered, the line load it makes at its two
/// ends, and its resultant by case, for a check by hand.
fn tapered_step(bands: &[&EnteredBand], line: &Line) -> Step {
    let mut entered = Vec::new();
    let mut made = Vec::new();
    for b in bands {
        let cases: Vec<String> = b
            .amounts
            .iter()
            .filter(|a| !a.not_gravity)
            .map(|a| {
                let to = a.to.unwrap_or(a.value);
                if a.unit == "psf" {
                    format!("{} {}×{} to {}×{}", a.case, trim2(b.width_ft), trim2(a.value), trim2(b.width_to_ft), trim2(to))
                } else {
                    format!("{} {} to {}", a.case, trim2(a.value), trim2(to))
                }
            })
            .collect();
        entered.push(format!("{} from {} to {} ft: {}", b.label, trim2(b.from_ft), trim2(b.to_ft), if cases.is_empty() { "0".into() } else { cases.join(", ") }));
        for (k, case) in ["D", "L", "S", "Lr"].iter().enumerate() {
            let Some(p) = b.piece(k).clip(line.start, line.end).filter(|p| p.w != 0.0 || p.w1 != 0.0) else { continue };
            let at = p.centroid().map(|x| format!(" at x = {x:.2} ft")).unwrap_or_default();
            made.push(format!("{} {case}: {} to {} plf, W = {} lb{at}", b.label, n0(p.w), n0(p.w1), n0(p.total())));
        }
    }
    Step {
        title: TAPERED_STEP.into(),
        formula: "w runs straight from w₁ to w₂ over the length ℓ;  W = (w₁ + w₂)·ℓ/2, acting ℓ·(w₁ + 2·w₂)/(3·(w₁ + w₂)) from the w₁ end".into(),
        subst: entered.join(";  "),
        result: if made.is_empty() { "nothing on the beam".into() } else { made.join(";  ") },
        cites: vec![],
    }
}

/// Every ASD gravity combination of the adopted ASCE 7 (2.4.1, gravity
/// rows, each with the load duration of its shortest load), checked for
/// bending and shear; and which one governs bending (the first with the
/// largest ratio). The Rust inside the page's "ASD load combinations"
/// node and inside `check_beam`: one function, so they cannot drift.
pub fn combo_checks(i: &WoodBeamInput, sec: &Section, f: &Factors, g: &Geometry) -> Result<(Vec<ComboCheck>, usize), String> {
    combos_of(i, sec, f, &Blocks::of(i, sec, g)?)
}

/// CD of the shortest load in a combination: the engineer's, or NDS Table
/// 2.3.2.
fn cd_of(i: &WoodBeamInput, duration: &str) -> Result<f64, String> {
    let own = match duration {
        "permanent" => i.own.cd_dead,
        "ten_years" => i.own.cd_live,
        "two_months" => i.own.cd_snow,
        "seven_days" => i.own.cd_roof_live,
        _ => None,
    };
    match own {
        Some(cd) if cd > 0.0 => Ok(cd),
        Some(_) => Err("A load duration factor must be greater than zero".into()),
        None => look("Table 2.3.2", &[duration], "CD"),
    }
}

/// The gravity combinations that have load in them (D alone always).
fn combos_used(i: &WoodBeamInput, totals: &[f64; 4]) -> Result<Vec<(String, [f64; 4], &'static str)>, String> {
    Ok(crate::combos::asd(&i.asce7, false)?
        .into_iter()
        .map(|c| (c.name, [c.k[0], c.k[1], c.k[2], c.k[3]], c.duration))
        .filter(|(name, k, _)| name == "D" || k[1] * totals[1] + k[2] * totals[2] + k[3] * totals[3] != 0.0)
        .collect())
}

/// `[case][part]` values at every station of a diagram.
type Table = [Vec<Vec<f64>>; 4];

fn table(blocks: &[Vec<Solved>; 4], read: impl Fn(&Solved) -> Vec<f64>) -> Table {
    [0, 1, 2, 3].map(|c: usize| blocks[c].iter().map(&read).collect())
}

fn combos_of(i: &WoodBeamInput, sec: &Section, f: &Factors, b: &Blocks) -> Result<(Vec<ComboCheck>, usize), String> {
    let at = |blocks: &[Vec<Solved>; 4]| spots(&b.line, blocks.iter().flatten().map(|s| &s.loads));
    let (sm, sv) = (at(&b.all), at(&b.near));
    let moments = table(&b.all, |s| sm.iter().map(|(x, _)| s.moment(*x)).collect());
    let shears = table(&b.near, |s| sv.iter().map(|(x, left)| s.shear(*x, *left)).collect());
    let snow = b.snow();
    let ways: &[bool] = if b.segs.len() > 1 { &[false, true] } else { &[false] };

    let fv_base = f.fv * f.cm_fv * f.ct * f.ci_fb * f.other_fv.unwrap_or(1.0);
    let mut combos = Vec::new();
    let mut gov_bend = -1.0;
    let mut gov = 0;
    // ASCE 7 2.4.1 in the project's edition, gravity rows only, each with
    // the load duration of its shortest load (NDS 2.3.2).
    for (name, k, dur) in combos_used(i, &b.totals)? {
        let cd = cd_of(i, dur)?;
        let mut bends: Vec<(Bend, Vec<[f64; 4]>)> = Vec::new();
        for &hogging in ways {
            let mut best = (0.0f64, 0.0f64, vec![[1.0; 4]; b.segs.len()]);
            for (q, (x, _)) in sm.iter().enumerate() {
                let (m, on) = b.place(&snow, &k, !hogging, |c, s| moments[c][s][q]);
                // A single span has one placing; its largest moment is taken
                // whichever way it bends.
                let size = if ways.len() == 1 { m.abs() } else if hogging { -m } else { m };
                if size > best.0 {
                    best = (size, *x, on);
                }
            }
            let (m, x, on) = best;
            let (fb, le, _, fbe) = f.bent(hogging);
            let fb_star = fb * cd * f.cm_fb * f.ct * f.cf * f.ci_fb * f.cr * f.other_fb.unwrap_or(1.0);
            let set = if hogging { f.hogging.and_then(|h| h.cl_set) } else { f.cl_set };
            let cl = set.unwrap_or_else(|| beam_stability(le, fbe, fb_star));
            // Sawn: CL applies with CF. Glulam and SCL: the lesser of CL and CV.
            let fb_adj = match i.member {
                MemberKind::Sawn | MemberKind::Timber => fb_star * cl,
                _ => fb_star * cl.min(f.cv),
            };
            let fb_actual = m * 12.0 / sec.s;
            let ratio = if fb_adj > 0.0 { fb_actual / fb_adj } else { f64::INFINITY };
            bends.push((Bend { hogging, m, x, cl, fb_star, fb_adj, fb_actual, ratio }, on));
        }
        // The first of equals: sagging.
        let mut worst = 0;
        for w in 1..bends.len() {
            if bends[w].0.ratio > bends[worst].0.ratio {
                worst = w;
            }
        }
        let (bend, on) = bends[worst].clone();

        let mut shear = (0.0f64, 0.0f64, vec![[1.0; 4]; b.segs.len()]);
        for (q, (x, _)) in sv.iter().enumerate() {
            for up in [true, false] {
                let (v, on) = b.place(&snow, &k, up, |c, s| shears[c][s][q]);
                if v.abs() > shear.0 {
                    shear = (v.abs(), *x, on);
                }
                if b.segs.len() == 1 {
                    break;
                }
            }
        }
        let (v_design, x_v, on_v) = shear;

        let react = |s: usize, on: &[[f64; 4]]| -> f64 {
            (0..4).map(|c| k[c] * b.all[c].iter().zip(on).map(|(p, o)| o[c] * p.reactions[s]).sum::<f64>()).sum()
        };
        let sup = 0..b.supports();
        let r: Vec<f64> = sup.clone().map(|s| react(s, &on)).collect();
        let reach = |up: bool| -> Vec<f64> { sup.clone().map(|s| b.place(&snow, &k, up, |c, p| b.all[c][p].reactions[s]).0).collect() };
        let (r_max, r_min) = (reach(true), reach(false));

        let fv_adj = fv_base * cd;
        let fv_actual = 1.5 * v_design / sec.area;
        let shear_ratio = if fv_adj > 0.0 { fv_actual / fv_adj } else { f64::INFINITY };
        if bend.ratio > gov_bend {
            gov_bend = bend.ratio;
            gov = combos.len();
        }
        combos.push(ComboCheck {
            name, k, cd, m: bend.m, x_m: bend.x, v_design, hogging: bend.hogging, r, r_max, r_min, on, on_v, x_v,
            fb_star: bend.fb_star, cl: bend.cl, fb_adj: bend.fb_adj, fv_adj, fb_actual: bend.fb_actual, fv_actual,
            bending_ratio: bend.ratio, shear_ratio,
            bends: bends.into_iter().map(|(b, _)| b).collect(),
        });
    }
    if combos.is_empty() {
        return Err("no load combination to check".into());
    }
    Ok((combos, gov))
}

/// Unfactored reactions by case at each support, for a beam laid out as `g`.
pub fn service_reactions(i: &WoodBeamInput, sec: &Section, g: &Geometry) -> Result<Vec<CaseReaction>, String> {
    Ok(case_reactions(&Blocks::of(i, sec, g)?))
}

/// Each case's reactions: on the whole beam, and placed for each support.
fn case_reactions(b: &Blocks) -> Vec<CaseReaction> {
    let snow = b.snow();
    CASES
        .iter()
        .enumerate()
        .map(|(case, name)| {
            let mut k = [0.0; 4];
            k[case] = 1.0;
            let sup = 0..b.supports();
            let reach = |up: bool| -> Vec<f64> { sup.clone().map(|s| b.place(&snow, &k, up, |c, p| b.all[c][p].reactions[s]).0).collect() };
            CaseReaction {
                case: (*name).into(),
                all: sup.clone().map(|s| b.all[case].iter().map(|p| p.reactions[s]).sum()).collect(),
                max: reach(true),
                min: reach(false),
            }
        })
        .collect()
}

/// Bearing at each support (NDS 3.10): the largest reaction of any combination
/// there, against the smaller of the beam's and the support's Fc⊥.
pub fn bearings_at(i: &WoodBeamInput, sec: &Section, f: &Factors, combos: &[ComboCheck], g: &Geometry) -> Result<Vec<Bearing>, String> {
    // Bearing (3.10) at each support: Cb = 1, as at the end of a member (an
    // interior support shorter than 6 in could take more, so this is safe);
    // CD does not apply.
    let fc_beam = f.fc_perp * f.cm_fc_perp * f.ct * f.cb.unwrap_or(1.0);
    let cm_support = if i.wet { look("Table 4A", &["Fc_perp"], "CM")? } else { 1.0 };
    let mut bearings = Vec::new();
    for (e, (_, end)) in i.in_order().into_iter().enumerate() {
        let at = |c: &ComboCheck| c.r_max[e];
        let c = combos.iter().max_by(|a, b| at(a).total_cmp(&at(b))).expect("D is always checked");
        let support = support_fc_perp(end);
        let fc_support = support.map(|(v, _)| i.own.fc_perp_support.unwrap_or(v) * cm_support * f.ct).unwrap_or(fc_beam);
        let fc_min = fc_beam.min(fc_support);
        let reaction = at(c);
        // A support that only ever lifts needs no bearing.
        let required_in = if i.supports.len() > 2 || i.overhang_left_ft > 0.0 || i.overhang_right_ft > 0.0 { reaction.max(0.0) } else { reaction } / (fc_min * sec.b);
        let jacks = if end.on == BearsOn::JackStuds { ((required_in / 1.5).ceil() as u32).max(1) } else { 0 };
        let on = match end.on {
            BearsOn::JackStuds => format!("{} {} jack stud(s)", g.studs[e], end.species.short()),
            BearsOn::Plate => format!("a {} plate", end.species.short()),
            other => other.label().to_string(),
        };
        bearings.push(Bearing {
            end: g.names[e].clone(),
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

/// G for shear deflection: the engineer's, or the maker's for SCL. None: E
/// is apparent and no shear term is added.
/// The shear modulus deflection counts, psi: the maker's for SCL, or the
/// engineer's own. `None`: no shear deflection is added.
pub fn shear_modulus(i: &WoodBeamInput, product: Option<&Product>) -> Option<f64> {
    let maker = product.filter(|_| i.member == MemberKind::Scl).map(|p| p.g_shear);
    i.own_now().g_shear.or(maker).filter(|g| *g > 0.0)
}

/// Deflection (NDS 3.5): each part of each case's shape superposed along
/// the beam with the loads placed for the worst of every span and overhang,
/// for the transient load alone and for the total on the chosen basis.
/// Returns the deflection, the dead load factor of the total, and the
/// total's combination in words.
pub fn deflection_of(i: &WoodBeamInput, sec: &Section, product: Option<&Product>, kcr: f64, ei: f64, g: &Geometry) -> Result<(Deflection, f64, String), String> {
    let b = Blocks::of(i, sec, g)?;
    let snow = b.snow();
    let grid = shape_grid(&b.line);
    // SCL with a published shear modulus: E is the bending E, so add shear
    // deflection, which follows the moment: M(x) / (κ G A) from the chord
    // between supports, κ = 5/6 for a rectangle.
    let kga = shear_modulus(i, product).map(|g| 5.0 / 6.0 * g * sec.area);
    let shapes = table(&b.all, |s| {
        let mut d = s.unit_deflection(&b.line);
        if let Some(kga) = kga {
            for (d, v) in d.iter_mut().zip(s.unit_shear_deflection(&b.line)) {
                *d += v * ei / kga;
            }
        }
        d
    });
    let dead_factor = match i.total_basis {
        TotalBasis::DeadPlusLive => 1.0,
        TotalBasis::HalfDead => 0.5,
        TotalBasis::Creep => kcr,
    };
    let rows: Vec<(String, [f64; 4])> = crate::combos::asd(&i.asce7, false)?.into_iter().skip(1).map(|c| (c.name.replace("D + ", ""), [0.0, c.k[1], c.k[2], c.k[3]])).collect();
    let n = b.segs.len();
    /// The worst of one length: size, combination, factors, placing.
    type Worst = (f64, String, [f64; 4], Vec<[f64; 4]>);
    // Up counts too where the beam has more than one length; a single span
    // is measured down.
    let ways: &[bool] = if n > 1 { &[true, false] } else { &[true] };
    let search = |dead: f64| -> Vec<Worst> {
        let mut worst: Vec<Worst> = vec![(0.0, "none".into(), [dead, 0.0, 0.0, 0.0], vec![[1.0; 4]; n]); n];
        let none = [("none".to_string(), [0.0; 4])];
        for (name, kt) in rows.iter().chain(none.iter().filter(|_| dead != 0.0)) {
            let k = [dead, kt[1], kt[2], kt[3]];
            for (q, (_, seg)) in grid.iter().enumerate() {
                for &down in ways {
                    let (d, on) = b.place(&snow, &k, down, |c, s| shapes[c][s][q]);
                    let d = if down { d } else { -d } / ei;
                    if d > worst[*seg].0 {
                        worst[*seg] = (d, name.clone(), k, on);
                    }
                }
            }
        }
        worst
    };
    let live = search(0.0);
    let dead = (0..grid.len()).map(|q| (0..n).map(|s| shapes[0][s][q]).sum::<f64>() / ei).fold(0.0, |a: f64, d| if n > 1 { a.max(d.abs()) } else { a.max(d) });
    let total = search(dead_factor);
    let dead_word = if dead_factor == 1.0 { "D".to_string() } else { format!("{dead_factor}D") };
    let spans: Vec<SpanDeflection> = (0..n)
        .map(|k| {
            let limit_ft = g.limit_length_ft(k, i.overhang_limit);
            SpanDeflection {
                name: g.segment_name(k),
                limit_ft,
                live_in: live[k].0,
                live_limit_in: limit_ft * 12.0 / i.live_limit,
                live_combo: live[k].1.clone(),
                total_in: total[k].0,
                total_limit_in: limit_ft * 12.0 / i.total_limit,
                total_combo: format!("{dead_word} + {}", total[k].1),
            }
        })
        .collect();
    let worst = |r: fn(&SpanDeflection) -> f64| {
        let mut at = 0;
        for k in 1..spans.len() {
            if r(&spans[k]) > r(&spans[at]) + 1e-12 {
                at = k;
            }
        }
        at
    };
    let live_at = worst(|s| s.live_in / s.live_limit_in);
    let total_at = worst(|s| s.total_in / s.total_limit_in);
    let drawn: Vec<usize> = (0..n).flat_map(|k| (k * grid.len() / n..(k + 1) * grid.len() / n).step_by(10)).collect();
    let (shape, shape_up) = if n == 1 {
        let (_, _, k, on) = &total[total_at];
        (drawn.iter().map(|&q| (grid[q].0, (0..4).map(|c| k[c] * on[0][c] * shapes[c][0][q]).sum::<f64>() / ei)).collect(), Vec::new())
    } else {
        // One placing leaves the spans it does not load almost flat, so the
        // picture takes the worst placing at every station.
        let reach = |down: bool| -> Vec<(f64, f64)> {
            drawn
                .iter()
                .map(|&q| {
                    let at = |kt: &[f64; 4]| b.place(&snow, &[dead_factor, kt[1], kt[2], kt[3]], down, |c, s| shapes[c][s][q]).0 / ei;
                    // Dead load alone is always one of them.
                    let d = rows.iter().map(|(_, kt)| at(kt)).fold(at(&[0.0; 4]), if down { f64::max } else { f64::min });
                    (grid[q].0, d)
                })
                .collect()
        };
        (reach(true), reach(false))
    };
    let (lv, tt) = (&spans[live_at], &spans[total_at]);
    let total_combo = tt.total_combo.clone();
    let deflection = Deflection {
        ei,
        live_in: lv.live_in,
        live_limit_in: lv.live_limit_in,
        live_combo: lv.live_combo.clone(),
        dead_in: dead,
        total_in: tt.total_in,
        total_limit_in: tt.total_limit_in,
        shape,
        shape_up,
        live_at,
        total_at,
        spans,
    };
    Ok((deflection, dead_factor, total_combo))
}

/// The largest reaction of any combination at each support, lb, and the
/// combination: what `bearings_at` bears, without the bending check.
pub fn end_reactions(i: &WoodBeamInput, sec: &Section, g: &Geometry) -> Result<Vec<(f64, String)>, String> {
    let b = Blocks::of(i, sec, g)?;
    let snow = b.snow();
    let mut best = vec![(f64::NEG_INFINITY, String::new()); b.supports()];
    for (name, k, _) in combos_used(i, &b.totals)? {
        for (s, at) in best.iter_mut().enumerate() {
            let r = b.place(&snow, &k, true, |c, p| b.all[c][p].reactions[s]).0;
            // `max_by` keeps the last of equals, as `bearings_at` does.
            if r >= at.0 {
                *at = (r, name.clone());
            }
        }
    }
    Ok(best)
}

/// Fc⊥ of what support `e` (0 = A) bears on, adjusted for wet service and
/// temperature, when it is softer wood (jack studs or a plate).
pub fn support_fc(i: &WoodBeamInput, e: usize, ct: f64) -> Result<Option<f64>, String> {
    let cm = if i.wet { look("Table 4A", &["Fc_perp"], "CM")? } else { 1.0 };
    Ok(i.in_order().get(e).and_then(|(_, s)| support_fc_perp(s)).map(|(v, _)| i.own.fc_perp_support.unwrap_or(v) * cm * ct))
}

/// Reactions of the combination that governs bending, from the reactions
/// of each case (superposition), so the free body can be checked by hand.
fn reaction_step(g: &Geometry, b: &Blocks, c: &ComboCheck) -> Step {
    let short = ["D", "L", "S", "Lr"];
    let continuous = g.is_continuous();
    let mut lines = vec![Vec::new(); g.names.len()];
    let mut total = 0.0;
    for (k, name) in short.iter().enumerate() {
        let f = c.k[k];
        let r: Vec<f64> = (0..g.names.len()).map(|s| b.all[k].iter().zip(&c.on).map(|(p, o)| o[k] * p.reactions[s]).sum()).collect();
        if f == 0.0 || r.iter().all(|x| *x == 0.0) {
            continue;
        }
        total += f * r.iter().sum::<f64>();
        let fk = if f == 1.0 { String::new() } else { format!("{}×", trim2(f)) };
        for (s, x) in r.iter().enumerate() {
            lines[s].push(format!("{fk}{} ({name})", n0(*x)));
        }
    }
    let join = |v: &[String]| if v.is_empty() { "0".to_string() } else { v.join(" + ") };
    let subst: Vec<String> = g.names.iter().zip(&lines).map(|(n, v)| format!("R_{n} = {}", join(v))).collect();
    let each: Vec<String> = g.names.iter().zip(&c.r).map(|(n, r)| format!("R_{n} = {} lb", n0(*r))).collect();
    let sum: Vec<String> = g.names.iter().map(|n| format!("R_{n}")).collect();
    Step {
        title: format!("Reactions, {}", c.name),
        formula: if g.names.len() > 2 {
            "M₋·L₁ + 2M(L₁ + L₂) + M₊·L₂ = −Σ P·a·b(L₁ + a)/L₁ − Σ P·a·b(L₂ + b)/L₂ at each interior support;  R = the shears each side".into()
        } else if continuous {
            "R_B = Σ P_i · a_i / L (a_i from A, negative left of A);  R_A = Σ P_i − R_B".into()
        } else {
            "R_A = Σ P_i (L − a_i) / L;  R_B = Σ P_i − R_A".into()
        },
        subst: format!("{}{}", subst.join(";  "), if continuous { format!(";  {}", placing(g, c)) } else { String::new() }),
        result: format!("{};  {} = {} lb, the whole factored load", each.join(";  "), sum.join(" + "), n0(total)),
        cites: vec![],
    }
}

/// Where the live, snow and roof live load are for the moment of `c`, in
/// words: "L on span A–B only".
pub fn placing(g: &Geometry, c: &ComboCheck) -> String {
    placing_of(g, &c.k, &c.on)
}

/// [`placing`] for any placing of the loads.
pub fn placing_of(g: &Geometry, k: &[f64; 4], on: &[[f64; 4]]) -> String {
    let mut out = Vec::new();
    for (case, short) in [(1, "L"), (2, "S"), (3, "Lr")] {
        if k[case] == 0.0 {
            continue;
        }
        let with = |v: f64| -> Vec<String> { on.iter().enumerate().filter(|(_, o)| o[case] == v).map(|(s, _)| g.segment_name(s)).collect() };
        let (full, half) = (with(1.0), with(0.5));
        out.push(if full.len() == on.len() {
            format!("{short} on the whole beam")
        } else if full.is_empty() && half.is_empty() {
            format!("no {short}")
        } else if half.is_empty() {
            format!("{short} on {} only", full.join(" and "))
        } else {
            format!("{short} full on {}, half on {}", full.join(" and "), half.join(" and "))
        });
    }
    out.join(", ")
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
    let rows = i.in_order();
    let continuous = g.is_continuous();
    let end_text = |e: usize| -> String {
        let name = &g.names[e];
        match rows[e].1.on {
            BearsOn::JackStuds => format!("ℓb,{name} = {} × 1.5 = {} in", g.studs[e], trim2(g.bearing_in[e])),
            BearsOn::Hanger => format!("ℓb,{name} = {} in (hanger seat, inside the opening)", trim2(g.bearing_in[e])),
            _ => format!("ℓb,{name} = {} in", trim2(g.bearing_in[e])),
        }
    };
    let (formula, rule) = match i.span_rule {
        SpanRule::CenterOfBearing => ("L = opening + ℓb,A/2 + ℓb,B/2;  beam = opening + ℓb,A + ℓb,B", "centre to centre of bearing"),
        SpanRule::HalfRequired => ("L = opening + ℓb,A,req/2 + ℓb,B,req/2 (NDS 3.2.1);  beam = opening + ℓb,A + ℓb,B", "NDS 3.2.1, half the bearing required"),
    };
    if continuous {
        let supports: Vec<String> = (0..rows.len()).map(end_text).collect();
        let lengths: Vec<String> = g
            .line
            .segments()
            .iter()
            .enumerate()
            .map(|(k, seg)| if seg.overhang { format!("{} {:.3} ft", g.segment_name(k), seg.length()) } else { format!("L of {} = {:.3} ft", g.segment_name(k), seg.length()) })
            .collect();
        let clear: Vec<String> = g.clear_ft().iter().map(|c| trim2(*c)).collect();
        out.push(step(
            "Span and bearing",
            match i.positions_to {
                PositionsTo::NearFace => "L = clear length + half the bearing at each support;  beam = spans + overhangs + the bearing outside the end reactions",
                PositionsTo::Center => "L = distance between the centres of the bearings;  beam = spans + overhangs + the bearing outside the end reactions",
            },
            format!("clear lengths {} ft;  {}", clear.join(", "), supports.join(";  ")),
            format!("{};  beam length = {:.3} ft ({})", lengths.join(";  "), g.beam_length_ft, ft_in(g.beam_length_ft)),
            vec![nds("3.2.1", "Span of bending members")],
        ));
    } else {
        out.push(step(
            "Span and bearing",
            formula,
            format!("opening = {} ft;  {};  {}", trim2(g.opening_ft), end_text(0), end_text(1)),
            format!("L = {:.3} ft ({rule});  beam length = {:.3} ft ({})", g.span_ft, g.beam_length_ft, ft_in(g.beam_length_ft)),
            vec![nds("3.2.1", "Span of bending members")],
        ));
    }
    out.push(step(
        "Section",
        "A = b·d;  S = b·d²/6;  I = b·d³/12",
        format!("b = {:.3} in, d = {:.3} in", sec.b, sec.d),
        format!("A = {:.2} in², S = {:.1} in³, I = {:.1} in⁴, self-weight {:.1} plf", sec.area, sec.s, sec.i, sec.weight_plf),
        vec![],
    ));
    let entered = entered_loads(i, &g.line);
    let mut parts: Vec<String> = entered
        .bands
        .iter()
        .filter(|b| b.full && !b.is_tapered())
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
    let tapered: Vec<&EnteredBand> = entered.bands.iter().filter(|b| b.is_tapered()).collect();
    let partial = entered.bands.iter().filter(|b| !b.full && !b.is_tapered()).count();
    let extra = match (partial, entered.points.len(), tapered.len()) {
        (0, 0, 0) => String::new(),
        (a, b, 0) => format!(" plus {a} partial and {b} point load(s), drawn on the elevation"),
        (a, b, t) => format!(" plus {t} tapered, {a} partial and {b} point load(s), drawn on the elevation"),
    };
    out.push(step(
        "Uniform loads by case",
        "w = LW × psf, or plf as entered (+ self-weight for dead)",
        if parts.is_empty() { format!("no loads over the whole {}", if continuous { "beam" } else { "span" }) } else { parts.join(";  ") },
        format!("D {} plf, L {} plf, S {} plf, Lr {} plf{extra}", n0(uniform[0]), n0(uniform[1]), n0(uniform[2]), n0(uniform[3])),
        vec![],
    ));
    if !tapered.is_empty() {
        out.push(tapered_step(&tapered, &g.line));
    }
    let mut fac = vec![nds("Table 2.3.2", "Load duration factor"), nds("4.3", "Adjustment of reference design values")];
    fac.extend(f.cites.iter().filter(|c| c.loc != "4.3").cloned());
    let size = match i.member {
        MemberKind::Sawn => format!("CF = {:.2} (size)", f.cf),
        MemberKind::Glulam => format!("CV = {:.3} (volume)", f.cv),
        MemberKind::Scl => format!("CV = (12/d)^n = {:.3} (maker's depth factor)", f.cv),
        MemberKind::Timber => format!("CF = {:.3} (beams and stringers over 12 in.: (12/d)^(1/9))", f.cf),
    };
    let cds = [("permanent", "D"), ("ten_years", "D+L"), ("two_months", "snow"), ("seven_days", "roof live")]
        .map(|(dur, what)| {
            let cd = cd_of(i, dur).unwrap_or(1.0);
            format!("{} {what}", if (cd * 10.0).fract().abs() < 1e-9 { format!("{cd:.1}") } else { format!("{cd:.2}") })
        })
        .join(", ");
    let others: String = [("on E, Ct", f.ct_e), ("other factor on Fb", f.other_fb), ("other factor on Fv", f.other_fv), ("Cb", f.cb)]
        .into_iter()
        .filter_map(|(n, v)| v.map(|v| format!("{n} = {v:.2};  ")))
        .collect();
    out.push(step(
        "Adjustment factors",
        "Fb′ = Fb·CD·CM·Ct·CL·CF·CV·Ci·Cr  (CL and CV: lesser governs)",
        others + &format!(
            "Fb = {} psi, Fv = {} psi, Fc⊥ = {} psi, E = {} psi;  CM = {:.2}/{:.2}/{:.2}/{:.2} (Fb/Fv/Fc⊥/E), Ct = {:.2}, Ci = {:.2}, Cr = {:.2}, {size}",
            n0(f.fb), n0(f.fv), n0(f.fc_perp), n0(f.e), f.cm_fb, f.cm_fv, f.cm_fc_perp, f.cm_e, f.ct, f.ci_fb, f.cr
        ),
        format!(
            "CD is per combination: {cds}; combinations from {} 2.4.1",
            ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone())
        ),
        fac,
    ));
    if let Some(h) = f.hogging {
        let edge = |name: &str, lu_ft: f64, le: f64, rb: f64, fbe: f64, hog: bool| -> (String, String) {
            let cl = cb.bends.iter().find(|b| b.hogging == hog).map(|b| b.cl).unwrap_or(1.0);
            if le > 0.0 {
                (format!("{name}: ℓu = {:.1} in → ℓe = {le:.1} in", lu_ft * 12.0), format!("{name}: RB = {rb:.2}, FbE = {} psi, CL = {cl:.3}", n0(fbe)))
            } else {
                (format!("{name}: ℓu = 0 (held along its length)"), format!("{name}: CL = 1.0"))
            }
        };
        let (ts, tr) = edge("top edge (sagging)", i.unbraced_ft, f.le_in, f.rb, f.fbe, false);
        let (bs, br) = edge("bottom edge (over supports)", h.lu_ft, h.le_in, h.rb, h.fbe, true);
        out.push(step(
            "Beam stability",
            "RB = √(ℓe·d/b²);  FbE = 1.20·Emin′/RB²;  CL from Eq. 3.3-6, for the edge in compression",
            format!("{ts};  {bs};  Emin′ = {} psi", n0(f.e_min_adj)),
            format!("{tr};  {br} ({})", cb.name),
            vec![nds("3.3.3", "Beam stability factor"), nds("Table 3.3.3", "Effective length for bending members"), nds("Eq. 3.3-5", "Slenderness ratio for bending members"), nds("Eq. 3.3-6", "Beam stability factor")],
        ));
    } else if f.le_in > 0.0 {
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
    if continuous {
        // Both ways of bending, each with the loads placed for it.
        let way = |b: &Bend| if b.hogging { "over a support (−)" } else { "in a span (+)" };
        let line = |b: &Bend| format!("{}: M = {} ft·lb at {:.2} ft, Fb* = {} psi, CL = {:.3}", way(b), n0(b.m), b.x, n0(b.fb_star), b.cl);
        let res = |b: &Bend| format!("{}: fb = {} psi ≤ Fb′ = {} psi → {:.0}%", way(b), n0(b.fb_actual), n0(b.fb_adj), b.ratio * 100.0);
        out.push(step(
            &format!("Bending, {}", cb.name),
            "fb = M/S ≤ Fb′, for the largest moment each way",
            format!("CD = {};  {};  the governing one with {}", cb.cd, cb.bends.iter().map(line).collect::<Vec<_>>().join(";  "), placing(g, cb)),
            cb.bends.iter().map(res).collect::<Vec<_>>().join(";  "),
            vec![nds("3.3", "Bending members: flexure")],
        ));
    } else {
        out.push(step(
            &format!("Bending, {}", cb.name),
            "fb = M/S ≤ Fb′",
            format!("M = {} ft·lb at {:.2} ft;  CD = {};  Fb* = {} psi", n0(cb.m), cb.x_m, cb.cd, n0(cb.fb_star)),
            format!("fb = {} psi ≤ Fb′ = {} psi → {:.0}%", n0(cb.fb_actual), n0(cb.fb_adj), cb.bending_ratio * 100.0),
            vec![nds("3.3", "Bending members: flexure")],
        ));
    }
    out.push(step(
        &format!("Shear, {}", cv.name),
        "fv = 3V/(2bd) ≤ Fv′ = Fv·CD·CM·Ct·Ci",
        format!(
            "V = {} lb with uniform load within d = {:.2} in of a support face left out and point loads there at x/d{}",
            n0(cv.v_design),
            sec.d,
            if continuous { format!(", at {:.2} ft with {}", cv.x_v, placing_of(g, &cv.k, &cv.on_v)) } else { String::new() }
        ),
        format!("fv = {} psi ≤ Fv′ = {} psi → {:.0}%", n0(cv.fv_actual), n0(cv.fv_adj), cv.shear_ratio * 100.0),
        vec![nds("3.4.2", "Actual shear stress parallel to grain"), nds("Eq. 3.4-2", "Shear stress in a rectangular bending member"), nds("3.4.3", "Shear design at supports")],
    ));
    let support_text: Vec<String> = bearings
        .iter()
        .filter(|b| b.fc_perp_support != b.fc_perp_beam || b.on.contains("stud") || b.on.contains("plate"))
        .map(|b| format!("{} {} on {} = {} psi", if continuous { "support" } else { "end" }, b.end, b.on, n0(b.fc_perp_support)))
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
    if continuous {
        let each: Vec<String> = d
            .spans
            .iter()
            .map(|s| {
                format!(
                    "{}: transient {:.3} in ({}) ≤ {:.2} ft/{} = {:.3} in, total {:.3} in ≤ {:.3} in",
                    s.name, s.live_in, s.live_combo, s.limit_ft, i.live_limit, s.live_limit_in, s.total_in, s.total_limit_in
                )
            })
            .collect();
        out.push(step(
            "Deflection",
            "Δ by superposition of each case, the loads placed for the worst of each span;  limit = L/n, with L twice an overhang",
            format!("E′I = {:.3}×10⁶ lb·in²;  dead Δ = {:.3} in;  total uses {}×D + transient, L/{}", d.ei / 1e6, d.dead_in, dead_factor, i.total_limit),
            each.join(";  "),
            vec![nds("3.5", "Bending members: deflection"), nds("3.5.2", "Long-term loading")],
        ));
    } else {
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
    }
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
    /// Jack studs needed at each support (0 when it is not on studs).
    pub studs: Vec<u32>,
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
        // Wood the project does not use is this sheet's own.
        let same = match o.pick.member {
            MemberKind::Sawn | MemberKind::Timber => i.stock() == self.stock(),
            MemberKind::Glulam => i.glulam == self.glulam,
            MemberKind::Scl => i.scl == self.scl,
        };
        if !same {
            i.wood_from = StockFrom::Sheet;
        }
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
                let studs = r.bearings.iter().map(|b| b.jacks).collect();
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

    /// A hip: 8 ft of 15 + 35 psf that runs out to nothing over the beam.
    #[test]
    fn a_tapered_width_checks_like_the_triangle_formula() {
        let hip = |w: f64, w_to: f64| TypedLoad { taper: "width".into(), width_to_ft: Some(w_to), ..area("Hip", w, &[("dead", 15.0), ("live", 35.0)]) };
        let mut i = WoodBeamInput { self_weight: false, kept: true, loads: vec![hip(8.0, 0.0)], ..WoodBeamInput::default() };
        let r = check_beam(&i).unwrap();
        let l = r.geometry.span_ft;
        let c = r.combos.iter().find(|c| c.name == "D + L").unwrap();
        let w = 8.0 * 50.0;
        assert!((c.m - w * l * l / (9.0 * 3f64.sqrt())).abs() < 1e-3 * c.m, "{} for wL²/9√3", c.m);
        assert!((c.r[0] - w * l / 3.0).abs() < 1e-6 && (c.r[1] - w * l / 6.0).abs() < 1e-6, "{:?}", c.r);
        assert_eq!(r.uniform, [0.0; 4], "not a uniform load");
        assert!(r.steps.iter().any(|s| s.title == TAPERED_STEP && s.result.contains("D: 120 to 0 plf")), "{:?}", r.steps.iter().map(|s| &s.result).collect::<Vec<_>>());
        assert!(r.steps.iter().position(|s| s.title == TAPERED_STEP) < r.steps.iter().position(|s| s.title.starts_with("Reactions")));
        // From and To the other way round is the same load.
        i.loads = vec![TypedLoad { from_ft: Some(l), to_ft: Some(0.0), ..hip(0.0, 8.0) }];
        let turned = check_beam(&i).unwrap();
        assert!((turned.combos[1].r[0] - r.combos[1].r[0]).abs() < 1e-6);
        // The same ends: the uniform load it was, to the last bit.
        i.loads = vec![hip(8.0, 8.0)];
        let same = check_beam(&i).unwrap();
        i.loads = vec![area("Hip", 8.0, &[("dead", 15.0), ("live", 35.0)])];
        assert_eq!(same, check_beam(&i).unwrap());
    }

    /// A tapered load typed past the beam keeps its slope; the part past
    /// the end is not on the beam.
    #[test]
    fn a_taper_past_the_end_is_cut_not_squeezed() {
        let line = Line::simple(10.0);
        let mut i = WoodBeamInput { self_weight: false, ..WoodBeamInput::default() };
        let mut t = plf("Drift", &[("snow", 200.0)]);
        t.taper = "load".into();
        t.set_amount_to("snow", Some(0.0), "plf");
        (t.from_ft, t.to_ft) = (Some(0.0), Some(20.0));
        i.loads = vec![t];
        let sec = section_of(&i).unwrap().0;
        let (cases, _) = case_loads(&i, &sec, &line).unwrap();
        assert_eq!(cases[2].pieces, vec![Piece::tapered(0.0, 10.0, 200.0, 100.0)]);
    }

    /// `span` ft centre to centre of 3 in of hard bearing at each end.
    fn simple(span: f64, w_dead: f64, w_live: f64) -> WoodBeamInput {
        WoodBeamInput {
            loads: vec![plf("Floor", &[("dead", w_dead), ("live", w_live)])],
            self_weight: false,
            nominal: Nominal::N2x10,
            kept: true,
            ..WoodBeamInput::simple(span - 0.25, hard(3.0), hard(3.0))
        }
    }

    fn hard(length_in: f64) -> Support {
        Support { on: BearsOn::Hard, length_in, ..Support::default() }
    }

    fn ends(i: &mut WoodBeamInput, opening: f64, a: Support, b: Support) {
        i.supports = WoodBeamInput::simple(opening, a, b).supports;
    }

    fn studs(n: f64) -> Support {
        Support { studs: n, ..Support::default() }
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
        ends(&mut i, 7.75, studs(2.0), studs(2.0));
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
        ends(&mut i, 6.0, studs(2.0), Support { on: BearsOn::Post, length_in: 5.5, ..Support::default() });
        let g = check_beam(&i).unwrap().geometry;
        assert_eq!(g.bearing_in, [3.0, 5.5]);
        assert!((g.beam_length_ft - (6.0 + 8.5 / 12.0)).abs() < 1e-12);
        assert!((g.span_ft - (6.0 + 4.25 / 12.0)).abs() < 1e-12);
        // A hanger adds nothing to the length or the span.
        i.supports[1].on = BearsOn::Hanger;
        let g = check_beam(&i).unwrap().geometry;
        assert!((g.beam_length_ft - 6.25).abs() < 1e-12 && (g.span_ft - 6.125).abs() < 1e-12);
        // NDS 3.2.1: half the bearing required, so never longer.
        i.supports[1].on = BearsOn::Post;
        i.span_rule = SpanRule::HalfRequired;
        let r = check_beam(&i).unwrap();
        assert!(r.geometry.span_ft < 6.0 + 4.25 / 12.0);
        let want = 6.0 + (r.bearings[0].required_in + r.bearings[1].required_in) / 24.0;
        assert!((r.geometry.span_ft - want).abs() < 1e-3, "{} vs {want}", r.geometry.span_ft);
    }

    #[test]
    fn auto_studs_settle_on_what_bearing_needs() {
        let mut i = simple(10.0, 600.0, 1200.0);
        ends(&mut i, 10.0, Support::default(), Support::default());
        assert_eq!(i.supports[0].on, BearsOn::JackStuds);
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
        let e = entered_loads(&i, &Line::simple(12.0));
        assert_eq!(e.uniform, [60.0, 0.0, 120.0, 0.0]);
        assert_eq!(e.bands.len(), 2);
        assert!(e.bands[0].full && !e.bands[1].full);
        assert!(e.bands[0].amounts.iter().any(|a| a.case == "W" && a.not_gravity));
        assert_eq!(e.points[0].p, [500.0, 800.0, 0.0, 0.0]);
        let r = check_beam(&i).unwrap();
        let d = &r.reactions[0];
        let want = 60.0 * 12.0 + 120.0 * 3.0 + 500.0;
        assert!((d.all[0] + d.all[1] - want).abs() < 1e-6);
        assert!(r.wind.is_some(), "wind has its own combinations");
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
        assert!((d.all[0] - 1000.0).abs() < 1e-9 && (d.all[1] - 500.0).abs() < 1e-9);
        assert_eq!(r.links[0].axial(LoadCase::Live), 2000.0);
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

    /// Three supports 10 ft apart, centre to centre, on 3 in of concrete.
    fn two_spans(w_dead: f64, w_live: f64) -> WoodBeamInput {
        WoodBeamInput {
            supports: [0.0, 10.0, 20.0].map(|x| Support { x_ft: x, ..hard(3.0) }).to_vec(),
            positions_to: PositionsTo::Center,
            bottom_unbraced_ft: Some(0.0),
            ..simple(10.0, w_dead, w_live)
        }
    }

    #[test]
    fn two_equal_spans_by_hand() {
        let r = check_beam(&two_spans(100.0, 200.0)).unwrap();
        let dl = r.combos.iter().find(|c| c.name == "D + L").unwrap();
        // Over the middle support, both spans loaded: wL²/8.
        let hog = dl.bends.iter().find(|b| b.hogging).unwrap();
        assert!((hog.m - 300.0 * 100.0 / 8.0).abs() < 1e-6 && (hog.x - 10.0).abs() < 1e-9, "{hog:?}");
        // In a span, live load on that span only: 0.0703 wL² of dead and
        // 0.0957 wL² of live, whose peaks are close but not at one place.
        let sag = dl.bends.iter().find(|b| !b.hogging).unwrap();
        let most = 0.0703125 * 10_000.0 + 0.095703 * 20_000.0;
        assert!(sag.m < most && sag.m > 0.985 * most, "{} vs {most}", sag.m);
        assert!(dl.hogging);
        // Largest reactions: 1.25wL at the middle; at the end 0.375 of dead
        // and 0.4375 of live (its span only).
        assert!((dl.r_max[1] - 1.25 * 3000.0).abs() < 1e-6);
        assert!((dl.r_max[0] - (375.0 + 875.0)).abs() < 1e-6);
        // The free body for the governing moment closes.
        assert!((dl.r.iter().sum::<f64>() - 6000.0).abs() < 1e-6);
        assert_eq!(r.bearings.len(), 3);
        assert_eq!(r.bearing.end, "B");
        // Live deflection, one span loaded: 0.0092 wL⁴/EI (tables: 0.0092).
        let ei = r.deflection.ei;
        let d = 0.00915 * (200.0 / 12.0) * 120f64.powi(4) / ei;
        assert!((r.deflection.live_in / d - 1.0).abs() < 0.01, "{} vs {d}", r.deflection.live_in);
    }

    /// Two equal spans with equal load bend alike, against the beam tables
    /// (aj, 2026-12-22: the picture showed a large first span and an almost
    /// flat second one, the shape with live load on the first span only).
    #[test]
    fn two_equal_spans_bend_alike() {
        let (wd, wl) = (100.0, 200.0);
        let r = check_beam(&two_spans(wd, wl)).unwrap();
        let d = &r.deflection;
        // wL⁴/EI in inches.
        let unit = |w: f64| w / 12.0 * 120f64.powi(4) / d.ei;
        // Live on one span: 0.00915; both loaded (dead): 1/184.6.
        for s in &d.spans {
            assert!((s.live_in / (0.00915 * unit(wl)) - 1.0).abs() < 0.01, "{s:?}");
            let most = 0.00915 * unit(wl) + unit(wd) / 184.6;
            assert!(s.total_in <= most * 1.001 && s.total_in > 0.98 * most, "{s:?} vs {most}");
        }
        let peak = |a: f64, b: f64| d.shape.iter().filter(|p| p.0 >= a && p.0 <= b).map(|p| p.1).fold(0.0, f64::max);
        let (first, second) = (peak(0.0, 10.0), peak(10.0, 20.0));
        assert!((first / second - 1.0).abs() < 1e-6);
        assert!((first / d.spans[0].total_in - 1.0).abs() < 2e-3);
    }

    /// Every on/off placing of the live load tried one by one gives no more
    /// than the check finds by adding up the parts that hurt.
    #[test]
    fn no_pattern_of_live_load_beats_the_one_found() {
        let mut i = two_spans(60.0, 0.0);
        i.supports = [0.0, 8.0, 21.0, 30.0].map(|x| Support { x_ft: x, ..hard(3.5) }).to_vec();
        i.overhang_right_ft = 4.0;
        let r = {
            let mut j = i.clone();
            j.loads.push(plf("L", &[("live", 250.0)]));
            j.loads.push(point("P", 12.0, &[("live", 900.0)]));
            check_beam(&j).unwrap()
        };
        let segs = r.geometry.line.segments();
        assert_eq!(segs.len(), 4);
        let found = r.combos.iter().find(|c| c.name == "D + L").unwrap();
        let best = |hog: bool| found.bends.iter().find(|b| b.hogging == hog).unwrap().m;
        let (mut sag, mut hog) = (0.0f64, 0.0f64);
        let mut rmax = vec![f64::NEG_INFINITY; 4];
        for mask in 0..16u32 {
            let mut dead = SpanLoads { pieces: vec![Piece::uniform(0.0, 34.0, 60.0)], points: vec![] };
            for (k, s) in segs.iter().enumerate().filter(|(k, _)| mask & (1 << k) != 0) {
                dead.pieces.push(Piece::uniform(s.x0, s.x1, 250.0));
                if k == 1 {
                    dead.points.push(Point { x: 12.0, p: 900.0 });
                }
            }
            let s = dead.solve(&r.geometry.line);
            for q in 0..=3400 {
                let m = s.moment(q as f64 / 100.0);
                sag = sag.max(m);
                hog = hog.max(-m);
            }
            for (a, b) in rmax.iter_mut().zip(&s.reactions) {
                *a = a.max(*b);
            }
        }
        assert!((best(false) / sag - 1.0).abs() < 1e-3, "{} vs {sag}", best(false));
        assert!((best(true) / hog - 1.0).abs() < 1e-6, "{} vs {hog}", best(true));
        for (a, b) in found.r_max.iter().zip(&rmax) {
            assert!((a - b).abs() < 1e-6, "{a} vs {b}");
        }
    }

    #[test]
    fn snow_runs_through_partial_loading() {
        let mut i = two_spans(0.0, 0.0);
        i.asce7 = "asce-7-16".into();
        i.loads = vec![plf("Snow", &[("snow", 200.0)])];
        let r = check_beam(&i).unwrap();
        let c = r.combos.iter().find(|c| c.name == "D + S").unwrap();
        // Over the middle support: full on both. In a span: full on it, half
        // on the other: 0.0957·wL² less half of 0.0254·wL² or so.
        let hog = c.bends.iter().find(|b| b.hogging).unwrap();
        assert!((hog.m - 2500.0).abs() < 1e-6);
        let sag = c.bends.iter().find(|b| !b.hogging).unwrap();
        // R_A = 0.4375·wL − 0.0625·(w/2)·L = 812.5 lb; M = R²/2w.
        assert!((sag.m - 812.5 * 812.5 / 400.0).abs() < 1.0, "{}", sag.m);
    }

    #[test]
    fn an_overhang_is_a_cantilever_and_can_lift_the_far_end() {
        let mut i = simple(8.0, 20.0, 0.0);
        i.overhang_right_ft = 6.0;
        i.loads.push(point("Tip", 14.0, &[("live", 1000.0)]));
        let r = check_beam(&i).unwrap();
        let dl = r.combos.iter().find(|c| c.name == "D + L").unwrap();
        assert!(dl.hogging);
        assert!((dl.m - (6000.0 + 20.0 * 18.0)).abs() < 1e-6);
        assert!(dl.r_min[0] < 0.0);
        assert!(r.notes.iter().any(|n| n.contains("Support A can lift")), "{:?}", r.notes);
        // The bottom edge: unbraced for the longest length, 8 ft.
        assert_eq!(r.factors.hogging.unwrap().lu_ft, 8.0);
        // Limits on an overhang use twice its length.
        let tip = r.deflection.spans.last().unwrap();
        assert_eq!(tip.name, "overhang past B");
        assert!((tip.limit_ft - 12.0).abs() < 1e-9);
        // Beam: 1.5 in outside A, 8 ft, 6 ft past B.
        assert!((r.geometry.beam_length_ft - 14.125).abs() < 1e-9);
    }

    #[test]
    fn near_faces_add_up_to_the_same_spans() {
        // 6 ft and 8 ft clear with a 5-1/2 in post between, 3 in at the ends.
        let mut i = two_spans(10.0, 10.0);
        i.positions_to = PositionsTo::NearFace;
        i.supports[1] = Support { x_ft: 6.0, on: BearsOn::Post, length_in: 5.5, ..Support::default() };
        i.supports[2].x_ft = 6.0 + 5.5 / 12.0 + 8.0;
        // The order of the rows does not matter.
        i.supports.swap(0, 2);
        let g = check_beam(&i).unwrap().geometry;
        let clear = g.clear_ft();
        assert!((clear[0] - 6.0).abs() < 1e-9 && (clear[1] - 8.0).abs() < 1e-9, "{clear:?}");
        assert!((g.line.supports[1] - (6.0 + 4.25 / 12.0)).abs() < 1e-9);
        assert_eq!(i.support_tags(), ["C", "B", "A"]);
        assert!((g.beam_length_ft - (6.0 + 8.0 + 11.5 / 12.0)).abs() < 1e-9);
    }

    #[test]
    fn an_unbalanced_glulam_is_weaker_over_a_support() {
        let mut i = two_spans(200.0, 400.0);
        i.member = MemberKind::Glulam;
        i.width_in = 5.5;
        i.depth_in = 12.0;
        let fb = |i: &WoodBeamInput| check_beam(i).unwrap().combos.last().unwrap().bends.iter().map(|b| b.fb_adj).collect::<Vec<_>>();
        let v4 = fb(&i);
        assert!((v4[1] / v4[0] - 1850.0 / 2400.0).abs() < 1e-9, "{v4:?}");
        i.glulam = "24F-V8".into();
        let v8 = fb(&i);
        assert!((v8[1] - v8[0]).abs() < 1e-9);
    }

    #[test]
    fn a_point_load_close_to_a_support_counts_in_part_for_shear() {
        // 9.25 in deep, face 1.5 in from the reaction: a load d/2 from the
        // face counts half (NDS 3.4.3.1(a)).
        let mut i = simple(10.0, 0.0, 0.0);
        i.loads = vec![point("P", (1.5 + 4.625) / 12.0, &[("live", 2000.0)])];
        let r = check_beam(&i).unwrap();
        let c = r.combos.iter().find(|c| c.name == "D + L").unwrap();
        let x = (1.5 + 4.625) / 12.0;
        assert!((c.v_design - 1000.0 * (10.0 - x) / 10.0).abs() < 1e-6, "{}", c.v_design);
    }

    #[test]
    fn supports_that_cannot_be_are_said_so() {
        let mut i = two_spans(10.0, 10.0);
        i.supports[2].x_ft = 10.0;
        assert!(check_beam(&i).unwrap_err().contains("same position"));
        let mut i = two_spans(10.0, 10.0);
        i.supports[1].on = BearsOn::Hanger;
        assert!(check_beam(&i).unwrap_err().contains("hanger"));
        i.supports.truncate(1);
        assert!(check_beam(&i).unwrap_err().contains("two supports"));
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
