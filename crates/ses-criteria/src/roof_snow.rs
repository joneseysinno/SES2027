//! Roof snow on the building (ASCE 7 Ch. 7 beyond the flat-roof value):
//! sloped roof snow ps on every roof, unbalanced snow on gable and hip
//! roofs, drifts and sliding snow at each roof step, and windward drifts at
//! parapets. Every number comes from a formula or table of the adopted
//! edition in the code library ([`Frame::eval`]); this module only decides
//! which case applies and draws the snow at its depth on a section.
//!
//! The roofs (ADR 0073) are the engineer's [`SnowRoof`]s, typed on the
//! sheet, plus every roof on Building sizes that no typed roof follows. A
//! typed roof may follow a drawn building part: what it leaves blank
//! (slope, shape, eave to ridge, overhang) is read from the drawing, so as
//! the drawing gets better the typed numbers can be cleared one by one.
//! What only the roof knows (thermal condition and R-value, exposure,
//! surface) is typed. Each roof gets its own Ce, Ct, pf, Cs and ps.
//!
//! Drawings show snow as depth (load / γ) on the building section, so the
//! picture is the snow profile the loads describe.

use serde::{Deserialize, Serialize};
use ses_calc::sketch::{Fill, Item, Sketch, Stroke, View};

use crate::frame::{Cite, Cited, Frame};
use crate::geometry::{Axis, Block, RoofForm, Side, Step, steps};
use crate::sheet::{SheetLine, SheetPod};
use crate::site::DesignCriteria;

const F: &str = "ASCE 7";

/// Slope limits of unbalanced snow on hip and gable roofs: 1/2 on 12 to
/// 7 on 12 (7.6.1), deg.
const UNBALANCED_MIN_DEG: f64 = 2.38;
const UNBALANCED_MAX_DEG: f64 = 30.2;
/// Narrow-roof case of 7.6.1: eave to ridge at most 20 ft.
const NARROW_W_FT: f64 = 20.0;
/// The low-slope minimum pm applies below 15 deg (7.3.3).
const LOW_SLOPE_DEG: f64 = 15.0;
/// Sliding snow: upper roof steeper than 2 on 12 (non-slippery), deg.
const SLIDING_MIN_DEG: f64 = 9.46;
/// Sliding snow off a slippery roof: steeper than 1/4 on 12 (7.9), deg.
const SLIDING_MIN_SLIPPERY_DEG: f64 = 1.19;
/// Sliding snow is spread over 15 ft from the upper eave (7.9).
const SLIDING_WIDTH_FT: f64 = 15.0;
/// Drifts need not be considered where hc/hb < 0.2 (7.7.1).
const HC_HB_MIN: f64 = 0.2;
/// A typed roof that names no size: eave to ridge, ft (drawing only).
const TYPED_W_FT: f64 = 15.0;

/// What keeps a roof warm or cold: the rows of ASCE 7 Table 7.3-2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thermal {
    /// The sheet's Ct (Roof factors), for every roof that names none.
    #[default]
    Building,
    /// Heated structure. ASCE 7-22 reads Ct from the roof R-value and pg.
    Heated,
    /// Kept just above freezing, or a cold ventilated roof.
    ColdVentilated,
    /// Unheated or open-air structure.
    Unheated,
    Freezer,
    /// Continuously heated greenhouse.
    Greenhouse,
}

impl Thermal {
    pub const ALL: [Thermal; 6] =
        [Thermal::Building, Thermal::Heated, Thermal::ColdVentilated, Thermal::Unheated, Thermal::Freezer, Thermal::Greenhouse];

    pub fn id(self) -> &'static str {
        match self {
            Thermal::Building => "building",
            Thermal::Heated => "heated",
            Thermal::ColdVentilated => "cold_ventilated",
            Thermal::Unheated => "unheated",
            Thermal::Freezer => "freezer",
            Thermal::Greenhouse => "greenhouse",
        }
    }

    pub fn from_id(s: &str) -> Self {
        Self::ALL.into_iter().find(|t| t.id() == s).unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Thermal::Building => "Same as the sheet's Ct",
            Thermal::Heated => "Heated building",
            Thermal::ColdVentilated => "Cold ventilated, or kept just above freezing",
            Thermal::Unheated => "Unheated or open-air",
            Thermal::Freezer => "Freezer building",
            Thermal::Greenhouse => "Heated greenhouse",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Thermal::Building => "Use the thermal factor Ct typed under Roof factors.",
            Thermal::Heated => "Heat from inside melts the snow from below. ASCE 7-16: Ct = 1.0. ASCE 7-22: Ct from the roof R-value and pg (1.0 to 1.2); better insulated roofs are colder and keep more snow.",
            Thermal::ColdVentilated => "Ventilated attic or roof with the insulation below the vent space, or a building kept just above freezing. ASCE 7-16: Ct = 1.1 (R over 25 below the vent space). ASCE 7-22: 1.2.",
            Thermal::Unheated => "Garages, barns, carports, porches and open structures: Ct = 1.2.",
            Thermal::Freezer => "Freezer building: Ct = 1.3.",
            Thermal::Greenhouse => "Continuously heated greenhouse with a roof R under 2.0: Ct = 0.85.",
        }
    }

    /// Its row in Table 7.3-2.
    fn row(self) -> Option<&'static str> {
        match self {
            Thermal::Building => None,
            Thermal::Heated => Some("heated"),
            Thermal::ColdVentilated => Some("cold_ventilated_or_just_above_freezing"),
            Thermal::Unheated => Some("unheated_or_open"),
            Thermal::Freezer => Some("freezer"),
            Thermal::Greenhouse => Some("greenhouse_heated"),
        }
    }
}

/// How exposed the roof is to wind: the columns of ASCE 7 Table 7.3-1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoofExposure {
    /// The sheet's Ce (Roof factors).
    #[default]
    Building,
    Fully,
    Partially,
    Sheltered,
}

impl RoofExposure {
    pub const ALL: [RoofExposure; 4] = [RoofExposure::Building, RoofExposure::Fully, RoofExposure::Partially, RoofExposure::Sheltered];

    pub fn id(self) -> &'static str {
        match self {
            RoofExposure::Building => "building",
            RoofExposure::Fully => "fully",
            RoofExposure::Partially => "partially",
            RoofExposure::Sheltered => "sheltered",
        }
    }

    pub fn from_id(s: &str) -> Self {
        Self::ALL.into_iter().find(|t| t.id() == s).unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            RoofExposure::Building => "Same as the sheet's Ce",
            RoofExposure::Fully => "Fully exposed",
            RoofExposure::Partially => "Partially exposed",
            RoofExposure::Sheltered => "Sheltered",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            RoofExposure::Building => "Use the exposure factor Ce typed under Roof factors.",
            RoofExposure::Fully => "Nothing higher than the roof shelters it: wind scours the snow off. Ce read from Table 7.3-1 for the site's terrain (wind exposure B, C or D).",
            RoofExposure::Partially => "The usual case: some shelter from terrain, trees or buildings, but neither fully exposed nor sheltered.",
            RoofExposure::Sheltered => "Tight among conifers or taller buildings: wind cannot move the snow. Largest Ce.",
        }
    }
}

/// Roof surface for the slope factor (ASCE 7 7.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoofSurface {
    /// Shingles, shakes, granular membranes, or anything that stops the
    /// snow sliding off (snow guards, vents, a wall below the eave).
    #[default]
    NonSlippery,
    /// Metal, slate, glass, smooth membranes, with nothing to stop the
    /// snow sliding off the eaves.
    Slippery,
}

impl RoofSurface {
    pub const ALL: [RoofSurface; 2] = [RoofSurface::NonSlippery, RoofSurface::Slippery];

    pub fn id(self) -> &'static str {
        match self {
            RoofSurface::NonSlippery => "non_slippery",
            RoofSurface::Slippery => "slippery",
        }
    }

    pub fn from_id(s: &str) -> Self {
        Self::ALL.into_iter().find(|t| t.id() == s).unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            RoofSurface::NonSlippery => "Not slippery, or obstructed",
            RoofSurface::Slippery => "Slippery and unobstructed",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            RoofSurface::NonSlippery => "Asphalt or wood shingles, shakes, membranes with aggregate or mineral granules; or any roof with snow guards, vents or other things that stop the snow sliding off the eaves. Solid line of Fig. 7.4-1.",
            RoofSurface::Slippery => "Metal, slate, glass, and smooth bituminous, rubber or plastic membranes, with room below the eaves for the snow to slide off. Dashed line of Fig. 7.4-1: Cs drops from a lower slope. ASCE 7-16 warm roofs need R of at least 30 (20 if ventilated); ASCE 7-22 gives no reduction at Ct of 1.1 or less.",
        }
    }
}

/// What carries the roof from eave to ridge. It decides the unbalanced case
/// of a narrow roof (7.6.1): the uniform leeward load is only for simply
/// supported prismatic members from ridge to eave.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoofMembers {
    /// Not said: a narrow roof shows both cases.
    #[default]
    NotSaid,
    /// Rafters from a ridge beam or ridge board to the wall.
    Rafters,
    /// Trusses, or any other framing that is not a simple ridge-to-eave span.
    Trusses,
}

impl RoofMembers {
    pub const ALL: [RoofMembers; 3] = [RoofMembers::NotSaid, RoofMembers::Rafters, RoofMembers::Trusses];

    pub fn id(self) -> &'static str {
        match self {
            RoofMembers::NotSaid => "not_said",
            RoofMembers::Rafters => "rafters",
            RoofMembers::Trusses => "trusses",
        }
    }

    pub fn from_id(s: &str) -> Self {
        Self::ALL.into_iter().find(|t| t.id() == s).unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            RoofMembers::NotSaid => "Not decided yet",
            RoofMembers::Rafters => "Rafters, ridge to eave",
            RoofMembers::Trusses => "Trusses",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            RoofMembers::NotSaid => "A roof with 20 ft or less from eave to ridge shows both unbalanced cases until you choose.",
            RoofMembers::Rafters => "Simply supported rafters of one size from the ridge to the eave. With 20 ft or less from eave to ridge, the leeward side takes one uniform load and the windward side none.",
            RoofMembers::Trusses => "Trusses are not simple ridge-to-eave spans, so the drift-shaped case applies at any width: 0.3 ps windward, and ps plus a surcharge beside the ridge leeward.",
        }
    }
}

/// One roof as the engineer typed it (ADR 0073). Blank numbers are read
/// from the building part it follows, or take a plain default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnowRoof {
    /// Stable id (`r1`); the roof's values are `roof/{id}/...`.
    pub id: String,
    pub name: String,
    /// The building part (a block id) this roof follows.
    #[serde(default)]
    pub part: Option<String>,
    #[serde(default)]
    pub shape: Option<RoofForm>,
    /// Rise in 12.
    #[serde(default)]
    pub pitch: Option<f64>,
    /// Horizontal eave to ridge (W in 7.6.1), ft.
    #[serde(default)]
    pub eave_to_ridge_ft: Option<f64>,
    /// Eave overhang past the wall, horizontal, ft.
    #[serde(default)]
    pub overhang_ft: Option<f64>,
    #[serde(default)]
    pub thermal: Thermal,
    /// Thermal resistance of the roof, ft² h °F/Btu.
    #[serde(default)]
    pub r_value: Option<f64>,
    #[serde(default)]
    pub ventilated: bool,
    #[serde(default)]
    pub exposure: RoofExposure,
    #[serde(default)]
    pub surface: RoofSurface,
    #[serde(default)]
    pub members: RoofMembers,
    /// Typed thermal factor; wins over `thermal`.
    #[serde(default)]
    pub ct: Option<f64>,
    /// Typed exposure factor; wins over `exposure`.
    #[serde(default)]
    pub ce: Option<f64>,
}

impl SnowRoof {
    /// A new typed roof: a 6 on 12 gable, 15 ft eave to ridge.
    pub fn new(id: &str, name: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            part: None,
            shape: Some(RoofForm::Gable),
            pitch: Some(6.0),
            eave_to_ridge_ft: Some(TYPED_W_FT),
            overhang_ft: None,
            thermal: Thermal::Building,
            r_value: None,
            ventilated: false,
            exposure: RoofExposure::Building,
            surface: RoofSurface::NonSlippery,
            members: RoofMembers::NotSaid,
            ct: None,
            ce: None,
        }
    }

    /// A roof that follows building part `b`, every number from the drawing.
    pub fn following(b: &Block) -> Self {
        Self {
            part: Some(b.id.clone()),
            shape: None,
            pitch: None,
            eave_to_ridge_ft: None,
            ..Self::new(&b.id, &b.name)
        }
    }

    /// Follow drawn part `now` (none: every number typed here), where it
    /// followed `was`. A number nobody typed does not outlive the change: a
    /// new roof's starting shape and size give way to the drawing's, and a
    /// roof that stops following keeps the drawing's numbers as its own, so
    /// neither turns into the 6 on 12 gable of [`SnowRoof::new`].
    pub fn follow(&mut self, now: Option<&Block>, was: Option<&Block>) {
        match (now, was) {
            (Some(b), None) => {
                let start = Self::new(&self.id, &self.name);
                if self.shape == start.shape {
                    self.shape = None;
                }
                if self.pitch == start.pitch {
                    self.pitch = None;
                }
                if self.eave_to_ridge_ft == start.eave_to_ridge_ft {
                    self.eave_to_ridge_ft = None;
                }
                // "Roof 2", as the sheet named it.
                if self.name.strip_prefix("Roof ").is_some_and(|n| n.parse::<u32>().is_ok()) {
                    self.name = b.name.clone();
                }
            }
            (None, Some(b)) => {
                self.shape = self.shape.or(Some(b.roof));
                self.pitch = self.pitch.or(Some(b.pitch));
                self.eave_to_ridge_ft = self.eave_to_ridge_ft.or(Some(b.run_ft()).filter(|w| *w > 0.0));
                self.overhang_ft = self.overhang_ft.or(Some(b.eave_overhang()).filter(|o| *o > 0.0));
            }
            _ => {}
        }
        self.part = now.map(|b| b.id.clone());
    }

    /// The next free id `r{n}` among `roofs`.
    pub fn next_id(roofs: &[SnowRoof]) -> String {
        (1..).map(|n| format!("r{n}")).find(|id| roofs.iter().all(|r| &r.id != id)).unwrap_or_default()
    }
}

/// The roofs the sheet loads: the typed roofs, then each drawn roof no
/// typed roof follows. A drawn roof's block is the drawing; a typed roof's
/// is made from its numbers (and its part's, where blank).
pub fn roofs_of(c: &DesignCriteria) -> Vec<(SnowRoof, Block)> {
    let blocks = &c.building.blocks;
    let mut out: Vec<(SnowRoof, Block)> = c
        .roofs
        .iter()
        .map(|r| {
            let part = r.part.as_deref().and_then(|p| blocks.iter().find(|b| b.id == p));
            (r.clone(), block_of(r, part))
        })
        .collect();
    for b in blocks {
        if !c.roofs.iter().any(|r| r.part.as_deref() == Some(b.id.as_str())) && !c.roofs.iter().any(|r| r.id == b.id) {
            out.push((SnowRoof::following(b), b.clone()));
        }
    }
    out
}

/// The block a roof is drawn and loaded as: its part, with the roof's
/// typed numbers over it, or a block made from the numbers alone.
fn block_of(r: &SnowRoof, part: Option<&Block>) -> Block {
    let mut b = match part {
        Some(p) => Block { id: r.id.clone(), name: r.name.clone(), ..p.clone() },
        None => Block {
            roof: RoofForm::Gable,
            pitch: 6.0,
            ridge: Axis::X,
            length: 40.0,
            width: 2.0 * TYPED_W_FT,
            eave_ft: 10.0,
            ..Block::new(&r.id, &r.name)
        },
    };
    if let Some(s) = r.shape {
        b.roof = s;
    }
    if let Some(p) = r.pitch {
        b.pitch = p.max(0.0);
    }
    if let Some(w) = r.eave_to_ridge_ft.filter(|w| *w > 0.0) {
        let across = match b.roof {
            RoofForm::Gable | RoofForm::Hip => 2.0 * w,
            RoofForm::Mono | RoofForm::Flat => w,
        };
        match b.ridge {
            Axis::X => b.width = across,
            Axis::Y => b.length = across,
        }
    }
    if let Some(o) = r.overhang_ft {
        b.overhang = crate::parts::Overhangs::eave_rake(b.ridge, o.max(0.0), 0.0);
    }
    b
}

/// The sloped roof snow of one roof, as the sheet's headline shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoofPs {
    /// The roof's id; its values are `roof/{id}/...`.
    pub id: String,
    pub name: String,
    /// `typed`, `Building sizes: Main`, or `typed, follows Main`.
    pub from: String,
    pub shape: RoofForm,
    /// Rise in 12.
    pub pitch: f64,
    pub slope_deg: f64,
    pub ce: f64,
    pub ct: f64,
    pub slippery: bool,
    pub cs: f64,
    /// Flat roof snow of this roof (its own Ce and Ct), psf.
    pub pf: f64,
    /// Sloped roof snow ps = Cs pf, psf.
    pub ps: f64,
    /// Minimum snow (separate uniform case) where the slope is under 15°.
    #[serde(default)]
    pub pm: Option<f64>,
    /// The larger uniform load: ps, or pm where it applies, psf.
    pub uniform: f64,
}

/// One drift (leeward, windward or at a parapet).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Drift {
    pub lu: f64,
    /// Drift height before the clear-height limit, ft.
    pub hd: f64,
    /// Drift height used (at most hc), ft.
    pub height: f64,
    pub width: f64,
    /// Peak surcharge γ hd, psf.
    pub pd: f64,
}

/// Snow at one roof step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepSnow {
    pub step: Step,
    pub hb: f64,
    pub hc: f64,
    /// None where hc/hb < 0.2 or W2 is missing.
    pub leeward: Option<Drift>,
    pub windward: Option<Drift>,
    /// Sliding load that lands on the lower roof, plf and psf over
    /// `sliding_width`. A lower roof narrower than 15 ft takes its share of
    /// 0.4 pf W (7.9), the rest falls past it.
    pub sliding_plf: Option<f64>,
    pub sliding_psf: Option<f64>,
    pub sliding_width: f64,
}

impl StepSnow {
    /// The larger drift (by surcharge, then width).
    pub fn governing(&self) -> Option<(&'static str, &Drift)> {
        match (&self.leeward, &self.windward) {
            (Some(l), Some(w)) if w.pd > l.pd + 1e-9 || (w.pd >= l.pd - 1e-9 && w.width > l.width) => Some(("windward", w)),
            (Some(l), _) => Some(("leeward", l)),
            (None, Some(w)) => Some(("windward", w)),
            _ => None,
        }
    }
}

/// Roof snow of one roof.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockSnow {
    pub id: String,
    pub cs: f64,
    /// Flat roof snow of this roof, psf.
    pub pf: f64,
    /// Balanced (sloped) roof snow ps, psf.
    pub ps: f64,
    /// Low-slope minimum when it applies (a separate uniform case), psf.
    pub pm: Option<f64>,
    pub unbalanced: Option<Unbalanced>,
    /// The case a narrow roof takes if it is built of trusses, while the
    /// engineer has not said what it is built of.
    pub if_trusses: Option<Unbalanced>,
    pub parapet: Option<Drift>,
    /// Slippery and unobstructed, and the edition gives it a curve.
    pub slippery: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Unbalanced {
    /// Narrow roof (W at most 20 ft): leeward uniform `leeward`, windward 0.
    pub narrow: bool,
    pub windward: f64,
    pub leeward: f64,
    /// Rectangular leeward surcharge next to the ridge, psf, and its width.
    pub surcharge: f64,
    pub surcharge_width: f64,
    pub run: f64,
}

/// What the roof snow sheet adds to the flat-roof lines.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RoofSnow {
    /// ps of every roof, in the order of [`roofs_of`].
    pub roofs: Vec<RoofPs>,
    pub pods: Vec<SheetPod>,
    pub views: Vec<View>,
    pub notes: Vec<String>,
}

/// Building-wide numbers every roof starts from.
struct Ctx<'a> {
    c: &'a DesignCriteria,
    frame: &'a Frame<'a>,
    pg: f64,
    is: f64,
    w2: Option<f64>,
    gamma: Cited,
    /// The sheet's Ce and Ct (Roof factors).
    ce: f64,
    ct: f64,
    /// Typed flat roof snow for every roof.
    pf_entered: Option<f64>,
    pm: Option<f64>,
    pm_max: Option<f64>,
}

/// A number with where it came from.
#[derive(Debug, Clone)]
struct Got {
    value: f64,
    source: String,
    cite: Option<Cite>,
}

/// One roof's own factors.
struct RoofFactors {
    ce: Got,
    ct: Got,
    pf: Got,
    /// Slippery is used for Cs (the edition has a slippery line here).
    slippery: bool,
    notes: Vec<String>,
}

impl Ctx<'_> {
    fn eval(&self, out: &str, vars: &[(&str, f64)]) -> Option<Cited> {
        self.frame.eval(F, out, vars).ok()
    }

    fn cite(&self, loc: &str) -> Option<Cite> {
        self.frame.cite(F, loc)
    }

    /// Ct of `r`: typed, the sheet's, Table 7.3-2, or (ASCE 7-22 heated
    /// roofs) Table 7.3-3 by R-value and pg.
    fn ct(&self, r: &SnowRoof, notes: &mut Vec<String>) -> Got {
        if let Some(v) = r.ct.filter(|v| *v > 0.0) {
            return Got { value: v, source: "typed".into(), cite: self.cite("Table 7.3-2") };
        }
        let Some(row) = r.thermal.row() else {
            return Got { value: self.ct, source: "sheet's Ct".into(), cite: self.cite("Table 7.3-2") };
        };
        if r.thermal == Thermal::Heated
            && let Some((cite, table)) = self.frame.table(F, "Table 7.3-3")
        {
            let (v, how) = match r.r_value {
                Some(rv) => (interpolate_ct(table, rv, self.pg), format!("heated, R-{} at pg {} psf", fmt(rv), fmt(self.pg))),
                None => {
                    notes.push(format!("{}: enter the roof R-value; without it Ct is taken as 1.2 (the most insulated row).", r.name));
                    (1.2, "heated, R not entered: 1.2".into())
                }
            };
            return Got { value: v, source: how, cite: Some(cite) };
        }
        match self.frame.lookup(F, "Ct", &[row]) {
            Ok(c) => Got { value: c.value, source: r.thermal.label().to_lowercase(), cite: Some(c.cite) },
            Err(_) => Got { value: self.ct, source: "sheet's Ct (no table row)".into(), cite: self.cite("Table 7.3-2") },
        }
    }

    /// Ce of `r`: typed, the sheet's, or Table 7.3-1 for the site's
    /// terrain and the roof's exposure.
    fn ce(&self, r: &SnowRoof) -> Got {
        if let Some(v) = r.ce.filter(|v| *v > 0.0) {
            return Got { value: v, source: "typed".into(), cite: self.cite("Table 7.3-1") };
        }
        if r.exposure == RoofExposure::Building {
            return Got { value: self.ce, source: "sheet's Ce".into(), cite: self.cite("Table 7.3-1") };
        }
        let terrain = self.c.wind_site.wind_exposure.id();
        match self.frame.lookup(F, "Ce", &[terrain, r.exposure.id()]) {
            Ok(c) => Got {
                value: c.value,
                source: format!("exposure {terrain}, {}", r.exposure.label().to_lowercase()),
                cite: Some(c.cite),
            },
            Err(_) => Got { value: self.ce, source: "sheet's Ce (no table row)".into(), cite: self.cite("Table 7.3-1") },
        }
    }

    fn factors(&self, r: &SnowRoof) -> RoofFactors {
        let mut notes = Vec::new();
        let ce = self.ce(r);
        let ct = self.ct(r, &mut notes);
        let pf = match self.pf_entered {
            Some(v) => Got { value: v, source: "typed for every roof".into(), cite: self.cite("Eq. 7.3-1") },
            None => {
                let mut vars = vec![("Ce", ce.value), ("Ct", ct.value), ("Is", self.is), ("pg", self.pg)];
                if let Some(m) = self.pm_max {
                    vars.push(("pmmax", m));
                }
                match self.eval("pf", &vars) {
                    Some(c) => Got { value: c.value, source: format!("0.7 Ce Ct{} pg", if self.frame.inputs_of(F, "pf").iter().any(|v| v == "Is") { " Is" } else { "" }), cite: Some(c.cite) },
                    None => Got { value: 0.7 * ce.value * ct.value * self.is * self.pg, source: "0.7 Ce Ct pg".into(), cite: self.cite("7.3") },
                }
            }
        };
        let mut slippery = r.surface == RoofSurface::Slippery;
        if slippery {
            // Does the edition's curve give a slippery reduction here?
            let probe = |slip: f64| self.cs_at(45.0, ct.value, slip, r).map(|c| c.value);
            if probe(1.0) == probe(0.0) {
                slippery = false;
                notes.push(format!(
                    "{}: slippery gives no reduction here ({}, Ct {}{}), so the solid line is used.",
                    r.name,
                    self.frame.edition_id(F),
                    fmt(ct.value),
                    if self.frame.inputs_of(F, "Cs").iter().any(|v| v == "Rroof") { ", needs R of at least 30, or 20 ventilated" } else { "" }
                ));
            }
        }
        RoofFactors { ce, ct, pf, slippery, notes }
    }

    fn cs_at(&self, theta: f64, ct: f64, slip: f64, r: &SnowRoof) -> Option<Cited> {
        self.eval(
            "Cs",
            &[("theta", theta), ("Ct", ct), ("slip", slip), ("Rroof", r.r_value.unwrap_or(0.0)), ("vent", if r.ventilated { 1.0 } else { 0.0 })],
        )
    }

    /// Does the ice dam load apply to `r` (warm roof by the edition's
    /// rule)? Unknown R counts as warm.
    fn ice_dam_applies(&self, r: &SnowRoof, ct: f64) -> bool {
        self.eval("icedam", &[("Ct", ct), ("Rroof", r.r_value.unwrap_or(0.0)), ("vent", if r.ventilated { 1.0 } else { 0.0 })])
            .is_none_or(|c| c.value >= 0.5)
    }

    /// Drift height for fetch `lu`, or None when the edition needs W2 and
    /// it was not entered.
    fn hd(&self, lu: f64) -> Option<Cited> {
        let needs_w2 = self.frame.inputs_of(F, "hd").iter().any(|v| v == "W2");
        if needs_w2 && self.w2.is_none() {
            return None;
        }
        let w2 = self.w2.unwrap_or(0.0);
        self.eval("hd", &[("lu", lu), ("pg", self.pg), ("W2", w2), ("gamma", self.gamma.value)])
            .map(|c| Cited { value: c.value.max(0.0), ..c })
    }

    /// A drift of fetch `lu` against clear height `hc`; `windward` takes
    /// 0.75 hd and the windward width rule.
    fn drift(&self, lu: f64, hc: f64, windward: bool) -> Option<(Drift, Cite)> {
        let hd0 = self.hd(lu)?;
        let (hd, w) = if windward {
            let hdw = self.eval("hdw", &[("hd", hd0.value)])?.value;
            (hdw, self.eval("wdw", &[("hdw", hdw), ("hc", hc)])?.value)
        } else {
            (hd0.value, self.eval("wd", &[("hd", hd0.value), ("hc", hc)])?.value)
        };
        let height = self.eval("hdc", &[("hd", hd), ("hc", hc)])?.value;
        let pd = self.eval("pd", &[("gamma", self.gamma.value), ("hdc", height)])?.value;
        Some((Drift { lu, hd, height, width: w, pd }, hd0.cite))
    }

    /// The unbalanced case with a surcharge beside the ridge (7.6.1): every
    /// gable and hip but the narrow ones on simple rafters. `None` when the
    /// drift height needs W2 and there is none.
    fn drifted(&self, b: &Block, run: f64, ps: f64) -> Option<(Unbalanced, Cite)> {
        let hd = self.hd(run)?;
        let sr = 12.0 / b.pitch.max(0.01);
        let vars = [("hd", hd.value), ("gamma", self.gamma.value), ("Sr", sr), ("ps", ps)];
        let u = Unbalanced {
            narrow: false,
            windward: self.eval("pwu", &vars)?.value,
            leeward: ps,
            surcharge: self.eval("pus", &vars)?.value,
            surcharge_width: self.eval("wus", &vars)?.value.min(run),
            run,
        };
        Some((u, hd.cite))
    }

    fn block(&self, b: &Block, f: &RoofFactors, r: &SnowRoof) -> (BlockSnow, Option<Cite>, Option<Cite>) {
        let theta = b.slope_deg();
        let cs = self.cs_at(theta, f.ct.value, if f.slippery { 1.0 } else { 0.0 }, r);
        let cs_v = cs.as_ref().map_or(1.0, |c| c.value);
        let pf = f.pf.value;
        let ps = self.eval("ps", &[("Cs", cs_v), ("pf", pf)]).map_or(cs_v * pf, |c| c.value);
        let pm = if theta < LOW_SLOPE_DEG { self.pm } else { None };
        let mut hd_cite = None;
        let (mut unbalanced, mut if_trusses) = (None, None);
        if matches!(b.roof, RoofForm::Gable | RoofForm::Hip) && (UNBALANCED_MIN_DEG..=UNBALANCED_MAX_DEG).contains(&theta) {
            let run = b.run_ft();
            if run <= NARROW_W_FT && r.members != RoofMembers::Trusses {
                let lee = self.eval("pun", &[("Is", self.is), ("pg", self.pg)]).map_or(self.pg, |c| c.value);
                unbalanced = Some(Unbalanced { narrow: true, windward: 0.0, leeward: lee, surcharge: 0.0, surcharge_width: 0.0, run });
                if r.members == RoofMembers::NotSaid {
                    if_trusses = self.drifted(b, run, ps).map(|(u, _)| u);
                }
            } else if let Some((u, cite)) = self.drifted(b, run, ps) {
                hd_cite = Some(cite);
                unbalanced = Some(u);
            }
        }
        let parapet = (b.parapet_ft > 0.0 && theta < LOW_SLOPE_DEG)
            .then(|| {
                let hb = self.eval("hb", &[("ps", ps), ("gamma", self.gamma.value)])?.value;
                let hc = b.parapet_ft - hb;
                if hb > 0.0 && hc / hb < HC_HB_MIN {
                    return None;
                }
                self.drift(b.length.max(b.width), hc.max(0.0), true).map(|(d, c)| {
                    hd_cite.get_or_insert(c);
                    d
                })
            })
            .flatten();
        (BlockSnow { id: b.id.clone(), cs: cs_v, pf, ps, pm, unbalanced, if_trusses, parapet, slippery: f.slippery }, cs.map(|c| c.cite), hd_cite)
    }

    fn step(&self, s: &Step, upper: &Block, upper_snow: Option<&BlockSnow>, lower: &BlockSnow) -> StepSnow {
        let hb = self.eval("hb", &[("ps", lower.ps), ("gamma", self.gamma.value)]).map_or(0.0, |c| c.value);
        let hc = (s.height - hb).max(0.0);
        let needed = hb <= 0.0 || hc / hb >= HC_HB_MIN;
        let leeward = needed.then(|| self.drift(s.lu_upper, hc, false).map(|d| d.0)).flatten();
        let windward = needed.then(|| self.drift(s.lu_lower, hc, true).map(|d| d.0)).flatten();
        let min_deg = if upper_snow.is_some_and(|u| u.slippery) { SLIDING_MIN_SLIPPERY_DEG } else { SLIDING_MIN_DEG };
        let slides = slides_onto(upper, s.side) && upper.slope_deg() > min_deg;
        let width = SLIDING_WIDTH_FT.min(s.lu_lower);
        let pf = upper_snow.map_or(lower.pf, |u| u.pf);
        let sliding_plf = slides
            .then(|| self.eval("psl", &[("pf", pf), ("Wr", upper.run_ft())]).map(|c| c.value))
            .flatten()
            .map(|all| {
                if width >= SLIDING_WIDTH_FT {
                    return all;
                }
                let share = all * width / SLIDING_WIDTH_FT;
                crate::work::hand(self.frame, "7.9", "psl", "psl = 0.4 pf W × width / 15", format!("psl = {} × {} / 15", fmt2(all), fmt2(width)), share);
                share
            });
        let sliding_psf = sliding_plf.map(|p| if width > 0.0 { p / width } else { 0.0 });
        if let (Some(plf), Some(psf)) = (sliding_plf, sliding_psf) {
            crate::work::hand(self.frame, "7.9", "psf", "psf = plf / width", format!("psf = {} / {}", fmt2(plf), fmt2(width)), psf);
        }
        StepSnow {
            step: s.clone(),
            hb,
            hc,
            leeward,
            windward,
            sliding_plf,
            sliding_psf,
            sliding_width: width,
        }
    }
}

/// Ct from Table 7.3-3 (rows `R pg`): straight-line between the rows and
/// columns, R and pg held to the table's ends; R over the last row is 1.2.
fn interpolate_ct(t: &ses_codes::outline::LookupDef, r: f64, pg: f64) -> f64 {
    let i = t.outputs.iter().position(|o| o == "Ct").unwrap_or(0);
    let pts: Vec<(f64, f64, f64)> = t
        .rows
        .iter()
        .filter_map(|row| {
            let r = row.keys.first()?.parse().ok()?;
            let p = row.keys.get(1)?.parse().ok()?;
            Some((r, p, row.values.get(i).copied().flatten()?))
        })
        .collect();
    let axis = |k: usize| {
        let mut v: Vec<f64> = pts.iter().map(|p| if k == 0 { p.0 } else { p.1 }).collect();
        v.sort_by(f64::total_cmp);
        v.dedup();
        v
    };
    let (rs, ps) = (axis(0), axis(1));
    let (Some(&r_hi), Some(&r_lo)) = (rs.last(), rs.first()) else { return 1.2 };
    if r > r_hi {
        return 1.2;
    }
    let at = |r: f64, p: f64| pts.iter().find(|q| q.0 == r && q.1 == p).map_or(1.2, |q| q.2);
    let bracket = |xs: &[f64], x: f64| -> (f64, f64, f64) {
        let x = x.clamp(xs[0], xs[xs.len() - 1]);
        for w in xs.windows(2) {
            if x <= w[1] {
                return (w[0], w[1], (x - w[0]) / (w[1] - w[0]));
            }
        }
        (xs[0], xs[0], 0.0)
    };
    let _ = r_lo;
    let (r0, r1, tr) = bracket(&rs, r);
    let (p0, p1, tp) = bracket(&ps, pg);
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    lerp(lerp(at(r0, p0), at(r0, p1), tp), lerp(at(r1, p0), at(r1, p1), tp), tr)
}

/// Does `b`'s roof shed snow over its `side` edge (an eave, not a gable
/// end or the high side of a mono)?
fn slides_onto(b: &Block, side: Side) -> bool {
    match b.roof {
        RoofForm::Flat => false,
        RoofForm::Hip => true,
        // `side.axis()` is the side's normal; eaves face across the ridge.
        RoofForm::Gable => side.axis() != b.ridge,
        // The low edge is opposite the high one.
        RoofForm::Mono => side != b.mono_high_side() && side.axis() != b.ridge,
    }
}

fn fmt(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 { format!("{v:.0}") } else { format!("{v:.1}") }
}

fn fmt2(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn shape_label(s: RoofForm) -> &'static str {
    match s {
        RoofForm::Flat => "flat",
        RoofForm::Gable => "gable",
        RoofForm::Hip => "hip",
        RoofForm::Mono => "mono-slope",
    }
}

/// Roof snow of the building in `frame`.
pub fn roof_snow(c: &DesignCriteria, frame: &Frame) -> RoofSnow {
    let g = &c.building;
    let mut notes = Vec::new();
    let roofs = roofs_of(c);
    if roofs.is_empty() {
        notes.push("Add a roof (or type the building on Building sizes) to get the sloped roof snow ps.".into());
        return RoofSnow { notes, ..Default::default() };
    }
    let f = crate::sheet::flat_roof(c, frame);
    let pg = c.snow.ground_snow_psf;
    let gamma = frame.eval(F, "gamma", &[("pg", pg)]).unwrap_or_else(|_| Cited {
        value: (0.13 * pg + 14.0).min(30.0),
        cite: Cite { edition: frame.edition_id(F), key: String::new(), loc: "7.7-1".into(), verify: true },
    });
    let cx = Ctx {
        c,
        frame,
        pg,
        is: f.is.unwrap_or(1.0),
        w2: c.snow.winter_wind_w2,
        gamma: gamma.clone(),
        ce: if c.snow.snow_ce > 0.0 { c.snow.snow_ce } else { 1.0 },
        ct: if c.snow.snow_ct > 0.0 { c.snow.snow_ct } else { 1.0 },
        // Balanced snow starts from pf (or the engineer's override), never
        // from the minimum pm, which is its own uniform case.
        pf_entered: f.entered.then_some(f.governing),
        pm: f.pm.as_ref().map(|m| m.value),
        pm_max: f.pm_max.as_ref().map(|m| m.value),
    };
    if frame.inputs_of(F, "hd").iter().any(|v| v == "W2") && cx.w2.is_none() && (!g.blocks.is_empty() || roofs.iter().any(|(_, b)| b.run_ft() > NARROW_W_FT)) {
        notes.push(format!("{}: enter the winter wind parameter W2 on Site criteria to get drift heights.", frame.edition_id(F)));
    }
    let mut pods = Vec::new();
    let mut views = Vec::new();
    let mut summary = Vec::new();
    // Snow of each drawn block (by block id), for the steps.
    let mut by_block = std::collections::HashMap::new();
    let mut gamma_line = Some(
        SheetLine::num("snow/gamma", "γ", "Snow density", gamma.value, "pcf", format!("from pg {} psf", fmt(pg)))
            .cite(Some(gamma.cite.clone()))
            .value_of("snow.density"),
    );
    for (r, b) in &roofs {
        frame.at(&format!("{} roof", r.name));
        let rf = cx.factors(r);
        notes.extend(rf.notes.iter().cloned());
        let (bs, cs_cite, hd_cite) = cx.block(b, &rf, r);
        let drawn = r.part.as_deref().and_then(|p| g.blocks.iter().find(|x| x.id == p));
        let from = match (c.roofs.iter().any(|t| t.id == r.id), drawn) {
            (true, Some(d)) => format!("typed, follows {}", d.name),
            (true, None) => "typed".to_string(),
            (false, Some(d)) => format!("Building sizes: {}", d.name),
            (false, None) => "Building sizes".to_string(),
        };
        let from_part = |typed: bool| if typed { "typed" } else if drawn.is_some() { "Building sizes" } else { "default" };
        let k = |f: &str| format!("roof/{}/{f}", r.id);
        let mut lines: Vec<SheetLine> = gamma_line.take().into_iter().collect();
        lines.push(
            SheetLine::num(&k("theta"), "θ", "Roof slope", b.slope_deg(), "deg", format!("{} on 12, {} ({})", fmt2(b.pitch), shape_label(b.roof), from_part(r.pitch.is_some())))
                .value_of("building.roof_slope"),
        );
        if matches!(b.roof, RoofForm::Gable | RoofForm::Hip | RoofForm::Mono) {
            lines.push(
                SheetLine::num(&k("w"), "W", "Eave to ridge, horizontal", b.run_ft(), "ft", from_part(r.eave_to_ridge_ft.is_some()))
                    .cite(cx.cite("7.6.1"))
                    .value_of("snow.eave_to_ridge"),
            );
        }
        lines.push(SheetLine::num(&k("ce"), "Ce", "Exposure factor", rf.ce.value, "", rf.ce.source.clone()).cite(rf.ce.cite.clone()).value_of("snow.ce"));
        if let Some(rv) = r.r_value {
            lines.push(
                SheetLine::num(&k("r"), "R", "Roof thermal resistance", rv, "ft² h °F/Btu", if r.ventilated { "typed, ventilated" } else { "typed, unventilated" })
                    .value_of("snow.roof_r_value"),
            );
        }
        lines.push(SheetLine::num(&k("ct"), "Ct", "Thermal factor", rf.ct.value, "", rf.ct.source.clone()).cite(rf.ct.cite.clone()).value_of("snow.ct"));
        lines.push(SheetLine::num(&k("pf"), "pf", "Flat roof snow on this roof", rf.pf.value, "psf", rf.pf.source.clone()).cite(rf.pf.cite.clone()));
        lines.push(
            SheetLine::num(&k("slippery"), "", "Slippery, unobstructed surface", if bs.slippery { 1.0 } else { 0.0 }, "", if bs.slippery { "dashed line of Fig. 7.4-1" } else { "solid line of Fig. 7.4-1" })
                .value_of("snow.slippery"),
        );
        lines.push(
            SheetLine::num(&k("cs"), "Cs", "Slope factor", bs.cs, "", format!("θ {}°, Ct {}{}", fmt(b.slope_deg()), fmt2(rf.ct.value), if bs.slippery { ", slippery" } else { "" }))
                .cite(cs_cite)
                .value_of("snow.cs"),
        );
        lines.push(
            SheetLine::num(&k("ps"), "ps", "Sloped roof snow", bs.ps, "psf", format!("Cs pf = {} × {}", fmt2(bs.cs), fmt(rf.pf.value)))
                .cite(cx.cite("Eq. 7.4-1").or(cx.cite("7.4")))
                .value_of("snow.sloped_roof"),
        );
        if let Some(pm) = bs.pm {
            lines.push(
                SheetLine::num(&k("pm"), "pm", "Minimum snow (separate uniform case)", pm, "psf", "slope under 15°")
                    .cite(cx.cite("7.3.3").or(cx.cite("7.3.4"))),
            );
        }
        let mut pod_notes = Vec::new();
        let oh = b.eave_overhang();
        if oh > 0.0 {
            if cx.ice_dam_applies(r, rf.ct.value) {
                let ice = frame.eval(F, "pice", &[("pf", rf.pf.value)]).unwrap_or_else(|_| Cited {
                    value: 2.0 * rf.pf.value,
                    cite: Cite { edition: frame.edition_id(F), key: String::new(), loc: "7.4.5".into(), verify: true },
                });
                lines.push(
                    SheetLine::num(&k("ice"), "p", "Ice dam load on the eave overhangs", ice.value, "psf", format!("2 pf, overhang {} ft", fmt(oh)))
                        .cite(Some(ice.cite))
                        .value_of("snow.ice_dam"),
                );
                pod_notes.push(if r.r_value.is_none() && cx.frame.inputs_of(F, "icedam").iter().any(|v| v == "Rroof") {
                    "Ice dam load applies to warm roofs that drain over the eave (unventilated below R-30, ventilated below R-20); the roof R-value is not entered, so it is applied. Dead load only with it.".to_string()
                } else {
                    "Ice dam load on the overhangs, with dead load only.".to_string()
                });
            } else {
                pod_notes.push(format!("No ice dam load: the roof is cold enough ({}).", cx.cite("7.4.5").map_or("7.4.5".into(), |c| c.label())));
            }
        }
        match &bs.unbalanced {
            Some(u) if u.narrow => {
                lines.push(SheetLine::num(&k("pu_lee"), "pu", "Unbalanced, leeward (uniform)", u.leeward, "psf", format!("W = {} ft, narrow roof", fmt(u.run))).cite(cx.cite("7.6.1")));
                lines.push(SheetLine::num(&k("pu_wind"), "pu", "Unbalanced, windward", 0.0, "psf", "narrow roof").cite(cx.cite("7.6.1")));
                if let Some(t) = &bs.if_trusses {
                    lines.push(SheetLine::num(&k("tr_wind"), "pu", "Unbalanced if trusses, windward", t.windward, "psf", "0.3 ps").cite(cx.cite("7.6.1")));
                    lines.push(SheetLine::num(&k("tr_lee"), "pu", "Unbalanced if trusses, leeward base", t.leeward, "psf", "ps").cite(cx.cite("7.6.1")));
                    lines.push(SheetLine::num(&k("tr_sur"), "pu", "Unbalanced if trusses, leeward surcharge at the ridge", t.surcharge, "psf", format!("hd γ / √S over {} ft", fmt(t.surcharge_width))).cite(cx.cite("7.6.1")));
                }
                if r.members == RoofMembers::NotSaid {
                    pod_notes.push("The uniform unbalanced load is only for simple rafters from ridge to eave (7.6.1). A truss roof takes the case with a surcharge beside the ridge. Say which this roof is.".into());
                }
            }
            Some(u) => {
                lines.push(SheetLine::num(&k("pu_wind"), "pu", "Unbalanced, windward", u.windward, "psf", "0.3 ps").cite(cx.cite("7.6.1")));
                lines.push(SheetLine::num(&k("pu_lee"), "pu", "Unbalanced, leeward base", u.leeward, "psf", "ps").cite(cx.cite("7.6.1")));
                lines.push(SheetLine::num(&k("pu_sur"), "pu", "Unbalanced leeward surcharge at the ridge", u.surcharge, "psf", format!("hd γ / √S, lu = W = {} ft", fmt(u.run))).cite(hd_cite.clone()).value_of("snow.unbalanced_surcharge"));
                lines.push(SheetLine::num(&k("pu_w"), "", "Surcharge width from the ridge", u.surcharge_width, "ft", "8 √S hd / 3").cite(cx.cite("7.6.1")).value_of("snow.unbalanced_width"));
            }
            None if matches!(b.roof, RoofForm::Gable | RoofForm::Hip) => {
                pod_notes.push(format!("No unbalanced case: slope {}° is outside 1/2 to 7 on 12 (or W2 is missing).", fmt(b.slope_deg())));
            }
            None => {}
        }
        if let Some(d) = &bs.parapet {
            lines.push(SheetLine::num(&k("parapet_pd"), "pd", "Parapet drift surcharge (windward)", d.pd, "psf", format!("hd {} ft, lu {} ft", fmt(d.height), fmt(d.lu))).cite(cx.cite("7.8")).value_of("snow.drift_load"));
            lines.push(SheetLine::num(&k("parapet_w"), "w", "Parapet drift width", d.width, "ft", "windward rule").cite(cx.cite("7.7.1")));
        }
        if let Some(v) = section_view(b, &bs, cx.gamma.value) {
            views.push(v);
        }
        summary.push(RoofPs {
            id: r.id.clone(),
            name: r.name.clone(),
            from,
            shape: b.roof,
            pitch: if b.roof == RoofForm::Flat { 0.0 } else { b.pitch },
            slope_deg: b.slope_deg(),
            ce: rf.ce.value,
            ct: rf.ct.value,
            slippery: bs.slippery,
            cs: bs.cs,
            pf: bs.pf,
            ps: bs.ps,
            pm: bs.pm,
            uniform: bs.pm.map_or(bs.ps, |m| m.max(bs.ps)),
        });
        pods.push(SheetPod { id: format!("roof-{}", r.id), title: format!("{} roof", r.name), lines, notes: pod_notes });
        if let Some(p) = drawn.map(|d| d.id.clone()).or_else(|| g.blocks.iter().any(|x| x.id == r.id).then(|| r.id.clone())) {
            by_block.entry(p).or_insert(bs);
        }
    }
    let blocks = |id: &str| g.blocks.iter().find(|b| b.id == id);
    for s in steps(g) {
        let (Some(u), Some(l), Some(lower)) = (blocks(&s.upper), blocks(&s.lower), by_block.get(&s.lower)) else { continue };
        frame.at(&format!("{} over {}", u.name, l.name));
        let ss = cx.step(&s, u, by_block.get(&s.upper), lower);
        let k = |f: &str| format!("step/{}/{f}", s.id);
        let mut lines = vec![
            SheetLine::num(&k("hb"), "hb", "Balanced snow depth on the lower roof", ss.hb, "ft", "ps / γ").cite(cx.cite("7.7.1")),
            SheetLine::num(&k("hc"), "hc", "Clear height above the balanced snow", ss.hc, "ft", format!("step {} ft − hb", fmt(s.height))).cite(cx.cite("7.7.1")),
        ];
        let mut notes = Vec::new();
        for (name, d) in [("leeward", &ss.leeward), ("windward", &ss.windward)] {
            if let Some(d) = d {
                let src = format!("lu {} ft ({} roof)", fmt(d.lu), if name == "leeward" { "upper" } else { "lower" });
                lines.push(SheetLine::num(&k(&format!("{name}_hd")), "hd", &format!("Drift height, {name}"), d.height, "ft", if d.height < d.hd { format!("{src}; limited to hc") } else { src }).cite(cx.cite("7.7.1")));
                lines.push(SheetLine::num(&k(&format!("{name}_w")), "w", &format!("Drift width, {name}"), d.width, "ft", "").cite(cx.cite("7.7.1")));
            }
        }
        if let Some((which, d)) = ss.governing() {
            lines.push(SheetLine::num(&k("pd"), "pd", &format!("Drift surcharge at the step ({which} governs)"), d.pd, "psf", "γ hd, triangular").cite(cx.cite("7.7.1")).value_of("snow.drift_load"));
            lines.push(SheetLine::num(&k("w"), "w", "Drift width", d.width, "ft", "").cite(cx.cite("7.7.1")).value_of("snow.drift_width"));
            if d.width > s.lu_lower {
                notes.push(format!("The drift is wider than the lower roof ({} ft): truncate it at the far edge.", fmt(s.lu_lower)));
            }
        } else if ss.hb > 0.0 && ss.hc / ss.hb < HC_HB_MIN {
            notes.push("hc/hb is under 0.2: no drift needs to be considered.".into());
        }
        if let (Some(plf), Some(psf)) = (ss.sliding_plf, ss.sliding_psf) {
            let pf_up = by_block.get(&s.upper).map_or(lower.pf, |x| x.pf);
            lines.push(SheetLine::num(&k("sliding"), "", "Sliding snow onto the lower roof", plf, "plf", if ss.sliding_width < SLIDING_WIDTH_FT {
                format!("0.4 pf W × {} / 15, pf {} psf, W = {} ft: the lower roof is under 15 ft wide", fmt(ss.sliding_width), fmt(pf_up), fmt(u.run_ft()))
            } else {
                format!("0.4 pf W, pf {} psf, W = {} ft", fmt(pf_up), fmt(u.run_ft()))
            }).cite(cx.cite("7.9")).value_of("snow.sliding"));
            lines.push(SheetLine::num(&k("sliding_psf"), "", "Sliding snow, spread", psf, "psf", format!("over {} ft from the step", fmt(ss.sliding_width))).cite(cx.cite("7.9")));
            notes.push("Sliding snow is added to ps alone, not to the drift (7.9).".into());
        }
        if let Some(v) = drift_view(&s, u, l, &ss, cx.gamma.value) {
            views.push(v);
        }
        pods.push(SheetPod { id: format!("step-{}", s.id), title: format!("{} over {}", u.name, l.name), lines, notes });
    }
    notes.push("Drawings show snow at its depth (load ÷ γ) on a section of the building.".into());
    RoofSnow { roofs: summary, pods, views, notes }
}

/// The ground snow beside a flat roof carrying pf (or pm where it is
/// more): the picture of the sheet's own factors, before any one roof.
pub(crate) fn flat_view(c: &DesignCriteria, frame: &Frame) -> View {
    let f = crate::sheet::flat_roof(c, frame);
    let pg = c.snow.ground_snow_psf;
    // Drawn to one scale, the deeper of the two at 3 ft.
    let depth = |p: f64| 3.0 * p / pg.max(f.governing).max(1e-9);
    let bar = |id: &str, x: [f64; 2], y: f64, p: f64| Item::Region {
        id: id.into(),
        points: vec![[x[0], y], [x[1], y], [x[1], y + depth(p)], [x[0], y + depth(p)]],
        fill: Fill::Snow,
    };
    let mut items = vec![
        Item::Line { a: [-14.0, 0.0], b: [24.0, 0.0], stroke: Stroke::Ground },
        Item::Region { id: "house".into(), points: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 9.0], [0.0, 9.0]], fill: Fill::Structure },
    ];
    if pg > 0.0 {
        items.push(bar("ground", [-13.0, -1.0], 0.0, pg));
        items.push(bar("roof", [0.0, 20.0], 9.0, f.governing));
    }
    items.push(Item::Label { id: "pg".into(), at: [-7.0, depth(pg) + 1.5], text: format!("pg {} psf", fmt(pg)), input: None });
    items.push(Item::Label { id: "pf".into(), at: [10.0, 9.0 + depth(f.governing) + 1.5], text: format!("flat roof snow {} psf", fmt(f.governing)), input: None });
    View { id: "flat-roof".into(), title: "Ground snow and flat roof snow".into(), sketch: Sketch { items, warnings: vec![], ..Default::default() } }
}

/// A section across a block's ridge (gable or hip) with balanced snow and,
/// when it applies, the unbalanced profile; flat and mono roofs show the
/// balanced layer only.
fn section_view(b: &Block, bs: &BlockSnow, gamma: f64) -> Option<View> {
    if gamma <= 0.0 {
        return None;
    }
    let span = match (b.roof, b.ridge) {
        (RoofForm::Flat, _) => b.length.max(b.width),
        (_, Axis::X) => b.width,
        (_, Axis::Y) => b.length,
    };
    let e = b.eave_ft;
    let r = b.ridge_ft();
    let roof_at = |x: f64| -> f64 {
        match b.roof {
            RoofForm::Flat => e,
            RoofForm::Mono if b.reversed => r - (r - e) * x / span,
            RoofForm::Mono => e + (r - e) * x / span,
            _ => e + (r - e) * (1.0 - (2.0 * x / span - 1.0).abs()),
        }
    };
    // Eave overhangs run on at the roof's slope past the walls at x = 0
    // (south or west) and x = span (north or east).
    let (o0, o1) = match (b.roof, b.ridge) {
        (RoofForm::Flat, _) => (0.0, 0.0),
        (_, Axis::X) => (b.overhang.south, b.overhang.north),
        (_, Axis::Y) => (b.overhang.west, b.overhang.east),
    };
    let mut items = vec![Item::Line { a: [-4.0 - o0, 0.0], b: [span + 4.0 + o1, 0.0], stroke: Stroke::Ground }];
    let mut wall = vec![[0.0, 0.0], [span, 0.0], [span, roof_at(span)]];
    let n = 24;
    let mut xs: Vec<f64> = (0..=n).map(|i| span * i as f64 / n as f64).collect();
    if o0 > 0.0 {
        xs.insert(0, -o0);
    }
    if o1 > 0.0 {
        xs.push(span + o1);
    }
    for x in xs.iter().rev() {
        wall.push([*x, roof_at(*x)]);
    }
    wall.push([0.0, roof_at(0.0)]);
    wall.dedup();
    items.push(Item::Region { id: format!("sec-{}", b.id), points: wall, fill: Fill::Structure });
    // Balanced snow, or windward / leeward when unbalanced.
    let depth = |x: f64| -> f64 {
        match &bs.unbalanced {
            Some(u) => {
                let mid = span / 2.0;
                if x < mid - 1e-9 {
                    u.windward / gamma
                } else if x - mid <= u.surcharge_width {
                    (u.leeward + u.surcharge) / gamma
                } else {
                    u.leeward / gamma
                }
            }
            None => bs.ps / gamma,
        }
    };
    let mut snow: Vec<[f64; 2]> = xs.iter().map(|x| [*x, roof_at(*x)]).collect();
    let mut top: Vec<[f64; 2]> = Vec::new();
    for x in xs.iter() {
        top.push([*x, roof_at(*x) + depth(*x)]);
    }
    if let Some(u) = &bs.unbalanced {
        let mid = span / 2.0;
        // Sharp steps at the ridge and the surcharge edge.
        top.retain(|p| (p[0] - mid).abs() > 1e-9);
        top.push([mid, r + u.windward / gamma]);
        top.push([mid, r + (u.leeward + u.surcharge) / gamma]);
        top.sort_by(|a, b| a[0].total_cmp(&b[0]));
    }
    top.reverse();
    snow.extend(top);
    items.push(Item::Region { id: format!("snow-{}", b.id), points: snow, fill: Fill::Snow });
    let (title, label) = match &bs.unbalanced {
        Some(u) if u.narrow => ("unbalanced (narrow roof)", format!("leeward {} psf, windward 0", fmt(u.leeward))),
        Some(u) => (
            "unbalanced",
            format!("windward {} psf · leeward {} + {} psf over {} ft", fmt(u.windward), fmt(u.leeward), fmt(u.surcharge), fmt(u.surcharge_width)),
        ),
        None => ("balanced", format!("ps {} psf", fmt(bs.ps))),
    };
    items.push(Item::Label { id: format!("snowlabel-{}", b.id), at: [span / 2.0, r + depth(span * 0.75) + 2.0], text: label, input: None });
    Some(View {
        id: format!("snow-{}", b.id),
        title: format!("{}: {title} snow, section across the ridge", b.name),
        sketch: Sketch { items, warnings: vec![], ..Default::default() },
    })
}

/// Section through a step with the balanced snow, the governing drift and
/// any sliding snow on the lower roof.
fn drift_view(s: &Step, u: &Block, l: &Block, ss: &StepSnow, gamma: f64) -> Option<View> {
    let base = crate::geometry::step_view(&crate::geometry::BuildingGeometry { blocks: vec![u.clone(), l.clone()], ..Default::default() }, s)?;
    let mut items = base.sketch.items;
    let hl = items
        .iter()
        .find_map(|i| match i {
            Item::Region { id, points, .. } if id.starts_with("lo-") => Some(points[2][1]),
            _ => None,
        })
        .unwrap_or(0.0);
    let ll = s.lu_lower;
    let hb = ss.hb;
    items.push(Item::Region { id: format!("bal-{}", s.id), points: vec![[0.0, hl], [ll, hl], [ll, hl + hb], [0.0, hl + hb]], fill: Fill::Snow });
    if let Some((which, d)) = ss.governing() {
        let w = d.width.min(ll);
        let h_end = d.height * (1.0 - w / d.width.max(1e-9));
        items.push(Item::Region {
            id: format!("drift-{}", s.id),
            points: vec![[0.0, hl + hb], [0.0, hl + hb + d.height], [w, hl + hb + h_end], [w, hl + hb]],
            fill: Fill::Snow,
        });
        items.push(Item::Dim { id: format!("dw-{}", s.id), a: [0.0, hl + hb + d.height], b: [w, hl + hb + h_end], offset: 1.5, text: format!("w {} ft", fmt(d.width)), input: None });
        items.push(Item::Label { id: format!("dl-{}", s.id), at: [w / 2.0 + 2.0, hl + hb + d.height + 2.5], text: format!("{which} drift pd {} psf", fmt(d.pd)), input: None });
    }
    if let Some(psf) = ss.sliding_psf {
        let w = ss.sliding_width;
        let top = hl + hb + psf / gamma.max(1e-9);
        items.push(Item::Region { id: format!("slide-{}", s.id), points: vec![[0.0, hl + hb], [w, hl + hb], [w, top], [0.0, top]], fill: Fill::Snow });
        items.push(Item::Arrow { id: format!("sa-{}", s.id), at: [w / 2.0, top], dir: [0.0, -1.0], text: format!("sliding {} psf", fmt(psf)), input: None });
    }
    Some(View {
        id: format!("drift-{}", s.id),
        title: format!("Drift at {} over {}", u.name, l.name),
        sketch: Sketch { items, warnings: vec!["Snow drawn at its depth; lower roof shown flat at its edge height.".into()], ..Default::default() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Adoption;
    use crate::geometry::BuildingGeometry;

    fn flat(id: &str, x: f64, len: f64, eave: f64) -> Block {
        Block { x, length: len, width: 30.0, eave_ft: eave, roof: RoofForm::Flat, pitch: 0.0, ..Block::new(id, id) }
    }

    fn criteria(adoption: Adoption, blocks: Vec<Block>) -> DesignCriteria {
        let mut c = DesignCriteria::default();
        c.adoption = adoption;
        c.snow.ground_snow_psf = 30.0;
        c.snow.snow_ce = 1.0;
        c.snow.snow_ct = 1.0;
        c.snow.snow_is = 1.0;
        c.snow.winter_wind_w2 = Some(0.5);
        c.building = BuildingGeometry { blocks, ..Default::default() };
        c
    }

    fn step_pod<'a>(r: &'a RoofSnow, key: &str) -> &'a SheetLine {
        r.pods.iter().flat_map(|p| p.lines.iter()).find(|l| l.key == key).unwrap_or_else(|| panic!("no {key}"))
    }

    #[test]
    fn a_ten_foot_step_gets_a_leeward_drift_in_7_16() {
        let c = criteria(Adoption::Ibc2021, vec![flat("b1", 0.0, 100.0, 20.0), flat("b2", 100.0, 50.0, 10.0)]);
        let frame = c.frame();
        let r = roof_snow(&c, &frame);
        // pg 30: γ = 17.9 pcf; pf = 21 psf; hb = 1.173 ft; hc = 8.83 ft.
        let hb = step_pod(&r, "step/b1-b2/hb").value.unwrap();
        assert!((hb - 21.0 / 17.9).abs() < 1e-6);
        // Leeward hd = 0.43 100^(1/3) 40^(1/4) - 1.5 = 3.6086 ft < hc.
        let hd = step_pod(&r, "step/b1-b2/leeward_hd").value.unwrap();
        let want = 0.43 * 100f64.powf(1.0 / 3.0) * 40f64.powf(0.25) - 1.5;
        assert!((hd - want).abs() < 1e-6);
        assert!((step_pod(&r, "step/b1-b2/pd").value.unwrap() - 17.9 * want).abs() < 1e-6);
        assert!((step_pod(&r, "step/b1-b2/w").value.unwrap() - 4.0 * want).abs() < 1e-6);
        assert!(r.views.iter().any(|v| v.id == "drift-b1-b2"));
    }

    #[test]
    fn under_7_22_the_drift_needs_w2_and_the_windward_width_is_eight_times() {
        let mut c = criteria(Adoption::Ibc2024, vec![flat("b1", 0.0, 20.0, 20.0), flat("b2", 20.0, 200.0, 10.0)]);
        let frame = c.frame();
        let r = roof_snow(&c, &frame);
        let g = 0.13 * 30.0 + 14.0;
        let hd = |lu: f64| 1.5 * (30f64.powf(0.74) * lu.powf(0.70) * 0.5f64.powf(1.7) / g).sqrt();
        let lee = step_pod(&r, "step/b1-b2/leeward_hd").value.unwrap();
        assert!((lee - hd(20.0)).abs() < 1e-6);
        let ww = step_pod(&r, "step/b1-b2/windward_hd").value.unwrap();
        assert!((ww - 0.75 * hd(200.0)).abs() < 1e-6);
        assert!((step_pod(&r, "step/b1-b2/windward_w").value.unwrap() - 8.0 * ww).abs() < 1e-6);
        c.snow.winter_wind_w2 = None;
        let r = roof_snow(&c, &c.frame());
        assert!(r.notes.iter().any(|n| n.contains("W2")));
        assert!(r.pods.iter().flat_map(|p| &p.lines).all(|l| !l.key.ends_with("_hd")));
    }

    #[test]
    fn a_gable_gets_unbalanced_snow_and_slides_onto_a_lower_roof() {
        let mut up = Block { length: 40.0, width: 50.0, eave_ft: 20.0, pitch: 4.0, ridge: Axis::Y, ..Block::new("b1", "Main") };
        up.roof = RoofForm::Gable;
        let c = criteria(Adoption::Ibc2021, vec![up, flat("b2", 40.0, 30.0, 10.0)]);
        let frame = c.frame();
        let r = roof_snow(&c, &frame);
        // Ridge along y: the east side is an eave, W = 20 ft: narrow roof.
        assert_eq!(step_pod(&r, "roof/b1/pu_lee").value, Some(30.0));
        // Sliding: 0.4 pf W = 0.4 x 21 x 20 = 168 plf over 15 ft.
        assert!((step_pod(&r, "step/b1-b2/sliding").value.unwrap() - 168.0).abs() < 1e-9);
        assert!((step_pod(&r, "step/b1-b2/sliding_psf").value.unwrap() - 11.2).abs() < 1e-9);
    }

    #[test]
    fn a_wide_gable_has_a_leeward_surcharge() {
        let b = Block { length: 80.0, width: 60.0, eave_ft: 12.0, pitch: 3.0, ridge: Axis::X, roof: RoofForm::Gable, ..Block::new("b1", "Main") };
        let c = criteria(Adoption::Ibc2021, vec![b]);
        let r = roof_snow(&c, &c.frame());
        // W = 30 ft, S = 4: hd = 0.43 30^(1/3) 40^(1/4) - 1.5.
        let hd = 0.43 * 30f64.powf(1.0 / 3.0) * 40f64.powf(0.25) - 1.5;
        let sur = step_pod(&r, "roof/b1/pu_sur").value.unwrap();
        assert!((sur - hd * 17.9 / 2.0).abs() < 1e-6);
        assert!((step_pod(&r, "roof/b1/pu_w").value.unwrap() - 8.0 * 2.0 * hd / 3.0).abs() < 1e-6);
        assert!(r.views.iter().any(|v| v.id == "snow-b1" && v.title.contains("unbalanced")));
    }

    fn line<'a>(r: &'a RoofSnow, key: &str) -> Option<f64> {
        r.pods.iter().flat_map(|p| p.lines.iter()).find(|l| l.key == key).and_then(|l| l.value)
    }

    fn typed(adoption: Adoption, roof: SnowRoof) -> DesignCriteria {
        let mut c = criteria(adoption, vec![]);
        c.roofs = vec![roof];
        c
    }

    #[test]
    fn a_typed_roof_gets_its_ps_without_a_drawing() {
        // 7-16, pg 30, Ce = Ct = Is = 1: pf 21; 10 on 12 is 39.8°, so
        // Cs = (70 - 39.8) / 40 and ps = Cs 21.
        let r = SnowRoof { pitch: Some(10.0), ..SnowRoof::new("r1", "Main") };
        let c = typed(Adoption::Ibc2021, r);
        let out = roof_snow(&c, &c.frame());
        assert_eq!(out.roofs.len(), 1);
        let theta = (10.0f64 / 12.0).atan().to_degrees();
        let cs = (70.0 - theta) / 40.0;
        assert!((out.roofs[0].ps - cs * 21.0).abs() < 1e-9);
        assert_eq!(line(&out, "roof/r1/ps"), Some(out.roofs[0].ps));
        assert_eq!(out.roofs[0].from, "typed");
        // Steeper than 7 on 12: no unbalanced case.
        assert_eq!(line(&out, "roof/r1/pu_lee"), None);
        // The default 6 on 12, W = 15 ft: a narrow roof, leeward Is pg.
        let c = typed(Adoption::Ibc2021, SnowRoof::new("r1", "Main"));
        assert_eq!(line(&roof_snow(&c, &c.frame()), "roof/r1/pu_lee"), Some(30.0));
    }

    #[test]
    fn each_roof_has_its_own_ce_and_ct() {
        // An unheated garage (Ct 1.2) next to the house (sheet's Ct 1.0).
        let mut c = criteria(Adoption::Ibc2021, vec![]);
        c.wind_site.wind_exposure = crate::site::WindExposure::C;
        c.roofs = vec![
            SnowRoof { pitch: Some(4.0), ..SnowRoof::new("r1", "House") },
            SnowRoof { pitch: Some(4.0), thermal: Thermal::Unheated, exposure: RoofExposure::Sheltered, ..SnowRoof::new("r2", "Garage") },
        ];
        let out = roof_snow(&c, &c.frame());
        assert_eq!(line(&out, "roof/r1/ct"), Some(1.0));
        assert_eq!(line(&out, "roof/r2/ct"), Some(1.2));
        assert_eq!(line(&out, "roof/r2/ce"), Some(1.1));
        // pf = 0.7 x 1.1 x 1.2 x 1.0 x 30.
        assert!((out.roofs[1].pf - 0.7 * 1.1 * 1.2 * 30.0).abs() < 1e-9);
        assert!((out.roofs[0].pf - 21.0).abs() < 1e-9);
    }

    #[test]
    fn under_7_16_a_warm_slippery_roof_needs_its_insulation() {
        // 6 on 12 metal roof on a heated house.
        let mut r = SnowRoof { surface: RoofSurface::Slippery, thermal: Thermal::Heated, ..SnowRoof::new("r1", "Main") };
        let c = typed(Adoption::Ibc2021, r.clone());
        let out = roof_snow(&c, &c.frame());
        // No R-value: the solid line (Cs = 1 up to 30°).
        assert_eq!(out.roofs[0].cs, 1.0);
        assert!(!out.roofs[0].slippery);
        assert!(out.notes.iter().any(|n| n.contains("slippery gives no reduction")));
        r.r_value = Some(38.0);
        let c = typed(Adoption::Ibc2021, r);
        let out = roof_snow(&c, &c.frame());
        let theta = 0.5f64.atan().to_degrees();
        assert!((out.roofs[0].cs - (70.0 - theta) / 65.0).abs() < 1e-9);
        assert!(out.roofs[0].slippery);
    }

    #[test]
    fn under_7_22_a_heated_roof_reads_ct_from_its_r_value() {
        let mut c = typed(
            Adoption::Ibc2024,
            SnowRoof { thermal: Thermal::Heated, r_value: Some(38.0), surface: RoofSurface::Slippery, ..SnowRoof::new("r1", "Main") },
        );
        c.snow.ground_snow_psf = 60.0;
        let out = roof_snow(&c, &c.frame());
        // R-30 1.11, R-40 1.15 at pg 60: R-38 is 1.142.
        let ct = line(&out, "roof/r1/ct").unwrap();
        assert!((ct - 1.142).abs() < 1e-9, "{ct}");
        // 1.1 < Ct < 1.2, slippery: knee at 10°.
        let theta = 0.5f64.atan().to_degrees();
        assert!((out.roofs[0].cs - (70.0 - theta) / 60.0).abs() < 1e-9);
        // Over R-50, 1.2; no R entered, 1.2 with a note.
        c.roofs[0].r_value = Some(60.0);
        assert_eq!(line(&roof_snow(&c, &c.frame()), "roof/r1/ct"), Some(1.2));
        c.roofs[0].r_value = None;
        let out = roof_snow(&c, &c.frame());
        assert_eq!(line(&out, "roof/r1/ct"), Some(1.2));
        assert!(out.notes.iter().any(|n| n.contains("R-value")));
    }

    #[test]
    fn under_7_22_a_warm_slippery_roof_gets_no_reduction() {
        let c = typed(Adoption::Ibc2024, SnowRoof { surface: RoofSurface::Slippery, ..SnowRoof::new("r1", "Main") });
        let out = roof_snow(&c, &c.frame());
        assert_eq!(out.roofs[0].cs, 1.0);
        assert!(!out.roofs[0].slippery);
    }

    #[test]
    fn a_typed_roof_follows_its_drawn_part_where_left_blank() {
        let b = Block { length: 80.0, width: 60.0, eave_ft: 12.0, pitch: 3.0, ridge: Axis::X, roof: RoofForm::Gable, ..Block::new("b1", "Main") };
        let mut c = criteria(Adoption::Ibc2021, vec![b.clone()]);
        // Drawn only: one roof, from Building sizes.
        let out = roof_snow(&c, &c.frame());
        assert_eq!(out.roofs.len(), 1);
        assert_eq!(out.roofs[0].from, "Building sizes: Main");
        assert_eq!(line(&out, "roof/b1/w"), Some(30.0));
        // A typed roof follows it with its own Ct; the slope stays drawn.
        c.roofs = vec![SnowRoof { thermal: Thermal::ColdVentilated, ..SnowRoof::following(&b) }];
        c.roofs[0].id = "r1".into();
        let out = roof_snow(&c, &c.frame());
        assert_eq!(out.roofs.len(), 1);
        assert_eq!(out.roofs[0].from, "typed, follows Main");
        assert_eq!(out.roofs[0].pitch, 3.0);
        assert_eq!(line(&out, "roof/r1/w"), Some(30.0));
        assert_eq!(line(&out, "roof/r1/ct"), Some(1.1));
        // Typing the slope overrides the drawing.
        c.roofs[0].pitch = Some(5.0);
        assert_eq!(roof_snow(&c, &c.frame()).roofs[0].pitch, 5.0);
    }

    #[test]
    fn a_new_roof_set_to_follow_a_drawn_one_takes_its_numbers() {
        // A mono porch beside the house: 4 on 12, 8 ft across.
        let porch = Block { length: 40.0, width: 8.0, eave_ft: 10.0, pitch: 4.0, ridge: Axis::X, roof: RoofForm::Mono, ..Block::new("p", "Porch") };
        let mut c = criteria(Adoption::Ibc2021, vec![porch.clone()]);
        let drawn = roof_snow(&c, &c.frame()).roofs[0].clone();

        c.roofs = vec![SnowRoof::new("r1", "Roof 1")];
        c.roofs[0].follow(Some(&porch), None);
        assert_eq!(c.roofs[0], SnowRoof { id: "r1".into(), ..SnowRoof::following(&porch) });
        let out = roof_snow(&c, &c.frame());
        assert_eq!((out.roofs.len(), out.roofs[0].pitch, out.roofs[0].ps), (1, 4.0, drawn.ps));
        assert_eq!(line(&out, "roof/r1/w"), Some(8.0), "not the 15 ft a new roof starts from");

        // What was typed stays typed.
        let mut typed = SnowRoof { pitch: Some(9.0), ..SnowRoof::new("r1", "Lean-to") };
        typed.follow(Some(&porch), None);
        assert_eq!((typed.pitch, typed.shape, typed.name.as_str()), (Some(9.0), None, "Lean-to"));

        // Let go of the drawing, it keeps the drawing's numbers.
        c.roofs[0].follow(None, Some(&porch));
        let r = &c.roofs[0];
        assert_eq!((r.part.as_ref(), r.shape, r.pitch, r.eave_to_ridge_ft), (None, Some(RoofForm::Mono), Some(4.0), Some(8.0)));
    }

    #[test]
    fn a_cold_roof_carries_no_ice_dam() {
        let warm = SnowRoof { overhang_ft: Some(2.0), ..SnowRoof::new("r1", "Main") };
        let c = typed(Adoption::Ibc2021, warm.clone());
        assert!(line(&roof_snow(&c, &c.frame()), "roof/r1/ice").is_some());
        // 7-16: a heated roof with R-38 unventilated is not warm enough to dam.
        let c = typed(Adoption::Ibc2021, SnowRoof { thermal: Thermal::Heated, r_value: Some(38.0), ..warm.clone() });
        assert!(line(&roof_snow(&c, &c.frame()), "roof/r1/ice").is_none());
        // 7-22: by Ct; unheated (1.2) carries none.
        let c = typed(Adoption::Ibc2024, SnowRoof { thermal: Thermal::Unheated, ..warm });
        assert!(line(&roof_snow(&c, &c.frame()), "roof/r1/ice").is_none());
    }

    #[test]
    fn eave_overhangs_carry_an_ice_dam_load_of_twice_pf() {
        let mut c = DesignCriteria::default();
        c.snow.ground_snow_psf = 40.0;
        c.snow.winter_wind_w2 = Some(0.5);
        let mut b = Block { length: 40.0, width: 30.0, eave_ft: 10.0, pitch: 6.0, ridge: Axis::X, roof: RoofForm::Gable, ..Block::new("b1", "Main") };
        b.overhang = crate::parts::Overhangs::eave_rake(Axis::X, 2.0, 0.0);
        c.building = BuildingGeometry { blocks: vec![b.clone()], ..Default::default() };
        let r = roof_snow(&c, &c.frame());
        let pf = crate::sheet::flat_roof(&c, &c.frame()).pf.value;
        let ice = r.pods.iter().flat_map(|p| p.lines.iter()).find(|l| l.key == "roof/b1/ice").unwrap();
        assert!((ice.value.unwrap() - 2.0 * pf).abs() < 1e-9);
        // Rake (gable-end) overhangs alone carry no ice dam.
        b.overhang = crate::parts::Overhangs::eave_rake(Axis::X, 0.0, 2.0);
        c.building = BuildingGeometry { blocks: vec![b], ..Default::default() };
        let r = roof_snow(&c, &c.frame());
        assert!(r.pods.iter().flat_map(|p| p.lines.iter()).all(|l| l.key != "roof/b1/ice"));
    }
}
