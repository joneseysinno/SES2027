//! User inputs. Serialized as-is into storage.

use crate::rebar::{Bar, Layer};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum LateralMode {
    /// K0 = 1 - sin(phi). Use for a wall propped at the top (no yielding).
    AtRest,
    /// Rankine Ka. Only valid if the wall can move enough to mobilise it.
    Active,
    /// Equivalent fluid pressure given directly by the geotechnical report, pcf.
    EquivalentFluid,
    /// The least lateral soil load of IBC Table 1610.1 for the soil class:
    /// at rest where the top is held, active where it is free.
    IbcTable,
}

/// Seismic earth-pressure method (IBC 1803.5.12 for Seismic Design Category D, E, F).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SeismicMethod {
    /// Static pressure only. Allowed for SDC A–C, or when no seismic snapshot is loaded.
    #[default]
    None,
    /// Pseudo-static Mononobe–Okabe active coefficient on the virtual back.
    MononobeOkabe,
    /// Seed–Whitman dynamic increment ΔP_AE = (3/8) k_h γ H².
    SeedWhitman,
    /// The reported EFP or K already includes seismic; no added force.
    IncludedInReport,
    /// Wood (1973): a wall that cannot yield (braced basement wall),
    /// ΔP_E = k_h γ H² at 0.58 H.
    Wood,
    /// Seismic pressure given by the geotechnical report as a uniform
    /// p = c·H psf, added to the static pressure.
    ReportPressure,
    /// Seismic pressure given by the geotechnical report as a constant
    /// uniform p psf over the retained height, added to the static pressure.
    ReportUniform,
}

impl SeismicMethod {
    pub fn id(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::MononobeOkabe => "mononobe_okabe",
            Self::SeedWhitman => "seed_whitman",
            Self::IncludedInReport => "included",
            Self::Wood => "wood",
            Self::ReportPressure => "report_pressure",
            Self::ReportUniform => "report_uniform",
        }
    }
    pub fn from_id(id: &str) -> Self {
        match id {
            "mononobe_okabe" => Self::MononobeOkabe,
            "seed_whitman" => Self::SeedWhitman,
            "included" => Self::IncludedInReport,
            "wood" => Self::Wood,
            "report_pressure" => Self::ReportPressure,
            "report_uniform" => Self::ReportUniform,
            _ => Self::None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None (static only)",
            Self::MononobeOkabe => "Mononobe–Okabe",
            Self::SeedWhitman => "Seed–Whitman",
            Self::IncludedInReport => "Included in the reported lateral pressure",
            Self::Wood => "Wood (wall that cannot yield)",
            Self::ReportPressure => "Seismic pressure c·H from the report",
            Self::ReportUniform => "Constant seismic pressure (psf) from the report",
        }
    }
    /// True when the method computes an added seismic force from k_h.
    pub fn computes(self) -> bool {
        matches!(
            self,
            Self::MononobeOkabe
                | Self::SeedWhitman
                | Self::Wood
                | Self::ReportPressure
                | Self::ReportUniform
        )
    }
    /// Does the method assume the wall moves enough (1 to 2 in.) to mobilise
    /// the active wedge?
    pub fn yielding(self) -> bool {
        matches!(self, Self::MononobeOkabe | Self::SeedWhitman)
    }
    /// k_h from the project PGA_M: the design-earthquake PGA is ⅔ PGA_M (IBC
    /// 1803.5.12 asks for design earthquake motions; ASCE 7 §11.4.5 takes them
    /// as ⅔ of MCE), halved for a wall that can move 1 to 2 in. (AASHTO LRFD
    /// 11.6.5.2.2).
    pub fn kh_from_pgam(self, pgam: f64) -> f64 {
        let pga = 2.0 / 3.0 * pgam.max(0.0);
        if self.yielding() { 0.5 * pga } else { pga }
    }
}

/// Structural system of the wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WallType {
    /// Basement wall propped at the top by a floor diaphragm (the original app).
    #[default]
    Propped,
    /// Free-standing cantilever retaining wall: stem fixed in a footing with a
    /// toe and a heel, stability from its own weight and the soil on the heel.
    Cantilever,
}

impl WallType {
    pub fn name(self) -> &'static str {
        match self {
            WallType::Propped => "Supported at the top (basement wall)",
            WallType::Cantilever => "Cantilever retaining wall",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            WallType::Propped => "propped",
            WallType::Cantilever => "cantilever",
        }
    }
    pub fn from_id(id: &str) -> WallType {
        if id == "cantilever" {
            WallType::Cantilever
        } else {
            WallType::Propped
        }
    }
}

/// Options that apply to a cantilever wall only. Defaults keep older saved
/// designs (which are all propped walls) loading unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cantilever {
    /// Backfill slope above the top of the wall, degrees from horizontal (β).
    pub slope: f64,
    /// Depth of soil over the toe, above the top of footing, ft. Its weight is
    /// counted on the footing; it also gives passive resistance if `passive`.
    pub toe_soil: f64,
    /// The wall is backfilled on both sides: the soil on the other side,
    /// `toe_soil` high, pushes back at the same pressure as the backfill.
    /// Off, it is weight on the toe only.
    pub both_sides: bool,
    /// Count passive resistance of the soil in front of the footing for sliding.
    pub passive: bool,
    /// Base friction coefficient μ = tan δ. None uses tan(⅔φ).
    pub friction: Option<f64>,
    /// Required safety factor against overturning about the toe.
    pub fs_overturning: f64,
    /// Required safety factor against sliding (2.0 is used when passive is counted
    /// and this is less).
    pub fs_sliding: f64,
    /// Eccentricity of the loads on top of the wall from the stem centreline, in.
    /// Positive toward the exposed (front) face, which adds to the soil moment.
    pub top_ecc: f64,
    /// A basement floor slab cast against the exposed face of the stem at the
    /// top of the footing. It holds the base horizontally (a pin at the top of
    /// footing), so sliding is carried by the slab instead of base friction.
    /// The stem is still fixed in the footing: with a free top, a pinned stem
    /// base would be a mechanism.
    pub slab: bool,
    /// Out-of-plane wind from the wall or building above, strength level
    /// (ASCE 7 W), applied as a horizontal point load at the top of the stem, plf.
    /// Checked acting toward the exposed face and toward the backfill.
    pub wind_top: f64,
    /// Out-of-plane seismic load from above, strength level (ASCE 7 E), plf.
    pub seismic_top: f64,
}

impl Default for Cantilever {
    fn default() -> Self {
        Cantilever {
            slope: 0.0,
            toe_soil: 2.0,
            both_sides: false,
            passive: false,
            friction: None,
            fs_overturning: 1.5,
            fs_sliding: 1.5,
            top_ecc: 0.0,
            slab: false,
            wind_top: 0.0,
            seismic_top: 0.0,
        }
    }
}

/// Rotational restraint of the wall at the top of footing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BaseFixity {
    /// Free to rotate: simple span between footing and diaphragm.
    #[default]
    Pinned,
    /// Rotation prevented by the footing: propped cantilever. The fixing moment
    /// is resisted by the soil-face vertical bars and is carried into the footing.
    Fixed,
}

/// Where a soil value came from. Printed beside the value in the report so a
/// reviewer knows what governs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ValueSource {
    /// Representative value from the soil-type table (Bowles ranges).
    #[default]
    General,
    /// Taken from a geotechnical report.
    Report,
    /// Estimated by the engineer (engineering judgment), not from a report.
    Estimated,
}

impl ValueSource {
    pub const ALL: [ValueSource; 3] = [
        ValueSource::General,
        ValueSource::Report,
        ValueSource::Estimated,
    ];

    /// Short tag printed after a value.
    pub fn tag(self) -> &'static str {
        match self {
            ValueSource::General => "general value",
            ValueSource::Report => "geotech report",
            ValueSource::Estimated => "estimated",
        }
    }
    /// Longer name for selectors and notes.
    pub fn name(self) -> &'static str {
        match self {
            ValueSource::General => "General value (soil-type table)",
            ValueSource::Report => "Geotechnical report",
            ValueSource::Estimated => "Estimated (engineering judgment)",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            ValueSource::General => "general",
            ValueSource::Report => "report",
            ValueSource::Estimated => "estimated",
        }
    }
    pub fn from_id(id: &str) -> ValueSource {
        match id {
            "report" => ValueSource::Report,
            "estimated" => ValueSource::Estimated,
            _ => ValueSource::General,
        }
    }
}

/// Source of each soil value that enters the calculations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SoilSources {
    pub gamma: ValueSource,
    pub phi: ValueSource,
    pub cohesion: ValueSource,
    pub q_allow: ValueSource,
}

impl SoilSources {
    pub fn all(src: ValueSource) -> Self {
        SoilSources {
            gamma: src,
            phi: src,
            cohesion: src,
            q_allow: src,
        }
    }
    pub fn list(&self) -> [ValueSource; 4] {
        [self.gamma, self.phi, self.cohesion, self.q_allow]
    }
    pub fn any(&self, src: ValueSource) -> bool {
        self.list().contains(&src)
    }
    pub fn every(&self, src: ValueSource) -> bool {
        self.list().iter().all(|&s| s == src)
    }
}

/// Which soil value is being edited or tagged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoilValue {
    Gamma,
    Phi,
    Cohesion,
    QAllow,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Soil {
    /// Preset id, or "custom" when the values were entered by hand (see `sources`).
    pub preset: String,
    pub description: String,
    pub gamma: f64,
    pub phi: f64,
    pub cohesion: f64,
    pub q_allow: f64,
    pub lateral: LateralMode,
    /// Equivalent fluid pressure, pcf (used when `lateral` is EquivalentFluid).
    pub efp: f64,
    /// Geotechnical report reference, free text.
    pub report: String,
    /// Source of each value. None for designs saved before this existed: their
    /// source is taken from `preset` (see `Soil::sources`).
    #[serde(default)]
    pub sources: Option<SoilSources>,
    /// Seismic earth-pressure method. Defaults to None so older saved runs stay static.
    #[serde(default)]
    pub seismic: SeismicMethod,
    /// Horizontal seismic coefficient k_h (fraction of g). Used when `seismic` computes
    /// an increment. Prefill from PGA_M when a project seismic snapshot is available.
    #[serde(default)]
    pub kh: f64,
    /// ReportPressure: seismic pressure p = c·H, psf per ft of retained height (pcf).
    #[serde(default)]
    pub seismic_coef: f64,
    /// ReportUniform: constant seismic pressure p over the retained height, psf.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub seismic_psf: f64,
    /// Add the seismic inertia of the wall (and, for a cantilever, the soil
    /// over the heel), AASHTO LRFD 11.6.5.1. Off for runs saved before it existed.
    #[serde(default)]
    pub inertia: bool,
    /// Backfill class of IBC Table 1610.1 (used when `lateral` is IbcTable).
    #[serde(default = "default_ibc_class")]
    pub ibc_class: String,
    /// The floor that holds the top of a propped wall is a flexible
    /// diaphragm (wood sheathing), so IBC 1610.1 lets a wall no more than
    /// 8 ft below grade take active pressure.
    #[serde(default)]
    pub flexible_top: bool,
}

pub const DEFAULT_IBC_CLASS: &str = "SM";
/// Depth below grade up to which IBC 1610.1 lets a wall under a flexible
/// diaphragm take active pressure, ft.
pub const FLEXIBLE_TOP_MAX: f64 = 8.0;

fn default_ibc_class() -> String {
    DEFAULT_IBC_CLASS.into()
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl Soil {
    /// Whether the method adds a seismic push with the values entered: the
    /// report's pressure for the report methods, k_h for the others.
    pub fn shakes(&self) -> bool {
        match self.seismic {
            SeismicMethod::ReportPressure => self.seismic_coef > 0.0,
            SeismicMethod::ReportUniform => self.seismic_psf > 0.0,
            method => method.computes() && self.kh > 0.0,
        }
    }
    /// The report value the seismic method uses: c (pcf) for c·H, p (psf) for
    /// a constant pressure.
    pub fn seismic_input(&self) -> f64 {
        if self.seismic == SeismicMethod::ReportUniform {
            self.seismic_psf
        } else {
            self.seismic_coef
        }
    }
    /// Source of each value. Older designs with no stored sources: a hand-entered
    /// ("custom") soil was always labelled as geotechnical report values.
    pub fn sources(&self) -> SoilSources {
        self.sources.unwrap_or_else(|| {
            if self.preset == "custom" {
                SoilSources::all(ValueSource::Report)
            } else {
                SoilSources::all(ValueSource::General)
            }
        })
    }

    pub fn source_of(&self, v: SoilValue) -> ValueSource {
        let s = self.sources();
        match v {
            SoilValue::Gamma => s.gamma,
            SoilValue::Phi => s.phi,
            SoilValue::Cohesion => s.cohesion,
            SoilValue::QAllow => s.q_allow,
        }
    }

    pub fn set_source(&mut self, v: SoilValue, src: ValueSource) {
        let mut s = self.sources();
        match v {
            SoilValue::Gamma => s.gamma = src,
            SoilValue::Phi => s.phi = src,
            SoilValue::Cohesion => s.cohesion = src,
            SoilValue::QAllow => s.q_allow = src,
        }
        self.sources = Some(s);
        // Once any value is no longer the table value, the soil is hand-entered.
        if !s.every(ValueSource::General) {
            self.preset = "custom".into();
        }
    }

    /// Change one value by hand. A value that was the table value becomes an
    /// estimate: editing it does not by itself make it a report value. A value
    /// already marked as report or estimate keeps its source.
    pub fn edit(&mut self, v: SoilValue, value: f64) {
        match v {
            SoilValue::Gamma => self.gamma = value,
            SoilValue::Phi => self.phi = value,
            SoilValue::Cohesion => self.cohesion = value,
            SoilValue::QAllow => self.q_allow = value,
        }
        let src = match self.source_of(v) {
            ValueSource::General => ValueSource::Estimated,
            other => other,
        };
        // Read the sources before `preset` turns "custom", so the untouched
        // values keep their table labels.
        let mut s = self.sources();
        match v {
            SoilValue::Gamma => s.gamma = src,
            SoilValue::Phi => s.phi = src,
            SoilValue::Cohesion => s.cohesion = src,
            SoilValue::QAllow => s.q_allow = src,
        }
        self.sources = Some(s);
        self.preset = "custom".into();
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wall {
    /// Clear height between lateral supports (top of footing to diaphragm), ft.
    pub height: f64,
    /// Thickness, in.
    pub thickness: f64,
    /// Retained soil height above top of footing, ft.
    pub backfill: f64,
    pub fc: f64,
    pub fy: f64,
    /// Concrete unit weight, pcf.
    pub gamma_c: f64,
    /// Vertical bars at the interior face (flexural tension face of a propped wall).
    pub vert_inside: Layer,
    /// Clear cover to the interior-face vertical bars, in.
    pub cover_inside: f64,
    /// Vertical bars at the soil face.
    pub vert_outside: Layer,
    /// Clear cover to the soil-face vertical bars, in.
    pub cover_outside: f64,
    /// Horizontal bars, each face.
    pub horiz: Layer,
    /// Fixed-base propped wall: extra soil-face bars at the base, added to
    /// `vert_outside` (which runs full height) and cut off one development
    /// extension past where `vert_outside` alone is enough. None: no extra bars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_bars: Option<Layer>,
    /// Rotational restraint at the base. Defaults to pinned so designs saved
    /// before this option existed load unchanged.
    #[serde(default)]
    pub base: BaseFixity,
    /// Vertical reinforcement layout. A propped wall has two layers or one
    /// centered; one at the soil face would miss its span moment. Defaults to two layers so saved walls load unchanged.
    #[serde(default, skip_serializing_if = "Curtain::is_double")]
    pub curtain: Curtain,
}

/// How the vertical bars of the wall are laid out. ACI 318-19
/// 11.7.2.3 asks for two layers only in walls thicker than 10 in., and exempts
/// cantilever retaining walls at any thickness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Curtain {
    /// A layer at each face: `vert_outside` at the soil face, `vert_inside` at the exposed face.
    #[default]
    Double,
    /// One layer (`vert_outside`) at the soil-face cover.
    SoilFace,
    /// One layer (`vert_outside`) at mid-thickness.
    Center,
}

impl Curtain {
    pub const ALL: [Curtain; 3] = [Curtain::Double, Curtain::SoilFace, Curtain::Center];
    pub fn is_double(&self) -> bool {
        *self == Curtain::Double
    }
    pub fn single(self) -> bool {
        self != Curtain::Double
    }
    pub fn name(self) -> &'static str {
        match self {
            Curtain::Double => "Two curtains",
            Curtain::SoilFace => "Single curtain, soil face",
            Curtain::Center => "Single curtain, centered",
        }
    }
}

/// Load class of ACI 318-19 5.3.1. The class chooses the load factor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoadKind {
    Dead,
    Live,
    RoofLive,
    Snow,
}

impl LoadKind {
    pub const ALL: [LoadKind; 4] = [
        LoadKind::Dead,
        LoadKind::Live,
        LoadKind::RoofLive,
        LoadKind::Snow,
    ];
    pub fn symbol(self) -> &'static str {
        match self {
            LoadKind::Dead => "D",
            LoadKind::Live => "L",
            LoadKind::RoofLive => "Lr",
            LoadKind::Snow => "S",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            LoadKind::Dead => "Dead",
            LoadKind::Live => "Live",
            LoadKind::RoofLive => "Roof live",
            LoadKind::Snow => "Snow",
        }
    }
    /// Stable id for select boxes.
    pub fn id(self) -> &'static str {
        match self {
            LoadKind::Dead => "dead",
            LoadKind::Live => "live",
            LoadKind::RoofLive => "roof-live",
            LoadKind::Snow => "snow",
        }
    }
    pub fn from_id(id: &str) -> Option<LoadKind> {
        LoadKind::ALL.into_iter().find(|k| k.id() == id)
    }
}

/// Where a load line acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoadPlace {
    /// Line load on top of the wall, plf, taken as concentric.
    WallTop,
    /// Uniform surcharge on the retained soil surface, psf.
    Backfill,
}

impl LoadPlace {
    pub const ALL: [LoadPlace; 2] = [LoadPlace::WallTop, LoadPlace::Backfill];
    pub fn unit(self) -> &'static str {
        match self {
            LoadPlace::WallTop => "plf",
            LoadPlace::Backfill => "psf",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            LoadPlace::WallTop => "Top of wall",
            LoadPlace::Backfill => "Backfill surcharge",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            LoadPlace::WallTop => "top",
            LoadPlace::Backfill => "backfill",
        }
    }
    pub fn from_id(id: &str) -> Option<LoadPlace> {
        LoadPlace::ALL.into_iter().find(|p| p.id() == id)
    }
}

/// One named load: "Main roof", "Second floor", "Snow".
///
/// `cases` empty keeps `kind` and `value`. A list is the load: each type in
/// the place's unit (plf on the wall, psf on the backfill), or converted
/// from `psf` with `width_ft`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadLine {
    pub title: String,
    pub kind: LoadKind,
    pub place: LoadPlace,
    /// plf on the wall top, psf on the backfill. Used when `cases` is empty.
    pub value: f64,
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
    pub cases: Vec<ses_calc::loads::CaseAmount>,
}

fn kind_of(id: &str) -> Option<LoadKind> {
    match id {
        "dead" => Some(LoadKind::Dead),
        "live" => Some(LoadKind::Live),
        "roof_live" | "roof-live" => Some(LoadKind::RoofLive),
        "snow" => Some(LoadKind::Snow),
        _ => None,
    }
}

impl LoadLine {
    pub fn new(title: &str, kind: LoadKind, place: LoadPlace, value: f64) -> LoadLine {
        LoadLine {
            title: title.into(),
            kind,
            place,
            value,
            source: String::new(),
            surface_id: String::new(),
            diaphragm_id: String::new(),
            line: String::new(),
            width_ft: 0.0,
            cases: Vec::new(),
        }
    }

    /// Each type this line adds, in the place's unit.
    pub fn contributions(&self) -> Vec<(LoadKind, f64)> {
        if self.cases.is_empty() {
            return vec![(self.kind, self.value)];
        }
        let unit = self.place.unit();
        let mut out = Vec::new();
        for c in &self.cases {
            let Some(kind) = kind_of(&c.load) else {
                continue;
            };
            let v = if c.unit.is_empty() || c.unit == unit {
                c.value
            } else {
                ses_calc::loads::in_unit(c.value, &c.unit, unit, self.width_ft, 0.0)
            };
            out.push((kind, v));
        }
        out
    }
}

/// Starting lines offered when a load is added. Only title, kind and place are preset.
pub fn load_presets() -> Vec<LoadLine> {
    use LoadKind::*;
    use LoadPlace::*;
    vec![
        LoadLine::new("Roof dead", Dead, WallTop, 0.0),
        LoadLine::new("Roof live", RoofLive, WallTop, 0.0),
        LoadLine::new("Snow", Snow, WallTop, 0.0),
        LoadLine::new("Floor dead", Dead, WallTop, 0.0),
        LoadLine::new("Floor live", Live, WallTop, 0.0),
        LoadLine::new("Wall above", Dead, WallTop, 0.0),
        LoadLine::new("Backfill surcharge", Live, Backfill, 0.0),
    ]
}

/// Load factors on each class for one combination.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Factors {
    pub d: f64,
    pub l: f64,
    pub lr: f64,
    pub s: f64,
}

impl Factors {
    pub const SERVICE: Factors = Factors {
        d: 1.0,
        l: 1.0,
        lr: 1.0,
        s: 1.0,
    };
    pub fn of(&self, kind: LoadKind) -> f64 {
        match kind {
            LoadKind::Dead => self.d,
            LoadKind::Live => self.l,
            LoadKind::RoofLive => self.lr,
            LoadKind::Snow => self.s,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "LoadsRepr")]
pub struct Loads {
    pub lines: Vec<LoadLine>,
}

/// Saved designs from before load lines held `{ dead, live, surcharge }`.
#[derive(Deserialize)]
#[serde(untagged)]
enum LoadsRepr {
    Lines {
        lines: Vec<LoadLine>,
    },
    Legacy {
        dead: f64,
        live: f64,
        surcharge: f64,
    },
}

impl From<LoadsRepr> for Loads {
    fn from(r: LoadsRepr) -> Loads {
        match r {
            LoadsRepr::Lines { lines } => Loads { lines },
            LoadsRepr::Legacy {
                dead,
                live,
                surcharge,
            } => Loads::legacy(dead, live, surcharge),
        }
    }
}

impl Loads {
    /// The three loads of the original single-entry form.
    pub fn legacy(dead: f64, live: f64, surcharge: f64) -> Loads {
        Loads {
            lines: vec![
                LoadLine::new(
                    "Dead load on top of wall",
                    LoadKind::Dead,
                    LoadPlace::WallTop,
                    dead,
                ),
                LoadLine::new(
                    "Live load on top of wall",
                    LoadKind::Live,
                    LoadPlace::WallTop,
                    live,
                ),
                LoadLine::new(
                    "Live surcharge on backfill",
                    LoadKind::Live,
                    LoadPlace::Backfill,
                    surcharge,
                ),
            ],
        }
    }
    /// The lines as they are drawn and listed: one entry per load type, its
    /// amount in `value`. A line keeps its amounts in `cases`, and `kind`
    /// and `value` only speak for a line without them. A line with nothing
    /// entered stays as one zero entry.
    pub fn entries(&self) -> Vec<LoadLine> {
        let entry = |l: &LoadLine, (kind, value): (LoadKind, f64)| LoadLine {
            kind,
            value,
            cases: Vec::new(),
            ..l.clone()
        };
        let mut out = Vec::new();
        for l in &self.lines {
            let all = l.contributions();
            let before = out.len();
            out.extend(all.iter().filter(|(_, v)| *v != 0.0).map(|c| entry(l, *c)));
            if out.len() == before {
                out.push(entry(l, (all.first().map_or(l.kind, |c| c.0), 0.0)));
            }
        }
        out
    }

    pub fn total(&self, place: LoadPlace, kind: LoadKind) -> f64 {
        self.lines
            .iter()
            .filter(|l| l.place == place)
            .flat_map(|l| l.contributions())
            .filter(|(k, _)| *k == kind)
            .map(|(_, v)| v)
            .sum()
    }
    /// Σ factor × value at one place.
    pub fn factored(&self, place: LoadPlace, f: &Factors) -> f64 {
        LoadKind::ALL
            .iter()
            .map(|&k| f.of(k) * self.total(place, k))
            .sum()
    }
    pub fn has(&self, kind: LoadKind) -> bool {
        self.lines
            .iter()
            .any(|l| l.contributions().iter().any(|(k, v)| *k == kind && *v != 0.0))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Footing {
    /// Width, ft.
    pub width: f64,
    /// Thickness, in.
    pub thickness: f64,
    /// Projection beyond the soil face of the wall, in.
    pub heel: f64,
    /// Transverse bottom bars.
    pub bars: Layer,
    /// Clear cover to bottom bars, in.
    pub cover: f64,
    /// Number of longitudinal bars (detailing only).
    pub long_count: u32,
    pub long_bar: Bar,
    /// true: backfill and surcharge over the soil-side projection are applied as
    /// footing load and bearing is compared on a gross basis (conservative).
    /// false: they are treated as overburden and q_a is taken as a net value.
    #[serde(default)]
    pub gross_bearing: bool,
    /// Interior slab-on-grade thickness, in. (drawn; it provides the sliding restraint).
    pub slab: f64,
    /// Top transverse bars (heel of a cantilever wall). Not used by the propped wall.
    #[serde(default = "default_top_bars")]
    pub top_bars: Layer,
    /// Clear cover to the top bars, in.
    #[serde(default = "default_top_cover")]
    pub top_cover: f64,
}

fn default_top_bars() -> Layer {
    Layer {
        bar: Bar::N5,
        spacing: 12.0,
    }
}
fn default_top_cover() -> f64 {
    2.0
}

/// What the designer is allowed to choose. Not used by the analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignBrief {
    /// Wall thickness to keep, in. None lets the designer choose.
    pub thickness: Option<f64>,
    /// Largest bar the designer may use.
    pub max_bar: Bar,
    /// Reinforcement the engineer fixes for a what-if. The designer sizes
    /// everything else around it and every check runs against it.
    #[serde(default, skip_serializing_if = "BarOverrides::is_empty")]
    pub overrides: BarOverrides,
    /// Stem curtain layout to keep (cantilever only). None: one curtain at
    /// the soil face, or two curtains when no single-curtain stem passes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curtain: Option<Curtain>,
    /// Let the designer try every curtain layout and keep the cheapest that
    /// passes (ignores `curtain`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub curtain_cheapest: bool,
    /// Compare the wall with Utah's empirical foundation wall table (IBC
    /// 1807.1.6.4 as amended by Utah Code 15A-3-108). It changes no check.
    #[serde(default)]
    pub utah_table: bool,
}

impl Default for DesignBrief {
    fn default() -> Self {
        DesignBrief {
            thickness: None,
            max_bar: Bar::N9,
            overrides: BarOverrides::default(),
            curtain: None,
            curtain_cheapest: false,
            utah_table: false,
        }
    }
}

/// A bar layer the engineer may fix in part: the size, the spacing, or both.
/// A part left as None is chosen by the designer.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct LayerOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar: Option<Bar>,
    /// Centre-to-centre spacing, in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
}

impl LayerOverride {
    pub fn is_empty(&self) -> bool {
        self.bar.is_none() && self.spacing.is_none()
    }

    /// Both parts fixed: the whole layer.
    pub fn layer(&self) -> Option<Layer> {
        Some(Layer {
            bar: self.bar?,
            spacing: self.spacing?,
        })
    }

    /// True when `l` agrees with every part that is fixed.
    pub fn admits(&self, l: &Layer) -> bool {
        self.bar.is_none_or(|b| b == l.bar)
            && self.spacing.is_none_or(|s| (s - l.spacing).abs() < 1e-9)
    }

    /// Short text for the summary: "#6 @ 12 in.", "#6 (spacing by designer)".
    pub fn label(&self) -> String {
        match (self.bar, self.spacing) {
            (Some(b), Some(s)) => format!("{} @ {} in.", b.label(), crate::rebar::trim(s)),
            (Some(b), None) => format!("{} bars (spacing by the designer)", b.label()),
            (None, Some(s)) => format!(
                "bars @ {} in. (size by the designer)",
                crate::rebar::trim(s)
            ),
            (None, None) => "designer".into(),
        }
    }
}

/// Reinforcement fixed by the engineer, layer by layer. Empty by default:
/// the designer chooses every bar.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BarOverrides {
    /// Stem vertical bars at the soil face (the cantilever's main bars).
    #[serde(default, skip_serializing_if = "LayerOverride::is_empty")]
    pub stem_soil: LayerOverride,
    /// Stem vertical bars at the interior face of a propped wall, or the
    /// exposed face of a cantilever.
    #[serde(default, skip_serializing_if = "LayerOverride::is_empty")]
    pub stem_front: LayerOverride,
    /// Horizontal bars, each face.
    #[serde(default, skip_serializing_if = "LayerOverride::is_empty")]
    pub horiz: LayerOverride,
    /// Footing bottom transverse bars.
    #[serde(default, skip_serializing_if = "LayerOverride::is_empty")]
    pub footing_bottom: LayerOverride,
    /// Footing top transverse bars (cantilever heel).
    #[serde(default, skip_serializing_if = "LayerOverride::is_empty")]
    pub footing_top: LayerOverride,
    /// Footing longitudinal bars: size and count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_bar: Option<Bar>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_count: Option<u32>,
}

impl BarOverrides {
    pub fn is_empty(&self) -> bool {
        self.stem_soil.is_empty()
            && self.stem_front.is_empty()
            && self.horiz.is_empty()
            && self.footing_bottom.is_empty()
            && self.footing_top.is_empty()
            && self.long_bar.is_none()
            && self.long_count.is_none()
    }

    /// The fixed layers in words, for the status line and the report:
    /// "soil face #6 @ 12 in.; footing bottom #5 bars (spacing by the designer)".
    pub fn describe(&self, kind: WallType) -> String {
        let front = match kind {
            WallType::Propped => "interior face",
            WallType::Cantilever => "exposed face",
        };
        let mut parts: Vec<String> = [
            ("stem soil face", &self.stem_soil),
            (front, &self.stem_front),
            ("horizontal", &self.horiz),
            ("footing bottom", &self.footing_bottom),
            ("footing top", &self.footing_top),
        ]
        .into_iter()
        .filter(|(_, o)| !o.is_empty())
        .map(|(name, o)| format!("{name} {}", o.label()))
        .collect();
        match (self.long_count, self.long_bar) {
            (None, None) => {}
            (n, b) => parts.push(format!(
                "footing longitudinal {} {}",
                n.map(|n| n.to_string())
                    .unwrap_or_else(|| "(count by the designer)".into()),
                b.map(|b| b.label()).unwrap_or_else(|| "bars".into())
            )),
        }
        parts.join("; ")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Meta {
    pub project: String,
    pub engineer: String,
    pub date: String,
    pub sheet: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Inputs {
    /// Structural system. Older saved designs are propped walls.
    #[serde(default)]
    pub kind: WallType,
    /// Cantilever-only options.
    #[serde(default)]
    pub cant: Cantilever,
    pub meta: Meta,
    pub wall: Wall,
    pub soil: Soil,
    pub loads: Loads,
    pub footing: Footing,
    /// Designer options. Defaults so designs saved before it existed load unchanged.
    #[serde(default)]
    pub design: DesignBrief,
    /// ASCE 7 edition key of the load combinations (`asce-7-22`): the
    /// project's. Empty means the SES default.
    #[serde(default)]
    pub asce7: String,
    /// The engineer's own values in place of the calculator's (ADR 0138).
    #[serde(default, skip_serializing_if = "crate::own::is_blank")]
    pub own: crate::own::OwnValues,
}

/// The thickness a new foundation wall starts at, in.
pub const FOUNDATION_WALL_THICKNESS: f64 = 8.0;

impl Default for Inputs {
    /// The 12 in. x 18 ft basement wall from the project sketch.
    fn default() -> Self {
        Inputs {
            kind: WallType::Propped,
            cant: Cantilever::default(),
            meta: Meta {
                project: "12 in. basement retaining wall".into(),
                engineer: String::new(),
                date: String::new(),
                sheet: "S-1".into(),
            },
            wall: Wall {
                height: 18.0,
                thickness: 12.0,
                backfill: 18.0,
                fc: 4000.0,
                fy: 60000.0,
                gamma_c: 150.0,
                vert_inside: Layer {
                    bar: Bar::N7,
                    spacing: 6.0,
                },
                cover_inside: 1.5,
                vert_outside: Layer {
                    bar: Bar::N5,
                    spacing: 12.0,
                },
                cover_outside: 2.0,
                horiz: Layer {
                    bar: Bar::N5,
                    spacing: 12.0,
                },
                base_bars: None,
                base: BaseFixity::Pinned,
                curtain: Curtain::Double,
            },
            soil: Soil {
                preset: "silty-sand".into(),
                description: "Silty sand (SM)".into(),
                gamma: 120.0,
                phi: 30.0,
                cohesion: 0.0,
                q_allow: 2000.0,
                lateral: LateralMode::AtRest,
                efp: 60.0,
                report: String::new(),
                sources: None,
                seismic: SeismicMethod::None,
                kh: 0.0,
                seismic_coef: 0.0,
                seismic_psf: 0.0,
                inertia: false,
                ibc_class: default_ibc_class(),
                flexible_top: false,
            },
            loads: Loads::legacy(516.0, 480.0, 40.0),
            footing: Footing {
                width: 3.0,
                thickness: 12.0,
                heel: 12.0,
                bars: Layer {
                    bar: Bar::N5,
                    spacing: 12.0,
                },
                cover: 3.0,
                long_count: 3,
                long_bar: Bar::N5,
                gross_bearing: false,
                slab: 4.0,
                top_bars: default_top_bars(),
                top_cover: default_top_cover(),
            },
            design: DesignBrief::default(),
            asce7: String::new(),
            own: Default::default(),
        }
    }
}

impl Inputs {
    /// Does IBC 1610.1 let this propped wall take active pressure: a flexible
    /// diaphragm at the top and no more than 8 ft below grade?
    pub fn active_allowed(&self) -> bool {
        self.kind == WallType::Propped && self.soil.flexible_top && self.wall.backfill <= FLEXIBLE_TOP_MAX + 1e-9
    }

    /// Which column of IBC Table 1610.1 the wall takes: true for active.
    pub fn table_active(&self) -> bool {
        self.kind == WallType::Cantilever || self.active_allowed()
    }

    /// Lateral soil load of IBC Table 1610.1 for the backfill class, psf per
    /// ft of depth. `None` when the class is not in the table.
    pub fn table_pcf(&self) -> Option<f64> {
        // The project's edition; both print the same table.
        let key = if self.asce7 == "asce-7-16" { "ibc-2021" } else { "ibc-2024" };
        let column = if self.table_active() { "active" } else { "at_rest" };
        ses_codes::catalog()
            .edition_by_key(key)?
            .provision("Table 1610.1")?
            .lookups
            .first()?
            .value(&[self.soil.ibc_class.as_str()], column)
    }

    /// The lateral pressure where it is given as a fluid weight, pcf: the
    /// report's, or the IBC table's.
    pub(crate) fn fluid_pcf(&self) -> f64 {
        match self.soil.lateral {
            LateralMode::IbcTable => self.table_pcf().unwrap_or(0.0),
            _ => self.soil.efp,
        }
    }

    /// D + L + the larger of Lr and S at one place: roof live and snow are
    /// alternatives, never added together. Snow takes the service factor of
    /// the edition (0.7 in ASCE 7-22, where snow is at strength level).
    pub fn service(&self, place: LoadPlace) -> f64 {
        let t = |k| self.loads.total(place, k);
        t(LoadKind::Dead) + t(LoadKind::Live) + t(LoadKind::RoofLive).max(crate::own::service_snow(self) * t(LoadKind::Snow))
    }

    /// Switch the wall type and the defaults that go with it: a propped wall
    /// cannot yield (at-rest pressure) and is checked on a net bearing basis
    /// (q_a from a report is net; the soil over the projection is overburden);
    /// a cantilever yields (active) and counts the soil on its heel (gross).
    pub fn set_kind(&mut self, kind: WallType) {
        if self.kind == kind {
            return;
        }
        self.kind = kind;
        match (kind, self.soil.lateral) {
            (WallType::Cantilever, LateralMode::AtRest) => self.soil.lateral = LateralMode::Active,
            (WallType::Propped, LateralMode::Active) => self.soil.lateral = LateralMode::AtRest,
            _ => {}
        }
        self.footing.gross_bearing = kind == WallType::Cantilever;
    }

    /// The same criteria with the stem and footing set to the designer's
    /// sizes, so a new sheet or an example passes as entered. Unchanged when
    /// the designer finds nothing.
    pub fn with_optimized_sizes(mut self) -> Inputs {
        let s = crate::design::optimize(&self);
        if s.ok {
            self.adopt_sizes(&s.inputs);
        }
        self
    }

    /// Take the stem thickness, footing size and curtain layout of `designed`
    /// (the designer's wall), keeping every criterion and bar choice.
    pub fn adopt_sizes(&mut self, designed: &Inputs) {
        self.wall.thickness = designed.wall.thickness;
        self.wall.curtain = designed.wall.curtain;
        self.footing.width = designed.footing.width;
        self.footing.thickness = designed.footing.thickness;
        self.footing.heel = designed.footing.heel;
    }

    /// Where a new sheet starts: a house foundation wall 4 ft high with soil
    /// to its top, 8 in. thick so the framing above sits on it easily (aj,
    /// 2026-12-23). It stands free, the harder case; held at the top by a slab
    /// or a floor, it needs less footing.
    pub fn foundation_example() -> Inputs {
        let mut i = Inputs::default();
        i.set_kind(WallType::Cantilever);
        i.meta.project = "Foundation wall".into();
        i.wall.height = 4.0;
        i.wall.backfill = 4.0;
        i.wall.thickness = FOUNDATION_WALL_THICKNESS;
        i.wall.fc = 3000.0;
        i.wall.cover_inside = 1.5;
        i.wall.cover_outside = 1.5;
        i.wall.curtain = Curtain::Center;
        i.design.curtain = Some(Curtain::Center);
        i.soil.lateral = LateralMode::IbcTable;
        i.soil.q_allow = 1500.0;
        i.cant.toe_soil = 0.5;
        i.loads = Loads {
            lines: vec![
                LoadLine::new("Yard surcharge", LoadKind::Live, LoadPlace::Backfill, 40.0),
                LoadLine::new("Roof and floor", LoadKind::Dead, LoadPlace::WallTop, 594.0),
                LoadLine::new("Floor", LoadKind::Live, LoadPlace::WallTop, 480.0),
            ],
        };
        i
    }

    /// The same wall buried on both sides, as a stem wall under a slab on
    /// grade: soil to 6 in. below the top on each side.
    pub fn both_sides_example() -> Inputs {
        let mut i = Inputs::foundation_example();
        i.meta.project = "Foundation wall, soil on both sides".into();
        i.wall.backfill = 3.5;
        i.cant.toe_soil = 3.5;
        i.cant.both_sides = true;
        i
    }

    /// A house basement wall 8 ft high and 8 in. thick, held at the top by
    /// the floor and at the base by the slab.
    pub fn house_basement_example() -> Inputs {
        let mut i = Inputs::foundation_example();
        i.set_kind(WallType::Propped);
        i.meta.project = "House basement wall".into();
        i.wall.height = 8.0;
        i.wall.backfill = 7.5;
        i
    }

    /// A 12 ft cantilever retaining wall in silty sand with level backfill and
    /// a 100 psf live surcharge.
    pub fn cantilever_example() -> Inputs {
        let mut i = Inputs::default();
        i.kind = WallType::Cantilever;
        i.meta.project = "Cantilever retaining wall".into();
        i.wall.height = 12.0;
        i.wall.backfill = 12.0;
        i.wall.base = BaseFixity::Fixed;
        i.wall.cover_inside = 2.0;
        i.wall.cover_outside = 2.0;
        i.soil.lateral = LateralMode::Active;
        i.loads = Loads {
            lines: vec![LoadLine::new(
                "Backfill surcharge",
                LoadKind::Live,
                LoadPlace::Backfill,
                100.0,
            )],
        };
        i.footing.width = 8.0;
        i.footing.thickness = 14.0;
        i.footing.heel = 60.0;
        i.footing.gross_bearing = true;
        i
    }

    /// A basement wall open to the floor or roof above: a cantilever stem with
    /// the basement slab against it at the base, and the out-of-plane wind and
    /// seismic reaction of the wall above at its top.
    pub fn basement_open_example() -> Inputs {
        let mut i = Inputs::cantilever_example();
        i.meta.project = "Basement wall open to the floor above".into();
        i.wall.height = 10.0;
        i.wall.backfill = 9.0;
        i.cant.toe_soil = 0.0;
        i.cant.slab = true;
        i.cant.wind_top = 250.0;
        i.cant.seismic_top = 150.0;
        i.footing.slab = 4.0;
        i
    }
}
