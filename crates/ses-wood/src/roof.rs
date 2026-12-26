//! Roof framing and uplift (NDS 2024, ASD; loads by case from ASCE 7).
//!
//! Four members, one sheet:
//! * a **truss** from wall to wall, with its overhangs: its reactions and
//!   uplift. The truss itself is the manufacturer's design;
//! * a **girder** truss carrying the trusses that frame into it: the same;
//! * a **rafter** from a wall to a structural ridge beam: rafter and ridge
//!   are sized here;
//! * a **jack** from an eave beam up to a ledger on a wall: the ledger and
//!   its fasteners are sized here, and the jack too unless it is a truss.
//!
//! Statics are worked on the plan (horizontal) projection. Gravity loads
//! act down on it. Wind acts square to the slope; its vertical part is the
//! pressure times the plan length, which sets reactions and uplift. Bending
//! of a sloped rafter by wind is on its true length, so the wind line load
//! is divided by cos²θ there.
//!
//! What it assumes: dry service, normal temperature; sheathing holds the
//! top edge; a ridge beam that carries the rafters' top ends. Rafters held
//! by ceiling ties with no ridge beam push the walls out and are not this
//! check.

use serde::{Deserialize, Serialize};
use ses_check::{CaseLoad, CaseLoads, LoadCase};
use ses_hardware::roof::{RafterHanger, Tie, girder_ties, rafter_hanger, ties};

use crate::beam::{BearsOn, MemberKind, PositionsTo, SizeTry, Support, WoodBeamInput, beam_stability, check_beam, look, products, size_options};
use crate::combos::WoodCombo;
use crate::lumber::{Grade, Grading, Species, Stock, lumber, size_factors, width_class};
use crate::section::{Nominal, SawnSection};
use crate::shear_transfer::{YieldModes, fe_small, nail, yield_modes};
use crate::stock::{StockFrom, WoodStock};

pub mod own;
pub use own::{OwnValues, assumed};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoofKind {
    #[default]
    Truss,
    Girder,
    Rafter,
    Jack,
}

impl RoofKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Truss => "Roof truss",
            Self::Girder => "Girder truss",
            Self::Rafter => "Rafter and ridge beam",
            Self::Jack => "Jack on a ledger",
        }
    }

    /// Names of the two bearings, x = 0 first.
    pub fn ends(self) -> [&'static str; 2] {
        match self {
            Self::Truss | Self::Girder => ["left bearing", "right bearing"],
            Self::Rafter => ["wall", "ridge"],
            Self::Jack => ["eave beam", "ledger"],
        }
    }

    /// Both ends sit on a wall or a beam.
    pub fn is_truss(self) -> bool {
        matches!(self, Self::Truss | Self::Girder)
    }

    pub fn has_ledger(self) -> bool {
        self == Self::Jack
    }
}

/// Which end the step to a higher roof is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepAt {
    #[default]
    None,
    /// x = 0: the left bearing or the eave.
    Low,
    /// x = span: the right bearing, the ridge or the ledger.
    High,
    /// The member runs beside the step, so its whole length is in the drift.
    Beside,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeadOn {
    /// Psf of roof surface: divided by cosθ on the plan.
    #[default]
    Slope,
    Plan,
}

/// Name of the wind set for a member in the corner zone.
pub const CORNER: &str = "up, corner zone";

fn is_blank(o: &OwnValues) -> bool {
    o.is_blank()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoofInput {
    pub kind: RoofKind,
    /// Between bearings, on the plan.
    pub span_ft: f64,
    /// Plan length past the low (left) bearing, and past the right one.
    pub overhang_ft: f64,
    pub overhang_right_ft: f64,
    pub slope_in12: f64,
    pub spacing_in: f64,
    /// Girder: span of the trusses that frame into it.
    pub carried_ft: f64,
    pub plies: f64,

    pub dead_psf: f64,
    pub dead_on: DeadOn,
    pub roof_live_psf: f64,
    pub snow_psf: f64,
    pub attic_dead_psf: f64,
    pub attic_live_psf: Option<f64>,
    pub attic_from_ft: f64,
    pub attic_to_ft: Option<f64>,
    pub overbuild_psf: f64,
    pub overbuild_from_ft: f64,
    pub overbuild_to_ft: Option<f64>,

    pub unbalanced: bool,
    pub lee_psf: Option<f64>,
    pub windward_psf: Option<f64>,
    /// Blank: missing, and the member does not pass where the code asks for
    /// it ([`Self::missing`]). Zero: there is none.
    pub surcharge_psf: Option<f64>,
    pub surcharge_ft: Option<f64>,
    pub step_at: StepAt,
    pub drift_psf: f64,
    pub drift_ft: f64,
    pub sliding_psf: f64,
    pub sliding_ft: f64,
    /// From a step beside the member to the member.
    pub beside_ft: f64,
    /// Eave ice load on the overhang (2 pf); 0 where it does not apply.
    pub ice_psf: f64,

    /// Strength level, net of internal pressure. Up with either sign.
    pub wind_up_psf: f64,
    pub wind_up_overhang_psf: Option<f64>,
    /// The corner zone's uplift, on the whole member: a safe upper bound for
    /// one that is partly in it. `None`: corners are not looked at.
    pub wind_corner_psf: Option<f64>,
    pub wind_corner_overhang_psf: Option<f64>,
    pub wind_down_psf: Option<f64>,
    pub dead_uplift_psf: Option<f64>,
    /// ASD, on each tie line, along and across the plate.
    pub lateral_along_lb: f64,
    pub lateral_across_lb: f64,

    pub plate_species: Species,
    pub seat_in: f64,
    pub tie: String,
    pub ties_each: f64,

    /// The jack is a manufacturer's truss, not sized here.
    pub by_maker: bool,
    pub kept: bool,
    pub nominal: Nominal,
    /// The species and grade are the project's, or this
    /// sheet's own (ADR 0220).
    #[serde(default = "StockFrom::sheet")]
    pub wood_from: StockFrom,
    pub species: Species,
    pub grade: Grade,
    /// Level cut of the birdsmouth.
    pub cut_in: f64,
    pub live_limit: f64,
    pub total_limit: f64,

    pub ridge_span_ft: f64,
    pub ridge_both_sides: bool,
    /// `auto`, `sawn`, `scl`, `glulam`.
    pub ridge_family: String,
    /// The project's glulam and LVL, for the ridge beam; the method fills
    /// it in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ridge_stock: Option<WoodStock>,
    pub ridge_seat_in: f64,
    pub ridge_max_depth_in: f64,

    pub ledger_nail: String,
    pub stud_spacing_in: f64,
    pub ledger_gap_in: f64,
    pub nails_per_stud: Option<f64>,
    /// Depth of a manufacturer's jack at the wall.
    pub heel_in: f64,

    #[serde(skip_serializing_if = "is_blank")]
    pub own: OwnValues,
    pub asce7: String,
}

impl Default for RoofInput {
    fn default() -> Self {
        Self {
            kind: RoofKind::Truss,
            span_ft: 24.0,
            overhang_ft: 1.0,
            overhang_right_ft: 1.0,
            slope_in12: 6.0,
            spacing_in: 24.0,
            carried_ft: 24.0,
            plies: 1.0,
            dead_psf: 15.0,
            dead_on: DeadOn::Slope,
            roof_live_psf: 20.0,
            snow_psf: 30.0,
            attic_dead_psf: 0.0,
            attic_live_psf: None,
            attic_from_ft: 0.0,
            attic_to_ft: None,
            overbuild_psf: 0.0,
            overbuild_from_ft: 0.0,
            overbuild_to_ft: None,
            unbalanced: true,
            lee_psf: None,
            windward_psf: None,
            surcharge_psf: None,
            surcharge_ft: None,
            step_at: StepAt::None,
            drift_psf: 0.0,
            drift_ft: 0.0,
            sliding_psf: 0.0,
            sliding_ft: 0.0,
            beside_ft: 2.0,
            ice_psf: 0.0,
            wind_up_psf: 30.0,
            wind_up_overhang_psf: None,
            wind_corner_psf: None,
            wind_corner_overhang_psf: None,
            wind_down_psf: None,
            dead_uplift_psf: None,
            lateral_along_lb: 0.0,
            lateral_across_lb: 0.0,
            plate_species: Species::DougFirLarch,
            seat_in: 3.5,
            tie: "auto".into(),
            ties_each: 1.0,
            by_maker: false,
            kept: false,
            nominal: Nominal::N2x10,
            wood_from: StockFrom::Project,
            species: Species::DougFirLarch,
            grade: Grade::No2,
            cut_in: 3.5,
            live_limit: 240.0,
            total_limit: 180.0,
            ridge_span_ft: 12.0,
            ridge_both_sides: true,
            ridge_family: "auto".into(),
            ridge_stock: None,
            ridge_seat_in: 5.5,
            ridge_max_depth_in: 0.0,
            ledger_nail: "16d common".into(),
            stud_spacing_in: 16.0,
            ledger_gap_in: 0.4375,
            nails_per_stud: None,
            heel_in: 5.5,
            own: OwnValues::default(),
            asce7: crate::combos::DEFAULT_ASCE7.into(),
        }
    }
}

impl RoofInput {
    pub fn cos(&self) -> f64 {
        12.0 / (144.0 + self.slope_in12 * self.slope_in12).sqrt()
    }

    /// The sheet with its project's lumber, unless the lumber is its own.
    pub fn with_stock(&self, w: &WoodStock) -> Self {
        let mut i = self.clone();
        if i.wood_from.follows() {
            i.species = w.species;
            i.grade = w.grade;
            i.ridge_stock = Some(w.clone());
        } else {
            i.ridge_stock = None;
        }
        i
    }

    pub fn stock(&self) -> Stock<'_> {
        Stock { species: self.species, grading: Grading::Visual, grade: self.grade, msr: "" }
    }

    /// This sheet sizes a sawn rafter or jack.
    pub fn sizes_member(&self) -> bool {
        self.kind == RoofKind::Rafter || (self.kind == RoofKind::Jack && !self.by_maker)
    }

    pub fn plies_n(&self) -> f64 {
        if self.kind.is_truss() { self.plies.round().max(1.0) } else { 1.0 }
    }

    /// Overhang past the right bearing: only a truss has one.
    fn right(&self) -> f64 {
        if self.kind == RoofKind::Truss { self.overhang_right_ft.max(0.0) } else { 0.0 }
    }

    pub fn attic_live(&self) -> f64 {
        self.attic_live_psf.unwrap_or_else(|| if self.kind.is_truss() { attic_default() } else { 0.0 })
    }

    pub fn wind_down(&self) -> f64 {
        self.wind_down_psf.unwrap_or(16.0)
    }

    pub fn wind_overhang(&self) -> f64 {
        self.wind_up_overhang_psf.unwrap_or(self.wind_up_psf).abs()
    }

    /// Uplift is entered with either sign: a wind sheet writes suction as a
    /// negative pressure.
    pub fn wind_up(&self) -> f64 {
        self.wind_up_psf.abs()
    }

    /// Uplift of the corner zone on the roof and on the overhang.
    pub fn wind_corner(&self) -> Option<(f64, f64)> {
        let roof = self.wind_corner_psf?.abs();
        Some((roof, self.wind_corner_overhang_psf.map_or(roof.max(self.wind_overhang()), f64::abs)))
    }

    pub fn windward(&self) -> f64 {
        self.windward_psf.unwrap_or(0.3 * self.snow_psf)
    }

    /// The leeward surcharge and its width from the ridge.
    pub fn surcharge(&self) -> (f64, f64) {
        (self.surcharge_psf.unwrap_or(0.0), self.surcharge_ft.unwrap_or(0.0))
    }

    /// The part of the unbalanced snow nobody has given. A lee side load of
    /// the engineer's own is the narrow roof case, which has no surcharge.
    pub fn missing(&self) -> Option<String> {
        if !self.has_unbalanced() || self.snow_psf <= 0.0 || self.lee_psf.is_some() {
            return None;
        }
        let what = match (self.surcharge_psf, self.surcharge_ft) {
            (None, _) => "The leeward snow surcharge",
            (Some(p), None) if p > 0.0 => "The width of the leeward snow surcharge",
            _ => return None,
        };
        Some(crate::own::missing(what, "the unbalanced snow is low beside the ridge"))
    }

    pub fn lee(&self) -> f64 {
        self.lee_psf.unwrap_or(self.snow_psf)
    }

    pub fn dead_uplift(&self) -> f64 {
        self.dead_uplift_psf.unwrap_or(self.dead_psf)
    }

    /// ASCE 7 7.6.1 asks for the unbalanced case from 1/2 to 7 on 12, on a
    /// gable. A jack roof slopes one way.
    pub fn has_unbalanced(&self) -> bool {
        self.unbalanced && self.kind != RoofKind::Jack && (0.5..=7.0).contains(&self.slope_in12)
    }

    /// The span the area loads act on: a girder's come from the trusses it
    /// carries.
    pub fn loaded_span(&self) -> f64 {
        if self.kind == RoofKind::Girder { self.carried_ft } else { self.span_ft }
    }
}

/// ASCE 7 Table 4.3-1, uninhabitable attic without storage.
fn attic_default() -> f64 {
    ses_codes::catalog()
        .edition("asce-7-22")
        .and_then(|e| e.provision("Table 4.3-1"))
        .and_then(|p| p.lookups.iter().find_map(|l| l.value(&["dwelling_uninhabitable_attic_no_storage"], "Lo")))
        .unwrap_or(10.0)
}

pub(crate) fn dense(s: Species) -> bool {
    matches!(s, Species::DougFirLarch | Species::SouthernPine)
}

/// A line load on the plan, plf (or psf before the tributary width), down +.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Strip {
    pub from: f64,
    pub to: f64,
    pub w0: f64,
    pub w1: f64,
    pub what: String,
}

/// Loads of one case acting together: one arrangement of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadSet {
    /// D, D0 (the dead load that resists uplift), L, S, Lr, W.
    pub case: String,
    /// "balanced", "unbalanced, right side lee".
    pub name: String,
    pub strips: Vec<Strip>,
    /// Unfactored reactions, lb, at x = 0 and x = span.
    pub low: f64,
    pub high: f64,
}

impl Strip {
    fn force(&self) -> f64 {
        (self.w0 + self.w1) / 2.0 * (self.to - self.from)
    }

    /// Moment of the load about x = 0.
    fn first(&self) -> f64 {
        let l = self.to - self.from;
        self.w0 * l * (self.from + l / 2.0) + (self.w1 - self.w0) * l / 2.0 * (self.from + 2.0 * l / 3.0)
    }

    /// The part left of `x`.
    fn left_of(&self, x: f64) -> Option<Strip> {
        if x <= self.from {
            return None;
        }
        let to = self.to.min(x);
        let w1 = self.w0 + (self.w1 - self.w0) * (to - self.from) / (self.to - self.from);
        Some(Strip { to, w1, ..self.clone() })
    }
}

/// Reactions at x = 0 and x = `span`.
fn reactions(strips: &[Strip], span: f64) -> (f64, f64) {
    let total: f64 = strips.iter().map(Strip::force).sum();
    let high = strips.iter().map(Strip::first).sum::<f64>() / span;
    (total - high, high)
}

/// Shear and moment just right of `x`, strips acting down, sagging +.
fn at(strips: &[Strip], r: (f64, f64), span: f64, x: f64) -> (f64, f64) {
    let (mut v, mut m) = (0.0, 0.0);
    if x >= 0.0 {
        v += r.0;
        m += r.0 * x;
    }
    if x > span {
        v += r.1;
        m += r.1 * (x - span);
    }
    for s in strips.iter().filter_map(|s| s.left_of(x)) {
        v -= s.force();
        m -= s.force() * x - s.first();
    }
    (v, m)
}

/// Adds a strip clipped to the loaded length.
fn push(out: &mut Vec<Strip>, from: f64, to: f64, w0: f64, w1: f64, what: &str) {
    if to - from > 1e-9 && (w0 != 0.0 || w1 != 0.0) {
        out.push(Strip { from, to, w0, w1, what: what.into() });
    }
}

/// A load that falls from `peak` at an end of the span to nothing over
/// `width`, cut off where the roof ends.
fn taper(out: &mut Vec<Strip>, at: StepAt, peak: f64, width: f64, (a, b): (f64, f64), what: &str) {
    if width <= 0.0 || peak <= 0.0 {
        return;
    }
    match at {
        StepAt::Low => {
            let to = (a + width).min(b);
            push(out, a, to, peak, peak * (1.0 - (to - a) / width), what);
        }
        StepAt::High => {
            let from = (b - width).max(a);
            push(out, from, b, peak * (1.0 - (b - from) / width), peak, what);
        }
        StepAt::None | StepAt::Beside => {}
    }
}

/// The drift and the sliding snow on a member that runs beside the step,
/// psf: the mean over the strip of roof it carries.
pub fn beside(i: &RoofInput) -> (f64, f64) {
    let half = i.spacing_in / 24.0;
    let (from, to) = ((i.beside_ft - half).max(0.0), i.beside_ft + half);
    // The part of the strip inside a width, and the middle of that part.
    let inside = |width: f64| {
        let end = to.min(width);
        let part = ((end - from) / (to - from)).max(0.0);
        (part, (from + end) / 2.0)
    };
    let drift = if i.drift_ft > 0.0 {
        let (part, mid) = inside(i.drift_ft);
        i.drift_psf * (1.0 - mid / i.drift_ft).max(0.0) * part
    } else {
        0.0
    };
    (drift, i.sliding_psf * inside(i.sliding_ft).0)
}

/// Every load set in psf on the loaded span, from `-overhang` to the right.
fn area_sets(i: &RoofInput) -> Vec<LoadSet> {
    let l = i.loaded_span();
    let (a, b) = (-i.overhang_ft.max(0.0), l + i.right());
    let mut out: Vec<LoadSet> = Vec::new();
    let mut set = |case: &str, name: &str, strips: Vec<Strip>| {
        if !strips.is_empty() {
            out.push(LoadSet { case: case.into(), name: name.into(), strips, low: 0.0, high: 0.0 });
        }
    };
    let on_plan = |psf: f64| if i.dead_on == DeadOn::Slope { psf / i.cos() } else { psf };
    let mut d = Vec::new();
    push(&mut d, a, b, on_plan(i.dead_psf), on_plan(i.dead_psf), "Roof dead");
    let (af, at_) = (i.attic_from_ft.clamp(0.0, l), i.attic_to_ft.unwrap_or(l).clamp(0.0, l));
    push(&mut d, af, at_, i.attic_dead_psf, i.attic_dead_psf, "Attic or ceiling dead");
    push(&mut d, i.overbuild_from_ft.clamp(a, b), i.overbuild_to_ft.unwrap_or(b).clamp(a, b), i.overbuild_psf, i.overbuild_psf, "Overbuild dead");
    set("D", "", d);
    let mut d0 = Vec::new();
    push(&mut d0, a, b, on_plan(i.dead_uplift()), on_plan(i.dead_uplift()), "Dead that resists uplift");
    set("D0", "", d0);
    let mut v = Vec::new();
    push(&mut v, af, at_, i.attic_live(), i.attic_live(), "Attic live");
    set("L", "", v);
    let mut v = Vec::new();
    push(&mut v, a, b, i.roof_live_psf, i.roof_live_psf, "Roof live");
    set("Lr", "", v);

    let balanced = |to: &mut Vec<Strip>| push(to, a, b, i.snow_psf, i.snow_psf, "Balanced snow");
    let mut v = Vec::new();
    balanced(&mut v);
    set("S", "balanced", v);
    if i.has_unbalanced() && i.snow_psf > 0.0 {
        let ridge = if i.kind == RoofKind::Rafter { b } else { l / 2.0 };
        // The lee side right of the ridge, then left of it. A rafter is the
        // whole of one side, its ridge at x = span.
        if i.kind != RoofKind::Rafter {
            let mut v = Vec::new();
            push(&mut v, a, ridge, i.windward(), i.windward(), "Windward snow");
            push(&mut v, ridge, b, i.lee(), i.lee(), "Leeward snow");
            push(&mut v, ridge, (ridge + i.surcharge().1).min(b), i.surcharge().0, i.surcharge().0, "Leeward surcharge");
            set("S", "unbalanced, right side lee", v);
        }
        if i.kind != RoofKind::Girder {
            let mut v = Vec::new();
            push(&mut v, a, ridge, i.lee(), i.lee(), "Leeward snow");
            push(&mut v, (ridge - i.surcharge().1).max(a), ridge, i.surcharge().0, i.surcharge().0, "Leeward surcharge");
            if i.kind != RoofKind::Rafter {
                push(&mut v, ridge, b, i.windward(), i.windward(), "Windward snow");
            }
            set("S", if i.kind == RoofKind::Rafter { "unbalanced, this side lee" } else { "unbalanced, left side lee" }, v);
        }
    }
    if i.step_at != StepAt::None {
        if i.drift_psf > 0.0 && i.drift_ft > 0.0 {
            let mut v = Vec::new();
            balanced(&mut v);
            taper(&mut v, i.step_at, i.drift_psf, i.drift_ft, (a, b), "Drift");
            if i.step_at == StepAt::Beside {
                let w = beside(i).0;
                push(&mut v, a, b, w, w, "Drift");
            }
            set("S", "drift at the roof step", v);
        }
        if i.sliding_psf > 0.0 && i.sliding_ft > 0.0 {
            let mut v = Vec::new();
            balanced(&mut v);
            let (from, to, w) = match i.step_at {
                StepAt::Low => (a, (a + i.sliding_ft).min(b), i.sliding_psf),
                StepAt::Beside => (a, b, beside(i).1),
                _ => ((b - i.sliding_ft).max(a), b, i.sliding_psf),
            };
            push(&mut v, from, to, w, w, "Sliding snow");
            set("S", "sliding from the upper roof", v);
        }
    }
    if i.ice_psf > 0.0 {
        let mut v = Vec::new();
        push(&mut v, a, 0.0, i.ice_psf, i.ice_psf, "Eave ice");
        push(&mut v, l, b, i.ice_psf, i.ice_psf, "Eave ice");
        set("S", "ice on the eaves", v);
    }
    let mut up = |name: &str, roof: f64, overhang: f64| {
        let mut v = Vec::new();
        push(&mut v, a, 0.0, -overhang, -overhang, "Wind up, overhang");
        push(&mut v, 0.0, l, -roof, -roof, "Wind up");
        push(&mut v, l, b, -overhang, -overhang, "Wind up, overhang");
        set("W", name, v);
    };
    up("up", i.wind_up(), i.wind_overhang());
    if let Some((roof, overhang)) = i.wind_corner() {
        up(CORNER, roof, overhang);
    }
    let mut v = Vec::new();
    push(&mut v, a, b, i.wind_down(), i.wind_down(), "Wind down");
    set("W", "down", v);
    out
}

/// Load at `x` of strips, taking the left side where they meet.
fn intensity(strips: &[Strip], x: f64) -> f64 {
    strips.iter().filter(|s| x > s.from && x <= s.to + 1e-9).map(|s| s.w0 + (s.w1 - s.w0) * (x - s.from) / (s.to - s.from)).sum()
}

/// What each load is on the member, plf, with its reactions.
fn load_sets(i: &RoofInput) -> Vec<LoadSet> {
    let mut sets = area_sets(i);
    let width = i.spacing_in / 12.0;
    for s in &mut sets {
        if i.kind == RoofKind::Girder {
            // The girder holds the right end of each truss it carries, and
            // half a space of roof on its own other side.
            let r = reactions(&s.strips, i.carried_ft).1;
            let own = intensity(&s.strips, i.carried_ft) * width / 2.0;
            s.strips = vec![Strip { from: 0.0, to: i.span_ft, w0: r + own, w1: r + own, what: format!("From trusses, {}", if s.name.is_empty() { &s.case } else { &s.name }) }];
        } else {
            for t in &mut s.strips {
                t.w0 *= width;
                t.w1 *= width;
            }
        }
        (s.low, s.high) = reactions(&s.strips, i.span_ft);
    }
    sets
}

/// One ASD combination with one arrangement of the snow and the wind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoofCombo {
    /// "D + 0.7S (unbalanced, right side lee)".
    pub name: String,
    pub cite: String,
    /// Factors on D, L, S, Lr, W.
    pub k: [f64; 5],
    pub cd: f64,
    /// Load sets used, by index, in the order of `k`; none where the factor
    /// or the load is zero.
    pub sets: [Option<usize>; 5],
    pub low: f64,
    pub high: f64,
}

/// One check: a demand beside what is allowed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoofItem {
    pub name: String,
    pub demand: f64,
    pub capacity: f64,
    pub unit: String,
    pub ratio: f64,
    pub combo: String,
}

fn item(name: &str, demand: f64, capacity: f64, unit: &str, combo: &str) -> RoofItem {
    let demand = demand.max(0.0);
    let ratio = if demand <= 0.0 { 0.0 } else if capacity > 0.0 { demand / capacity } else { f64::MAX };
    RoofItem { name: name.into(), demand, capacity, unit: unit.into(), ratio, combo: combo.into() }
}

/// The tie at the bearings and what one holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TieChoice {
    pub model: String,
    pub each: f64,
    pub up: f64,
    pub f1: f64,
    pub f2: f64,
    pub member_fasteners: String,
    pub wall_fasteners: String,
    /// The lightest that holds the uplift was taken.
    pub picked: bool,
}

/// A sawn rafter's section, stresses and the combination behind each check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RafterCheck {
    pub b: f64,
    pub d: f64,
    pub s: f64,
    pub i: f64,
    pub fb: f64,
    pub fv: f64,
    pub e: f64,
    pub e_min: f64,
    pub cf: f64,
    pub cr: f64,
    /// Depth cut out by the birdsmouth, and what is left, square to the rafter.
    pub notch: f64,
    pub dn: f64,
    /// In-span sagging moment (lb-ft), its CD and Fb′.
    pub m: f64,
    pub m_cd: f64,
    pub m_combo: String,
    pub fb_adj: f64,
    /// Shear square to the rafter at the birdsmouth and at the top, lb.
    pub v_low: f64,
    pub v_low_cd: f64,
    pub v_high: f64,
    pub v_high_cd: f64,
    /// Tail moment at the wall.
    pub m_tail: f64,
    pub m_tail_cd: f64,
    /// Net uplift moment, with the bottom edge in compression.
    pub m_up: f64,
    pub m_up_combo: String,
    pub cd_up: f64,
    pub lu_up_ft: f64,
    pub le_in: f64,
    pub rb: f64,
    pub fbe: f64,
    pub fb_star_up: f64,
    pub cl: f64,
    /// Square to the rafter, with the limits on its sloped length.
    pub live_in: f64,
    pub total_in: f64,
    pub live_limit_in: f64,
    pub total_limit_in: f64,
    pub live_combo: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HangerCheck {
    pub model: String,
    pub face_fasteners: String,
    pub rafter_fasteners: String,
    pub cd: f64,
    pub down: f64,
    pub up: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RidgeCheck {
    /// Service line loads from the rafters: D, L, S, Lr, plf.
    pub w: [f64; 4],
    /// Wind uplift on it, strength level, plf.
    pub w_up: f64,
    pub snow_name: String,
    pub sides: f64,
    pub label: String,
    pub b: f64,
    pub d: f64,
    pub weight_plf: f64,
    pub combo: String,
    /// The governing combination's line load, plf, and its moment, lb-ft.
    pub w_total: f64,
    pub span_ft: f64,
    pub m: f64,
    pub ratio: f64,
    pub governs: String,
    pub items: Vec<RoofItem>,
    /// Unfactored reaction at each end, for the post under it.
    pub post: CaseLoads,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LedgerCheck {
    pub nominal: String,
    pub d: f64,
    pub need: f64,
    pub nail: String,
    pub modes: YieldModes,
    /// Reference value used: the yield equations' or the engineer's.
    pub z: f64,
    pub cd: f64,
    pub per_stud: f64,
    /// ASD load each stud takes, down (at `cd`) and up, lb.
    pub down: f64,
    pub up: f64,
}

/// One row of the sizing table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RafterOption {
    pub nominal: Nominal,
    pub spacing_in: f64,
    pub ratio: f64,
    pub governs: String,
    pub passes: bool,
    /// Board feet for each square foot of roof.
    pub bf_per_sf: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoofResult {
    pub label: String,
    pub cos: f64,
    pub trib_ft: f64,
    pub sloped_ft: f64,
    pub sets: Vec<LoadSet>,
    pub combos: Vec<RoofCombo>,
    /// Indexes into `combos`: largest down at each bearing, and the least
    /// (most uplift).
    pub down: [usize; 2],
    pub up: [usize; 2],
    /// Net uplift at each bearing, lb, positive up, ASD; 0 when held down.
    pub uplift: [f64; 2],
    pub fc_perp: f64,
    pub bearing_b: f64,
    pub tie: TieChoice,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rafter: Option<RafterCheck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hanger: Option<HangerCheck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ridge: Option<RidgeCheck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ledger: Option<LedgerCheck>,
    pub items: Vec<RoofItem>,
    /// Unfactored reactions by case at each bearing: lb from one member, and
    /// plf along the wall. Wind is the uplift, negative.
    pub links: Vec<CaseLoads>,
    pub links_plf: Vec<CaseLoads>,
    /// The bearing with the larger reaction.
    pub link: CaseLoads,
    pub ratio: f64,
    pub passes: bool,
    /// A site value the check needs and does not have. It never passes then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
    pub notes: Vec<String>,
}

impl RoofResult {
    pub fn item(&self, name: &str) -> Option<&RoofItem> {
        self.items.iter().find(|i| i.name == name)
    }

    /// The set of `case` with the largest reaction at bearing `end`.
    pub fn largest(&self, case: &str, end: usize) -> Option<&LoadSet> {
        self.sets.iter().filter(|s| s.case == case).max_by(|a, b| [a.low, a.high][end].total_cmp(&[b.low, b.high][end]))
    }
}

/// The nail's reference lateral value through the ledger into a stud, the
/// wall sheathing counted as thickness but not as bearing.
pub fn nail_value(i: &RoofInput) -> Result<YieldModes, String> {
    let (d, len, fyb) = nail(&i.ledger_nail).ok_or_else(|| format!("\"{}\" is not a nail SES knows", i.ledger_nail))?;
    let lm = len - 1.5 - i.ledger_gap_in.max(0.0);
    if lm < 6.0 * d {
        return Err(format!("{} goes {lm:.2} in into the stud, under 6D = {:.2} in: use a longer fastener", i.ledger_nail, 6.0 * d));
    }
    let g = |s: Species| crate::values(s, Grade::No2).g;
    Ok(yield_modes(d, 1.5, lm, fe_small(g(i.species)), fe_small(g(i.plate_species)), fyb))
}

pub(crate) fn hanger_of(i: &RoofInput) -> Option<&'static RafterHanger> {
    rafter_hanger(i.nominal.label(), i.kind.has_ledger())
}

/// The ties this member can use, least uplift first.
pub fn tie_list(i: &RoofInput) -> Vec<&'static Tie> {
    let plies = i.plies_n() as u32;
    if i.kind == RoofKind::Girder && plies > 1 {
        girder_ties().iter().filter(|t| t.plies == plies).collect()
    } else {
        ties().iter().collect()
    }
}

/// Both pieces a tie nails to are in the maker's DF/SP column.
pub fn dense_tie(i: &RoofInput) -> bool {
    dense(i.plate_species) && (i.kind.is_truss() || dense(i.species))
}

fn pick_tie(i: &RoofInput, o: &OwnValues, uplift: f64) -> Result<TieChoice, String> {
    let list = tie_list(i);
    let each = i.ties_each.round().max(1.0);
    let dense = dense_tie(i);
    let make = |t: &Tie, picked: bool| {
        let h = t.held(dense);
        TieChoice {
            model: t.model.clone(),
            each,
            up: o.tie_up_lb.unwrap_or(h.up),
            f1: h.f1,
            f2: h.f2,
            member_fasteners: t.member_fasteners.clone(),
            wall_fasteners: t.wall_fasteners.clone(),
            picked,
        }
    };
    if i.tie.trim().is_empty() || i.tie == "auto" {
        let all: Vec<TieChoice> = list.iter().map(|t| make(t, true)).collect();
        let pass = all.iter().find(|t| unity(i, t, uplift) <= 1.0).or(all.last());
        return pass.cloned().ok_or_else(|| "SES has no tiedown for a girder of this many plies".to_string());
    }
    // A tie of the other table (plies changed after it was picked) is still
    // looked up by name.
    ties()
        .iter()
        .chain(girder_ties())
        .find(|t| t.model.eq_ignore_ascii_case(i.tie.trim()))
        .map(|t| make(t, false))
        .ok_or_else(|| format!("\"{}\" is not a tie SES has values for", i.tie))
}

/// The maker's Unity Equation for loads in more than one direction.
fn unity(i: &RoofInput, t: &TieChoice, uplift: f64) -> f64 {
    let part = |load: f64, one: f64| if load <= 0.0 { 0.0 } else if one > 0.0 { load / (one * t.each) } else { f64::MAX };
    part(uplift, t.up) + part(i.lateral_along_lb, t.f1) + part(i.lateral_across_lb, t.f2)
}

fn positive(v: f64, what: &str) -> Result<(), String> {
    if v > 0.0 && v.is_finite() { Ok(()) } else { Err(format!("{what} must be more than zero")) }
}

fn combos_of(i: &RoofInput, o: &OwnValues, sets: &[LoadSet]) -> Result<Vec<RoofCombo>, String> {
    let cd_of = |c: &WoodCombo| -> Result<f64, String> {
        let own = match c.duration {
            "permanent" => o.cd_dead,
            "ten_years" => o.cd_live,
            "two_months" => o.cd_snow,
            "seven_days" => o.cd_roof_live,
            _ => o.cd_wind,
        };
        own.map_or_else(|| crate::combos::cd(c.duration), Ok)
    };
    let of = |case: &str| -> Vec<Option<usize>> { (0..sets.len()).filter(|k| sets[*k].case == case).map(Some).collect() };
    let or_none = |v: Vec<Option<usize>>, k: f64| if k == 0.0 || v.is_empty() { vec![None] } else { v };
    let mut out = Vec::new();
    for c in crate::combos::asd(&i.asce7, true)?.iter().filter(|c| c.k[5] == 0.0) {
        let k = [c.k[0], c.k[1], c.k[2], c.k[3], c.k[4]];
        // Less than the whole dead load: it is there to resist uplift.
        let dead = or_none(of(if k[0] < 1.0 { "D0" } else { "D" }), k[0])[0];
        let live = or_none(of("L"), k[1])[0];
        let roof = or_none(of("Lr"), k[3])[0];
        let cd = cd_of(c)?;
        for snow in or_none(of("S"), k[2]) {
            for wind in or_none(of("W"), k[4]) {
                let used = [dead, live, snow, roof, wind];
                let sum = |end: fn(&LoadSet) -> f64| -> f64 { used.iter().zip(k).filter_map(|(s, k)| s.map(|s| k * end(&sets[s]))).sum() };
                let words: Vec<&str> = [snow.map(|s| sets[s].name.as_str()), wind.map(|w| match sets[w].name.as_str() {
                    "up" => "wind up",
                    CORNER => "wind up at a corner",
                    _ => "wind down",
                })].into_iter().flatten().collect();
                out.push(RoofCombo {
                    name: if words.is_empty() { c.name.clone() } else { format!("{} ({})", c.name, words.join(", ")) },
                    cite: c.cite.clone(),
                    k,
                    cd,
                    sets: used,
                    low: sum(|s| s.low),
                    high: sum(|s| s.high),
                });
            }
        }
    }
    Ok(out)
}

/// The factored strips of a combination, as they act down on the plan.
pub fn factored(c: &RoofCombo, sets: &[LoadSet]) -> Vec<Strip> {
    bending_strips(c, sets, 1.0)
}

/// One load line for strips that overlap: a piece between each two places
/// where a load starts or stops.
pub fn merged(strips: &[Strip]) -> Vec<Strip> {
    let mut xs: Vec<f64> = strips.iter().flat_map(|s| [s.from, s.to]).collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let mut out: Vec<Strip> = Vec::new();
    for p in xs.windows(2) {
        let on = |x: f64| -> f64 { strips.iter().filter(|s| s.from <= p[0] + 1e-6 && s.to >= p[1] - 1e-6).map(|s| s.w0 + (s.w1 - s.w0) * (x - s.from) / (s.to - s.from)).sum() };
        let (w0, w1) = (on(p[0]), on(p[1]));
        match out.last_mut() {
            Some(l) if (l.w0 - l.w1).abs() < 1e-6 && (w0 - w1).abs() < 1e-6 && (l.w1 - w0).abs() < 1e-6 => l.to = p[1],
            _ => push(&mut out, p[0], p[1], w0, w1, ""),
        }
    }
    out
}

/// The factored strips of a combination as they bend the rafter: wind is
/// square to it, so its line load is over cos² on the plan.
fn bending_strips(c: &RoofCombo, sets: &[LoadSet], cos: f64) -> Vec<Strip> {
    let mut out = Vec::new();
    for (j, s) in c.sets.iter().enumerate() {
        let Some(s) = s else { continue };
        let k = if j == 4 { c.k[j] / (cos * cos) } else { c.k[j] };
        out.extend(sets[*s].strips.iter().map(|t| Strip { w0: k * t.w0, w1: k * t.w1, ..t.clone() }));
    }
    out
}

const STATIONS: usize = 240;

/// Midspan-region deflection of the span between the bearings, in, down +,
/// for strips in plf on the plan and EI in lb·in². Returns the largest.
fn deflection(strips: &[Strip], span: f64, ei: f64) -> f64 {
    let r = reactions(strips, span);
    let h = span / STATIONS as f64;
    let curv: Vec<f64> = (0..=STATIONS).map(|k| at(strips, r, span, k as f64 * h).1 * 12.0 / ei).collect();
    let h_in = h * 12.0;
    // Slope and drop by the trapezoid rule, then the chord taken out.
    let (mut slope, mut y) = (0.0, vec![0.0]);
    for k in 1..=STATIONS {
        let next = slope + (curv[k - 1] + curv[k]) / 2.0 * h_in;
        y.push(y[k - 1] + (slope + next) / 2.0 * h_in - (curv[k] - curv[k - 1]) * h_in * h_in / 12.0);
        slope = next;
    }
    let end = y[STATIONS];
    y.iter().enumerate().map(|(k, v)| end * k as f64 / STATIONS as f64 - v).fold(0.0, f64::max)
}

struct Worst {
    value: f64,
    over_cd: f64,
    cd: f64,
    name: String,
}

impl Worst {
    fn new() -> Self {
        Worst { value: 0.0, over_cd: 0.0, cd: 1.0, name: String::new() }
    }

    fn see(&mut self, value: f64, c: &RoofCombo) {
        if value / c.cd > self.over_cd + 1e-9 {
            *self = Worst { value, over_cd: value / c.cd, cd: c.cd, name: c.name.clone() };
        }
    }
}

fn check_rafter(i: &RoofInput, o: &OwnValues, sets: &[LoadSet], combos: &[RoofCombo]) -> Result<(RafterCheck, Vec<RoofItem>), String> {
    let sec = SawnSection::from_nominal(i.nominal);
    let class = width_class(sec.d);
    let v = lumber(&i.stock(), class)?;
    let (fb, fv, e, e_min) = (o.fb.unwrap_or(v.fb), o.fv.unwrap_or(v.fv), o.e.unwrap_or(v.e), o.e_min.unwrap_or(v.e_min));
    let cf = match o.cf {
        Some(cf) => cf,
        None => size_factors(&i.stock(), class, false)?.fb,
    };
    let cr = match o.cr {
        Some(cr) => cr,
        None => look("4.3.9", &[if i.spacing_in <= 24.0 { "repetitive" } else { "other" }], "Cr")?,
    };
    let cos = i.cos();
    let sin = (1.0 - cos * cos).max(0.0).sqrt();
    let l = i.span_ft;
    let notch = i.cut_in.max(0.0) * sin;
    let dn = sec.d - notch;
    if dn <= 0.0 {
        return Err(format!("The birdsmouth cuts {notch:.2} in, through the whole {}", i.nominal.label()));
    }

    let (mut m, mut tail, mut low, mut high, mut up) = (Worst::new(), Worst::new(), Worst::new(), Worst::new(), Worst::new());
    for c in combos {
        let strips = bending_strips(c, sets, cos);
        let r = reactions(&strips, l);
        // Where the shear crosses zero is not needed: the grid also holds
        // every place a load starts or stops.
        let mut xs: Vec<f64> = (1..STATIONS).map(|k| l * k as f64 / STATIONS as f64).collect();
        xs.extend(strips.iter().flat_map(|s| [s.from, s.to]).filter(|x| *x > 0.0 && *x < l));
        let ms: Vec<f64> = xs.iter().map(|x| at(&strips, r, l, *x).1).collect();
        m.see(ms.iter().copied().fold(0.0, f64::max), c);
        let at_wall = at(&strips, r, l, 0.0).1;
        tail.see(-at_wall, c);
        if c.sets[4].is_some_and(|w| sets[w].name != "down") {
            up.see(-ms.iter().copied().fold(0.0, f64::min), c);
        }
        low.see((at(&strips, r, l, 1e-9).0 * cos).abs(), c);
        high.see((at(&strips, r, l, l - 1e-9).0 * cos).abs(), c);
    }

    let fb_adj = fb * m.cd * cf * cr;
    let fb_of = |m_ft: f64, d: f64| m_ft * 12.0 / (sec.b * d * d / 6.0);

    // Uplift: the bottom edge is in compression and may be free.
    let lu_up_ft = o.lu_up_ft.unwrap_or(l / cos).max(0.0);
    let lu = lu_up_ft * 12.0;
    let slender = lu / sec.d;
    let le_in = if slender < 7.0 { 2.06 * lu } else { 1.63 * lu + 3.0 * sec.d };
    let rb = (le_in * sec.d / (sec.b * sec.b)).sqrt();
    let fbe = if rb > 0.0 { 1.20 * e_min / (rb * rb) } else { 0.0 };
    let fb_star_up = fb * up.cd * cf * cr;
    let cl = beam_stability(le_in, fbe, fb_star_up);

    // Deflection square to the rafter: the plan's over cos², on a limit of
    // the sloped length.
    let ei = e * sec.i;
    let (mut live_in, mut live_combo, mut total_in) = (0.0f64, String::from("none"), 0.0f64);
    for c in combos.iter().filter(|c| c.k[4] == 0.0) {
        let all = bending_strips(c, sets, cos);
        let mut transient = c.clone();
        transient.sets[0] = None;
        let t = deflection(&bending_strips(&transient, sets, cos), l, ei) / (cos * cos);
        if t > live_in {
            (live_in, live_combo) = (t, c.name.clone());
        }
        total_in = total_in.max(deflection(&all, l, ei) / (cos * cos));
    }
    let limit = |n: f64| l / cos * 12.0 / n;

    let k = RafterCheck {
        b: sec.b,
        d: sec.d,
        s: sec.s,
        i: sec.i,
        fb,
        fv,
        e,
        e_min,
        cf,
        cr,
        notch,
        dn,
        m: m.value,
        m_cd: m.cd,
        m_combo: m.name.clone(),
        fb_adj,
        v_low: low.value,
        v_low_cd: low.cd,
        v_high: high.value,
        v_high_cd: high.cd,
        m_tail: tail.value,
        m_tail_cd: tail.cd,
        m_up: up.value,
        m_up_combo: up.name.clone(),
        cd_up: up.cd,
        lu_up_ft,
        le_in,
        rb,
        fbe,
        fb_star_up,
        cl,
        live_in,
        total_in,
        live_limit_in: limit(i.live_limit),
        total_limit_in: limit(i.total_limit),
        live_combo: live_combo.clone(),
    };
    let notched = 2.0 / 3.0 * fv * low.cd * sec.b * dn * (dn / sec.d).powi(2);
    let whole = 2.0 / 3.0 * fv * high.cd * sec.b * sec.d;
    let mut items = vec![
        item("Rafter bending", fb_of(k.m, sec.d), fb_adj, "psi", &m.name),
        item("Shear at the birdsmouth", low.value, notched, "lb", &low.name),
        item("Shear at the top", high.value, whole, "lb", &high.name),
        item("Rafter live deflection", live_in, k.live_limit_in, "in", &live_combo),
        item("Rafter total deflection", total_in, k.total_limit_in, "in", "dead + transient"),
        item("Birdsmouth depth", notch, sec.d / 4.0, "in", "the cut"),
    ];
    if tail.value > 0.0 {
        items.push(item("Rafter tail", fb_of(tail.value, dn), fb * tail.cd * cf * cr, "psi", &tail.name));
    }
    if up.value > 0.0 {
        items.push(item("Rafter bending in uplift", fb_of(up.value, sec.d), fb_star_up * cl, "psi", &up.name));
        if rb > 50.0 {
            items.push(item("Slenderness in uplift", rb, 50.0, "", &up.name));
        }
    }
    Ok((k, items))
}

fn ridge_tries(i: &RoofInput) -> Vec<SizeTry> {
    i.ridge_stock.as_ref().map_or_else(SizeTry::defaults, SizeTry::of)
        .into_iter()
        .filter(|t| match i.ridge_family.as_str() {
            "sawn" => matches!(t, SizeTry::Sawn { .. }),
            "scl" => matches!(t, SizeTry::Scl { .. }),
            "glulam" => matches!(t, SizeTry::Glulam { .. }),
            _ => true,
        })
        .collect()
}

fn check_ridge(i: &RoofInput, sets: &[LoadSet]) -> Result<RidgeCheck, String> {
    positive(i.ridge_span_ft, "The ridge beam span")?;
    let per = 12.0 / i.spacing_in;
    let sides = if i.ridge_both_sides { 2.0 } else { 1.0 };
    let of = |case: &str| sets.iter().filter(|s| s.case == case).map(|s| s.high).fold(0.0, f64::max) * per * sides;
    // Unbalanced snow is lee on one side and windward on the other; every
    // other arrangement is the same on both.
    let windward = {
        let mut v = Vec::new();
        push(&mut v, -i.overhang_ft.max(0.0), i.span_ft, i.windward(), i.windward(), "Windward snow");
        reactions(&v, i.span_ft).1
    };
    let (snow, snow_name) = sets
        .iter()
        .filter(|s| s.case == "S")
        .map(|s| {
            let one = s.high * per;
            (if s.name.starts_with("unbalanced") { one + (sides - 1.0) * windward } else { sides * one }, s.name.clone())
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap_or_default();
    let w = [of("D"), of("L"), snow, of("Lr")];
    let w_up = -sets.iter().filter(|s| s.case == "W" && s.name == "up").map(|s| s.high).fold(0.0, f64::min) * per * sides;

    let mut load = ses_calc::loads::TypedLoad::entered("Rafters");
    for (case, v) in [("dead", w[0]), ("live", w[1]), ("snow", w[2]), ("roof_live", w[3])] {
        load.set_amount(case, v, "plf");
    }
    let end = Support { on: BearsOn::Post, length_in: i.ridge_seat_in, ..Support::default() };
    let base = WoodBeamInput {
        supports: vec![end.clone(), Support { x_ft: i.ridge_span_ft, ..end }],
        positions_to: PositionsTo::Center,
        loads: vec![load],
        live_limit: i.live_limit,
        total_limit: i.total_limit,
        max_depth_in: i.ridge_max_depth_in,
        asce7: i.asce7.clone(),
        ..WoodBeamInput::default()
    };
    let tries = ridge_tries(i);
    let options = size_options(&base, &tries);
    // The lightest that passes in the first family with one; with none, the
    // one that comes closest.
    let best = options
        .iter()
        .find(|o| o.passes)
        .or_else(|| options.iter().min_by(|a, b| a.ratio.total_cmp(&b.ratio)))
        .ok_or("No ridge beam section fits the greatest depth allowed")?;
    let mut trial = base.with_pick(&best.pick);
    trial.species = best.stock.species;
    trial.grading = best.stock.grading;
    trial.grade = best.stock.grade;
    trial.msr = best.stock.msr.clone();
    debug_assert!(matches!(trial.member, MemberKind::Sawn | MemberKind::Scl | MemberKind::Glulam) || products::scl(&trial.scl).is_some());
    let r = check_beam(&trial)?;
    let c = r.combos.iter().find(|c| c.name == r.governing_combo).ok_or("the ridge beam has no governing combination")?;
    let total = [w[0] + r.section.weight_plf, w[1], w[2], w[3]];
    let post: Vec<CaseLoad> = [LoadCase::Dead, LoadCase::Live, LoadCase::Snow, LoadCase::RoofLive]
        .into_iter()
        .zip(total)
        .map(|(case, w)| CaseLoad::new(case, w * i.ridge_span_ft / 2.0, 0.0, 0.0))
        .chain([CaseLoad::new(LoadCase::Wind, -w_up * i.ridge_span_ft / 2.0, 0.0, 0.0)])
        .collect();
    Ok(RidgeCheck {
        w,
        w_up,
        snow_name,
        sides,
        label: r.section.label.clone(),
        b: r.section.b,
        d: r.section.d,
        weight_plf: r.section.weight_plf,
        combo: c.name.clone(),
        w_total: total.iter().zip(c.k).map(|(w, k)| w * k).sum(),
        span_ft: i.ridge_span_ft,
        m: c.m,
        ratio: r.ratio,
        governs: r.items.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)).map(|x| x.name.clone()).unwrap_or_default(),
        items: r.items.iter().map(|x| item(&x.name, x.demand, x.capacity, &x.unit, &x.combo)).collect(),
        post: CaseLoads::new(post),
    })
}

fn check_ledger(i: &RoofInput, o: &OwnValues, combos: &[RoofCombo], uplift: f64) -> Result<LedgerCheck, String> {
    positive(i.stud_spacing_in, "The stud spacing")?;
    let modes = nail_value(i)?;
    let z = o.nail_z_lb.unwrap_or(modes.z);
    let share = i.stud_spacing_in / i.spacing_in;
    let worst = combos.iter().max_by(|a, b| (a.high / a.cd).total_cmp(&(b.high / b.cd))).ok_or("no combinations")?;
    let (down, up) = (worst.high.max(0.0) * share, uplift * share);
    let cd_w = o.cd_wind.map_or_else(|| crate::combos::cd("ten_minutes"), Ok)?;
    let need_nails = (down / (z * worst.cd)).max(up / (z * cd_w)).ceil().max(2.0);
    let per_stud = i.nails_per_stud.map(|n| n.round().max(1.0)).unwrap_or(need_nails);
    let need = if i.by_maker { i.heel_in } else { SawnSection::from_nominal(i.nominal).d / i.cos() };
    let sizes = [Nominal::N2x6, Nominal::N2x8, Nominal::N2x10, Nominal::N2x12];
    let depth = |n: &Nominal| SawnSection::from_nominal(*n).d;
    let pick = sizes.iter().find(|n| depth(n) + 1e-6 >= need).unwrap_or(&Nominal::N2x12);
    Ok(LedgerCheck { nominal: pick.label().into(), d: depth(pick), need, nail: i.ledger_nail.clone(), modes, z, cd: worst.cd, per_stud, down, up })
}

fn index_by(combos: &[RoofCombo], key: impl Fn(&RoofCombo) -> f64) -> usize {
    (0..combos.len()).fold(0, |best, k| if key(&combos[k]) > key(&combos[best]) + 1e-9 { k } else { best })
}

/// The loads by case at a bearing, `k` times each. Snow is its worst
/// arrangement; wind is the uplift, away from the corners.
fn case_loads(sets: &[LoadSet], end: usize, k: f64) -> CaseLoads {
    let r = |s: &LoadSet| [s.low, s.high][end];
    let most = |case: &str| sets.iter().filter(|s| s.case == case).map(r).fold(0.0, f64::max);
    let up = sets.iter().filter(|s| s.case == "W" && s.name == "up").map(r).fold(0.0, f64::min);
    CaseLoads::new(
        [(LoadCase::Dead, most("D")), (LoadCase::Live, most("L")), (LoadCase::Snow, most("S")), (LoadCase::RoofLive, most("Lr")), (LoadCase::Wind, up)]
            .into_iter()
            .map(|(c, v)| CaseLoad::new(c, k * v, 0.0, 0.0))
            .collect(),
    )
}

/// The check of the member on the sheet, with its own size.
pub fn check(i: &RoofInput) -> Result<RoofResult, String> {
    let mut r = check_member(i)?;
    if i.kind == RoofKind::Rafter {
        let ridge = check_ridge(i, &r.sets)?;
        r.items.push(RoofItem { name: "Ridge beam".into(), demand: ridge.ratio, capacity: 1.0, unit: "".into(), ratio: ridge.ratio, combo: format!("{}, {}", ridge.governs.to_lowercase(), ridge.combo) });
        r.notes.push(format!("Ridge beam: open a wood beam sheet for {} to print its full check and size its posts. It must be held up at both ends down to the footing.", ridge.label));
        if ridge.w_up > 0.0 {
            r.notes.push("Tie the ridge beam down to its posts for the wind uplift in its reaction.".into());
        }
        r.ridge = Some(ridge);
    }
    r.ratio = r.items.iter().map(|x| x.ratio).fold(0.0, f64::max);
    r.passes = r.ratio <= 1.0 && r.missing.is_none();
    Ok(r)
}

/// Everything but the ridge beam, which does not change with the rafter.
fn check_member(i: &RoofInput) -> Result<RoofResult, String> {
    positive(i.span_ft, "The span")?;
    positive(i.spacing_in, "The spacing")?;
    positive(i.seat_in, "The bearing length")?;
    if i.kind == RoofKind::Girder {
        positive(i.carried_ft, "The span of the trusses the girder carries")?;
    }
    if !(0.0..=24.0).contains(&i.slope_in12) {
        return Err("The slope must be from 0 to 24 on 12".into());
    }
    positive(i.live_limit.min(i.total_limit), "The deflection limit")?;
    let o = i.own_now();
    let cos = i.cos();
    let sets = load_sets(i);
    let combos = combos_of(i, &o, &sets)?;
    if combos.is_empty() {
        return Err("The code library has no ASD combinations for this edition".into());
    }
    let down = [index_by(&combos, |c| c.low), index_by(&combos, |c| c.high)];
    let up = [index_by(&combos, |c| -c.low), index_by(&combos, |c| -c.high)];
    let uplift = [(-combos[up[0]].low).max(0.0), (-combos[up[1]].high).max(0.0)];

    // Bearing on the plate, and the tie. A truss has both at both ends.
    let mut items = Vec::new();
    let missing = i.missing();
    let mut notes: Vec<String> = missing.iter().cloned().collect();
    let fc_perp = o.fc_perp.unwrap_or(crate::values(i.plate_species, Grade::No2).fc_perp);
    let b = 1.5 * i.plies_n();
    let (r_down, r_name) = if i.kind.is_truss() && combos[down[1]].high > combos[down[0]].low { (combos[down[1]].high, &combos[down[1]].name) } else { (combos[down[0]].low, &combos[down[0]].name) };
    items.push(item("Bearing on the plate", r_down / (b * i.seat_in), fc_perp, "psi", r_name));
    let (r_up, up_name) = if i.kind.is_truss() && uplift[1] > uplift[0] { (uplift[1], &combos[up[1]].name) } else { (uplift[0], &combos[up[0]].name) };
    let tie = pick_tie(i, &o, r_up)?;
    let u = unity(i, &tie, r_up);
    let lateral = i.lateral_along_lb > 0.0 || i.lateral_across_lb > 0.0;
    items.push(RoofItem {
        name: "Uplift tie".into(),
        demand: if lateral { u } else { r_up },
        capacity: if lateral { 1.0 } else { tie.up * tie.each },
        unit: if lateral { "" } else { "lb" }.into(),
        ratio: u,
        combo: up_name.clone(),
    });

    let mut rafter = None;
    let mut hanger = None;
    if i.sizes_member() {
        let (k, more) = check_rafter(i, &o, &sets, &combos)?;
        items.extend(more);
        rafter = Some(k);
        let model = hanger_of(i);
        if model.is_none() && (o.hanger_down_lb.is_none() || o.hanger_up_lb.is_none()) {
            notes.push(format!("SES has no sloped hanger for a {}: enter the hanger's allowable loads, or the top end is not checked.", i.nominal.label()));
        }
        if model.is_some() || (o.hanger_down_lb.is_some() && o.hanger_up_lb.is_some()) {
            let good = dense(i.species);
            let cap = |cd: f64| o.hanger_down_lb.unwrap_or_else(|| model.map_or(0.0, |h| h.down(good, cd, i.slope_in12 > 12.0)));
            let worst = combos.iter().max_by(|a, b| (a.high / cap(a.cd)).total_cmp(&(b.high / cap(b.cd)))).expect("combinations are never empty");
            let h = HangerCheck {
                model: model.map_or("the hanger you entered".into(), |h| h.model.clone()),
                face_fasteners: model.map(|h| h.face_fasteners.clone()).unwrap_or_default(),
                rafter_fasteners: model.map(|h| h.rafter_fasteners.clone()).unwrap_or_default(),
                cd: worst.cd,
                down: cap(worst.cd),
                up: o.hanger_up_lb.unwrap_or_else(|| model.map_or(0.0, |h| h.up(good))),
            };
            items.push(item("Hanger, down", worst.high, h.down, "lb", &worst.name));
            items.push(item("Hanger, uplift", uplift[1], h.up, "lb", &combos[up[1]].name));
            hanger = Some(h);
        }
    } else if i.kind == RoofKind::Jack {
        notes.push(format!("The jack truss maker supplies the hanger at the ledger: {:.0} lb down, {:.0} lb up (ASD).", combos[down[1]].high, uplift[1]));
    }

    let mut ledger = None;
    if i.kind.has_ledger() {
        let k = check_ledger(i, &o, &combos, uplift[1])?;
        let cd_w = o.cd_wind.map_or_else(|| crate::combos::cd("ten_minutes"), Ok)?;
        let name = &combos.iter().max_by(|a, b| (a.high / a.cd).total_cmp(&(b.high / b.cd))).expect("not empty").name;
        items.push(item("Ledger nails, down", k.down, k.per_stud * k.z * k.cd, "lb", name));
        items.push(item("Ledger nails, uplift", k.up, k.per_stud * k.z * cd_w, "lb", &combos[up[1]].name));
        // The size is taken to cover the jack's end, so this is a check only
        // when no 2x is deep enough.
        if k.need > k.d + 1e-6 {
            items.push(item("Ledger depth", k.need, k.d, "in", "the cut end"));
        }
        if k.per_stud > 5.0 {
            notes.push(format!("{} nails in each stud is a lot for a {} ledger: use structural screws and enter their value.", k.per_stud, k.nominal));
        }
        ledger = Some(k);
    }

    if i.kind.is_truss() {
        notes.push("The truss, its plates and its web bracing are the manufacturer's design (deferred submittal). Give them these loads; compare the reactions on their sheets with these.".into());
        if i.kind == RoofKind::Girder {
            notes.push("The hangers that hold the carried trusses on the girder are part of the truss submittal.".into());
        }
    } else {
        notes.push("Rafters need a ridge beam or a ledger that carries their top ends. With ceiling ties and no ridge beam they push the walls out, and this check does not cover that.".into());
    }
    if i.unbalanced && i.kind != RoofKind::Jack && !i.has_unbalanced() {
        notes.push("Unbalanced snow is not asked for at this slope: ASCE 7 7.6.1 covers 1/2 to 7 on 12.".into());
    }
    if i.has_unbalanced() && i.surcharge().0 == 0.0 && i.lee_psf.is_none() {
        notes.push("The unbalanced snow has no leeward surcharge: take it from the snow criteria (hd γ/√S over 8/3 hd √S), or for a roof up to 20 ft wide enter pg on the lee side and 0 on the windward side.".into());
    }
    if i.step_at != StepAt::None && i.drift_psf <= 0.0 && i.sliding_psf <= 0.0 {
        notes.push("A roof step is picked but no drift is entered.".into());
    }
    if i.step_at == StepAt::Beside && i.kind == RoofKind::Girder {
        notes.push("The drift beside a step is put on every truss the girder carries, as if each stood at the distance entered.".into());
    }
    if i.seat_in < 3.5 && i.kind.is_truss() {
        notes.push("Check the seat with the truss maker: 3 1/2 in is the usual least bearing.".into());
    }
    if i.overbuild_psf > 0.0 {
        notes.push("The overbuild is taken as spread evenly: brace it down to each truss or rafter below. Size its own rafters on a second sheet, with the distance between braces as the span. Its dead load is not used against uplift.".into());
    }
    if tie.each > 1.0 {
        notes.push("Two ties on one member less than 2 1/2 in thick go on opposite sides of the plate, or where their nails miss each other (Simpson C-C-2026 p. 300, note 2).".into());
    }
    if tie.model == "H2.5A" && i.kind == RoofKind::Truss {
        notes.push("H2.5A on a 2x4 bottom chord with 1 1/2 in nails holds only 260 lb (Simpson C-C-2026 p. 300, note 12).".into());
    }
    if i.wind_corner().is_none() {
        notes.push("Corners of the roof are not looked at: enter the corner zone's uplift (zone 3 on the wind sheet), or size those ties on a sheet of their own.".into());
    } else {
        notes.push("The corner zone's uplift is put on the whole member, which is on the safe side. It sizes the tie, hanger and rafter here. The wind passed on to the beam or wall is the uplift away from the corners.".into());
    }
    if r_up <= 0.0 {
        notes.push("Dead load holds the member down; the tie shown is the least one, for a continuous load path.".into());
    } else {
        notes.push("Carry the uplift on past the plate: plate to stud, stud to floor, down to the footing.".into());
    }
    notes.extend(crate::own::left_out_notes(&i.left_out(), i.nominal.label()));
    let replaced = o.replaced(&assumed(&RoofInput { own: OwnValues::default(), ..i.clone() }));
    if !replaced.is_empty() {
        notes.push(crate::own::own_note(&replaced, &i.own.why));
    }

    let links = vec![case_loads(&sets, 0, 1.0), case_loads(&sets, 1, 1.0)];
    let along = if i.kind == RoofKind::Girder { 0.0 } else { 12.0 / i.spacing_in };
    let links_plf = vec![case_loads(&sets, 0, along), case_loads(&sets, 1, along)];
    let link = links[usize::from(combos[down[1]].high > combos[down[0]].low)].clone();
    let label = match i.kind {
        RoofKind::Rafter => format!("{} {} rafters at {:.0} in", i.nominal.label(), i.stock().label(), i.spacing_in),
        RoofKind::Jack if !i.by_maker => format!("{} {} jacks at {:.0} in", i.nominal.label(), i.stock().label(), i.spacing_in),
        RoofKind::Jack => format!("Jack trusses at {:.0} in", i.spacing_in),
        RoofKind::Girder => format!("({:.0}) ply girder truss, {:.1} ft", i.plies_n(), i.span_ft),
        RoofKind::Truss => format!("Trusses at {:.0} in, {:.1} ft", i.spacing_in, i.span_ft),
    };
    let ratio = items.iter().map(|x| x.ratio).fold(0.0, f64::max);
    Ok(RoofResult {
        label,
        cos,
        trib_ft: if i.kind == RoofKind::Girder { i.carried_ft / 2.0 + i.spacing_in / 24.0 } else { i.spacing_in / 12.0 },
        sloped_ft: i.span_ft / cos,
        sets,
        combos,
        down,
        up,
        uplift,
        fc_perp,
        bearing_b: b,
        tie,
        rafter,
        hanger,
        ridge: None,
        ledger,
        items,
        links,
        links_plf,
        link,
        ratio,
        passes: ratio <= 1.0 && missing.is_none(),
        missing,
        notes,
    })
}

/// Rafter sizes at each usual spacing, the sheet's spacing first. Within a
/// spacing, those that pass from the lightest.
pub fn rafter_options(i: &RoofInput) -> Vec<RafterOption> {
    if !i.sizes_member() {
        return Vec::new();
    }
    let mut spacings = vec![i.spacing_in];
    spacings.extend([12.0, 16.0, 24.0].into_iter().filter(|s| (s - i.spacing_in).abs() > 1e-6));
    let mut out = Vec::new();
    for spacing_in in spacings {
        for nominal in [Nominal::N2x4, Nominal::N2x6, Nominal::N2x8, Nominal::N2x10, Nominal::N2x12] {
            let Ok(r) = check_member(&RoofInput { nominal, spacing_in, ..i.clone() }) else { continue };
            // Without a hanger of its size the top end is not checked, so the
            // size is not offered as one that passes.
            let hung = r.hanger.is_some();
            let gov = r.items.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)).map(|x| x.name.clone()).unwrap_or_default();
            let nominal_d: f64 = nominal.label().trim_start_matches("2x").parse().unwrap_or(0.0);
            out.push(RafterOption {
                nominal,
                spacing_in,
                ratio: r.ratio,
                governs: if hung { gov } else { "no hanger of this size".into() },
                passes: r.passes && hung,
                bf_per_sf: 2.0 * nominal_d / 12.0 * 12.0 / spacing_in,
            });
        }
    }
    out
}

/// The size the sheet follows until one is kept: the smallest that passes
/// at its spacing.
pub fn suggested(i: &RoofInput, options: &[RafterOption]) -> Option<Nominal> {
    options.iter().find(|o| o.passes && (o.spacing_in - i.spacing_in).abs() < 1e-6).map(|o| o.nominal)
}

/// The input with the size it uses: the kept one, or the suggested.
pub fn resolved(i: &RoofInput) -> RoofInput {
    if !i.sizes_member() || i.kept {
        return i.clone();
    }
    let nominal = suggested(i, &rafter_options(i)).unwrap_or(Nominal::N2x12);
    RoofInput { nominal, ..i.clone() }
}

#[cfg(test)]
mod tests;
