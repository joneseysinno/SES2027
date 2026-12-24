//! Shallow footings: a spot footing under a post, column or pedestal, and a
//! continuous footing under a wall. Soil by allowable stress, concrete by
//! ACI 318-19 strength design.
//!
//! How a footing is checked, and so what this file does:
//!
//! 1. **Loads by case.** Axial load, shear and moment arrive unfactored
//!    (D, L, S, Lr, W, E). The footing, the pedestal or stem and the soil
//!    over the footing are dead load. Every row of the project's ASCE 7
//!    2.4.1/2.4.5 (soil) and 2.3.1/2.3.6 (concrete) is run; wind and seismic
//!    both ways.
//! 2. **Soil.** e = M/N. Inside the middle third the pressure is a trapezoid,
//!    q = N/A (1 ± 6e/B); outside it a triangle 3(B/2 − e) long, because soil
//!    does not pull. Then uplift, overturning about the toe, and sliding.
//! 3. **Bending and one-way shear** of the part beyond the support, a
//!    cantilever pushed up by the soil less its own weight. A direction works
//!    as **reinforced** concrete only when its bars count: deep enough,
//!    enough steel, close enough, and *developed* past the critical section.
//!    A small footing's bars often are not (a 24 in. square leaves 5 in.),
//!    and then it works as **plain** concrete (Chapter 14), as an ordinary
//!    wall footing does across its width. The sheet takes whichever is
//!    stronger and says which.
//! 4. **Two-way shear** around the support, with the part of the moment that
//!    goes by shear (8.4.4.2), and **bearing** of the support on the footing.
//! 5. **Point loads on a wall footing.** A post beside an opening, or a
//!    hold-down, acts on the footing and its stem together, as a grade beam:
//!    the length it needs to find enough soil (down) or enough weight (up),
//!    and the bending that takes.

use serde::{Deserialize, Serialize};
use ses_calc::loads::{TypedLoad, in_unit};
pub use ses_check::LoadCase;
use ses_check::{CaseLoads, Check, CodeRef, Step, aci, asce, ibc};
use ses_codes::combos::{Combo, DEFAULT_ASCE7, Set};

use crate::flexure::{RectSection, phi_mn_rect};
use crate::rebar::Bar;
use own::Basis;

pub mod own;
mod steps;

/// A ratio with no capacity under it. Finite, so a stored result keeps it.
pub const NO_CAPACITY: f64 = 999.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FootingKind {
    #[default]
    Spot,
    Continuous,
}

/// What stands on the footing: where bending is checked (Table 13.2.7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Support {
    /// Concrete column, pedestal or wall: at its face.
    #[default]
    Concrete,
    /// Masonry wall: halfway from its centre to its face.
    Masonry,
    /// Post on a steel base plate: halfway from the post's face to the
    /// plate's edge.
    BasePlate,
}

/// What the sheet checks. Flat, one field per row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FootingInput {
    pub kind: FootingKind,
    /// B: across a wall, or the way the moment tips a spot footing, ft.
    pub width_ft: f64,
    /// L: the other side of a spot footing, ft.
    pub length_ft: f64,
    pub thickness_in: f64,
    pub bar: Bar,
    /// Spot: bars that run along B.
    pub bars_b: f64,
    /// Bars that run along L; lengthwise in a continuous footing.
    pub bars_l: f64,
    /// Continuous: spacing of bars across the footing, in. Zero: none.
    pub cross_spacing_in: f64,
    /// Bars end in standard hooks.
    pub hooked: bool,

    pub support: Support,
    /// Support along B (a wall's thickness), in.
    pub support_b_in: f64,
    /// Support along L, in (spot).
    pub support_l_in: f64,
    /// Base plate sides, in.
    pub plate_b_in: f64,
    pub plate_l_in: f64,
    /// Support off the footing's centre along B, in.
    pub offset_in: f64,
    /// Height of a concrete pedestal or stem over the footing, ft.
    pub stem_ft: f64,

    /// Bottom of the footing below grade, in.
    pub depth_in: f64,
    pub frost_in: f64,
    pub allowable_pressure_psf: f64,
    /// The allowable is a net pressure: soil dug out does not count.
    pub net: bool,

    pub fc: f64,
    pub fy: f64,

    /// Unfactored case loads from the post, column or wall above, lb and
    /// ft·lb (a force flow fills this). On a wall footing, a point load.
    pub loads: CaseLoads,
    /// Tributary areas: psf × width, × length on a spot footing.
    pub areas: Vec<TypedLoad>,
    /// Line loads, plf (× length on a spot footing).
    pub lines: Vec<TypedLoad>,
    /// Point loads, lb. On a wall footing: a post or a hold-down.
    pub axial: Vec<TypedLoad>,
    /// Shears at the top of the pedestal or stem, lb (per foot of wall).
    pub shears: Vec<TypedLoad>,
    /// Moments at the top of the pedestal or stem, ft·lb (per foot of wall).
    pub moments: Vec<TypedLoad>,
    /// Wind and seismic act either way.
    pub both_ways: bool,
    /// For vertical seismic, 0.2 SDS D, in the concrete checks. Blank:
    /// missing, and a footing with a seismic load does not pass. Zero: the
    /// engineer leaves it out.
    pub sds: Option<f64>,

    /// Continuous: wall from the point load to its nearer and farther ends, ft.
    pub near_ft: f64,
    pub far_ft: f64,
    /// Continuous: clear width of an opening on one side of the point load,
    /// ft. The wall load over it reached the point load through its header
    /// (ADR 0179), so only the footing and stem weigh on that side, and
    /// `near_ft` is the wall the other way. Zero: wall both sides.
    pub open_ft: f64,
    /// Continuous: length of a narrow pier between two openings, ft, with
    /// the point load on it. Past it the soil carries no wall. Zero: none.
    pub pier_ft: f64,
    /// Continuous: the wall load beside the point load by case, plf, where
    /// it is not the areas and lines (they are the wall's worst foot).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wall_here: Option<ByCase>,
    /// Continuous: more point loads along the wall, each with its own room.
    /// The worst of them, or of the one above, is the one worked (ADR 0179).
    pub points: Vec<WallPoint>,
    /// Continuous: bars in the top of the stem.
    pub top_bars: f64,

    /// Widest footing the sizing table may use, ft. Zero: any.
    pub max_width_ft: f64,
    /// The sheet picks the size: the least concrete that works. Off once an engineer picks one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub follow: bool,
    /// ASCE 7 edition key of the load combinations (`asce-7-22`): the
    /// project's. Empty means the SES default.
    pub asce7: String,
    #[serde(skip_serializing_if = "own::is_blank")]
    pub own: own::OwnValues,
}

impl Default for FootingInput {
    /// A porch post on a 24 in. square footing with an 8 in. pedestal.
    fn default() -> Self {
        let mut roof = TypedLoad::entered("Porch roof");
        roof.width_ft = 6.0;
        roof.height_ft = Some(10.0);
        roof.cases = vec![
            ses_calc::loads::CaseAmount::new("dead", 15.0, "psf"),
            ses_calc::loads::CaseAmount::new("snow", 30.0, "psf"),
        ];
        Self {
            kind: FootingKind::Spot,
            width_ft: 2.0,
            length_ft: 2.0,
            thickness_in: 10.0,
            bar: Bar::N4,
            bars_b: 3.0,
            bars_l: 3.0,
            cross_spacing_in: 0.0,
            hooked: false,
            support: Support::Concrete,
            support_b_in: 8.0,
            support_l_in: 8.0,
            plate_b_in: 5.5,
            plate_l_in: 5.5,
            offset_in: 0.0,
            stem_ft: 2.0,
            depth_in: 30.0,
            frost_in: 30.0,
            allowable_pressure_psf: 1500.0,
            net: false,
            fc: 3000.0,
            fy: 60_000.0,
            loads: CaseLoads::default(),
            areas: vec![roof],
            lines: Vec::new(),
            axial: Vec::new(),
            shears: Vec::new(),
            moments: Vec::new(),
            both_ways: true,
            sds: None,
            near_ft: 10.0,
            far_ft: 10.0,
            open_ft: 0.0,
            pier_ft: 0.0,
            wall_here: None,
            points: Vec::new(),
            top_bars: 1.0,
            max_width_ft: 0.0,
            follow: false,
            asce7: String::new(),
            own: own::OwnValues::default(),
        }
    }
}

/// A point load on a wall footing: a header's end, or a post or beam that
/// stands on the wall. Service loads by case, lb.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WallPoint {
    pub label: String,
    /// The drawing gave it, and writes it again (ADR 0164).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub drawn: bool,
    pub dead: f64,
    pub live: f64,
    pub snow: f64,
    pub roof_live: f64,
    pub wind: f64,
    pub seismic: f64,
    /// As the input's own `near_ft`, `far_ft`, `open_ft`, `pier_ft` and
    /// `wall_here`.
    pub near_ft: f64,
    pub far_ft: f64,
    pub open_ft: f64,
    pub pier_ft: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wall_here: Option<ByCase>,
}

impl WallPoint {
    pub fn by_case(&self) -> ByCase {
        [self.dead, self.live, self.snow, self.roof_live, self.wind, self.seismic]
    }

    pub fn case_mut(&mut self, id: &str) -> Option<&mut f64> {
        Some(match id {
            "dead" => &mut self.dead,
            "live" => &mut self.live,
            "snow" => &mut self.snow,
            "roof_live" => &mut self.roof_live,
            "wind" => &mut self.wind,
            "seismic" => &mut self.seismic,
            _ => return None,
        })
    }

    fn acts(&self) -> bool {
        self.by_case().iter().any(|x| *x != 0.0)
    }
}

/// One point load along the wall as it was checked.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PointRow {
    pub label: String,
    /// Service loads by case, lb.
    pub load: ByCase,
    pub near_ft: f64,
    pub open_ft: f64,
    #[serde(default)]
    pub pier_ft: f64,
    /// The wall load beside it, plf.
    #[serde(default)]
    pub wall: ByCase,
    /// The worst of the soil, the hold-down and the grade beam.
    pub ratio: f64,
    pub governs: String,
}

/// A size the optimizer can put back on the sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FootingPick {
    pub width_ft: f64,
    pub length_ft: f64,
    pub thickness_in: f64,
    pub bar: Bar,
    pub bars_b: f64,
    pub bars_l: f64,
    pub cross_spacing_in: f64,
}

impl FootingInput {
    pub fn pick(&self) -> FootingPick {
        FootingPick {
            width_ft: self.width_ft,
            length_ft: self.length_ft,
            thickness_in: self.thickness_in,
            bar: self.bar,
            bars_b: self.bars_b,
            bars_l: self.bars_l,
            cross_spacing_in: self.cross_spacing_in,
        }
    }

    pub fn with_pick(&self, p: &FootingPick) -> Self {
        Self {
            width_ft: p.width_ft,
            length_ft: p.length_ft,
            thickness_in: p.thickness_in,
            bar: p.bar,
            bars_b: p.bars_b,
            bars_l: p.bars_l,
            cross_spacing_in: p.cross_spacing_in,
            ..self.clone()
        }
    }

    fn spot(&self) -> bool {
        self.kind == FootingKind::Spot
    }

    /// The length the loads act on, ft: the footing's, or one foot of wall.
    pub fn strip_ft(&self) -> f64 {
        if self.spot() { self.length_ft } else { 1.0 }
    }

    /// `24 in x 24 in x 10 in with (3) #4 each way`.
    pub fn label(&self) -> String {
        let (b, t) = (trim(self.width_ft * 12.0), trim(self.thickness_in));
        let bar = self.bar.label();
        if self.spot() {
            let steel = if self.bars_b == self.bars_l {
                format!("({}) {bar} each way", trim(self.bars_b))
            } else {
                format!("({}) {bar} along B, ({}) along L", trim(self.bars_b), trim(self.bars_l))
            };
            format!("{b} × {} × {t} in with {steel}", trim(self.length_ft * 12.0))
        } else {
            let across = if self.cross_spacing_in > 0.0 { format!(", {bar} @ {} in across", trim(self.cross_spacing_in)) } else { String::new() };
            format!("{b} × {t} in continuous with ({}) {bar}{across}", trim(self.bars_l))
        }
    }
}

/// Loads by case: D, L, S, Lr, W, E.
pub type ByCase = [f64; 6];
pub const CASES: [&str; 6] = ["D", "L", "S", "Lr", "W", "E"];
const IDS: [&str; 6] = ["dead", "live", "snow", "roof_live", "wind", "seismic"];
pub const LOAD_CASES: [LoadCase; 6] =
    [LoadCase::Dead, LoadCase::Live, LoadCase::Snow, LoadCase::RoofLive, LoadCase::Wind, LoadCase::Seismic];

/// What reaches the footing, unfactored, on the strip (all of a spot
/// footing, a foot of a continuous one).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct FootingLoads {
    /// From above, lb.
    pub p: ByCase,
    /// Shear at the top of the stem, lb.
    pub v: ByCase,
    /// Moment at the top of the stem, ft·lb.
    pub m: ByCase,
    /// Point load on a wall footing, lb.
    pub point: ByCase,
    /// Footing, pedestal or stem, and soil over the footing, lb.
    pub footing_lb: f64,
    pub stem_lb: f64,
    pub soil_lb: f64,
}

/// One allowable-stress row on the soil.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ServiceRow {
    pub name: String,
    /// All the load on the soil, lb, and its moment about the centre, ft·lb.
    pub n: f64,
    pub m: f64,
    pub e_ft: f64,
    /// Pressures at the more and the less loaded edge, psf (gross).
    pub q_max: f64,
    pub q_min: f64,
    /// Length of footing in contact, ft.
    pub contact_ft: f64,
    /// q_max against the allowable (net of the soil dug out when asked).
    pub q_demand: f64,
    pub q_allow: f64,
    pub uplift: f64,
    pub hold: f64,
    pub over: f64,
    pub resist: f64,
    pub slide: f64,
    pub slide_hold: f64,
}

/// One strength row on the concrete.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StrengthRow {
    pub name: String,
    /// Factored load from the support and the stem, lb.
    pub pu: f64,
    /// All the factored load on the soil, lb, and its moment, ft·lb.
    pub n: f64,
    pub m: f64,
    /// Factored footing and soil weight, psf: pushes down on the cantilever.
    pub w_psf: f64,
    /// Soil pressures at the left and right edge, psf (a negative one means
    /// the footing lifts there).
    pub q_left: f64,
    pub q_right: f64,
    /// Across B at the critical sections: bending with tension in the
    /// bottom and in the top, ft·lb, and shear, lb.
    pub mu_b: f64,
    pub mu_top: f64,
    pub vu_b: f64,
    /// Along L.
    pub mu_l: f64,
    pub vu_l: f64,
    /// Two-way shear, lb; the moment it carries, ft·lb; its stress, psi.
    pub vu_2: f64,
    pub m_2: f64,
    pub vu_2_psi: f64,
}

/// How one direction of the footing works.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Direction {
    /// Bars across the bend count; otherwise plain concrete.
    pub reinforced: bool,
    /// Why the bars do not count, or empty.
    pub why: String,
    /// Width that bends, in.
    pub b_in: f64,
    /// Cantilever from the critical section to the edge, ft (the longer).
    pub ell_ft: f64,
    /// The shorter side's, where the support is off centre: the room bars
    /// have.
    pub short_ft: f64,
    pub as_in2: f64,
    pub d_in: f64,
    /// Room for the bar past the critical section, and the length it needs, in.
    pub room_in: f64,
    pub ld_in: f64,
    /// Bar stress it can reach, psi.
    pub fs: f64,
    pub phi: f64,
    /// Bending strength with bars (0: they do not count) and plain, ft·lb.
    pub phi_mn_bars: f64,
    pub phi_mn_plain: f64,
    pub phi_mn: f64,
    /// Depth that carries shear, in, and the shear strength, lb.
    pub dv_in: f64,
    pub phi_vn: f64,
}

/// Two-way shear around the support.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Punching {
    /// The critical section fits inside the footing.
    pub applies: bool,
    pub reinforced: bool,
    /// Its sides and perimeter, in.
    pub c1: f64,
    pub c2: f64,
    pub bo: f64,
    pub d_in: f64,
    pub beta: f64,
    /// Part of the moment that goes by shear, and Jc, in⁴.
    pub gamma_v: f64,
    pub jc: f64,
    pub phi_vc_psi: f64,
}

/// A point load on a wall footing: the wall as a grade beam.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct GradeBeam {
    /// Service point load down, lb, and the soil left for it, lb/ft.
    pub down: f64,
    pub spare_plf: f64,
    pub spread_ft: f64,
    pub spread_have_ft: f64,
    pub down_combo: String,
    /// Service point load up, lb, the weight that holds it, lb/ft, and the
    /// most the wall can hold, lb.
    pub up: f64,
    pub weight_plf: f64,
    pub up_hold: f64,
    pub up_combo: String,
    /// Factored: load, moment (bottom and top tension) and shear.
    pub mu_bottom: f64,
    pub mu_top: f64,
    pub vu: f64,
    pub mu_combo: String,
    /// That row's load at the point (up is negative), lb, and what is on
    /// the wall, plf.
    pub mu_p: f64,
    pub mu_w: f64,
    /// Depth of the footing and stem, in, and their strengths.
    pub h_in: f64,
    pub phi_mn_bottom: f64,
    pub phi_mn_top: f64,
    pub phi_vn: f64,
    /// The soil each way when an opening is beside the load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beside: Option<Beside>,
    /// The wall on a narrow pier, plf over its length, as service load and
    /// as factored load. [`Self::spare_plf`] is then without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pier: Option<Pier>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Pier {
    pub ft: f64,
    pub wall_plf: f64,
    pub mu_wall_plf: f64,
}

impl Pier {
    /// The length that carries `p` and the wall on the pier with `soil` lb/ft
    /// left past it.
    fn length(p: f64, soil: f64, wall: f64, ft: f64) -> f64 {
        let inside = soil - wall;
        let s = if inside > 0.0 && p <= inside * ft {
            p / inside
        } else if soil > 0.0 {
            (p + wall * ft) / soil
        } else {
            NO_CAPACITY
        };
        s.min(NO_CAPACITY)
    }
}

/// A point load with wall on one side and an opening on the other. The soil
/// left for it differs, and the two lengths balance about the load.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Beside {
    /// Soil left on the opening's side, lb/ft ([`GradeBeam::spare_plf`] is
    /// the wall's).
    pub open_spare_plf: f64,
    /// Length needed under the wall and under the opening, ft.
    pub wall_ft: f64,
    pub open_ft: f64,
    /// Length there is: the wall, and half the opening (its other side has a
    /// load too).
    pub wall_have_ft: f64,
    pub open_have_ft: f64,
}

impl Beside {
    /// Lengths that carry `p` with soil `wall` and `open` lb/ft left on the
    /// two sides: `wall·a + open·b = p` and `wall·a² = open·b²`.
    fn lengths(p: f64, wall: f64, open: f64) -> (f64, f64) {
        if wall <= 0.0 || open <= 0.0 {
            return (NO_CAPACITY, NO_CAPACITY);
        }
        let root = (wall * open).sqrt();
        ((p / (wall + root)).min(NO_CAPACITY), (p / (open + root)).min(NO_CAPACITY))
    }

    fn ratio(&self) -> f64 {
        ratio_of(self.wall_ft, self.wall_have_ft).max(ratio_of(self.open_ft, self.open_have_ft))
    }
}

impl GradeBeam {
    /// [`Self::sides`] of the service load, over all the length it needs.
    pub fn needs(&self) -> [(f64, f64); 2] {
        match &self.beside {
            None => [(self.spread_ft / 2.0, self.down / self.spread_ft.max(1e-9)); 2],
            Some(b) => [(b.wall_ft, self.spare_plf), (b.open_ft, b.open_spare_plf)],
        }
    }

    /// The soil under a load `p` down, each way from it: length, ft, and
    /// what it pushes up with, lb/ft. No longer than there is.
    pub fn sides(&self, p: f64) -> [(f64, f64); 2] {
        match &self.beside {
            None => {
                let s = self.spread_ft.min(self.spread_have_ft.max(0.1));
                [(s / 2.0, p / s); 2]
            }
            Some(b) => {
                // The load splits by the root of the soil left on each side.
                let (w, o) = (self.spare_plf.max(0.0).sqrt(), b.open_spare_plf.max(0.0).sqrt());
                let share = if w + o > 0.0 { w / (w + o) } else { 0.5 };
                let side = |need: f64, have: f64, p: f64| {
                    let l = need.min(have.max(0.1));
                    (l, p / l)
                };
                [side(b.wall_ft, b.wall_have_ft, p * share), side(b.open_ft, b.open_have_ft, p * (1.0 - share))]
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FootingItem {
    pub name: String,
    pub demand: f64,
    pub capacity: f64,
    pub unit: String,
    pub ratio: f64,
    pub combo: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FootingOption {
    pub label: String,
    pub pick: FootingPick,
    pub ratio: f64,
    pub governs: String,
    /// Concrete, ft³ (per foot of a continuous footing).
    pub volume_cf: f64,
    pub passes: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FootingResult {
    pub label: String,
    pub loads: FootingLoads,
    pub service: Vec<ServiceRow>,
    pub strength: Vec<StrengthRow>,
    /// Bending across B, then along L (spot only).
    pub across: Direction,
    pub along: Option<Direction>,
    pub punching: Option<Punching>,
    pub grade: Option<GradeBeam>,
    pub items: Vec<FootingItem>,
    pub steps: Vec<Step>,
    pub ratio: f64,
    pub passes: bool,
    /// A site value the check needs and does not have. It never passes then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
    pub notes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optimized: Option<FootingOption>,
    /// Every point load along a wall footing, and which of the input's list
    /// is worked above.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<PointRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<usize>,
    /// The ASCE 7 edition the run used.
    #[serde(default)]
    pub asce7: String,
}

impl FootingResult {
    pub fn item(&self, name: &str) -> Option<&FootingItem> {
        self.items.iter().find(|x| x.name == name)
    }

    /// The row an item names.
    pub fn service_row(&self, item: &str) -> Option<&ServiceRow> {
        let c = &self.item(item)?.combo;
        self.service.iter().find(|r| r.name == *c)
    }

    pub fn strength_row(&self, item: &str) -> Option<&StrengthRow> {
        let c = &self.item(item)?.combo;
        self.strength.iter().find(|r| r.name == *c)
    }
}

/// Every check, in the order the sheet lists them.
pub const CHECKS: &[&str] = &[
    "Bearing",
    "Uplift",
    "Overturning",
    "Sliding",
    "Bending",
    "Bending, top",
    "One-way shear",
    "Two-way shear",
    "Bearing on concrete",
    "Thickness and steel",
    "Depth and width",
    "Point load on the soil",
    "Hold-down",
    "Grade beam",
];

/// "24", "2.5".
pub(crate) fn trim(x: f64) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub(crate) fn ratio_of(demand: f64, capacity: f64) -> f64 {
    if demand <= 1e-9 {
        0.0
    } else if capacity > 1e-9 {
        (demand / capacity).min(NO_CAPACITY)
    } else {
        NO_CAPACITY
    }
}

/// The support's sides as the critical section sees them, in: B, L.
pub fn critical_support(i: &FootingInput) -> (f64, f64) {
    match i.support {
        Support::Concrete => (i.support_b_in, i.support_l_in),
        Support::Masonry => (i.support_b_in / 2.0, i.support_l_in / 2.0),
        Support::BasePlate => ((i.support_b_in + i.plate_b_in) / 2.0, (i.support_l_in + i.plate_l_in) / 2.0),
    }
}

/// The area that presses on the footing, in: B, L.
pub fn pressing(i: &FootingInput) -> (f64, f64) {
    match i.support {
        Support::BasePlate => (i.plate_b_in, i.plate_l_in),
        _ => (i.support_b_in, i.support_l_in),
    }
}

/// Bar spacing of `n` bars across `width_in` with side cover, in.
fn spacing(n: f64, width_in: f64, bar: Bar, cover: f64) -> f64 {
    if n < 2.0 { f64::INFINITY } else { (width_in - 2.0 * cover - bar.dia()) / (n - 1.0) }
}

/// Length a bottom bar needs past the critical section to reach fy, in:
/// straight (25.4.2.4) or hooked (25.4.3.1).
pub fn development(i: &FootingInput) -> f64 {
    if let Some(ld) = i.own.ld_in {
        return ld;
    }
    let b = Basis::of(i);
    let db = i.bar.dia();
    let s = if i.spot() {
        spacing(i.bars_b, i.length_ft * 12.0, i.bar, b.cover).min(spacing(i.bars_l, i.width_ft * 12.0, i.bar, b.cover))
    } else {
        i.cross_spacing_in.max(1.0)
    };
    let root = b.lambda * i.fc.sqrt();
    if i.hooked {
        let psi_r = if s >= 6.0 * db { 1.0 } else { 1.6 };
        let psi_o = if b.cover >= 6.0 * db { 1.0 } else { 1.25 };
        let psi_c = if i.fc < 6000.0 { i.fc / 15_000.0 + 0.6 } else { 1.0 };
        (i.fy * psi_r * psi_o * psi_c / (55.0 * root) * db.powf(1.5)).max(8.0 * db).max(6.0)
    } else {
        let psi_s = if i.bar.number() <= 6 { 0.8 } else { 1.0 };
        let cb = (b.cover + db / 2.0).min(s / 2.0);
        (3.0 / 40.0 * i.fy / root * psi_s / (cb / db).min(2.5) * db).max(12.0)
    }
}

/// One direction's strength: `b_in` wide, bars `n` or at a spacing, `layer`
/// bar diameters from the cover to the bar's centre.
fn direction(i: &FootingInput, b_in: f64, (ell_ft, short_ft): (f64, f64), as_in2: f64, s_in: f64, layer: f64) -> Direction {
    let b = Basis::of(i);
    let t = i.thickness_in;
    let d = t - b.cover - layer * i.bar.dia();
    let room = short_ft * 12.0 - b.cover;
    let ld = development(i);
    let stress = if i.hooked {
        if room >= ld { 1.0 } else { 0.0 }
    } else if room >= ld {
        1.0
    } else if room >= 12.0 {
        room / ld
    } else {
        0.0
    };
    let least = b.rho_min * b_in * t;
    let why = if as_in2 <= 0.0 {
        "no bars run this way".to_string()
    } else if d < b.d_min {
        format!("d = {} in is under {} in", trim(d), trim(b.d_min))
    } else if as_in2 < least * (1.0 - 1e-9) {
        format!("As = {as_in2:.2} in² is under {least:.2} in²")
    } else if s_in > b.s_max + 1e-9 {
        format!("bars are over {} in apart", trim(b.s_max))
    } else if stress <= 0.0 {
        format!("{} in past the critical section is too short to develop them ({} in needed)", trim(room.max(0.0)), trim((ld * 10.0).round() / 10.0))
    } else {
        String::new()
    };
    let root = b.lambda * i.fc.sqrt();
    let hp = (t - b.h_loss).max(0.0);
    let phi_mn_plain = b.phi_p * (5.0 * root).min(0.85 * i.fc) * b_in * hp * hp / 6.0 / 12.0;
    let (mut phi_mn_bars, mut phi, fs) = (0.0, b.phi_p, i.fy * stress);
    if why.is_empty() {
        let f = phi_mn_rect(RectSection { b: b_in, d, as_: as_in2, fc: i.fc, fy: fs, pu: 0.0 });
        phi = i.own.phi_f.unwrap_or(f.phi);
        phi_mn_bars = phi * f.mn;
    }
    let reinforced = phi_mn_bars > 0.0 && phi_mn_bars >= phi_mn_plain;
    let (dv, phi_vn) = if reinforced {
        let rho = as_in2 / (b_in * d);
        // Table 22.5.5.1 (c), no stirrups; not over 5λ√f′c (22.5.5.1.1).
        let v = (8.0 * b.lambda_s * rho.cbrt()).min(5.0) * root;
        (d, b.phi_v * v * b_in * d)
    } else {
        (hp, b.phi_p * 4.0 / 3.0 * root * b_in * hp)
    };
    Direction {
        reinforced,
        why,
        b_in,
        ell_ft,
        short_ft,
        as_in2,
        d_in: d,
        room_in: room.max(0.0),
        ld_in: ld,
        fs,
        phi: if reinforced { phi } else { b.phi_p },
        phi_mn_bars,
        phi_mn_plain,
        phi_mn: phi_mn_bars.max(phi_mn_plain),
        dv_in: dv,
        phi_vn,
    }
}

fn punching(i: &FootingInput, across: &Direction, along: &Direction) -> Punching {
    let b = Basis::of(i);
    let reinforced = across.reinforced && along.reinforced;
    let d = if reinforced { (across.d_in + along.d_in) / 2.0 } else { (i.thickness_in - b.h_loss).max(0.1) };
    let (sb, sl) = critical_support(i);
    let (c1, c2) = (sb + d, sl + d);
    let bo = 2.0 * (c1 + c2);
    let beta = sb.max(sl) / sb.min(sl).max(1e-6);
    let root = b.lambda * i.fc.sqrt();
    let phi_vc_psi = if reinforced {
        b.phi_v * 4.0_f64.min(2.0 + 4.0 / beta).min(2.0 + b.alpha_s * d / bo) * b.lambda_s * root
    } else {
        // Table 14.5.5.1 (b).
        b.phi_p * (4.0 / 3.0 + 8.0 / (3.0 * beta)).min(8.0 / 3.0) * root
    };
    let gamma_v = 1.0 - 1.0 / (1.0 + 2.0 / 3.0 * (c1 / c2).sqrt());
    let jc = d * c1.powi(3) / 6.0 + c1 * d.powi(3) / 6.0 + d * c2 * c1 * c1 / 2.0;
    // Half the critical section must fit on each side of the support.
    let side = i.width_ft * 6.0 - i.offset_in.abs();
    let applies = c1 / 2.0 < side && c2 < i.length_ft * 12.0;
    Punching { applies, reinforced, c1, c2, bo, d_in: d, beta, gamma_v, jc, phi_vc_psi }
}

fn loads_of(i: &FootingInput) -> FootingLoads {
    let b = Basis::of(i);
    let spot = i.spot();
    let mut out = FootingLoads::default();
    for (k, case) in LOAD_CASES.iter().enumerate() {
        for l in i.loads.loads.iter().filter(|l| l.case == *case) {
            if spot {
                out.p[k] += l.axial;
                out.v[k] += l.shear;
                out.m[k] += l.moment;
            } else {
                out.point[k] += l.axial;
            }
        }
    }
    let unit = if spot { "lb" } else { "plf" };
    for (rows, from) in [(&i.areas, "psf"), (&i.lines, "plf")] {
        for t in rows {
            for (k, id) in IDS.iter().enumerate() {
                if let Some(a) = t.amount(id) {
                    let from = if a.unit.is_empty() { from } else { &a.unit };
                    out.p[k] += in_unit(a.value, from, unit, t.width_ft, t.height_ft.unwrap_or(0.0));
                }
            }
        }
    }
    for t in &i.axial {
        for (k, id) in IDS.iter().enumerate() {
            let v = t.in_unit(id, "lb", t.height_ft.unwrap_or(0.0));
            if spot { out.p[k] += v } else { out.point[k] += v }
        }
    }
    for (rows, to) in [(&i.shears, &mut out.v), (&i.moments, &mut out.m)] {
        for t in rows {
            for (k, id) in IDS.iter().enumerate() {
                to[k] += t.amount(id).map_or(0.0, |a| a.value);
            }
        }
    }
    let strip = i.strip_ft();
    let area = i.width_ft * strip;
    let t = i.thickness_in / 12.0;
    let sl = if spot { i.support_l_in / 12.0 } else { 1.0 };
    let under = i.support_b_in / 12.0 * sl;
    out.footing_lb = area * t * b.gamma_c;
    out.stem_lb = under * i.stem_ft.max(0.0) * b.gamma_c;
    out.soil_lb = (area - under).max(0.0) * (i.depth_in / 12.0 - t).max(0.0) * b.gamma_s;
    out
}

/// The rows of `set` with load in them: a case that does not act is left
/// out of a row and of its name, and each distinct row is run once. Rain
/// has no case here.
fn rows(i: &FootingInput, set: Set, acts: &[bool; 6]) -> Result<Vec<(Combo, f64, String)>, String> {
    let key = if i.asce7.trim().is_empty() { DEFAULT_ASCE7 } else { &i.asce7 };
    let mut seen: Vec<Combo> = Vec::new();
    let mut out = Vec::new();
    for raw in ses_codes::combos::combos(key, set)?.into_iter().filter(|c| c.r == 0.0) {
        let mut c = raw;
        c.cite = String::new();
        c.verify = false;
        for (f, on) in [(&mut c.l, acts[1]), (&mut c.s, acts[2]), (&mut c.lr, acts[3]), (&mut c.w, acts[4]), (&mut c.e, acts[5])] {
            if !on {
                *f = 0.0;
            }
        }
        // A row left with less than all the dead load and nothing to act
        // against it is no load at all.
        if c.e == 0.0 {
            c.ev = 0.0;
        }
        if (c.d < 1.0 && c.gravity()) || seen.contains(&c) {
            continue;
        }
        seen.push(c.clone());
        let name = c.name();
        if c.gravity() || !i.both_ways {
            out.push((c, 1.0, name));
        } else {
            out.push((c.clone(), 1.0, format!("{name} (+)")));
            out.push((c, -1.0, format!("{name} (−)")));
        }
    }
    Ok(out)
}

/// The row's loads other than dead, `x` by case.
fn transient(c: &Combo, sign: f64, x: &ByCase) -> f64 {
    c.l * x[1] + c.s * x[2] + c.lr * x[3] + sign * (c.w * x[4] + c.e * x[5])
}

/// Soil under N and M on a footing `b` × `l`: pressure at the left edge, at
/// the right edge (the straight line, below zero where it lifts), the most,
/// and the length in contact. `None`: N falls outside the footing.
fn pressure(n: f64, m: f64, b: f64, l: f64) -> Option<(f64, f64, f64, f64)> {
    if n <= 0.0 {
        return None;
    }
    let e = m / n;
    let a = e.abs();
    if a >= b / 2.0 - 1e-9 {
        return None;
    }
    let (big, small, contact) = if a <= b / 6.0 {
        (n / (b * l) * (1.0 + 6.0 * a / b), n / (b * l) * (1.0 - 6.0 * a / b), b)
    } else {
        let x = 3.0 * (b / 2.0 - a);
        let q = 2.0 * n / (l * x);
        (q, q * (1.0 - b / x), x)
    };
    let (left, right) = if e >= 0.0 { (small, big) } else { (big, small) };
    Some((left, right, big, contact))
}

/// Shear and moment at the section `x` from the edge `q_edge` acts on, of
/// the piece between the section and that edge: up is positive, per foot
/// of width. The pressure runs straight to `q_far` over `b`.
fn beyond(q_edge: f64, q_far: f64, b: f64, x: f64, w: f64) -> (f64, f64) {
    if x <= 0.0 {
        return (0.0, 0.0);
    }
    let slope = (q_far - q_edge) / b;
    // Where the soil lets go, measured from the edge.
    let q = |s: f64| (q_edge + slope * s).max(0.0);
    let zero = if slope.abs() > 1e-12 { -q_edge / slope } else { f64::NAN };
    let (from, to) = if zero > 0.0 && zero < x { if q_edge > 0.0 { (0.0, zero) } else { (zero, x) } } else { (0.0, x) };
    let mid = (from + to) / 2.0;
    let len = to - from;
    let v = len * (q(from) + q(to)) / 2.0;
    // Simpson is exact for a straight line times its arm.
    let m = len / 6.0 * (q(from) * (x - from) + 4.0 * q(mid) * (x - mid) + q(to) * (x - to));
    (v - w * x, m - w * x * x / 2.0)
}

fn check(i: &FootingInput) -> Result<(), String> {
    for (label, v) in [
        ("Width", i.width_ft),
        ("Thickness", i.thickness_in),
        ("Allowable bearing", i.allowable_pressure_psf),
        ("Support width", i.support_b_in),
        ("f′c", i.fc),
        ("fy", i.fy),
    ] {
        if !(v.is_finite() && v > 0.0) {
            return Err(format!("{label} must be greater than zero"));
        }
    }
    if i.spot() && !(i.length_ft > 0.0 && i.support_l_in > 0.0) {
        return Err("Length and support length must be greater than zero".into());
    }
    for (label, v) in [("Bars", i.bars_b), ("Bars", i.bars_l), ("Stem height", i.stem_ft), ("Bar spacing", i.cross_spacing_in), ("Frost depth", i.frost_in), ("Depth", i.depth_in), ("SDS", i.sds.unwrap_or(0.0)), ("Top bars", i.top_bars), ("Wall length", i.near_ft), ("Wall length", i.far_ft), ("Opening", i.open_ft), ("Pier", i.pier_ft)] {
        if !(v.is_finite() && v >= 0.0) {
            return Err(format!("{label} must be zero or more"));
        }
    }
    if i.support == Support::BasePlate && !(i.plate_b_in >= i.support_b_in && (!i.spot() || i.plate_l_in >= i.support_l_in)) {
        return Err("The base plate must be at least as big as the post".into());
    }
    let (sb, sl) = pressing(i);
    if sb / 2.0 + i.offset_in.abs() > i.width_ft * 6.0 + 1e-9 || (i.spot() && sl > i.length_ft * 12.0 + 1e-9) {
        return Err("The support is wider than the footing, or hangs over its edge".into());
    }
    own::refuse(&i.own)
}

const ON_WALL: [&str; 3] = ["Point load on the soil", "Hold-down", "Grade beam"];

impl FootingInput {
    /// The footing with the point load `r` worked: one of `points`, or its
    /// own.
    pub fn worked(&self, r: &FootingResult) -> Self {
        self.at(r.place.and_then(|k| self.points.get(k)))
    }

    /// With this one point load, or its own, and no list.
    fn at(&self, p: Option<&WallPoint>) -> Self {
        let mut i = Self { points: Vec::new(), ..self.clone() };
        if let Some(p) = p {
            let cases = IDS.iter().zip(p.by_case()).filter(|(_, v)| *v != 0.0).map(|(id, v)| ses_calc::loads::CaseAmount::new(id, v, "lb")).collect();
            i.axial = vec![TypedLoad { label: p.label.clone(), drawn: p.drawn, cases, ..TypedLoad::default() }];
            i.loads = CaseLoads::default();
            (i.near_ft, i.far_ft, i.open_ft, i.pier_ft, i.wall_here) = (p.near_ft, p.far_ft, p.open_ft, p.pier_ft, p.wall_here);
        }
        i
    }
}

/// Check the footing: a wall footing at each of its point loads, the worst
/// of them worked in full.
pub fn check_footing(i: &FootingInput) -> Result<FootingResult, String> {
    if i.spot() || !i.points.iter().any(WallPoint::acts) {
        return check_one(&i.at(None));
    }
    let own = check_one(&i.at(None))?;
    let mut all = Vec::new();
    if own.grade.is_some() {
        all.push((None, "Point load entered".to_string(), i.at(None), own));
    }
    for (k, p) in i.points.iter().enumerate().filter(|(_, p)| p.acts()) {
        let at = i.at(Some(p));
        let r = check_one(&at).map_err(|e| format!("{}: {e}", p.label))?;
        all.push((Some(k), p.label.clone(), at, r));
    }
    let worst = |r: &FootingResult| r.items.iter().filter(|x| ON_WALL.contains(&x.name.as_str())).fold((0.0, String::new()), |a, x| if x.ratio > a.0 { (x.ratio, x.name.clone()) } else { a });
    let rows: Vec<PointRow> = all
        .iter()
        .map(|(_, label, at, r)| {
            let (ratio, governs) = worst(r);
            let near_ft = if at.open_ft > 0.0 { at.near_ft } else { at.near_ft.min(at.far_ft) };
            PointRow { label: label.clone(), load: r.loads.point, near_ft, open_ft: at.open_ft, pier_ft: at.pier_ft, wall: at.wall_here.unwrap_or(r.loads.p), ratio, governs }
        })
        .collect();
    // The first of equals.
    let at = (0..rows.len()).reduce(|a, b| if rows[b].ratio > rows[a].ratio + 1e-9 { b } else { a }).unwrap_or(0);
    // What is missing at any of them holds the whole footing up.
    let missing = all.iter().find_map(|a| a.3.missing.clone());
    let (place, .., mut r) = all.swap_remove(at);
    if let Some(m) = missing.filter(|_| r.missing.is_none()) {
        r.notes.insert(0, m.clone());
        (r.passes, r.missing) = (false, Some(m));
    }
    r.place = place;
    steps::along(&mut r.steps, &rows, at);
    r.points = rows;
    Ok(r)
}

fn check_one(i: &FootingInput) -> Result<FootingResult, String> {
    check(i)?;
    let basis = Basis::of(i);
    let spot = i.spot();
    let (b, l) = (i.width_ft, i.strip_ft());
    let area = b * l;
    let t = i.thickness_in;
    let ld = loads_of(i);
    let off = i.offset_in / 12.0;
    let arm = i.stem_ft.max(0.0) + t / 12.0;
    let on = |k: usize| ld.p[k] != 0.0 || ld.v[k] != 0.0 || ld.m[k] != 0.0 || ld.point[k] != 0.0;
    let acts: [bool; 6] = std::array::from_fn(|k| k == 0 || on(k));
    // Moment about the footing's centre, at its underside.
    let tip: ByCase = std::array::from_fn(|k| ld.m[k] + ld.v[k] * arm + ld.p[k] * off);
    let self_lb = ld.footing_lb + ld.stem_lb + ld.soil_lb;
    let dead = ld.p[0] + self_lb;
    let dead_m = tip[0] + ld.stem_lb * off;

    // Soil: every allowable-stress row. The vertical seismic effect is left
    // out at the soil (ASCE 7 12.4.2.2).
    let q_lat = {
        let (z1, z0) = (i.depth_in / 12.0, (i.depth_in - t).max(0.0) / 12.0);
        basis.q_lat * (z1 * z1 - z0 * z0).max(0.0) / 2.0 * l
    };
    let dug = if i.net { basis.gamma_s * i.depth_in / 12.0 } else { 0.0 };
    let mut service = Vec::new();
    for (c, sg, name) in rows(i, Set::Asd, &acts)? {
        let tr = transient(&c, sg, &ld.p);
        let n = c.d * dead + tr;
        let m = c.d * dead_m + transient(&c, sg, &tip);
        let v = (c.d * ld.v[0] + transient(&c, sg, &ld.v)).abs();
        let up = (-tr).max(0.0);
        let down = c.d * dead + tr.max(0.0);
        let q_allow = i.allowable_pressure_psf * if c.gravity() { 1.0 } else { basis.lateral_increase };
        let (q_max, q_min, contact_ft) = match pressure(n, m, b, l) {
            Some((x, y, q, contact)) => (q, x.min(y).max(0.0), contact),
            None => (0.0, 0.0, 0.0),
        };
        let lifted = contact_ft <= 0.0;
        service.push(ServiceRow {
            name,
            n,
            m,
            e_ft: if n > 0.0 { m / n } else { 0.0 },
            q_max,
            q_min,
            contact_ft,
            // Tipped off its edge: no pressure holds it. Lifted whole: there
            // is none, and the uplift check says so.
            q_demand: if lifted && n > 0.0 { q_allow * NO_CAPACITY } else { (q_max - dug).max(0.0) },
            q_allow,
            uplift: up * basis.stability,
            hold: c.d * dead,
            // About the edge the load tips toward. The uplift lifts there too.
            over: if m.abs() > 1e-6 { (m.abs() + up * b / 2.0) * basis.stability } else { 0.0 },
            resist: down * b / 2.0,
            slide: v * basis.stability,
            slide_hold: basis.mu * n.max(0.0) + q_lat,
        });
    }

    // Concrete. Critical sections from the support, right and left of it.
    let (sb, sl) = critical_support(i);
    let half = |side: f64| b / 2.0 - side * off - sb / 24.0;
    let (right, left) = (half(1.0).max(0.0), half(-1.0).max(0.0));
    let ell_l = if spot { ((l - sl / 12.0) / 2.0).max(0.0) } else { 0.0 };
    let ab = i.bar.area();
    let across = if spot {
        direction(i, l * 12.0, (right.max(left), right.min(left)), i.bars_b.round() * ab, spacing(i.bars_b.round(), l * 12.0, i.bar, basis.cover), 0.5)
    } else {
        let s = i.cross_spacing_in;
        direction(i, 12.0, (right.max(left), right.min(left)), if s > 0.0 { ab * 12.0 / s } else { 0.0 }, s, 0.5)
    };
    let along = spot.then(|| direction(i, b * 12.0, (ell_l, ell_l), i.bars_l.round() * ab, spacing(i.bars_l.round(), b * 12.0, i.bar, basis.cover), 1.5));
    let punch = along.as_ref().map(|a| punching(i, &across, a));

    let mut strength = Vec::new();
    for (c, sg, name) in rows(i, Set::Strength, &acts)? {
        let fd = c.d + c.ev * 0.2 * i.sds.unwrap_or(0.0);
        let n = fd * dead + transient(&c, sg, &ld.p);
        let m = fd * dead_m + transient(&c, sg, &tip);
        let pu = fd * (ld.p[0] + ld.stem_lb) + transient(&c, sg, &ld.p);
        let w = fd * (ld.footing_lb + ld.soil_lb) / area;
        // Shear is cut at the depth that carries it.
        let cut = |ell: f64, dv: f64| (ell - dv / 12.0).max(0.0);
        let (mut mu_b, mut mu_top, mut vu_b) = (0.0_f64, 0.0_f64, 0.0_f64);
        let (mut mu_l, mut vu_l) = (0.0, 0.0);
        let (q_left, q_right) = match pressure(n, m, b, l) {
            Some((ql, qr, ..)) => {
                for (edge, far, ell) in [(qr, ql, right), (ql, qr, left)] {
                    let (_, mm) = beyond(edge, far, b, ell, w);
                    let (vv, _) = beyond(edge, far, b, cut(ell, across.dv_in), w);
                    mu_b = mu_b.max(mm * l);
                    mu_top = mu_top.max(-mm * l);
                    vu_b = vu_b.max(vv.abs() * l);
                }
                if let Some(a) = &along {
                    let q = (n / area - w).max(0.0);
                    mu_l = q * b * ell_l * ell_l / 2.0;
                    vu_l = q * b * cut(ell_l, a.dv_in);
                }
                (ql, qr)
            }
            None => {
                // At strength level the load tips past the edge: all of it
                // comes up at the toe, which bends the footing no more than
                // N on the whole cantilever.
                let ell = right.max(left);
                mu_b = n.max(0.0) * ell;
                vu_b = if cut(ell, across.dv_in) > 0.0 { n.max(0.0) } else { 0.0 };
                mu_top = w * l * ell * ell / 2.0;
                (0.0, 0.0)
            }
        };
        let (mut vu_2, mut m_2, mut vu_2_psi) = (0.0, 0.0, 0.0);
        if let Some(p) = punch.as_ref().filter(|p| p.applies) {
            let q = n / area - w;
            vu_2 = (q * (area - p.c1 * p.c2 / 144.0)).max(0.0);
            m_2 = (m - pu * off).abs();
            vu_2_psi = vu_2 / (p.bo * p.d_in) + p.gamma_v * m_2 * 12.0 * (p.c1 / 2.0) / p.jc;
        }
        strength.push(StrengthRow { name, pu, n, m, w_psf: w, q_left, q_right, mu_b, mu_top, vu_b, mu_l, vu_l, vu_2, m_2, vu_2_psi });
    }

    let has_point = ld.point.iter().any(|x| *x != 0.0);
    let grade = (!spot && has_point).then(|| grade_beam(i, &ld, &acts)).transpose()?;

    // The checks.
    let mut items: Vec<FootingItem> = Vec::new();
    let mut push = |name: &str, demand: f64, capacity: f64, unit: &str, combo: &str| {
        items.push(FootingItem { name: name.into(), demand, capacity, unit: unit.into(), ratio: ratio_of(demand, capacity), combo: combo.into() });
    };
    fn worst<'a, T>(rows: &'a [T], f: impl Fn(&T) -> (f64, f64)) -> Option<&'a T> {
        let r = |x: &T| {
            let (d, c) = f(x);
            ratio_of(d, c)
        };
        // The first of equals: rows with the least in them come first.
        rows.iter().reduce(|a, b| if r(b) > r(a) + 1e-9 { b } else { a })
    }
    let none = "nothing acts";
    type S = ServiceRow;
    let soil: [(&str, &str, fn(&S) -> (f64, f64)); 4] = [
        ("Bearing", "psf", |r| (r.q_demand, r.q_allow)),
        ("Uplift", "lb", |r| (r.uplift, r.hold)),
        ("Overturning", "ft·lb", |r| (r.over, r.resist)),
        ("Sliding", "lb", |r| (r.slide, r.slide_hold)),
    ];
    for (name, unit, f) in soil {
        let r = worst(&service, f).ok_or("No load combination has load")?;
        let (d, c) = f(r);
        push(name, d, c, unit, if d > 0.0 { &r.name } else { none });
    }
    let top_mn = across.phi_mn_plain;
    let gb = worst(&strength, |r| (r.mu_b, across.phi_mn)).ok_or("No strength combination has load")?;
    let gl = along.as_ref().and_then(|a| worst(&strength, |r| (r.mu_l, a.phi_mn)));
    match (&along, gl) {
        (Some(a), Some(g)) if ratio_of(g.mu_l, a.phi_mn) > ratio_of(gb.mu_b, across.phi_mn) => push("Bending", g.mu_l, a.phi_mn, "ft·lb", &g.name),
        _ => push("Bending", gb.mu_b, across.phi_mn, "ft·lb", &gb.name),
    }
    let gt = worst(&strength, |r| (r.mu_top, top_mn)).unwrap_or(gb);
    push("Bending, top", gt.mu_top, top_mn, "ft·lb", if gt.mu_top > 0.0 { &gt.name } else { none });
    let vb = worst(&strength, |r| (r.vu_b, across.phi_vn)).unwrap_or(gb);
    let vl = along.as_ref().and_then(|a| worst(&strength, |r| (r.vu_l, a.phi_vn)));
    match (&along, vl) {
        (Some(a), Some(g)) if ratio_of(g.vu_l, a.phi_vn) > ratio_of(vb.vu_b, across.phi_vn) => push("One-way shear", g.vu_l, a.phi_vn, "lb", &g.name),
        _ => push("One-way shear", vb.vu_b, across.phi_vn, "lb", &vb.name),
    }
    match &punch {
        Some(p) => {
            let g = worst(&strength, |r| (r.vu_2_psi, p.phi_vc_psi)).unwrap_or(gb);
            push("Two-way shear", g.vu_2_psi, p.phi_vc_psi, "psi", if p.applies { &g.name } else { "section is off the footing" });
        }
        None => push("Two-way shear", 0.0, 0.0, "psi", "a wall has one-way shear only"),
    }
    let bn = bearing_strength(i);
    let gp = worst(&strength, |r| (r.pu.max(0.0), bn)).unwrap_or(gb);
    push("Bearing on concrete", gp.pu.max(0.0), bn, "lb", &gp.name);

    // Thickness and steel: a plain direction needs its thickness, bars that
    // count need their depth, a wall footing needs its lengthwise bars.
    let reinforced = across.reinforced && along.as_ref().is_none_or(|a| a.reinforced);
    let (need, have, what) = if reinforced {
        let d = along.as_ref().map_or(across.d_in, |a| a.d_in.min(across.d_in));
        (basis.d_min, d, "d of the bars")
    } else {
        (basis.t_min, t, "thickness, plain concrete")
    };
    let long_need = if spot { 0.0 } else { basis.rho_long * b * 12.0 * t };
    let long_have = i.bars_l.round() * ab;
    let few = !spot && basis.rho_long > 0.0 && (i.bars_l.round() < 2.0 || i.bar.number() < 4);
    if few || ratio_of(long_need, long_have) > ratio_of(need, have) {
        push("Thickness and steel", long_need, if few { 0.0 } else { long_have }, "in²", "two #4 or more lengthwise");
    } else {
        push("Thickness and steel", need, have, "in", what);
    }
    let deep = basis.depth_min.max(i.frost_in);
    if ratio_of(basis.b_min, b * 12.0) > ratio_of(deep, i.depth_in) {
        push("Depth and width", basis.b_min, b * 12.0, "in", "least width");
    } else {
        push("Depth and width", deep, i.depth_in, "in", if i.frost_in > basis.depth_min { "frost depth" } else { "least depth" });
    }
    match &grade {
        Some(g) => {
            let (need, have) = match &g.beside {
                Some(b) if ratio_of(b.open_ft, b.open_have_ft) > ratio_of(b.wall_ft, b.wall_have_ft) => (b.open_ft, b.open_have_ft),
                Some(b) => (b.wall_ft, b.wall_have_ft),
                None => (g.spread_ft, g.spread_have_ft),
            };
            push("Point load on the soil", need, have, "ft", if g.down > 0.0 { &g.down_combo } else { none });
            push("Hold-down", g.up, g.up_hold, "lb", if g.up > 0.0 { &g.up_combo } else { none });
            let all = [(g.mu_bottom, g.phi_mn_bottom, "ft·lb"), (g.mu_top, g.phi_mn_top, "ft·lb"), (g.vu, g.phi_vn, "lb")];
            let (d, c, u) = all.into_iter().max_by(|x, y| ratio_of(x.0, x.1).total_cmp(&ratio_of(y.0, y.1))).unwrap_or_default();
            push("Grade beam", d, c, u, &g.mu_combo);
        }
        None => {
            for (name, unit) in [("Point load on the soil", "ft"), ("Hold-down", "lb"), ("Grade beam", "ft·lb")] {
                push(name, 0.0, 0.0, unit, if spot { "wall footings only" } else { "no point load" });
            }
        }
    }

    let ratio = items.iter().map(|x| x.ratio).fold(0.0, f64::max);
    let own = own::replaced(i);
    let missing = (i.sds.is_none() && acts[5]).then(|| ses_calc::own::missing("SDS", "the vertical earthquake is not in the concrete checks")).or_else(|| {
        // A footing nothing stands on is not a footing that works (ADR 0174).
        let bare = ld.p.iter().chain(&ld.point).all(|x| *x == 0.0) && ld.m.iter().chain(&ld.v).all(|x| *x == 0.0);
        bare.then(|| NO_LOAD.to_string())
    });
    let mut notes: Vec<String> = missing.iter().cloned().collect();
    notes.extend(notes_of(i, &across, along.as_ref(), &strength));
    if !own.is_empty() {
        notes.push(ses_calc::own::own_note(&own, &i.own.why));
    }
    let mut r = FootingResult {
        label: i.label(),
        loads: ld,
        service,
        strength,
        across,
        along,
        punching: punch,
        grade,
        items,
        steps: Vec::new(),
        ratio,
        passes: ratio <= 1.0 && missing.is_none(),
        missing,
        notes,
        optimized: None,
        points: Vec::new(),
        place: None,
        asce7: i.asce7.clone(),
    };
    r.steps = steps::steps(i, &r, &own);
    Ok(r)
}

/// φBn of the support on the footing, lb (22.8.3.2).
fn bearing_strength(i: &FootingInput) -> f64 {
    let (a1, a2) = bearing_areas(i);
    Basis::of(i).phi_b * 0.85 * i.fc * a1 * (a2 / a1).sqrt().min(2.0)
}

/// A1 and A2, in²: A2 spreads 2 to 1 through the footing, alike on all
/// sides, until it meets an edge.
pub fn bearing_areas(i: &FootingInput) -> (f64, f64) {
    let (sb, sl) = pressing(i);
    let to_b = i.width_ft * 6.0 - i.offset_in.abs() - sb / 2.0;
    let grow = (2.0 * i.thickness_in).min(to_b).max(0.0);
    if i.spot() {
        let grow = grow.min(i.length_ft * 6.0 - sl / 2.0).max(0.0);
        (sb * sl, (sb + 2.0 * grow) * (sl + 2.0 * grow))
    } else {
        (sb * 12.0, (sb + 2.0 * grow) * 12.0)
    }
}

/// The wall and its footing as a beam in the ground, under a point load.
fn grade_beam(i: &FootingInput, ld: &FootingLoads, acts: &[bool; 6]) -> Result<GradeBeam, String> {
    let basis = Basis::of(i);
    let b = i.width_ft;
    let self_lb = ld.footing_lb + ld.stem_lb + ld.soil_lb;
    let dug = if i.net { basis.gamma_s * i.depth_in / 12.0 } else { 0.0 };
    let (near, far) = (i.near_ft.min(i.far_ft), i.near_ft.max(i.far_ft));
    let open = i.open_ft > 0.0;
    let pier = !open && i.pier_ft > 0.0;
    // The wall beside the point load, by case.
    let wall = i.wall_here.unwrap_or(ld.p);
    let mut g = GradeBeam { spread_have_ft: if open { i.near_ft + i.open_ft / 2.0 } else { 2.0 * near }, ..Default::default() };
    if open {
        g.beside = Some(Beside { wall_have_ft: i.near_ft, open_have_ft: i.open_ft / 2.0, ..Default::default() });
    }
    // The most a wall lifted at one point holds: it turns about its far
    // end, w (a + b)² / 2b, which is all of w (a + b) when a = b.
    let holds = |w: f64| if far > 0.0 { w.max(0.0) * (near + far).powi(2) / (2.0 * far) } else { 0.0 };
    let (mut worst_down, mut worst_up) = (-1.0, -1.0);
    for (c, sg, name) in rows(i, Set::Asd, acts)? {
        let p = c.d * ld.point[0] + transient(&c, sg, &ld.point);
        let line = c.d * (wall[0] + self_lb) + transient(&c, sg, &wall);
        if p > 0.0 {
            let q = i.allowable_pressure_psf * if c.gravity() { 1.0 } else { basis.lateral_increase } + dug;
            let spare = q * b - line;
            if open {
                let other = q * b - c.d * self_lb;
                let (wall_ft, open_ft) = Beside::lengths(p, spare, other);
                let now = Beside { open_spare_plf: other.max(0.0), wall_ft, open_ft, wall_have_ft: i.near_ft, open_have_ft: i.open_ft / 2.0 };
                if now.ratio() > worst_down {
                    worst_down = now.ratio();
                    (g.down, g.spare_plf, g.spread_ft, g.down_combo) = (p, spare.max(0.0), (wall_ft + open_ft).min(NO_CAPACITY), name);
                    g.beside = Some(now);
                }
                continue;
            }
            let (spare, on_pier) = if pier { (q * b - c.d * self_lb, line - c.d * self_lb) } else { (spare, 0.0) };
            let s = if pier {
                Pier::length(p, spare, on_pier, i.pier_ft)
            } else if spare > 0.0 {
                (p / spare).min(NO_CAPACITY)
            } else {
                NO_CAPACITY
            };
            if s > worst_down {
                worst_down = s;
                (g.down, g.spare_plf, g.spread_ft, g.down_combo) = (p, spare.max(0.0), s, name);
                g.pier = pier.then_some(Pier { ft: i.pier_ft, wall_plf: on_pier, mu_wall_plf: 0.0 });
            }
        } else if p < 0.0 {
            // Live and snow do not hold it down: only what this row has.
            let up = -p * basis.stability;
            // Beside an opening, count only what runs past it both ways: the
            // wall above stops there, and leaving it out is the safe side.
            let line = if open || pier { c.d * self_lb } else { line };
            let hold = holds(line);
            if ratio_of(up, hold) > worst_up {
                worst_up = ratio_of(up, hold);
                (g.up, g.weight_plf, g.up_hold, g.up_combo) = (up, line.max(0.0), hold, name);
            }
        }
    }

    // Strength: the footing and stem bend together.
    let h = i.stem_ft.max(0.0) * 12.0 + i.thickness_in;
    let (bw, wide) = (i.support_b_in, b * 12.0);
    let root = basis.lambda * i.fc.sqrt();
    let d_bot = h - basis.cover - 1.5 * i.bar.dia();
    let d_top = h - 2.0 - i.bar.dia() / 2.0;
    let plain = basis.phi_p * 5.0 * root * bw * h * h / 6.0 / 12.0;
    let bend = |n: f64, d: f64, comp: f64| {
        let as_ = n.round() * i.bar.area();
        if as_ <= 0.0 || d <= 0.0 {
            return plain;
        }
        let f = phi_mn_rect(RectSection { b: comp, d, as_, fc: i.fc, fy: i.fy, pu: 0.0 });
        plain.max(i.own.phi_f.unwrap_or(f.phi) * f.mn)
    };
    g.h_in = h;
    g.phi_mn_bottom = bend(i.bars_l, d_bot, bw);
    g.phi_mn_top = bend(i.top_bars, d_top, wide);
    let shear = |n: f64, d: f64| {
        let rho = n.round() * i.bar.area() / (bw * d);
        let bars = basis.phi_v * (8.0 * basis.lambda_s * rho.cbrt()).min(5.0) * root * bw * d;
        bars.max(basis.phi_p * 4.0 / 3.0 * root * bw * h)
    };
    g.phi_vn = shear(i.bars_l.min(i.top_bars), d_bot.min(d_top).max(1.0));
    let mut worst = -1.0;
    for (c, sg, name) in rows(i, Set::Strength, acts)? {
        let fd = c.d + c.ev * 0.2 * i.sds.unwrap_or(0.0);
        let p = fd * ld.point[0] + transient(&c, sg, &ld.point);
        let w = fd * (wall[0] + self_lb) + transient(&c, sg, &wall);
        let w = if (open || pier) && p < 0.0 { fd * self_lb } else { w };
        let on_pier = w - fd * self_lb;
        let (bottom, top, v) = if let (Some(k), true) = (g.pier, p >= 0.0) {
            // The soil over s holds up the point load and the wall between.
            let s = g.spread_ft.min(g.spread_have_ft.max(0.1));
            let on = on_pier * k.ft.min(s);
            ((p + on) * s / 8.0 - on * k.ft.min(s) / 8.0, 0.0, (p / 2.0).max((p + on) * (s - k.ft.min(s)) / s / 2.0))
        } else if p >= 0.0 {
            // Each side cantilevers from the load.
            let sides = g.sides(p);
            let most = |f: fn(f64, f64) -> f64| sides.iter().map(|(l, q)| f(*l, *q)).fold(0.0, f64::max);
            (most(|l, q| q * l * l / 2.0), 0.0, most(|l, q| q * l))
        } else {
            lifted(-p, w, near, far)
        };
        g.mu_bottom = g.mu_bottom.max(bottom);
        g.mu_top = g.mu_top.max(top);
        g.vu = g.vu.max(v);
        let r = ratio_of(bottom, g.phi_mn_bottom).max(ratio_of(top, g.phi_mn_top)).max(ratio_of(v, g.phi_vn));
        if r > worst {
            worst = r;
            (g.mu_combo, g.mu_p, g.mu_w) = (name, p, w);
            if let Some(k) = &mut g.pier {
                k.mu_wall_plf = on_pier;
            }
        }
    }
    Ok(g)
}

/// A wall of weight `w` lifted by `t` at a point `near` and `far` from its
/// ends: moment with tension in the bottom, in the top, and shear.
fn lifted(t: f64, w: f64, near: f64, far: f64) -> (f64, f64, f64) {
    if w <= 0.0 || far <= 0.0 {
        // Nothing holds it; the hold-down check says so.
        return (0.0, 0.0, t);
    }
    if t <= 2.0 * w * near {
        // T/2 each way, on T/2w of wall.
        return (0.0, t * t / (8.0 * w), t / 2.0);
    }
    // All of the near side hangs from the load; the far side is a beam that
    // rests on its far end, r away.
    let k = t / w - near;
    let r = (k + (k * k - near * near).max(0.0).sqrt()).min(far).max(1e-6);
    let rest = (w * (r * r - near * near) / (2.0 * r)).max(0.0);
    (rest * rest / (2.0 * w), w * near * near / 2.0, (t - w * near).max(w * near))
}

/// Why a footing with no load on it does not pass.
const NO_LOAD: &str = "The load from above is missing, so this sheet does not pass: only the footing's own weight is checked. Draw what stands on it and run the member checks, or enter the load here.";

fn notes_of(i: &FootingInput, across: &Direction, along: Option<&Direction>, strength: &[StrengthRow]) -> Vec<String> {
    let mut notes = Vec::new();
    for (dir, name) in [(Some(across), if i.spot() { "along B" } else { "across the footing" }), (along, "along L")] {
        if let Some(d) = dir.filter(|d| !d.reinforced && d.as_in2 > 0.0) {
            let why = if d.why.is_empty() { "plain concrete is the stronger of the two".to_string() } else { d.why.clone() };
            notes.push(format!("The bars {name} are not counted in bending: {why}. That direction is checked as plain concrete (ACI Chapter 14)."));
        }
    }
    let plain = !across.reinforced || along.is_some_and(|a| !a.reinforced);
    if plain {
        notes.push("Plain concrete footings are limited in Seismic Design Category D to F (ACI 14.1.4): they are allowed under detached one- and two-family dwellings of three stories or less with stud bearing walls.".into());
    }
    if i.fc < 2_500.0 {
        notes.push("f′c is under 2,500 psi, the least ACI 318 allows (19.2.1.1).".into());
    }
    if strength.iter().any(|r| r.q_left == 0.0 && r.q_right == 0.0 && r.n > 0.0) {
        notes.push("In a strength row the load falls outside the footing. All of it is taken at the toe there, which is the most the concrete can feel; the soil and stability checks decide if the footing stands.".into());
    }
    if !i.spot() && i.loads.loads.iter().any(|l| l.shear != 0.0 || l.moment != 0.0) {
        notes.push("The shear and moment that came with the point load are not used on a wall footing.".into());
    }
    notes
}

/// Least number of bars that meets the steel ratio and the spacing on a
/// width.
fn least_bars(i: &FootingInput, width_in: f64, rho: f64) -> f64 {
    let b = Basis::of(i);
    let mut n = (rho * width_in * i.thickness_in / i.bar.area() - 1e-9).ceil().max(2.0);
    while spacing(n, width_in, i.bar, b.cover) > b.s_max && n < 40.0 {
        n += 1.0;
    }
    n
}

const THICKNESSES: [f64; 9] = [8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 30.0];

/// Sizes that work, narrowest first, each at its least thickness, with the
/// widest that fails just before them. Square under a post.
pub fn size_options(i: &FootingInput, count: usize) -> Vec<FootingOption> {
    let widths: Vec<f64> = if i.spot() {
        (2..=20).map(|k| k as f64 * 0.5).collect()
    } else {
        [12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 30.0, 36.0, 42.0, 48.0, 60.0, 72.0].iter().map(|x| x / 12.0).collect()
    };
    let mut out: Vec<FootingOption> = Vec::new();
    let mut last_fail = None;
    // A site value is missing: the sizes are listed by what could be checked,
    // and none passes.
    let mut waits = false;
    for w in widths.into_iter().filter(|w| i.max_width_ft <= 0.0 || *w <= i.max_width_ft + 1e-9) {
        let mut best: Option<FootingOption> = None;
        'size: for t in THICKNESSES {
            let mut base = FootingInput { width_ft: w, length_ft: if i.spot() { w } else { i.length_ft }, thickness_in: t, ..i.clone() };
            let b = Basis::of(&base);
            let steels: Vec<FootingInput> = if i.spot() {
                let n = least_bars(&base, w * 12.0, b.rho_min);
                (0..4).map(|k| FootingInput { bars_b: n + 2.0 * k as f64, bars_l: n + 2.0 * k as f64, ..base.clone() }).collect()
            } else {
                base.bars_l = least_bars(&base, w * 12.0, b.rho_long);
                [0.0, 18.0, 12.0, 8.0].iter().map(|s| FootingInput { cross_spacing_in: *s, ..base.clone() }).collect()
            };
            for s in steels {
                let Ok(r) = check_footing(&s) else { continue };
                let Some(g) = r.items.iter().reduce(|a, b| if b.ratio > a.ratio { b } else { a }) else { continue };
                let o = FootingOption { label: r.label.clone(), pick: s.pick(), ratio: r.ratio, governs: g.name.clone(), volume_cf: w * s.strip_ft() * t / 12.0, passes: r.ratio <= 1.0 };
                waits |= r.missing.is_some();
                let governs = g.name.clone();
                if o.passes || best.as_ref().is_none_or(|x| o.ratio < x.ratio) {
                    best = Some(o);
                }
                if best.as_ref().is_some_and(|x| x.passes) {
                    break 'size;
                }
                // More steel does not help the soil.
                if ["Bearing", "Uplift", "Overturning", "Sliding", "Depth and width"].contains(&governs.as_str()) {
                    break;
                }
            }
        }
        match best {
            Some(o) if o.passes => {
                out.extend(last_fail.take());
                out.push(o);
                if out.iter().filter(|o| o.passes).count() >= count {
                    break;
                }
            }
            Some(o) if out.is_empty() => last_fail = Some(o),
            _ => {}
        }
    }
    if out.is_empty() {
        out = last_fail.into_iter().collect();
    }
    for o in &mut out {
        o.passes &= !waits;
    }
    out
}

/// The least concrete that passes.
pub fn optimize(i: &FootingInput) -> Option<FootingOption> {
    size_options(i, 6).into_iter().filter(|o| o.passes).min_by(|a, b| a.volume_cf.total_cmp(&b.volume_cf))
}

/// The check with the optimizer's pick, as the method stores it.
pub fn check_and_optimize(i: &FootingInput) -> Result<FootingResult, String> {
    let mut r = check_footing(i)?;
    r.optimized = optimize(i);
    Ok(r)
}

#[cfg(test)]
mod tests;
