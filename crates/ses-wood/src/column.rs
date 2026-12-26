//! Wood column (post): one member in compression, checked to NDS (ASD), with
//! bending from an eccentric load or wind on its face.
//!
//! The member is a solid sawn post (4x dimension lumber or a 6x/8x timber),
//! a nailed built-up column of 2x plies (NDS 15.3), glulam, or structural
//! composite lumber (PSL, LVL, LSL). Axial loads arrive by case (dead, floor
//! live, snow, roof live, wind, seismic), from a beam or header above along
//! a force flow, from tributary floor and roof areas, or typed in.
//!
//! How a column fails, and so what this file checks:
//!
//! 1. **Crushing** of short columns: fc ≤ Fc*, the adjusted compression
//!    value parallel to grain.
//! 2. **Buckling** of slender ones: the column stability factor CP
//!    (NDS 3.7.1, Eq. 3.7-1) blends crushing and Euler buckling. Each axis
//!    has its own unbraced length; the axis with the larger ℓe/d governs.
//!    ℓe = Ke·ℓu, with Ke from NDS Appendix G (Table G1).
//!    A built-up column is checked about both axes, because Kf lowers it
//!    only across the plies (15.3.2): the lower CP is used.
//! 3. **Bending with compression** (NDS 3.9.2, 15.4.1): the axial load
//!    amplifies the bending (the P-Δ term 1 − fc/FcE1), and a load off
//!    centre a little more (1 + 0.234 fc/FcE). A load off centre both ways,
//!    as at a corner post, bends it about both axes.
//! 4. **Bearing** at the base: on a wood plate, the plate's Fc⊥ governs
//!    (3.10.2); on concrete or steel, the post's end grain (3.10.1).
//! 5. **Uplift** (0.6D + 0.6W, 0.6D + 0.7E): net tension, with the wind's
//!    bending in the same combination (3.9.1).
//! 6. **Post base**: the maker's loads down and up ([`ses_hardware::bases`]).
//! 7. **Nails or bolts** that make plies one column (15.3.3, 15.3.4).
//!
//! Each ASD combination of ASCE 7 2.4.1 is checked with its own load
//! duration factor CD (NDS Table 2.3.2), exactly as the wood beam is.

use serde::{Deserialize, Serialize};
use ses_calc::loads::TypedLoad;
use ses_check::{CaseLoad, CaseLoads, Check, LoadCase, Step, awc};

use crate::beam::products::{self, Product};
use crate::own::{Temperature, own_note, own_step};
use crate::stock::{StockFrom, WoodStock};
use crate::lumber::{Grade, Grading, Species, Stock, TimberUse, lumber, size_factors, timber, timber_cm, values};

pub use crate::joist::NDS;

pub mod own;
pub mod plies;
use own::OwnValues;

/// What the column is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnKind {
    /// One solid sawn post: 4x dimension lumber or a 6x/8x timber.
    #[default]
    Sawn,
    /// 2 to 5 plies of 2x nailed together (NDS 15.3).
    BuiltUp,
    Glulam,
    /// PSL, LVL or LSL.
    Scl,
}

/// Solid sawn post sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Post {
    #[default]
    P4x4,
    P4x6,
    P4x8,
    P6x6,
    P6x8,
    P8x8,
}

impl Post {
    pub const ALL: [Post; 6] = [Post::P4x4, Post::P4x6, Post::P4x8, Post::P6x6, Post::P6x8, Post::P8x8];

    /// Nominal size, as post bases are listed.
    pub fn label(self) -> &'static str {
        match self {
            Post::P4x4 => "4x4",
            Post::P4x6 => "4x6",
            Post::P4x8 => "4x8",
            Post::P6x6 => "6x6",
            Post::P6x8 => "6x8",
            Post::P8x8 => "8x8",
        }
    }

    /// Dressed (b, d), in. b is the narrow face.
    pub fn dims(self) -> (f64, f64) {
        match self {
            Post::P4x4 => (3.5, 3.5),
            Post::P4x6 => (3.5, 5.5),
            Post::P4x8 => (3.5, 7.25),
            Post::P6x6 => (5.5, 5.5),
            Post::P6x8 => (5.5, 7.5),
            Post::P8x8 => (7.5, 7.5),
        }
    }

    /// 5x5 and larger are timbers (Supplement Table 4D); smaller are
    /// dimension lumber (Table 4A).
    pub fn is_timber(self) -> bool {
        matches!(self, Post::P6x6 | Post::P6x8 | Post::P8x8)
    }

    /// The Table 4A width key for the size factor.
    fn width_key(self) -> &'static str {
        match self {
            Post::P4x4 => "2-4",
            Post::P4x6 => "6",
            _ => "8",
        }
    }
}

/// Ply depth of a built-up column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Ply {
    P2x4,
    #[default]
    P2x6,
    P2x8,
}

impl Ply {
    pub const ALL: [Ply; 3] = [Ply::P2x4, Ply::P2x6, Ply::P2x8];

    pub fn label(self) -> &'static str {
        match self {
            Ply::P2x4 => "2x4",
            Ply::P2x6 => "2x6",
            Ply::P2x8 => "2x8",
        }
    }

    pub fn depth(self) -> f64 {
        match self {
            Ply::P2x4 => 3.5,
            Ply::P2x6 => 5.5,
            Ply::P2x8 => 7.25,
        }
    }

    fn width_key(self) -> &'static str {
        match self {
            Ply::P2x4 => "2-4",
            Ply::P2x6 => "6",
            Ply::P2x8 => "8",
        }
    }
}

/// End conditions, NDS Appendix G Table G1 (recommended design Ke).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ends {
    /// Pinned top and bottom, braced against sway: Ke = 1.0. A post
    /// under a beam and on a footing, held by the floor or roof.
    #[default]
    Pinned,
    /// Fixed base, pinned top, braced: Ke = 0.80.
    FixedPinned,
    /// Fixed both ends, braced: Ke = 0.65.
    Fixed,
    /// Fixed base, free top (a flagpole post): Ke = 2.10.
    FixedFree,
    /// Typed Ke.
    Custom,
}

impl Ends {
    fn key(self) -> Option<&'static str> {
        match self {
            Ends::Pinned => Some("pinned_pinned"),
            Ends::FixedPinned => Some("fixed_pinned"),
            Ends::Fixed => Some("fixed_fixed"),
            Ends::FixedFree => Some("fixed_free"),
            Ends::Custom => None,
        }
    }
}

/// What the column bears on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Base {
    /// Concrete or a steel post base: end grain of the column (3.10.1).
    #[default]
    Concrete,
    /// A wood plate or beam of this species: its Fc⊥ (3.10.2).
    SpfPlate,
    HemFirPlate,
    DfPlate,
}

impl Base {
    /// Fc⊥ of the plate, psi; 0 on concrete, where the post's end grain
    /// governs.
    fn fc_perp(self) -> f64 {
        match self {
            Base::Concrete => 0.0,
            Base::SpfPlate => values(Species::Spf, Grade::No2).fc_perp,
            Base::HemFirPlate => values(Species::HemFir, Grade::No2).fc_perp,
            Base::DfPlate => values(Species::DougFirLarch, Grade::No2).fc_perp,
        }
    }
}

/// Nailed or bolted built-up column (NDS 15.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fastening {
    #[default]
    Nailed,
    Bolted,
}

/// What the sheet checks. Flat, one field per row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WoodColumnInput {
    /// Unbraced length about the strong axis (top of footing to the
    /// underside of the beam), ft. Drafting feeds it from the column's height.
    pub height_ft: f64,
    pub ends: Ends,
    /// Ke when `ends` is custom.
    pub ke: f64,
    /// Unbraced length about the weak axis, ft. Zero: the full height.
    pub weak_unbraced_ft: f64,
    /// Sheathing or a wall braces the weak axis along its length (a king
    /// or trimmer pack inside a sheathed wall).
    pub sheathed: bool,

    pub kind: ColumnKind,
    pub post: Post,
    pub plies: f64,
    pub ply: Ply,
    pub fastening: Fastening,
    /// The species and grade are the project's, or this
    /// sheet's own (ADR 0218).
    #[serde(default = "StockFrom::sheet")]
    pub wood_from: StockFrom,
    pub species: Species,
    pub grade: Grade,
    /// Visually graded or machine stress rated (4x posts and 2x plies).
    pub grading: Grading,
    /// MSR grade ("2100f-1.8E", Table 4C) when `grading` is MSR.
    pub msr: String,
    /// Glulam combination key (Table 5A).
    pub glulam: String,
    /// SCL product key.
    pub scl: String,
    /// Glulam or SCL width b (narrow face) and depth d, in.
    pub width_in: f64,
    pub depth_in: f64,
    /// Widest section the optimizer may offer, in (a wall's thickness for
    /// a post inside it). Zero: any.
    pub max_width_in: f64,

    pub wet: bool,
    pub incised: bool,
    pub temperature: Temperature,
    pub base: Base,
    /// The post base under a sawn post on concrete: "auto" for the least
    /// one that holds the loads, "none", or a model ("ABU66Z").
    pub post_base: String,
    /// The engineer's own reference values and factors (ADR 0138).
    #[serde(skip_serializing_if = "OwnValues::is_blank")]
    pub own: OwnValues,

    /// Unfactored case loads from the members it supports (a force flow
    /// from drafting fills this), lb.
    pub loads: CaseLoads,
    /// Tributary areas: psf over `width_ft` × `height_ft` (the length).
    pub areas: Vec<TypedLoad>,
    /// Point loads typed in or from a diaphragm, lb.
    pub axial: Vec<TypedLoad>,
    /// Add the column's own weight to dead.
    pub self_weight: bool,
    /// Eccentricity of the axial load about the strong axis, in (a beam
    /// bearing on one side of a cap). Zero: concentric.
    pub ecc_in: f64,
    /// The same about the weak axis, in: a corner post under two beams.
    pub ecc_weak_in: f64,
    /// Part of P·e taken with the axial load at the section checked: 1 is
    /// the moment at the cap, the safe side (NDS 15.4 lets it fall to zero
    /// at a pinned base).
    pub ecc_share: f64,
    /// Wind on the column's face, components and cladding at strength
    /// level, psf, over `wind_width_ft` of wall.
    pub wind_psf: f64,
    pub wind_width_ft: f64,
    /// The sheet picks the size: the smallest post that works. Off once an engineer picks one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub follow: bool,
    /// ASCE 7 edition of the load combinations (`asce-7-22`): the project's.
    pub asce7: String,
}

impl Default for WoodColumnInput {
    /// A porch post: 9 ft, under a beam carrying roof and snow.
    fn default() -> Self {
        Self {
            height_ft: 9.0,
            ends: Ends::Pinned,
            ke: 1.0,
            weak_unbraced_ft: 0.0,
            sheathed: false,
            kind: ColumnKind::Sawn,
            post: Post::P4x4,
            plies: 3.0,
            ply: Ply::P2x6,
            fastening: Fastening::Nailed,
            wood_from: StockFrom::Project,
            species: Species::DougFirLarch,
            grade: Grade::No2,
            grading: Grading::Visual,
            msr: "2100f-1.8E".into(),
            glulam: "24F-V4".into(),
            scl: products::default_column_scl(),
            width_in: 3.5,
            depth_in: 3.5,
            max_width_in: 0.0,
            wet: false,
            incised: false,
            temperature: Temperature::To100,
            base: Base::Concrete,
            post_base: "auto".into(),
            own: OwnValues::default(),
            loads: CaseLoads::default(),
            areas: vec![
                {
                    let mut t = TypedLoad::entered("Roof");
                    t.width_ft = 8.0;
                    t.height_ft = Some(10.0);
                    t.cases = vec![
                        ses_calc::loads::CaseAmount::new("dead", 15.0, "psf"),
                        ses_calc::loads::CaseAmount::new("snow", 30.0, "psf"),
                        ses_calc::loads::CaseAmount::new("roof_live", 20.0, "psf"),
                    ];
                    t
                },
            ],
            axial: Vec::new(),
            self_weight: true,
            ecc_in: 0.0,
            ecc_weak_in: 0.0,
            ecc_share: 1.0,
            wind_psf: 0.0,
            wind_width_ft: 0.0,
            follow: false,
            asce7: crate::combos::DEFAULT_ASCE7.into(),
        }
    }
}

/// A section the optimizer can put back on the sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnPick {
    pub kind: ColumnKind,
    pub post: Post,
    pub plies: f64,
    pub ply: Ply,
    pub species: Species,
    pub grade: Grade,
    #[serde(default)]
    pub grading: Grading,
    #[serde(default)]
    pub msr: String,
    pub glulam: String,
    pub scl: String,
    pub width_in: f64,
    pub depth_in: f64,
}

impl WoodColumnInput {
    pub fn pick(&self) -> ColumnPick {
        ColumnPick {
            kind: self.kind,
            post: self.post,
            plies: self.plies,
            ply: self.ply,
            species: self.species,
            grade: self.grade,
            grading: self.grading,
            msr: self.msr.clone(),
            glulam: self.glulam.clone(),
            scl: self.scl.clone(),
            width_in: self.width_in,
            depth_in: self.depth_in,
        }
    }

    /// The sheet with its project's lumber, unless the lumber is its own.
    pub fn with_stock(&self, w: &WoodStock) -> Self {
        let mut i = self.clone();
        if i.wood_from.follows() {
            i.species = w.species;
            i.grading = Grading::Visual;
            i.grade = w.grade;
        }
        i
    }

    pub fn with_pick(&self, p: &ColumnPick) -> Self {
        let mut i = self.clone();
        i.kind = p.kind;
        i.post = p.post;
        i.plies = p.plies;
        i.ply = p.ply;
        i.species = p.species;
        i.grade = p.grade;
        i.grading = p.grading;
        if !p.msr.is_empty() {
            i.msr = p.msr.clone();
        }
        i.glulam = p.glulam.clone();
        i.scl = p.scl.clone();
        i.width_in = p.width_in;
        i.depth_in = p.depth_in;
        // Lumber the project does not use is this sheet's own.
        if matches!(i.kind, ColumnKind::Sawn | ColumnKind::BuiltUp) && i.stock() != self.stock() {
            i.wood_from = StockFrom::Sheet;
        }
        i
    }

    fn plies_n(&self) -> f64 {
        self.plies.round().clamp(1.0, 5.0)
    }

    /// The lumber of a 4x post or the plies.
    pub fn stock(&self) -> Stock<'_> {
        Stock { species: self.species, grading: self.grading, grade: self.grade, msr: &self.msr }
    }
}

/// The section as built. `b` is the narrow (weak-axis) dimension, `d` the
/// wide one; bending from eccentricity and wind is about the strong axis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnSection {
    pub label: String,
    pub b: f64,
    pub d: f64,
    pub area: f64,
    /// Strong-axis section modulus, in³.
    pub s: f64,
    /// Weak-axis section modulus, in³. Plies of a built-up column bend one
    /// by one: nails let them slip.
    #[serde(default)]
    pub s_weak: f64,
    pub weight_plf: f64,
}

/// Reference values and every factor that does not change by combination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnFactors {
    pub fc: f64,
    pub fb: f64,
    pub ft: f64,
    pub fc_perp_base: f64,
    pub e_min: f64,
    /// Which table the values came from.
    pub source: String,
    pub cm_fc: f64,
    pub cm_fb: f64,
    pub cm_e: f64,
    pub ci_fc: f64,
    pub ci_e: f64,
    /// Size factor for Fc and for Fb (sawn), 1 otherwise.
    pub cf_fc: f64,
    pub cf_fb: f64,
    /// 0.8 sawn, 0.9 glulam and SCL.
    pub c: f64,
    /// Built-up column factor (NDS 15.3.2) about the axis that governs CP
    /// at D + L: 1 for a solid column and about the strong axis.
    pub kf: f64,
    /// The same across the plies, whichever axis governs.
    #[serde(default = "one")]
    pub kf_weak: f64,
    pub ke: f64,
    /// Effective length and slenderness about each axis.
    pub le_strong_in: f64,
    pub le_weak_in: f64,
    pub slender_strong: f64,
    pub slender_weak: f64,
    /// The axis with the lower CP at D + L ("strong", "weak").
    pub buckles: String,
    pub e_min_adj: f64,
    /// FcE about the governing axis and about the strong axis (bending).
    pub fce: f64,
    pub fce_strong: f64,
    /// About the weak axis; none when sheathing braces it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fce_weak: Option<f64>,
    /// Critical stress for a beam rolling over (3.3.3), for bending about
    /// both axes; none when the section cannot roll or is braced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fbe: Option<f64>,
    /// Bending value about the weak axis, before the factors of Fb.
    #[serde(default)]
    pub fb_weak: f64,
    /// Temperature factor on strength, and on Emin where it differs.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub ct: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ct_e: Option<f64>,
    /// Set by the engineer: other factors on Fc and Fb, CL, CP (before Kf)
    /// and Emin about the weak axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_fc: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_fb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cl: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cp: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub e_min_weak: Option<f64>,
}

fn one() -> f64 {
    1.0
}

fn is_one(x: &f64) -> bool {
    *x == 1.0
}

impl ColumnFactors {
    /// Ct on Emin.
    pub fn ct_for_e(&self) -> f64 {
        self.ct_e.unwrap_or(self.ct)
    }

    /// Fc* (every factor but CP) under a load duration factor.
    fn fc_star(&self, cd: f64) -> f64 {
        self.fc * cd * self.cm_fc * self.ct * self.cf_fc * self.ci_fc * self.other_fc.unwrap_or(1.0)
    }

    /// Every factor on a bending value but CL.
    fn fb_adj(&self, fb: f64, cd: f64) -> f64 {
        fb * cd * self.cm_fb * self.ct * self.cf_fb * self.ci_fc * self.other_fb.unwrap_or(1.0)
    }

    /// CP about the strong axis, and Kf·CP about the weak one unless it is
    /// braced: the engineer's CP, or NDS Eq. 3.7-1.
    pub fn cp_axes(&self, fc_star: f64) -> (f64, Option<f64>) {
        let of = |fce: f64, kf: f64| self.cp.map_or_else(|| cp(fce, fc_star, self.c, kf), |cp| cp * kf);
        (of(self.fce_strong, 1.0), self.fce_weak.map(|f| of(f, self.kf_weak)))
    }

    /// The lower CP of the two axes, and whether it is the weak one. Kf
    /// lowers only the weak axis, so the axis with the larger ℓe/d is not
    /// always the one that governs (NDS 15.3.2).
    pub fn cp_least(&self, fc_star: f64) -> (f64, bool) {
        match self.cp_axes(fc_star) {
            (s, Some(w)) if w < s => (w, true),
            (s, _) => (s, false),
        }
    }
}

/// One ASD combination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnCombo {
    pub name: String,
    pub cd: f64,
    /// Axial force, lb, compression positive.
    pub p: f64,
    /// Strong-axis moment, in·lb.
    pub m: f64,
    /// Weak-axis moment, in·lb.
    #[serde(default)]
    pub m_weak: f64,
    pub fc_star: f64,
    pub cp: f64,
    /// The axis that gave CP.
    #[serde(default)]
    pub axis: String,
    pub fc_adj: f64,
    pub fc: f64,
    /// Strong-axis bending stress before the axial load amplifies it, and
    /// the part of it that is the load's eccentricity.
    pub fb: f64,
    #[serde(default)]
    pub fe: f64,
    pub fb_adj: f64,
    /// About the weak axis (all of it eccentricity).
    #[serde(default)]
    pub fe_weak: f64,
    #[serde(default)]
    pub fb_weak_adj: f64,
    /// fc/Fc′, or Eq. 15.4-1 with bending (Eq. 3.9-3 when no load is off
    /// centre).
    pub ratio: f64,
}

impl ColumnCombo {
    pub fn bends(&self) -> bool {
        self.m > 0.0 || self.m_weak > 0.0
    }

    /// fc/Fc′.
    pub fn axial_ratio(&self) -> f64 {
        if self.fc_adj > 0.0 { self.fc / self.fc_adj } else { f64::INFINITY }
    }

    /// The strong-axis stress of Eq. 15.4-1: the eccentric part grows by
    /// 1 + 0.234 fc/FcE1.
    pub fn fb_grown(&self, f: &ColumnFactors) -> f64 {
        self.fb - self.fe + self.fe * (1.0 + 0.234 * self.fc / f.fce_strong)
    }

    /// NDS Eq. 15.4-1 with the condition of Eq. 15.4-2. Without a load off
    /// centre it is Eq. 3.9-3.
    fn interaction(&self, f: &ColumnFactors) -> f64 {
        if self.fc >= f.fce_strong {
            return f64::INFINITY;
        }
        let a1 = self.fb_grown(f);
        let mut ratio = self.axial_ratio().powi(2) + a1 / (self.fb_adj * (1.0 - self.fc / f.fce_strong));
        if self.fe_weak > 0.0 {
            let (weak, roll) = (f.fce_weak.map_or(0.0, |x| self.fc / x), f.fbe.map_or(0.0, |x| (a1 / x).powi(2)));
            if weak + roll >= 1.0 {
                return f64::INFINITY;
            }
            ratio += self.fe_weak * (1.0 + 0.234 * (weak + roll)) / (self.fb_weak_adj * (1.0 - weak - roll));
        }
        ratio
    }
}

/// The combination that uses the most of Fc′.
pub fn worst_axial(combos: &[ColumnCombo]) -> Option<&ColumnCombo> {
    combos.iter().max_by(|a, b| a.axial_ratio().total_cmp(&b.axial_ratio()))
}

/// The worst combination with a moment.
pub fn worst_bending(combos: &[ColumnCombo]) -> Option<&ColumnCombo> {
    combos.iter().filter(|c| c.bends()).max_by(|a, b| a.ratio.total_cmp(&b.ratio))
}

/// The combination that bears hardest: the heaviest on a plate, whose Fc⊥
/// takes no load duration factor, and the largest P/Fc* on end grain.
pub fn worst_bearing<'a>(combos: &'a [ColumnCombo], f: &ColumnFactors) -> Option<&'a ColumnCombo> {
    let used = |c: &ColumnCombo| if f.fc_perp_base > 0.0 { c.p } else { c.p / c.fc_star.max(1e-9) };
    combos.iter().max_by(|a, b| used(a).total_cmp(&used(b)))
}

/// A combination that leaves the post in net tension.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pull {
    pub name: String,
    /// Net tension, lb.
    pub t: f64,
    /// Bending from the wind on the face in the same combination, psi.
    pub fb: f64,
    pub fb_adj: f64,
}

impl Pull {
    /// NDS Eq. 3.9-1: ft/Ft′ + fb/Fb′.
    pub fn ratio(&self, area: f64, ft_adj: f64) -> f64 {
        self.t / area / ft_adj + self.fb / self.fb_adj
    }
}

/// The pull that uses the post up most.
pub fn worst_pull(pulls: &[Pull], area: f64, ft_adj: f64) -> Option<&Pull> {
    pulls.iter().max_by(|a, b| a.ratio(area, ft_adj).total_cmp(&b.ratio(area, ft_adj)))
}

/// The largest net uplift, lb.
pub fn uplift_of(pulls: &[Pull]) -> f64 {
    pulls.iter().map(|p| p.t).fold(0.0, f64::max)
}

/// The post base on the sheet, and what is asked of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BasePick {
    pub model: String,
    /// Fasteners and anchor, as the detail says them.
    pub fasteners: String,
    pub anchor: String,
    /// Allowable, and asked for, lb.
    pub down_allow: f64,
    pub up_allow: f64,
    pub down: f64,
    pub up: f64,
    pub ratio: f64,
}

/// One governing line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnItem {
    pub name: String,
    pub demand: f64,
    pub capacity: f64,
    pub unit: String,
    pub ratio: f64,
    pub combo: String,
}

/// A row of the sizing table, and the optimizer's pick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnOption {
    pub family: String,
    pub label: String,
    pub pick: ColumnPick,
    pub ratio: f64,
    pub governs: String,
    pub area: f64,
    pub passes: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WoodColumnResult {
    pub section: ColumnSection,
    pub factors: ColumnFactors,
    /// Service axial load by case: D, L, S, Lr, W, E, lb.
    pub by_case: [f64; 6],
    pub combos: Vec<ColumnCombo>,
    pub items: Vec<ColumnItem>,
    /// Allowable axial load P′ = Fc′·A for D + L (CD = 1.0), lb: the number
    /// an engineer compares with a post table.
    pub p_allow_lb: f64,
    /// Tallest column of this section that carries these loads, ft.
    pub max_height_ft: f64,
    /// Net uplift of the worst 0.6D combination, lb (0: none).
    pub uplift_lb: f64,
    /// The post base, when the table has one for this post.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_base: Option<BasePick>,
    /// How the plies of a built-up column are joined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joined: Option<plies::Joined>,
    pub steps: Vec<Step>,
    /// Unfactored loads by case at the base, self-weight in, for the
    /// footing below.
    pub link: CaseLoads,
    pub ratio: f64,
    pub passes: bool,
    pub notes: Vec<String>,
    /// The lightest passing section of the same kind; filled by the method,
    /// not by [`check_column`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optimized: Option<ColumnOption>,
}

pub const CASES: [&str; 6] = ["Dead", "Live", "Snow", "Roof live", "Wind", "Seismic"];
const IDS: [&str; 6] = ["dead", "live", "snow", "roof_live", "wind", "seismic"];
const LOAD_CASES: [LoadCase; 6] = [
    LoadCase::Dead,
    LoadCase::Live,
    LoadCase::Snow,
    LoadCase::RoofLive,
    LoadCase::Wind,
    LoadCase::Seismic,
];


fn look(loc: &str, keys: &[&str], out: &str) -> Result<f64, String> {
    ses_codes::catalog()
        .edition(NDS)
        .and_then(|e| e.provision(loc))
        .and_then(|p| p.lookups.iter().find_map(|l| l.value(keys, out)))
        .ok_or_else(|| format!("{NDS} {loc} has no {out} for {}", keys.join(" ")))
}

fn table_of(stock: &Stock<'_>, what: &str) -> String {
    match (stock.grading, stock.species) {
        (Grading::Msr, _) => format!("Supplement Table 4C (MSR {what})"),
        (_, Species::SouthernPine) => format!("Supplement Table 4B ({what})"),
        _ => format!("Supplement Table 4A ({what})"),
    }
}

fn scl_product(key: &str) -> Option<&'static Product> {
    products::scl(key)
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

struct Built {
    sec: ColumnSection,
    f: ColumnFactors,
    /// Ft′ base (without CD), psi.
    ft_base: f64,
    /// CM in it.
    cm_ft: f64,
    e_min_weak: f64,
    /// Kf of the plies, whichever axis buckles.
    kf_table: f64,
}

fn build(i: &WoodColumnInput) -> Result<Built, String> {
    build_inner(i)
}

/// The section as built and the factors that do not change by combination
/// (the Rust inside the column page's reference and factors nodes), and
/// Ft without CD for uplift.
pub fn section_and_factors(i: &WoodColumnInput) -> Result<(ColumnSection, ColumnFactors, f64), String> {
    let b = build_inner(i)?;
    Ok((b.sec, b.f, b.ft_base))
}

fn build_inner(i: &WoodColumnInput) -> Result<Built, String> {
    let own = i.own_now();
    let (ct, ct_e) = i.temperature.ct(i.wet)?;
    let ct = own.ct.unwrap_or(ct);
    let ct_e = own.ct_e.unwrap_or(ct_e);
    let (label, mut b, mut d, mut density, mut fc, mut fb, mut ft, mut e_min, mut e_min_weak, source, mut c, mut kf, mut cf_fc, mut cf_fb);
    let (mut cm_fc, mut cm_fb, mut cm_e) = (1.0, 1.0, 1.0);
    let (mut ci_fc, mut ci_e) = (1.0, 1.0);
    match i.kind {
        ColumnKind::Sawn => {
            let (pb, pd) = i.post.dims();
            b = pb;
            d = pd;
            density = if i.species == Species::SouthernPine { 40.0 } else { 35.0 };
            if i.post.is_timber() {
                label = format!("{} {} {}", i.post.label(), i.species.short(), i.grade.label());
                let v = timber(i.species, i.grade, TimberUse::PostsTimbers)?;
                (fb, ft, fc, e_min) = (v.fb, v.ft, v.fc, v.e_min);
                source = "Supplement Table 4D (posts and timbers)".to_string();
                cf_fc = 1.0;
                cf_fb = 1.0;
                if i.wet {
                    // Timbers: CM = 1.0 except Fc⊥ 0.67, Fc 0.91 (Table 4D);
                    // Southern Pine timber values hold wet or dry.
                    cm_fc = timber_cm(i.species, "Fc");
                }
            } else {
                let stock = i.stock();
                label = format!("{} {}", i.post.label(), stock.label());
                let v = lumber(&stock, i.post.width_key())?;
                (fb, ft, fc, e_min) = (v.fb, v.ft, v.fc, v.e_min);
                source = table_of(&stock, "4x dimension lumber");
                let sf = size_factors(&stock, i.post.width_key(), true)?;
                cf_fc = sf.fc;
                cf_fb = sf.fb;
                if i.wet {
                    cm_fc = if fc * cf_fc <= 750.0 { 1.0 } else { look("Table 4A", &["Fc"], "CM")? };
                    cm_fb = if fb * cf_fb <= 1150.0 { 1.0 } else { look("Table 4A", &["Fb"], "CM")? };
                    cm_e = look("Table 4A", &["Emin"], "CM")?;
                }
            }
            e_min_weak = e_min;
            c = 0.8;
            kf = 1.0;
            if i.incised {
                ci_fc = look("4.3.8", &["Fc"], "Ci")?;
                ci_e = look("4.3.8", &["Emin"], "Ci")?;
            }
        }
        ColumnKind::BuiltUp => {
            let n = i.plies_n();
            if !(2.0..=5.0).contains(&n) {
                return Err("A built-up column has 2 to 5 plies (NDS 15.3.1)".into());
            }
            b = 1.5 * n;
            d = i.ply.depth();
            let stock = i.stock();
            label = format!("({n}) {} {}", i.ply.label(), stock.label());
            density = if i.species == Species::SouthernPine { 40.0 } else { 35.0 };
            let v = lumber(&stock, i.ply.width_key())?;
            (fb, ft, fc, e_min) = (v.fb, v.ft, v.fc, v.e_min);
            e_min_weak = e_min;
            source = table_of(&stock, "2x plies");
            let sf = size_factors(&stock, i.ply.width_key(), false)?;
            cf_fc = sf.fc;
            cf_fb = sf.fb;
            if i.wet {
                cm_fc = if fc * cf_fc <= 750.0 { 1.0 } else { look("Table 4A", &["Fc"], "CM")? };
                cm_fb = if fb * cf_fb <= 1150.0 { 1.0 } else { look("Table 4A", &["Fb"], "CM")? };
                cm_e = look("Table 4A", &["Emin"], "CM")?;
            }
            if i.incised {
                ci_fc = look("4.3.8", &["Fc"], "Ci")?;
                ci_e = look("4.3.8", &["Emin"], "Ci")?;
            }
            c = 0.8;
            kf = look("15.3.2", &[match i.fastening {
                Fastening::Nailed => "nailed",
                Fastening::Bolted => "bolted",
            }], "Kfb")?;
        }
        ColumnKind::Glulam => {
            let p = products::glulam(&i.glulam).ok_or_else(|| format!("No glulam {}", i.glulam))?;
            if !(i.width_in > 0.0 && i.depth_in > 0.0) {
                return Err("Glulam width and depth must be greater than zero".into());
            }
            b = i.width_in.min(i.depth_in);
            d = i.width_in.max(i.depth_in);
            label = format!("{} x {} {}", fmt_in(b), fmt_in(d), p.label);
            density = p.density_pcf;
            (fb, ft, fc) = (p.fb, p.ft, p.fc);
            e_min = p.e_min;
            e_min_weak = p.e_min_y;
            source = "Supplement Table 5A".to_string();
            cf_fc = 1.0;
            cf_fb = 1.0;
            if i.wet {
                cm_fc = look("Table 5A", &["Fc"], "CM")?;
                cm_fb = look("Table 5A", &["Fb"], "CM")?;
                cm_e = look("Table 5A", &["Emin"], "CM")?;
            }
            c = 0.9;
            kf = 1.0;
        }
        ColumnKind::Scl => {
            let p = scl_product(&i.scl).ok_or_else(|| format!("No SCL product {}", i.scl))?;
            if i.wet && [own.cm_fc, own.cm_fb, own.cm_e].contains(&None) {
                return Err("SCL makers publish no wet service values. Use a treated sawn post or glulam, keep the column dry, or enter the CM factors on Fc, Fb and Emin yourself.".into());
            }
            if !(i.width_in > 0.0 && i.depth_in > 0.0) {
                return Err("SCL width and depth must be greater than zero".into());
            }
            b = i.width_in.min(i.depth_in);
            d = i.width_in.max(i.depth_in);
            label = format!("{} x {} {}", fmt_in(b), fmt_in(d), p.label);
            density = p.density_pcf;
            (fb, ft, fc) = (p.fb, p.ft, p.fc);
            e_min = p.e_min;
            e_min_weak = p.e_min_y;
            source = if p.legacy { format!("{} (generic grade, maker's report governs)", p.label) } else { format!("{} ({})", p.label, p.source) };
            cf_fc = 1.0;
            cf_fb = (12.0 / d).powf(p.depth_exp);
            c = 0.9;
            kf = 1.0;
        }
    }
    // The engineer's own values, where they gave them. Emin of sawn lumber
    // is one number for both axes.
    if matches!(i.kind, ColumnKind::Sawn | ColumnKind::BuiltUp) {
        e_min_weak = own.e_min.unwrap_or(e_min_weak);
    }
    let kf_own = own.kf.filter(|_| i.kind == ColumnKind::BuiltUp);
    let mut ci_ft = if i.incised && matches!(i.kind, ColumnKind::Sawn | ColumnKind::BuiltUp) { look("4.3.8", &["Ft"], "Ci")? } else { 1.0 };
    let mut cm_ft = if i.wet { look("Table 4A", &["Ft"], "CM")? } else { 1.0 };
    for (v, own) in [
        (&mut b, own.b_in), (&mut d, own.d_in), (&mut density, own.density_pcf),
        (&mut fc, own.fc), (&mut fb, own.fb), (&mut ft, own.ft), (&mut e_min, own.e_min), (&mut e_min_weak, own.e_min_weak),
        (&mut cf_fc, own.cf_fc), (&mut cf_fb, own.cf_fb), (&mut c, own.c), (&mut kf, kf_own),
        (&mut ci_fc, own.ci), (&mut ci_ft, own.ci), (&mut ci_e, own.ci_e),
    ] {
        if let Some(x) = own {
            if !(x.is_finite() && x > 0.0) {
                return Err("A size, design value or factor of your own must be greater than zero".into());
            }
            *v = x;
        }
    }
    if i.wet && (i.kind == ColumnKind::BuiltUp || (i.kind == ColumnKind::Sawn && !i.post.is_timber())) {
        // Table 4A's 750 and 1150 psi rules, on the values in use.
        cm_fc = if fc * cf_fc <= 750.0 { 1.0 } else { look("Table 4A", &["Fc"], "CM")? };
        cm_fb = if fb * cf_fb <= 1150.0 { 1.0 } else { look("Table 4A", &["Fb"], "CM")? };
    }
    for (v, own) in [(&mut cm_fc, own.cm_fc), (&mut cm_fb, own.cm_fb), (&mut cm_ft, own.cm_ft), (&mut cm_e, own.cm_e)] {
        *v = own.unwrap_or(*v);
    }
    let kf_table = kf;
    let fc_perp_base = if i.base == Base::Concrete {
        0.0
    } else {
        own.fc_perp_base.unwrap_or(i.base.fc_perp()) * if i.wet { look("Table 4A", &["Fc_perp"], "CM")? } else { 1.0 } * ct * own.cb.unwrap_or(1.0)
    };

    let ke = match i.ends.key() {
        Some(k) => look("Table G1", &[k], "Ke")?,
        None if i.ke > 0.0 => i.ke,
        None => return Err("Ke must be greater than zero".into()),
    };
    let lu = i.height_ft * 12.0;
    let le_strong = ke * lu;
    let le_weak = if i.sheathed {
        0.0
    } else if i.weak_unbraced_ft > 0.0 {
        ke * i.weak_unbraced_ft.min(i.height_ft) * 12.0
    } else {
        le_strong
    };
    let slender_strong = le_strong / d;
    let slender_weak = le_weak / b;
    let e_min_adj = e_min * cm_e * ct_e * ci_e;
    let e_min_weak_adj = e_min_weak * cm_e * ct_e * ci_e;
    let fce_strong = 0.822 * e_min_adj / (slender_strong * slender_strong).max(1e-12);
    let fce_weak = if slender_weak > 0.0 {
        0.822 * e_min_weak_adj / (slender_weak * slender_weak)
    } else {
        f64::INFINITY
    };
    // Kf applies to buckling across the plies (the weak axis, NDS 15.3.2).
    if i.kind != ColumnKind::BuiltUp {
        kf = 1.0;
    }
    let fce_weak = fce_weak.is_finite().then_some(fce_weak);
    // Bending about both axes only: a glulam or SCL value flatwise is the
    // maker's, and SES has none.
    let sawn = matches!(i.kind, ColumnKind::Sawn | ColumnKind::BuiltUp);
    let fb_weak = match own.fb_weak {
        Some(x) if x > 0.0 => x,
        Some(_) => return Err("A size, design value or factor of your own must be greater than zero".into()),
        None if sawn => fb,
        None if i.ecc_weak_in > 0.0 => return Err("A load off centre the weak way bends glulam or SCL flatwise. Enter its flatwise Fb under Design values.".into()),
        None => 0.0,
    };
    // 3.3.3 and Table 3.3.3 for any load on a single span. A section no
    // deeper than it is wide cannot roll.
    let fbe = (i.ecc_weak_in > 0.0 && d > b && le_weak > 0.0).then(|| {
        let lu = le_weak / ke;
        let le = if lu / d < 7.0 { 2.06 * lu } else if lu / d <= 14.3 { 1.63 * lu + 3.0 * d } else { 1.84 * lu };
        1.20 * e_min_weak_adj / (le * d / (b * b))
    });
    let ft_base = ft * ct * ci_ft * cm_ft;
    let area = b * d;
    let mut built = Built {
        sec: ColumnSection {
            label,
            b,
            d,
            area,
            s: b * d * d / 6.0,
            s_weak: if i.kind == ColumnKind::BuiltUp { d * b * b / 6.0 / i.plies_n() } else { d * b * b / 6.0 },
            weight_plf: area / 144.0 * density,
        },
        f: ColumnFactors {
            fc,
            fb,
            ft,
            fc_perp_base,
            e_min,
            source,
            cm_fc,
            cm_fb,
            cm_e,
            ci_fc,
            ci_e,
            cf_fc,
            cf_fb,
            c,
            kf: 1.0,
            kf_weak: kf,
            ke,
            le_strong_in: le_strong,
            le_weak_in: le_weak,
            slender_strong,
            slender_weak,
            buckles: "strong".into(),
            e_min_adj,
            fce: fce_strong,
            fce_strong,
            fce_weak,
            fbe,
            fb_weak,
            ct,
            ct_e: (ct_e != ct).then_some(ct_e),
            other_fc: own.other_fc,
            other_fb: own.other_fb,
            cl: own.cl,
            cp: own.cp,
            e_min_weak: own.e_min_weak.or(own.e_min.filter(|_| matches!(i.kind, ColumnKind::Sawn | ColumnKind::BuiltUp))),
        },
        ft_base,
        cm_ft,
        e_min_weak,
        kf_table,
    };
    let f = &mut built.f;
    if let (_, true) = f.cp_least(f.fc_star(look("Table 2.3.2", &["ten_years"], "CD")?)) {
        f.buckles = "weak".into();
        f.fce = f.fce_weak.unwrap_or(f.fce_strong);
        f.kf = f.kf_weak;
    }
    Ok(built)
}

/// NDS Eq. 3.7-1, times Kf for a built-up column (15.3.2).
pub fn cp(fce: f64, fc_star: f64, c: f64, kf: f64) -> f64 {
    if fc_star <= 0.0 {
        return 1.0;
    }
    if !fce.is_finite() {
        return kf;
    }
    let r = fce / fc_star;
    let a = (1.0 + r) / (2.0 * c);
    kf * (a - (a * a - r / c).max(0.0).sqrt()).clamp(0.0, 1.0)
}

/// Service axial load by case, lb: the flow, the tributary rows, the
/// column's weight.
pub fn by_case(i: &WoodColumnInput, sec: &ColumnSection) -> [f64; 6] {
    let mut out = [0.0; 6];
    for (k, case) in LOAD_CASES.iter().enumerate() {
        out[k] += i.loads.axial(*case);
    }
    for t in i.areas.iter().chain(&i.axial) {
        let len = t.height_ft.unwrap_or(0.0);
        for (k, id) in IDS.iter().enumerate() {
            if let Some(c) = t.amount(id) {
                out[k] += ses_calc::loads::in_unit(c.value, &c.unit, "lb", t.width_ft, len);
            }
        }
    }
    if i.self_weight {
        out[0] += sec.weight_plf * i.height_ft;
    }
    out
}

/// Strong-axis moments of a combination, in·lb: the load's eccentricity (the
/// part of P·e taken) and the wind on the face at midheight.
fn moments(i: &WoodColumnInput, p: f64, kw: f64) -> (f64, f64) {
    let ecc = p.max(0.0) * i.ecc_in.max(0.0) * i.ecc_share;
    let w = kw * i.wind_psf * i.wind_width_ft; // plf; kw is the ASD factor on W
    let wind = w * i.height_ft * i.height_ft / 8.0 * 12.0;
    (ecc, wind.abs())
}

/// CD of the shortest load in a combination: the engineer's, or NDS Table
/// 2.3.2.
fn cd_of(i: &WoodColumnInput, duration: &str) -> Result<f64, String> {
    let own = match duration {
        "permanent" => i.own.cd_dead,
        "ten_years" => i.own.cd_live,
        "two_months" => i.own.cd_snow,
        "seven_days" => i.own.cd_roof_live,
        "ten_minutes" => i.own.cd_wind,
        _ => None,
    };
    match own {
        Some(cd) if cd > 0.0 => Ok(cd),
        Some(_) => Err("A load duration factor must be greater than zero".into()),
        None => look("Table 2.3.2", &[duration], "CD"),
    }
}

/// Every ASD combination of a column.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub combos: Vec<ColumnCombo>,
    /// The ones that leave it in net tension.
    pub pulls: Vec<Pull>,
}

fn run(i: &WoodColumnInput, b: &Built, cases: &[f64; 6]) -> Result<Run, String> {
    let f = &b.f;
    let mut combos = Vec::new();
    // ASCE 7 2.4.1 and 2.4.5 in the project's edition; factors on D, L, S,
    // Lr, W, E. Rows where wind or seismic act against 0.6D are uplift.
    let (table, up): (Vec<_>, Vec<_>) = crate::combos::asd(&i.asce7, true)?
        .into_iter()
        .partition(|c| !(c.k[0] < 1.0 && (c.k[4] != 0.0 || c.k[5] != 0.0)));
    for c in &table {
        let (name, k, dur) = (&c.name, &c.k, c.duration);
        let transient: f64 = (1..6).map(|j| (k[j] * cases[j]).abs()).sum::<f64>()
            + if k[4] > 0.0 { i.wind_psf.abs() * i.wind_width_ft.abs() } else { 0.0 };
        if name != "D" && transient == 0.0 {
            continue;
        }
        // A combination named for wind or seismic runs only when that load
        // acts: it would otherwise repeat a gravity one at CD = 1.6.
        let wind = cases[4] != 0.0 || i.wind_psf * i.wind_width_ft != 0.0;
        if (k[4] != 0.0 && !wind) || (k[5] != 0.0 && cases[5] == 0.0) || (k[2] != 0.0 && cases[2] == 0.0) || (k[3] != 0.0 && cases[3] == 0.0) {
            continue;
        }
        let cd = cd_of(i, dur)?;
        let p: f64 = (0..6).map(|j| k[j] * cases[j]).sum();
        let (ecc, wind_m) = moments(i, p, k[4]);
        let fc_star = f.fc_star(cd);
        let (cpv, weak) = f.cp_least(fc_star);
        let fc = p.max(0.0) / b.sec.area;
        let m_weak = p.max(0.0) * i.ecc_weak_in.max(0.0) * i.ecc_share;
        let mut c = ColumnCombo {
            name: name.to_string(),
            cd,
            p,
            m: ecc + wind_m,
            m_weak,
            fc_star,
            cp: cpv,
            axis: if weak { "weak" } else { "strong" }.into(),
            fc_adj: fc_star * cpv,
            fc,
            fb: (ecc + wind_m) / b.sec.s,
            fe: ecc / b.sec.s,
            fb_adj: f.fb_adj(f.fb, cd) * f.cl.unwrap_or(1.0),
            fe_weak: if m_weak > 0.0 { m_weak / b.sec.s_weak } else { 0.0 },
            fb_weak_adj: f.fb_adj(f.fb_weak, cd),
            ratio: 0.0,
        };
        c.ratio = if c.bends() { c.interaction(f) } else { c.axial_ratio() };
        combos.push(c);
    }
    let mut pulls = Vec::new();
    for c in &up {
        let k = &c.k;
        let t = k[4] * cases[4].abs() + k[5] * cases[5].abs() - k[0] * cases[0];
        if t > 0.0 {
            let fb = moments(i, 0.0, k[4]).1 / b.sec.s;
            pulls.push(Pull { name: format!("{} (wind/seismic acting up)", c.name), t, fb, fb_adj: f.fb_adj(f.fb, cd_of(i, c.duration)?) * f.cl.unwrap_or(1.0) });
        }
    }
    Ok(Run { combos, pulls })
}

/// Every ASD combination checked, and the ones that pull the column up: the
/// Rust inside the column page's combinations node, the same `run`
/// `check_column` uses.
pub fn combos_of(i: &WoodColumnInput, sec: &ColumnSection, f: &ColumnFactors, cases: &[f64; 6]) -> Result<Run, String> {
    let b = Built { sec: sec.clone(), f: f.clone(), ft_base: 0.0, cm_ft: 1.0, e_min_weak: 0.0, kf_table: 1.0 };
    run(i, &b, cases)
}

/// Ft′ of the pulls, which are all wind or earthquake, psi.
pub fn ft_adj(i: &WoodColumnInput) -> Result<f64, String> {
    Ok(build(i)?.ft_base * cd_of(i, "ten_minutes")?)
}

/// The post base for a sawn post on concrete under these loads, lb.
pub fn base_pick(i: &WoodColumnInput, down: f64, up: f64) -> Option<BasePick> {
    if !base_wanted(i) || !matches!(i.species, Species::DougFirLarch | Species::SouthernPine) {
        return None;
    }
    let b = ses_hardware::bases::pick(i.post.label(), &i.post_base, down, up)?;
    Some(BasePick {
        model: b.model.clone(),
        fasteners: format!("({}) {} in nails", b.nails, b.nail),
        anchor: format!("{}{} in anchor bolt{}", if b.anchors > 1 { format!("({}) ", b.anchors) } else { String::new() }, fmt_in(b.anchor), if b.anchors > 1 { "s" } else { "" }),
        down_allow: b.down,
        up_allow: b.uplift,
        down,
        up,
        ratio: b.ratio(down, up),
    })
}

fn base_wanted(i: &WoodColumnInput) -> bool {
    i.kind == ColumnKind::Sawn && i.base == Base::Concrete && i.post_base != "none"
}

fn worst_ratio(i: &WoodColumnInput, height_ft: f64) -> f64 {
    let mut t = i.clone();
    t.height_ft = height_ft;
    if t.weak_unbraced_ft > height_ft {
        t.weak_unbraced_ft = 0.0;
    }
    let Ok(b) = build(&t) else { return f64::INFINITY };
    let cases = by_case(&t, &b.sec);
    let Ok(r) = run(&t, &b, &cases) else { return f64::INFINITY };
    let mut w = r.combos.iter().map(|c| c.ratio).fold(0.0, f64::max);
    if b.f.slender_strong.max(b.f.slender_weak) > 50.0 {
        w = f64::INFINITY;
    }
    w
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
pub fn check_column(i: &WoodColumnInput) -> Result<WoodColumnResult, String> {
    if !(i.height_ft.is_finite() && i.height_ft > 0.0) {
        return Err("Column height must be greater than zero".into());
    }
    let b = build(i)?;
    let cases = by_case(i, &b.sec);
    let r = run(i, &b, &cases)?;
    let f = &b.f;
    let sec = &b.sec;
    let mut notes = Vec::new();

    let mut items = Vec::new();
    let item = |name: &str, demand: f64, capacity: f64, unit: &str, combo: &str| {
        let ratio = if capacity > 0.0 { demand / capacity } else if demand > 0.0 { f64::INFINITY } else { 0.0 };
        ColumnItem { name: name.into(), demand, capacity, unit: unit.into(), ratio, combo: combo.into() }
    };
    let slender = f.slender_strong.max(f.slender_weak);
    items.push(item("Slenderness ℓe/d", slender, 50.0, "", if f.slender_weak >= f.slender_strong { "weak axis" } else { "strong axis" }));
    let gov_axial = worst_axial(&r.combos);
    match gov_axial {
        Some(c) => items.push(item("Compression", c.fc, c.fc_adj, "psi", &c.name)),
        None => items.push(item("Compression", 0.0, 1.0, "psi", "none")),
    }
    let gov_bend = worst_bending(&r.combos);
    match gov_bend {
        Some(c) => items.push(item("Compression and bending", c.ratio, 1.0, "", &c.name)),
        None => items.push(item("Compression and bending", 0.0, 1.0, "", "no moment")),
    }
    // Bearing at the base: the plate's Fc⊥, or end grain (3.10.1) at Fc*
    // with each combination's own CD.
    let bear = worst_bearing(&r.combos, f);
    let bear_cap = if f.fc_perp_base > 0.0 { f.fc_perp_base } else { bear.map_or_else(|| f.fc_star(0.9), |c| c.fc_star) };
    let bear_name = if f.fc_perp_base > 0.0 { "plate Fc⊥" } else { "end grain Fc*" };
    let bear_psi = bear.map_or(0.0, |c| c.fc);
    items.push(item("Bearing", bear_psi, bear_cap, "psi", &format!("{}, {bear_name}", bear.map_or("", |c| &c.name))));
    let heavy = r.combos.iter().max_by(|a, b| a.p.total_cmp(&b.p));
    let uplift_lb = uplift_of(&r.pulls);
    let pull_name = r.pulls.iter().max_by(|a, b| a.t.total_cmp(&b.t)).map(|p| p.name.clone()).unwrap_or_default();
    let post_base = base_pick(i, heavy.map_or(0.0, |c| c.p.max(0.0)), uplift_lb);
    match &post_base {
        Some(b) if b.up / b.up_allow > b.down / b.down_allow => items.push(item("Post base", b.up, b.up_allow, "lb", &format!("{} up, {pull_name}", b.model))),
        Some(b) => items.push(item("Post base", b.down, b.down_allow, "lb", &format!("{} down, {}", b.model, heavy.map_or("", |c| &c.name)))),
        None => items.push(item("Post base", 0.0, 1.0, "lb", "none")),
    }
    if base_wanted(i) && post_base.is_none() {
        notes.push(format!("No post base in the table for a {}: pick one from the maker for {} lb down and {} lb up.", b.sec.label, n0(heavy.map_or(0.0, |c| c.p)), n0(uplift_lb)));
    } else if post_base.is_some() && !matches!(i.post_base.as_str(), "auto" | "") && post_base.as_ref().is_some_and(|b| b.model != i.post_base) {
        notes.push(format!("{} is not made for this post; the least base that holds the loads is used.", i.post_base));
    }
    let ft_adj = b.ft_base * cd_of(i, "ten_minutes")?;
    let pull = worst_pull(&r.pulls, sec.area, ft_adj);
    if let Some(p) = pull {
        let mut it = item("Uplift tension", p.t / sec.area, ft_adj, "psi", &p.name);
        it.ratio = p.ratio(sec.area, ft_adj);
        items.push(it);
        notes.push(match &post_base {
            Some(b) if b.up > b.up_allow => format!("Net uplift {} lb under {pull_name}: more than the {} holds ({} lb). The post needs a hold-down each way, or a base rated for it.", n0(uplift_lb), b.model, n0(b.up_allow)),
            Some(b) => format!("Net uplift {} lb under {pull_name}: the {} and its anchor hold it at the base, and the beam needs a cap or strap rated for it at the top. The anchor in the concrete is not designed here.", n0(uplift_lb), b.model),
            None => format!("Net uplift {} lb under {pull_name}: a hold-down or post base rated for it is needed at both ends.", n0(uplift_lb)),
        });
    }
    let joined = if i.kind == ColumnKind::BuiltUp { Some(plies::join(i.fastening, i.plies_n(), sec.b / i.plies_n(), sec.d)?) } else { None };
    let mut ratio = items.iter().map(|x| x.ratio).fold(0.0, f64::max);
    if !ratio.is_finite() {
        ratio = f64::INFINITY;
    }

    // Allowable axial load for D + L (CD = 1.0), the post-table number.
    let fc_star1 = f.fc_star(look("Table 2.3.2", &["ten_years"], "CD")?);
    let p_allow_lb = fc_star1 * f.cp_least(fc_star1).0 * sec.area;

    // Tallest passing height, by halving, to 1/8 in.
    let (mut lo, mut hi) = (0.0_f64, 40.0_f64);
    if worst_ratio(i, hi) <= 1.0 {
        lo = hi;
    } else {
        while (hi - lo) * 12.0 > 0.125 {
            let mid = (lo + hi) / 2.0;
            if worst_ratio(i, mid) <= 1.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
    }
    let max_height_ft = (lo * 96.0).floor() / 96.0;

    if sec.d / sec.b > 2.0 && r.combos.iter().any(ColumnCombo::bends) {
        notes.push(format!("Depth over twice the width: the compression edge needs bracing for bending (NDS 4.4.1); CL is taken as {}.", f.cl.map_or("1".to_string(), |c| format!("{c} (set by the engineer)"))));
    }
    if i.kind == ColumnKind::BuiltUp {
        notes.push(format!(
            "Built-up column: {}. That is what lets Kf = {} apply across the plies. Every ply runs full height and bears at both ends.",
            joined.as_ref().map(|j| j.text.as_str()).unwrap_or_default(),
            b.kf_table
        ));
    }
    if i.kind == ColumnKind::Glulam {
        notes.push(format!("{}: bending combination used as a column; Table 5B axial combinations are not in the library yet.", f.source));
    }
    if i.kind == ColumnKind::Scl
        && let Some(p) = scl_product(&i.scl)
    {
        if p.legacy {
            notes.push(format!("{} is a generic grade from before the maker library; pick the product specified (Weyerhaeuser or Boise Cascade).", p.label));
        } else if p.verify {
            notes.push(format!("{}: some numbers are still marked ? in the code library; check them against the maker's current literature.", p.label));
        }
    }
    if i.kind == ColumnKind::Sawn && i.post.is_timber() && i.grading == Grading::Msr {
        notes.push("Timbers are visually graded: the post uses the Table 4D grade, not the MSR grade.".into());
    }
    if f.fc_perp_base == 0.0 && bear_psi > 0.75 * bear_cap && post_base.is_none() {
        notes.push("End-grain stress over 0.75 Fc*: bear on a steel plate or post base (NDS 3.10.1.3).".into());
    }
    let off_centre = i.ecc_in > 0.0 || i.ecc_weak_in > 0.0;
    if off_centre && i.ecc_share == 1.0 {
        notes.push("Eccentric moment is taken whole along the column (conservative against NDS 15.4).".into());
    } else if off_centre {
        notes.push(format!("{:.0}% of the eccentric moment P·e is taken with the axial load, as the engineer set it (NDS 15.4).", i.ecc_share * 100.0));
    }
    if i.temperature == Temperature::To100 && i.own.ct.is_none() {
        notes.push("Ct = 1.0: sustained temperatures up to 100 °F.".into());
    }
    notes.extend(crate::own::left_out_notes(&i.left_out(), &sec.label));
    let own = own::replaced(i);
    if !own.is_empty() {
        notes.push(own_note(&own, &i.own.why));
    }

    let mut link = CaseLoads::default();
    for (k, case) in LOAD_CASES.iter().enumerate() {
        if cases[k] != 0.0 {
            link.push(CaseLoad::new(*case, cases[k], 0.0, 0.0));
        }
    }

    let mut steps = steps(i, &b, &Shown { cases, axial: gov_axial, bend: gov_bend, bear, bear_cap, p_allow: p_allow_lb, pull, ft_adj, base: post_base.as_ref(), joined: joined.as_ref() });
    if !own.is_empty() {
        // After the section: everything below uses them.
        let (title, formula, subst, result) = own_step(&own, &i.own.why);
        steps.insert(1, Step { n: String::new(), title, refs: vec![], formula, subst, result, check: None, note: String::new() });
        for (k, s) in steps.iter_mut().enumerate() {
            s.n = (k + 1).to_string();
        }
    }

    Ok(WoodColumnResult {
        section: sec.clone(),
        factors: f.clone(),
        by_case: cases,
        combos: r.combos.clone(),
        items,
        p_allow_lb,
        max_height_ft,
        uplift_lb,
        post_base,
        joined,
        steps,
        link,
        ratio,
        passes: ratio <= 1.0,
        notes,
        optimized: None,
    })
}

/// What the steps are written from.
struct Shown<'a> {
    cases: [f64; 6],
    axial: Option<&'a ColumnCombo>,
    bend: Option<&'a ColumnCombo>,
    bear: Option<&'a ColumnCombo>,
    bear_cap: f64,
    p_allow: f64,
    pull: Option<&'a Pull>,
    ft_adj: f64,
    base: Option<&'a BasePick>,
    joined: Option<&'a plies::Joined>,
}

fn steps(i: &WoodColumnInput, b: &Built, shown: &Shown<'_>) -> Vec<Step> {
    let (cases, p_allow) = (&shown.cases, shown.p_allow);
    let (sec, f) = (&b.sec, &b.f);
    let mut out = Vec::new();
    let mut n = 0;
    let mut step = |title: &str, refs: Vec<ses_check::CodeRef>, formula: &str, subst: String, result: String, check: Option<Check>, note: &str| {
        n += 1;
        out.push(Step { n: n.to_string(), title: title.into(), refs, formula: formula.into(), subst, result, check, note: note.into() });
    };
    step(
        "Section",
        vec![],
        "A = b·d;  S = b·d²/6",
        format!("b = {:.3} in, d = {:.3} in", sec.b, sec.d),
        format!("A = {:.2} in², S = {:.2} in³, weight {:.1} plf", sec.area, sec.s, sec.weight_plf),
        None,
        &format!("{} — {}", sec.label, f.source),
    );
    step(
        "Axial load by case (service)",
        vec![],
        "P = flow from above + tributary area × psf + typed loads (+ own weight)",
        CASES.iter().zip(cases).filter(|(_, v)| **v != 0.0).map(|(c, v)| format!("{c} {} lb", n0(*v))).collect::<Vec<_>>().join(";  "),
        format!("D {} lb, L {} lb, S {} lb, Lr {} lb, W {} lb, E {} lb", n0(cases[0]), n0(cases[1]), n0(cases[2]), n0(cases[3]), n0(cases[4]), n0(cases[5])),
        None,
        "Each combination below adds these by its own factors.",
    );
    step(
        "Effective length and slenderness",
        vec![awc("Table G1", "Buckling length coefficients"), awc("3.7.1", "Column stability factor"), awc("3.7.1.4", "Slenderness limit")],
        "ℓe = Ke·ℓu;  slenderness = ℓe/d about each axis, ≤ 50",
        format!(
            "Ke = {:.2};  ℓe1 = {:.1} in;  ℓe1/d = {:.1} in / {:.3} in;  {}",
            f.ke,
            f.le_strong_in,
            f.le_strong_in,
            sec.d,
            if f.le_weak_in > 0.0 { format!("ℓe2 = {:.1} in;  ℓe2/b = {:.1} in / {:.3} in", f.le_weak_in, f.le_weak_in, sec.b) } else { "weak axis braced by sheathing".into() }
        ),
        format!("ℓe1/d = {:.1}{}", f.slender_strong, if f.le_weak_in > 0.0 { format!(", ℓe2/b = {:.1}", f.slender_weak) } else { String::new() }),
        chk(f.slender_strong.max(f.slender_weak) / 50.0, format!("{:.1} ≤ 50", f.slender_strong.max(f.slender_weak))),
        "1 is the strong axis (depth d) and 2 the weak axis (width b). A column buckles about the axis with the larger ℓe/d, which is not always the weak axis: sheathing or blocking can brace it. Plies nailed together are also softer across the plies (Kf), so both axes are checked.",
    );
    let weak_e = f.fce_weak.map(|x| (x, x * f.slender_weak * f.slender_weak / 0.822));
    step(
        "Euler buckling stress",
        vec![awc("Eq. 3.7-1", "Column stability factor")],
        "Emin′ = Emin·CM·Ct·Ci;  FcE = 0.822·Emin′/(ℓe/d)²",
        format!(
            "Emin′ = {} psi;  FcE1 = 0.822 × {} psi / {:.2}²{}",
            n0(f.e_min_adj),
            n0(f.e_min_adj),
            f.slender_strong,
            weak_e.map_or(";  weak axis braced".into(), |(_, e)| format!(";  FcE2 = 0.822 × {} psi / {:.2}²", n0(e), f.slender_weak))
        ),
        format!("FcE1 = {} psi{}", n0(f.fce_strong), weak_e.map_or(String::new(), |(x, _)| format!(", FcE2 = {} psi", n0(x)))),
        None,
        "",
    );
    if let Some(c) = shown.axial {
        let mut refs = vec![awc("Table 2.3.2", "Load duration factor"), awc("4.3", "Adjustment of reference design values"), awc("Eq. 3.7-1", "Column stability factor")];
        if i.kind == ColumnKind::BuiltUp {
            refs.push(awc("15.3.2", "Column stability factor for built-up columns"));
        }
        let (strong, weak) = f.cp_axes(c.fc_star);
        step(
            &format!("Column stability factor, {}", c.name),
            refs,
            "Fc* = Fc·CD·CM·Ct·CF·Ci;  α = (1 + FcE/Fc*)/2c;  CP = Kf·[α − √(α² − (FcE/Fc*)/c)]",
            format!(
                "Fc* = {} psi × {:.2} × {:.2} × {:.2} × {:.2} × {:.2}{};  c = {};  FcE1/Fc* = {:.3}{}{}",
                n0(f.fc), c.cd, f.cm_fc, f.ct, f.cf_fc, f.ci_fc,
                f.other_fc.map_or(String::new(), |x| format!(" × {x:.2}")),
                f.c,
                f.fce_strong / c.fc_star,
                f.fce_weak.map_or(";  weak axis braced".into(), |x| format!(";  FcE2/Fc* = {:.3};  Kf = {}", x / c.fc_star, f.kf_weak)),
                f.cp.map_or(String::new(), |x| format!(";  CP = {x} set by the engineer"))
            ),
            format!(
                "Fc* = {} psi, CP1 = {strong:.3}{}, CP = {:.3}, Fc′ = Fc*·CP = {} psi",
                n0(c.fc_star), weak.map_or(String::new(), |w| format!(", CP2 = {w:.3}")), c.cp, n0(c.fc_adj)
            ),
            None,
            "CP falls from 1 (a short column crushes) toward 0 (a long one buckles elastically). Kf is 1 about the strong axis, and the lower CP of the two axes is used.",
        );
        step(
            &format!("Compression, {}", c.name),
            vec![awc("3.6", "Compression members: general"), awc("3.7.1", "Column stability factor")],
            "fc = P/A ≤ Fc′",
            format!("P = {} lb;  fc = {} lb / {:.2} in²", n0(c.p), n0(c.p), sec.area),
            format!("fc = {} psi, Fc′ = {} psi → {:.0}%", n0(c.fc), n0(c.fc_adj), c.axial_ratio() * 100.0),
            chk(c.axial_ratio(), format!("fc/Fc′ = {:.2}", c.axial_ratio())),
            "",
        );
    }
    if let Some(c) = shown.bend {
        let both = c.fe_weak > 0.0;
        let mut refs = vec![awc("3.9.2", "Bending and axial compression"), awc("Eq. 3.9-3", "Bending and axial compression")];
        if c.fe > 0.0 || both {
            refs.push(awc("15.4.1", "General equations, eccentric load with side loads"));
        }
        let a1 = c.fb_grown(f);
        step(
            &format!("Compression and bending, {}", c.name),
            refs,
            if both {
                "(fc/Fc′)² + a1/[Fb1′(1 − fc/FcE1)] + a2/[Fb2′(1 − fc/FcE2 − (a1/FbE)²)] ≤ 1.0;  a1 = fb1 + fe1(1 + 0.234 fc/FcE1);  a2 = fe2[1 + 0.234 fc/FcE2 + 0.234 (a1/FbE)²]"
            } else {
                "(fc/Fc′)² + a1/[Fb1′(1 − fc/FcE1)] ≤ 1.0;  a1 = fb1 + fe1(1 + 0.234 fc/FcE1)"
            },
            format!(
                "fb1 = {} psi (wind {} psf × {} ft);  fe1 = {} psi;  e1 = {} in;  Fb1′ = {} psi;  FcE1 = {} psi{}",
                n0(c.fb - c.fe), i.wind_psf, i.wind_width_ft, n0(c.fe), i.ecc_in, n0(c.fb_adj), n0(f.fce_strong),
                if both {
                    format!(
                        ";  fe2 = {} psi;  e2 = {} in;  Fb2′ = {} psi;  {};  {}",
                        n0(c.fe_weak), i.ecc_weak_in, n0(c.fb_weak_adj),
                        f.fce_weak.map_or("weak axis braced".into(), |x| format!("FcE2 = {} psi", n0(x))),
                        f.fbe.map_or("cannot roll over".into(), |x| format!("FbE = {} psi", n0(x)))
                    )
                } else {
                    String::new()
                }
            ),
            if both {
                format!("a1 = {} psi, ratio = {:.3}", n0(a1), c.ratio)
            } else {
                format!("({:.1}/{:.1})² + {:.1}/[{:.1} × (1 − {:.1}/{:.1})] = {:.3}", c.fc, c.fc_adj, a1, c.fb_adj, c.fc, f.fce_strong, c.ratio)
            },
            chk(c.ratio, format!("interaction = {:.2}", c.ratio)),
            "The axial load magnifies bending: as fc nears FcE1 the denominator goes to zero. The 0.234 term is the extra bow of a load off centre.",
        );
    }
    if let Some(c) = shown.bear {
        let plate = f.fc_perp_base > 0.0;
        step(
            &format!("Bearing at the base, {}", c.name),
            vec![if plate { awc("3.10.2", "Bearing perpendicular to grain") } else { awc("3.10.1", "Bearing parallel to grain") }],
            if plate { "fc⊥ = P/A ≤ Fc⊥′ = Fc⊥·CM·Ct·Cb" } else { "fc = P/A ≤ Fc* = Fc·CD·CM·Ct·CF·Ci" },
            format!("P = {} lb;  fc = {} lb / {:.2} in²", n0(c.p), n0(c.p), sec.area),
            format!("fc = {} psi ≤ {} psi → {:.0}%", n0(c.fc), n0(shown.bear_cap), c.fc / shown.bear_cap * 100.0),
            chk(c.fc / shown.bear_cap, format!("demand/capacity = {:.2}", c.fc / shown.bear_cap)),
            if plate { "Load duration does not raise Fc⊥, so the heaviest combination governs." } else { "End grain on concrete or steel. CP does not apply: the end cannot buckle." },
        );
    }
    if let Some(j) = shown.joined {
        step(
            match i.fastening {
                Fastening::Nailed => "Plies joined by nails",
                Fastening::Bolted => "Plies joined by bolts",
            },
            vec![match i.fastening {
                Fastening::Nailed => awc("15.3.3", "Nailed built-up columns"),
                Fastening::Bolted => awc("15.3.4", "Bolted built-up columns"),
            }],
            match i.fastening {
                Fastening::Nailed => "length ≥ t(n − 1) + 3/4 t;  15D ≤ end ≤ 18D;  20D ≤ spacing ≤ 6t;  10D ≤ rows ≤ 20D;  5D ≤ edge ≤ 20D",
                Fastening::Bolted => "7D ≤ end ≤ 8.4D;  4D ≤ spacing ≤ 6t;  1.5D ≤ rows ≤ 10D;  1.5D ≤ edge ≤ 10D",
            },
            format!("{} plies of t = {:.2} in, d = {:.2} in;  D = {} in", i.plies_n(), sec.b / i.plies_n(), sec.d, j.diameter),
            j.text.clone(),
            None,
            "Without this the plies are separate columns and Kf does not apply. A face wider than 3t takes two rows; with one row the fasteners stagger.",
        );
    }
    step(
        "Allowable axial load, D + L",
        vec![awc("3.7.1", "Column stability factor")],
        "P′ = Fc′·A",
        format!("Fc′ = {:.0} psi;  P′ = {:.0} psi × {:.2} in²", p_allow / sec.area, p_allow / sec.area, sec.area),
        format!("P′ = {} lb", n0(p_allow)),
        None,
        "CD = 1.0, for comparison with post tables. The combinations above use their own CD.",
    );
    if let Some(p) = shown.pull {
        let (ft, ratio) = (p.t / sec.area, p.ratio(sec.area, shown.ft_adj));
        let bent = p.fb > 0.0;
        step(
            &format!("Uplift, {}", p.name),
            if bent { vec![awc("3.8", "Tension members"), awc("3.9.1", "Bending and axial tension")] } else { vec![awc("3.8", "Tension members")] },
            if bent { "ft/Ft′ + fb/Fb′ ≤ 1.0;  Ft′ = Ft·CD·CM·Ct·Ci" } else { "ft = T/A ≤ Ft′ = Ft·CD·CM·Ct·Ci" },
            format!("T = {} lb;  A = {:.2} in²{}", n0(p.t), sec.area, if bent { format!(";  fb = {} psi;  Fb′ = {} psi", n0(p.fb), n0(p.fb_adj)) } else { String::new() }),
            format!("ft = {ft:.0} psi, Ft′ = {:.0} psi → {:.0}%", shown.ft_adj, ratio * 100.0),
            chk(ratio, format!("tension ratio = {ratio:.2}")),
            "Net uplift also needs a connector at each end; the post itself rarely governs.",
        );
    }
    if let Some(b) = shown.base {
        step(
            &format!("Post base, {}", b.model),
            vec![],
            "P/P_allow ≤ 1.0 down;  T/T_allow ≤ 1.0 up",
            format!("P = {} lb;  P_allow = {} lb;  T = {} lb;  T_allow = {} lb", n0(b.down), n0(b.down_allow), n0(b.up), n0(b.up_allow)),
            format!("{}: {}, {} → {:.0}%", b.model, b.fasteners, b.anchor, b.ratio * 100.0),
            chk(b.ratio, format!("post base = {:.2}", b.ratio)),
            &format!("{}. DF-L or Southern Pine post. Load duration does not raise the load down; the uplift already has the 1.6 of wind and earthquake.", ses_hardware::bases::SOURCE),
        );
    }
    out
}

/// Every common section of the same kind family, for the same height,
/// loads and conditions. The lightest that pass first within each family.
pub fn size_options(i: &WoodColumnInput) -> Vec<ColumnOption> {
    let base = i.pick();
    let mut picks: Vec<(String, ColumnPick)> = Vec::new();
    for post in Post::ALL {
        picks.push(("Sawn".into(), ColumnPick { kind: ColumnKind::Sawn, post, ..base.clone() }));
    }
    for plies in [2.0, 3.0, 4.0] {
        for ply in Ply::ALL {
            picks.push(("Built-up".into(), ColumnPick { kind: ColumnKind::BuiltUp, plies, ply, ..base.clone() }));
        }
    }
    // The sheet's own SCL when it is a library column product, else the
    // library's first PSL column.
    let scl = products::scl(&i.scl).filter(|p| p.column && !p.legacy).map(|p| p.key.clone()).unwrap_or_else(products::default_column_scl);
    for (w, d) in [(3.5, 3.5), (3.5, 5.25), (5.25, 5.25), (5.25, 7.0), (7.0, 7.0)] {
        picks.push(("PSL".into(), ColumnPick { kind: ColumnKind::Scl, scl: scl.clone(), width_in: w, depth_in: d, ..base.clone() }));
    }
    for (w, d) in [(3.125, 4.5), (3.125, 6.0), (5.125, 6.0), (5.125, 7.5), (6.75, 7.5), (6.75, 9.0)] {
        picks.push(("Glulam".into(), ColumnPick { kind: ColumnKind::Glulam, glulam: "24F-V4".into(), width_in: w, depth_in: d, ..base.clone() }));
    }
    let mut out: Vec<ColumnOption> = picks
        .into_iter()
        .filter_map(|(family, pick)| {
            let r = check_column(&i.with_pick(&pick)).ok()?;
            if i.max_width_in > 0.0 && r.section.b > i.max_width_in + 1e-6 {
                return None;
            }
            let gov = r.items.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio))?;
            Some(ColumnOption {
                family,
                label: r.section.label.clone(),
                pick,
                ratio: r.ratio,
                governs: gov.name.clone(),
                area: r.section.area,
                passes: r.passes,
            })
        })
        .collect();
    out.sort_by(|a, b| a.family.cmp(&b.family).then(b.passes.cmp(&a.passes)).then(a.area.total_cmp(&b.area)));
    let mut kept = Vec::new();
    for fam in ["Sawn", "Built-up", "PSL", "Glulam"] {
        let rows: Vec<&ColumnOption> = out.iter().filter(|o| o.family == fam).collect();
        let passing: Vec<&ColumnOption> = rows.iter().copied().filter(|o| o.passes).take(3).collect();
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

fn family_of(kind: ColumnKind) -> &'static str {
    match kind {
        ColumnKind::Sawn => "Sawn",
        ColumnKind::BuiltUp => "Built-up",
        ColumnKind::Scl => "PSL",
        ColumnKind::Glulam => "Glulam",
    }
}

/// The smallest passing section of the same family as the engineer's (a
/// sawn post stays sawn), else of any family.
pub fn optimize(i: &WoodColumnInput) -> Option<ColumnOption> {
    let rows = size_options(i);
    let fam = family_of(i.kind);
    let smallest = |f: &dyn Fn(&ColumnOption) -> bool| {
        rows.iter().filter(|o| o.passes && f(o)).min_by(|a, b| a.area.total_cmp(&b.area)).cloned()
    };
    smallest(&|o| o.family == fam).or_else(|| smallest(&|_| true))
}

/// The check with the optimizer's pick, as a method stores it.
pub fn check_and_optimize(i: &WoodColumnInput) -> Result<WoodColumnResult, String> {
    let mut r = check_column(i)?;
    r.optimized = optimize(i);
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_calc::loads::CaseAmount;

    fn axial(d: f64, l: f64) -> WoodColumnInput {
        let mut t = TypedLoad::entered("P");
        t.cases = vec![CaseAmount::new("dead", d, "lb"), CaseAmount::new("live", l, "lb")];
        WoodColumnInput { areas: vec![], axial: vec![t], self_weight: false, ..WoodColumnInput::default() }
    }

    #[test]
    fn a_4x4_post_by_hand() {
        // 4x4 DF-L No.2, 9 ft, pinned: le/d = 108/3.5 = 30.86.
        let r = check_column(&axial(1000.0, 2000.0)).unwrap();
        assert!((r.factors.slender_strong - 108.0 / 3.5).abs() < 1e-9);
        // FcE = 0.822 × 580,000 / 30.86² = 500.7 psi.
        let fce = 0.822 * 580_000.0 / (108.0f64 / 3.5).powi(2);
        assert!((r.factors.fce - fce).abs() < 1e-6);
        let dl = r.combos.iter().find(|c| c.name == "D + L").unwrap();
        // Fc* = 1350 × 1.0 × CF 1.15 = 1552.5 psi.
        assert!((dl.fc_star - 1552.5).abs() < 1e-9);
        let rr = fce / 1552.5;
        let a = (1.0 + rr) / 1.6;
        let cp_hand = a - (a * a - rr / 0.8).sqrt();
        assert!((dl.cp - cp_hand).abs() < 1e-12);
        assert!((dl.fc - 3000.0 / 12.25).abs() < 1e-9);
        assert!(r.passes, "{:?}", r.items);
    }

    #[test]
    fn sheathing_moves_buckling_to_the_strong_axis() {
        let mut i = axial(1000.0, 2000.0);
        i.kind = ColumnKind::BuiltUp;
        i.plies = 2.0;
        i.ply = Ply::P2x6;
        let free = check_column(&i).unwrap();
        assert_eq!(free.factors.buckles, "weak");
        assert_eq!(free.factors.kf, 0.6);
        i.sheathed = true;
        let held = check_column(&i).unwrap();
        assert_eq!(held.factors.buckles, "strong");
        assert_eq!(held.factors.kf, 1.0);
        assert!(held.p_allow_lb > free.p_allow_lb);
    }

    #[test]
    fn snow_takes_its_load_duration_and_wind_adds_bending() {
        let mut i = WoodColumnInput::default();
        let r = check_column(&i).unwrap();
        // ASCE 7-22 snow is strength level: ASD carries 0.7S (2.4.1).
        let ds = r.combos.iter().find(|c| c.name == "D + 0.7S").unwrap();
        assert_eq!(ds.cd, 1.15);
        i.asce7 = "asce-7-16".into();
        let old = check_column(&i).unwrap();
        assert!(old.combos.iter().any(|c| c.name == "D + S"));
        i.wind_psf = 25.0;
        i.wind_width_ft = 4.0;
        let w = check_column(&i).unwrap();
        let c = w.combos.iter().find(|c| c.name == "D + 0.6W").unwrap();
        assert_eq!(c.cd, 1.6);
        assert!((c.m - 0.6 * 25.0 * 4.0 * 81.0 / 8.0 * 12.0).abs() < 1e-6);
        assert!(c.ratio > c.fc / c.fc_adj);
    }

    /// (3) 2x4, 9 ft, free both ways, by hand: Fc* = 1350 × 1.15 = 1552.5.
    /// Depth 3.5: FcE 500.7, CP 0.297. Plies 4.5: FcE 827.7, CP 0.456,
    /// × 0.6 = 0.274, the lower although it is the stockier way.
    #[test]
    fn a_built_up_post_takes_the_lower_of_both_axes() {
        let i = WoodColumnInput { kind: ColumnKind::BuiltUp, plies: 3.0, ply: Ply::P2x4, ..axial(1000.0, 2000.0) };
        let r = check_column(&i).unwrap();
        let dl = r.combos.iter().find(|c| c.name == "D + L").unwrap();
        assert!((dl.cp - 0.273_884).abs() < 1e-5, "{}", dl.cp);
        assert_eq!((dl.axis.as_str(), r.factors.buckles.as_str()), ("weak", "weak"));
        assert!(r.factors.slender_strong > r.factors.slender_weak);
        assert_eq!(r.joined.unwrap().fastener, "30d common nails");
    }

    /// 6x6 DF-L No.2, 9 ft, 3000 lb of D + L, 0.92 in off centre: by hand
    /// from NDS 15.4.1, once the strong way and once both ways.
    #[test]
    fn a_load_off_centre_follows_15_4_1() {
        let i = WoodColumnInput { post: Post::P6x6, ecc_in: 0.92, ..axial(1000.0, 2000.0) };
        let one = check_column(&i).unwrap();
        let both = check_column(&WoodColumnInput { ecc_weak_in: 0.92, ..i }).unwrap();
        let ratio = |r: &WoodColumnResult| r.combos.iter().find(|c| c.name == "D + L").unwrap().ratio;
        let fc = 3000.0 / 30.25;
        let fce = 0.822 * 470_000.0 / (108.0_f64 / 5.5).powi(2);
        let (x, rr) = (fc / fce, fce / 700.0);
        let a = (1.0 + rr) / 1.6;
        let axial = fc / (700.0 * (a - (a * a - rr / 0.8).sqrt()));
        let bend = fc * 6.0 * 0.92 / 5.5 * (1.0 + 0.234 * x) / (750.0 * (1.0 - x));
        assert!((ratio(&one) - (axial * axial + bend)).abs() < 1e-9);
        // Square, so it cannot roll over and the second way is the same.
        assert!((ratio(&both) - (axial * axial + 2.0 * bend)).abs() < 1e-9);
        // Compression is still reported.
        assert!((one.items.iter().find(|x| x.name == "Compression").unwrap().ratio - axial).abs() < 1e-9);
    }

    /// Dead alone at CD 0.9 can bear harder than a heavier snow row at 1.15.
    #[test]
    fn end_grain_takes_the_worst_load_for_its_duration() {
        let mut i = axial(3000.0, 0.0);
        i.axial[0].cases.push(CaseAmount::new("snow", 500.0, "lb"));
        let r = check_column(&i).unwrap();
        let b = r.items.iter().find(|x| x.name == "Bearing").unwrap();
        assert!(b.combo.starts_with("D,"), "{}", b.combo);
        assert!((b.ratio - 3000.0 / 12.25 / (1552.5 * 0.9)).abs() < 1e-9);
        // On a plate the heaviest row governs.
        i.base = Base::SpfPlate;
        let r = check_column(&i).unwrap();
        assert!(r.items.iter().find(|x| x.name == "Bearing").unwrap().combo.starts_with("D + 0.7S"));
    }

    #[test]
    fn wind_that_lifts_and_bends_adds_up_and_picks_the_base() {
        let mut i = axial(500.0, 0.0);
        i.loads = CaseLoads::new(vec![CaseLoad::new(LoadCase::Wind, -3000.0, 0.0, 0.0)]);
        let lift = check_column(&i).unwrap();
        // 0.6 × 3000 − 0.6 × 500 = 1500 lb: past the ABW44Z's 1,005.
        assert_eq!(lift.post_base.as_ref().unwrap().model, "ABU44Z");
        assert!((lift.items.iter().find(|x| x.name == "Post base").unwrap().ratio - 1500.0 / 1900.0).abs() < 1e-9);
        i.wind_psf = 25.0;
        i.wind_width_ft = 2.0;
        let bent = check_column(&i).unwrap();
        let t = |r: &WoodColumnResult| r.items.iter().find(|x| x.name == "Uplift tension").unwrap().ratio;
        let fb = 0.6 * 25.0 * 2.0 * 81.0 / 8.0 * 12.0 / (3.5f64.powi(3) / 6.0);
        assert!((t(&bent) - t(&lift) - fb / (900.0 * 1.6 * 1.5)).abs() < 1e-9);
        i.species = Species::Spf;
        assert!(check_column(&i).unwrap().post_base.is_none());
        // 0.6 × 6000 − 0.6 × 500 = 3300 lb: no 4x4 base holds it, and the
        // sheet says so.
        i.species = Species::DougFirLarch;
        i.loads = CaseLoads::new(vec![CaseLoad::new(LoadCase::Wind, -6000.0, 0.0, 0.0)]);
        let r = check_column(&i).unwrap();
        assert!(!r.passes && r.notes.iter().any(|n| n.contains("more than the ABU44Z holds")), "{:?}", r.notes);
    }

    #[test]
    fn uplift_is_reported() {
        let mut i = axial(500.0, 0.0);
        i.loads = CaseLoads::new(vec![CaseLoad::new(LoadCase::Wind, -2000.0, 0.0, 0.0)]);
        let r = check_column(&i).unwrap();
        assert!((r.uplift_lb - (0.6 * 2000.0 - 0.6 * 500.0)).abs() < 1e-9);
        assert!(r.items.iter().any(|x| x.name == "Uplift tension"));
    }

    #[test]
    fn the_optimizer_picks_the_smallest_passing_post() {
        let i = axial(8000.0, 12000.0);
        let r = check_and_optimize(&i).unwrap();
        assert!(!r.passes);
        let o = r.optimized.unwrap();
        assert!(o.passes);
        assert_eq!(o.family, "Sawn");
        // Every smaller sawn post fails.
        for p in Post::ALL {
            let (b, d) = p.dims();
            if b * d < o.area {
                let t = check_column(&i.with_pick(&ColumnPick { post: p, ..i.pick() })).unwrap();
                assert!(!t.passes, "{} passes but is smaller", p.label());
            }
        }
    }

    #[test]
    fn the_tallest_height_is_where_it_stops_passing() {
        let i = axial(1000.0, 2000.0);
        let r = check_column(&i).unwrap();
        assert!(r.max_height_ft > i.height_ft);
        assert!(worst_ratio(&i, r.max_height_ft) <= 1.0);
        assert!(worst_ratio(&i, r.max_height_ft + 0.05) > 1.0);
    }

    #[test]
    fn tributary_rows_are_area_times_pressure() {
        let r = check_column(&WoodColumnInput { self_weight: false, ..WoodColumnInput::default() }).unwrap();
        assert!((r.by_case[0] - 15.0 * 80.0).abs() < 1e-9);
        assert!((r.by_case[2] - 30.0 * 80.0).abs() < 1e-9);
    }
}
