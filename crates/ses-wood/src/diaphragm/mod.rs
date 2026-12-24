//! Wood structural panel diaphragm design per SDPWS 2021 (NDS 2024 §1.1.1.4).
//!
//! One load direction per run. Loads are entered by what makes them (wind
//! pressure × tributary height, a seismic coefficient × weight, soil behind a
//! wall that the diaphragm props), over all or part of the length, plus point
//! loads. Any number of wall lines resist them; the share each line takes is
//! flexible (tributary), rigid (rigidity + torsion) or the envelope of both
//! ([`lines`]).

mod checks;
pub mod joints;
pub mod lines;
mod openings;
pub mod options;
pub mod own;
mod statics;
mod tables;

pub use checks::{
    asd_capacities, aspect_limit, check_aspect, check_chord_or_collector, check_open_front,
    deflection_cantilever_point, deflection_cantilever_uniform, deflection_simple, earth_allowable,
    load_duration_factors,
};
pub use joints::{DragClip, Joints, SpliceKind};
pub use lines::{Distribution, Loads, Piece, Point, Station};
pub use openings::{OpeningEnd, OpeningResult, OpeningSide, prescriptive};
pub use options::{Schedule, ScheduleOption, size_options};
pub use statics::{
    ChordSplice, Geometry, LoadCaseForce, MultiBayResult, Opening, StaticsResult, analyze,
    analyze_multi_bay, bay_geometries, collector_along, collector_force, net_depth, reactions,
    zone_a_length_simple,
};
pub use tables::{
    CommonNail, FramingFace, LookupKey, NailSpacing, PanelCase, PanelGrade, PanelMaterial,
    PanelThickness, TableEntry, lookup, species_factor,
};

use serde::{Deserialize, Serialize};
use ses_check::{CalcError, Check, Step, awc_confirm};

use crate::lumber::{Grade, Species, values};
use crate::section::{Nominal, SawnSection};

use checks::{ChordCheckInput, OpenFrontInput, SheathingDemand, sheathing_capacity_step, sheathing_demand_step};
use own::{Factors, OwnValues, factor, short};
use tables::LookupKey as Key;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NailingZoneMode {
    Uniform,
    TwoZone,
}

/// Which ASD factor turns the 10-minute nominal shear into the earth
/// allowable. SDPWS 2021 4.1.4 covers wind (2.0) and seismic (2.8) only;
/// soil is the engineer's call (aj 2026-12-09: wind basis by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EarthBasis {
    /// vn/2.0 × CD_perm/CD_short: earth as a sustained, non-seismic load.
    #[default]
    Wind,
    /// vn/2.8 × CD_perm/CD_short: conservative.
    Seismic,
}

impl EarthBasis {
    pub fn omega(self) -> f64 {
        match self {
            Self::Wind => 2.0,
            Self::Seismic => 2.8,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Wind => "wind basis vn/2.0 × 0.9/1.6",
            Self::Seismic => "seismic basis vn/2.8 × 0.9/1.6 (conservative)",
        }
    }
}

/// Kind of lateral load on the diaphragm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineLoadKind {
    Wind,
    Seismic,
    Earth,
}

impl LineLoadKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wind => "Wind",
            Self::Seismic => "Seismic",
            Self::Earth => "Earth",
        }
    }
}

/// Wind on the walls this diaphragm props: `w = p·h + extra` (strength-level
/// W, plf along the length), from `from_ft` to `to_ft` (blank: the whole length).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindLoad {
    /// Net design wind pressure on the wall (windward + leeward), psf.
    pub p_psf: f64,
    /// Tributary height of wall (and parapet) that the diaphragm carries, ft.
    pub h_ft: f64,
    /// Any other wind line load, plf.
    #[serde(default)]
    pub add_plf: f64,
    #[serde(default)]
    pub from_ft: Option<f64>,
    #[serde(default)]
    pub to_ft: Option<f64>,
}

impl WindLoad {
    pub fn w_plf(&self) -> f64 {
        self.p_psf * self.h_ft + self.add_plf
    }
}

/// Seismic inertia of the diaphragm level: `w = Cp·(q_D·W + w_walls)`
/// (strength-level E, plf along the length).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeismicLoad {
    /// Diaphragm force coefficient Fpx/wpx (or Cs), strength level.
    pub coef: f64,
    /// Story force coefficient Fx/wpx, strength level: what this strip gives
    /// the shear walls (ASCE 7 12.8.3). Blank gives them Cp's force.
    #[serde(default)]
    pub story_coef: Option<f64>,
    /// Dead load of the floor or roof, psf of plan (times the depth W).
    pub dead_psf: f64,
    /// Weight of walls that move with this strip, lb per ft of length.
    #[serde(default)]
    pub wall_plf: f64,
    #[serde(default)]
    pub from_ft: Option<f64>,
    #[serde(default)]
    pub to_ft: Option<f64>,
}

impl SeismicLoad {
    pub fn w_plf(&self, depth_ft: f64) -> f64 {
        self.coef * (self.dead_psf * depth_ft + self.wall_plf)
    }

    /// The coefficient the shear walls are designed for.
    pub fn wall_coef(&self) -> f64 {
        self.story_coef.unwrap_or(self.coef)
    }

    /// The strip's line load for the shear walls below.
    pub fn wall_w_plf(&self, depth_ft: f64) -> f64 {
        self.wall_coef() * (self.dead_psf * depth_ft + self.wall_plf)
    }
}

/// Soil against a wall that spans from its base (a slab or footing) up to this
/// diaphragm: the diaphragm takes the wall's top reaction,
/// `R = γ·h³/(6·L) + q·h²/(2·L) + extra` (service H, plf along the length).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EarthLoad {
    /// Equivalent fluid pressure (at-rest for a wall propped at the top), pcf.
    pub gamma_pcf: f64,
    /// Retained height of soil above the wall's base support, ft.
    pub h_ft: f64,
    /// Wall span from the base support to this diaphragm, ft.
    pub span_ft: f64,
    /// Uniform lateral pressure from surcharge over the retained height, psf.
    #[serde(default)]
    pub q_psf: f64,
    /// Any other earth line load (for example a retaining wall run's top reaction), plf.
    #[serde(default)]
    pub add_plf: f64,
    #[serde(default)]
    pub from_ft: Option<f64>,
    #[serde(default)]
    pub to_ft: Option<f64>,
}

impl EarthLoad {
    pub fn w_plf(&self) -> Result<f64, CalcError> {
        if self.h_ft <= 0.0 && self.q_psf == 0.0 {
            return Ok(self.add_plf);
        }
        if !(self.span_ft > 0.0) {
            return Err(CalcError::Invalid("Earth: the wall span must be greater than zero".into()));
        }
        if self.h_ft > self.span_ft + 1e-9 {
            return Err(CalcError::Invalid(
                "Earth: the retained height cannot exceed the wall span to the diaphragm".into(),
            ));
        }
        let h = self.h_ft.max(0.0);
        Ok(self.gamma_pcf * h.powi(3) / (6.0 * self.span_ft)
            + self.q_psf * h * h / (2.0 * self.span_ft)
            + self.add_plf)
    }
}

/// A concentrated load at `x_ft` (a drag strut, a cantilevered bay's reaction).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PointLoad {
    pub kind: LineLoadKind,
    pub p_lb: f64,
    pub x_ft: f64,
}

/// One resisting wall line at `x_ft` from the left end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WallLine {
    /// Grid name (A, B, 1, 2...). Blank takes A, B, C... by order entered.
    #[serde(default)]
    pub label: String,
    pub x_ft: f64,
    /// Relative rigidity for a rigid diaphragm. Blank: total shear wall
    /// length on the line (the full depth when the line has no segments).
    #[serde(default)]
    pub rigidity: Option<f64>,
    /// Length of the diaphragm edge along this line, where it is shorter
    /// than the depth (an L-shaped plan). Shear walls on the line measure
    /// from its own start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_ft: Option<f64>,
}

/// A shear wall on a wall line, named by the line's label (a link, not nesting).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WallSegment {
    #[serde(default)]
    pub line: String,
    /// Start along the wall line from the bottom chord, ft.
    pub y_ft: f64,
    pub length_ft: f64,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WoodDiaphragmInput {
    /// Depth between chords (the wall-line direction), ft.
    pub depth_ft: f64,
    /// Overall length along the load direction, ft.
    pub length_ft: f64,

    #[serde(default)]
    pub distribution: Distribution,
    /// Rigid only: add ±5% accidental torsion to seismic.
    #[serde(default = "default_true")]
    pub accidental_torsion: bool,

    #[serde(default)]
    pub wall_lines: Vec<WallLine>,
    #[serde(default)]
    pub wall_segments: Vec<WallSegment>,

    #[serde(default)]
    pub wind: Vec<WindLoad>,
    #[serde(default)]
    pub seismic: Vec<SeismicLoad>,
    #[serde(default)]
    pub earth: Vec<EarthLoad>,
    #[serde(default)]
    pub point_loads: Vec<PointLoad>,

    pub panel_grade: PanelGrade,
    pub panel_material: PanelMaterial,
    pub thickness: PanelThickness,
    pub nail: CommonNail,
    pub blocked: bool,
    pub panel_case: PanelCase,
    pub framing_face: FramingFace,
    pub boundary_spacing: NailSpacing,
    #[serde(default)]
    pub high_load: bool,

    pub zone_mode: NailingZoneMode,
    /// Zone B (lighter) spacing when two-zone. Ignored for uniform.
    #[serde(default)]
    pub zone_b_spacing: Option<NailSpacing>,
    /// User-entered Zone A length from each wall line, ft. Checked against required.
    #[serde(default)]
    pub zone_a_length_ft: f64,

    pub framing_species: Species,
    #[serde(default)]
    pub framing_grade: Grade,
    /// Override specific gravity; None uses the species table.
    #[serde(default)]
    pub g_override: Option<f64>,

    pub chord_nominal: Nominal,
    #[serde(default)]
    pub chord_hole_area_in2: f64,
    /// Chord modulus of elasticity override, psi. None uses species E.
    #[serde(default)]
    pub chord_e_psi: Option<f64>,

    #[serde(default)]
    pub openings: Vec<Opening>,
    /// Block every panel edge in the sub-diaphragms around the openings,
    /// where the rest of the diaphragm is unblocked.
    #[serde(default)]
    pub block_openings: bool,
    /// Coil strap at the openings' corners. Blank: the lightest that works.
    #[serde(default)]
    pub opening_strap: String,
    #[serde(default)]
    pub chord_splices: Vec<ChordSplice>,

    /// ASD basis for the earth allowable (default wind, vn/2.0).
    #[serde(default)]
    pub earth_basis: EarthBasis,

    /// Seismic collector overstrength Ω0 (default 1.0).
    #[serde(default = "one")]
    pub omega0: f64,

    /// SDC D to F with an irregularity 12.3.3.4 names (a re-entrant corner
    /// is one): 25% more seismic force in collectors and their connections,
    /// unless Ω0 is already in them.
    #[serde(default)]
    pub irregular: bool,

    /// How the top plate crosses a joint, and with what.
    #[serde(default)]
    pub splice: SpliceKind,
    #[serde(default = "plate_nail")]
    pub splice_nail: String,
    /// Nails each side of the joint. Blank: as many as the force needs.
    #[serde(default)]
    pub splice_nails: Option<f64>,
    #[serde(default = "lap")]
    pub splice_lap_ft: f64,
    /// Blank: the lightest strap that works.
    #[serde(default)]
    pub splice_strap: String,
    /// Clip from the drag to the wall's top plate.
    #[serde(default)]
    pub drag_clip: DragClip,
    /// Clips on the most loaded drag. Blank: as many as it needs.
    #[serde(default)]
    pub drag_clips: Option<f64>,
    /// Rows of sheathing nails into the drag: 2 where panels meet on it.
    #[serde(default = "one")]
    pub drag_rows: f64,

    /// ASCE 7 edition of the load factors: the project's.
    #[serde(default = "asce7")]
    pub asce7: String,

    #[serde(default)]
    pub torsionally_irregular: bool,
    #[serde(default)]
    pub multi_story: bool,
    #[serde(default)]
    pub cd: Option<f64>,
    #[serde(default)]
    pub ie: Option<f64>,
    #[serde(default)]
    pub allowable_drift_in: Option<f64>,
    /// Average drift of the wall lines under the same load, in. Used for the
    /// open-front drift check and to tell flexible from rigid (12.3.1.3).
    #[serde(default)]
    pub wall_deflection_in: Option<f64>,
    /// The engineer's own factors, table values and limits (ADR 0138).
    #[serde(default, skip_serializing_if = "own::is_blank")]
    pub own: OwnValues,
}

fn one() -> f64 {
    1.0
}

fn plate_nail() -> String {
    "16d common".into()
}

fn lap() -> f64 {
    4.0
}

fn asce7() -> String {
    crate::combos::DEFAULT_ASCE7.into()
}

/// A, B, ... Z, then 27, 28...
pub fn default_label(i: usize) -> String {
    if i < 26 {
        ((b'A' + i as u8) as char).to_string()
    } else {
        (i + 1).to_string()
    }
}

fn line(x: f64) -> WallLine {
    WallLine { label: String::new(), x_ft: x, rigidity: None, depth_ft: None }
}

impl Default for WoodDiaphragmInput {
    fn default() -> Self {
        Self {
            depth_ft: 30.0,
            length_ft: 40.0,
            distribution: Distribution::Flexible,
            accidental_torsion: true,
            wall_lines: vec![line(0.0), line(40.0)],
            wall_segments: Vec::new(),
            // 20 psf × 6 ft = 120 plf.
            wind: vec![WindLoad { p_psf: 20.0, h_ft: 6.0, add_plf: 0.0, from_ft: None, to_ft: None }],
            // 0.2 × (10 psf × 30 ft + 100 plf) = 80 plf.
            seismic: vec![SeismicLoad { coef: 0.2, story_coef: None, dead_psf: 10.0, wall_plf: 100.0, from_ft: None, to_ft: None }],
            earth: Vec::new(),
            point_loads: Vec::new(),
            panel_grade: PanelGrade::RatedSheathing,
            panel_material: PanelMaterial::Osb,
            thickness: PanelThickness::T15_32,
            nail: CommonNail::N10d,
            blocked: true,
            panel_case: PanelCase::Case1,
            framing_face: FramingFace::TwoInch,
            boundary_spacing: NailSpacing::S6,
            high_load: false,
            zone_mode: NailingZoneMode::Uniform,
            zone_b_spacing: None,
            zone_a_length_ft: 0.0,
            framing_species: Species::DougFirLarch,
            framing_grade: Grade::No2,
            g_override: None,
            chord_nominal: Nominal::N2x6,
            chord_hole_area_in2: 0.0,
            chord_e_psi: None,
            openings: Vec::new(),
            block_openings: false,
            opening_strap: String::new(),
            chord_splices: Vec::new(),
            earth_basis: EarthBasis::Wind,
            omega0: 1.0,
            irregular: false,
            splice: SpliceKind::Lap,
            splice_nail: plate_nail(),
            splice_nails: None,
            splice_lap_ft: lap(),
            splice_strap: String::new(),
            drag_clip: DragClip::default(),
            drag_clips: None,
            drag_rows: 1.0,
            asce7: asce7(),
            torsionally_irregular: false,
            multi_story: false,
            cd: None,
            ie: None,
            allowable_drift_in: None,
            wall_deflection_in: None,
            own: OwnValues::default(),
        }
    }
}

impl WoodDiaphragmInput {
    /// Simple blocked roof: 40×30 ft, 15/32 OSB 10d@6, DF-L, Case 1.
    pub fn simple_example() -> Self {
        Self::default()
    }

    /// Open-front cantilever on the right.
    pub fn open_front_example() -> Self {
        Self {
            depth_ft: 40.0,
            length_ft: 32.0,
            wind: vec![WindLoad { p_psf: 20.0, h_ft: 5.0, add_plf: 0.0, from_ft: None, to_ft: None }],
            seismic: vec![SeismicLoad { coef: 0.3, story_coef: None, dead_psf: 15.0, wall_plf: 0.0, from_ft: None, to_ft: None }],
            wall_lines: vec![line(0.0), line(20.0)],
            wall_segments: vec![
                WallSegment { line: "A".into(), y_ft: 5.0, length_ft: 30.0 },
                WallSegment { line: "B".into(), y_ft: 5.0, length_ft: 30.0 },
            ],
            ..Self::default()
        }
    }

    /// A 60 ft floor over three wall lines with a partial basement wall
    /// (soil on the first 30 ft) and wind on the whole length.
    pub fn three_lines_earth_example() -> Self {
        Self {
            depth_ft: 30.0,
            length_ft: 60.0,
            wall_lines: vec![line(0.0), line(30.0), line(60.0)],
            wall_segments: vec![
                WallSegment { line: "A".into(), y_ft: 0.0, length_ft: 12.0 },
                WallSegment { line: "A".into(), y_ft: 18.0, length_ft: 12.0 },
                WallSegment { line: "B".into(), y_ft: 10.0, length_ft: 10.0 },
                WallSegment { line: "C".into(), y_ft: 0.0, length_ft: 30.0 },
            ],
            wind: vec![WindLoad { p_psf: 25.0, h_ft: 5.0, add_plf: 0.0, from_ft: None, to_ft: None }],
            seismic: vec![SeismicLoad { coef: 0.15, story_coef: None, dead_psf: 15.0, wall_plf: 80.0, from_ft: None, to_ft: None }],
            earth: vec![EarthLoad {
                gamma_pcf: 60.0,
                h_ft: 6.0,
                span_ft: 9.0,
                q_psf: 0.0,
                add_plf: 0.0,
                from_ft: Some(0.0),
                to_ft: Some(30.0),
            }],
            ..Self::default()
        }
    }

    /// A 40 x 28 ft second floor, unblocked but for the sub-diaphragm around
    /// a 12 x 7 ft stair near one end.
    pub fn stair_example() -> Self {
        Self {
            depth_ft: 28.0,
            length_ft: 40.0,
            wind: vec![WindLoad { p_psf: 28.0, h_ft: 9.0, add_plf: 0.0, from_ft: None, to_ft: None }],
            seismic: vec![SeismicLoad { coef: 0.15, story_coef: None, dead_psf: 15.0, wall_plf: 200.0, from_ft: None, to_ft: None }],
            thickness: PanelThickness::T19_32,
            blocked: false,
            block_openings: true,
            openings: vec![Opening { x_ft: 8.0, length_ft: 12.0, width_ft: 7.0, y_ft: 9.0, ..Default::default() }],
            ..Self::default()
        }
    }

    /// The Bailey residence roof (sheets A-1 and S-2), wind and seismic
    /// north-south. Four lines: garage west wall, west drag truss, east drag
    /// truss, east wall. Lengths along each line are scaled off the plans.
    ///
    /// `w_ns` is the wind sheet's north-south load along the roof diaphragm,
    /// plf at strength level, for the garage, master suite, link, great room,
    /// east bedrooms and northeast bedroom. Each block counts in full, so
    /// walls two blocks share count twice (conservative).
    ///
    /// `e` is the seismic sheet's Cp, Fx/wpx and weight wpx, kips, of the diaphragm on
    /// the garage, master suite, link, great room, east bedrooms and front
    /// porch (ASCE 7 12.10.1.1). Snow is in the weights.
    pub fn bailey_example(w_ns: [f64; 6], e: [(f64, f64, f64); 6]) -> Self {
        let on = |label: &str, x_ft: f64, depth: f64| WallLine { label: label.into(), x_ft, rigidity: None, depth_ft: Some(depth) };
        let wall = |line: &str, y_ft: f64, length_ft: f64| WallSegment { line: line.into(), y_ft, length_ft };
        // Where each block stands along the length, ft.
        let (garage, wing, link, great, east) = ((0.0, 27.2), (0.0, 30.5), (30.5, 36.7), (36.7, 71.2), (71.2, 83.5));
        let wind = |w: f64, (a, b): (f64, f64)| WindLoad { p_psf: 0.0, h_ft: 0.0, add_plf: w, from_ft: Some(a), to_ft: Some(b) };
        let seismic = |(coef, story, wpx_kips): (f64, f64, f64), (a, b): (f64, f64)| SeismicLoad {
            coef,
            story_coef: Some(story),
            dead_psf: 0.0,
            wall_plf: (wpx_kips * 10_000.0 / (b - a)).round() / 10.0,
            from_ft: Some(a),
            to_ft: Some(b),
        };
        let porch = (28.5, 79.6);
        Self {
            depth_ft: 54.5,
            length_ft: 83.5,
            wall_lines: vec![on("1", 0.0, 54.5), on("2", 30.5, 47.2), on("3", 71.0, 41.7), on("4", 83.5, 41.7)],
            // y from the south end of each line. Line 1, from the foundation
            // plan: a 3'-6" pier, the 18 ft garage door, 19'-7 1/2" of wall, a
            // 7 ft bump-out off the line and 6'-4 1/2" of wall. Line 2's wall
            // is Bedroom 1's east wall; line 3's is Bedroom 3's west wall;
            // line 4's has windows left out.
            wall_segments: vec![
                wall("1", 0.0, 3.5),
                wall("1", 21.5, 19.625),
                wall("1", 48.125, 6.375),
                wall("2", 27.3, 19.9),
                wall("3", 21.3, 20.4),
                wall("4", 0.0, 24.0),
            ],
            wind: w_ns.into_iter().zip([garage, wing, link, great, east, east]).map(|(w, at)| wind(w, at)).collect(),
            seismic: e.into_iter().zip([garage, wing, link, great, east, porch]).map(|(e, at)| seismic(e, at)).collect(),
            thickness: PanelThickness::T7_16,
            nail: CommonNail::N8d,
            blocked: false,
            panel_case: PanelCase::Case1,
            irregular: true,
            // S-2 calls out (8) A34 at each drag truss.
            drag_clip: DragClip::A34F1,
            drag_clips: Some(8.0),
            ..Self::default()
        }
    }

    /// Labels in input order (blank labels take A, B, C...).
    pub fn labels(&self) -> Vec<String> {
        self.wall_lines
            .iter()
            .enumerate()
            .map(|(i, l)| if l.label.trim().is_empty() { default_label(i) } else { l.label.trim().to_string() })
            .collect()
    }

    /// The seismic load the shear walls take: Fx where it is given. Point
    /// loads stay as typed.
    fn wall_seismic(&self) -> Result<Loads, CalcError> {
        let seismic = self.seismic.iter().map(|s| SeismicLoad { coef: s.wall_coef(), ..s.clone() }).collect();
        Self { seismic, ..self.clone() }.loads_of(LineLoadKind::Seismic)
    }

    /// The loads of one kind as pieces and points (strength W/E, service H).
    pub fn loads_of(&self, kind: LineLoadKind) -> Result<Loads, CalcError> {
        let l = self.length_ft;
        let span = |from: Option<f64>, to: Option<f64>, what: &str| -> Result<(f64, f64), CalcError> {
            let a = from.unwrap_or(0.0);
            let b = to.filter(|t| *t > 0.0).unwrap_or(l);
            if !(a >= -1e-9 && b <= l + 1e-9 && b > a) {
                return Err(CalcError::Invalid(format!(
                    "{what}: from {a} ft to {b} ft must lie on the 0 to {l} ft length, from before to"
                )));
            }
            Ok((a.max(0.0), b.min(l)))
        };
        let mut out = Loads::default();
        match kind {
            LineLoadKind::Wind => {
                for w in &self.wind {
                    let (a, b) = span(w.from_ft, w.to_ft, "Wind")?;
                    out.pieces.push(Piece { x0: a, x1: b, w: w.w_plf() });
                }
            }
            LineLoadKind::Seismic => {
                for s in &self.seismic {
                    let (a, b) = span(s.from_ft, s.to_ft, "Seismic")?;
                    out.pieces.push(Piece { x0: a, x1: b, w: s.w_plf(self.depth_ft) });
                }
            }
            LineLoadKind::Earth => {
                for e in &self.earth {
                    let (a, b) = span(e.from_ft, e.to_ft, "Earth")?;
                    out.pieces.push(Piece { x0: a, x1: b, w: e.w_plf()? });
                }
            }
        }
        for p in self.point_loads.iter().filter(|p| p.kind == kind) {
            if !(p.x_ft >= -1e-9 && p.x_ft <= l + 1e-9) {
                return Err(CalcError::Invalid(format!("Point load at {} ft is off the length", p.x_ft)));
            }
            out.points.push(Point { x: p.x_ft.clamp(0.0, l), p: p.p_lb });
        }
        out.pieces.retain(|p| p.w != 0.0);
        out.points.retain(|p| p.p != 0.0);
        Ok(out)
    }
}

/// Forces at one wall line, the largest over every combination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineResult {
    pub label: String,
    pub x_ft: f64,
    /// Rigidity used (relative).
    pub rigidity: f64,
    /// Total shear wall length on the line, ft (0 when none entered).
    pub wall_length_ft: f64,
    /// Largest ASD force into the line's walls, lb: seismic from Fx.
    pub reaction_lb: f64,
    /// Combination and basis that gave it.
    pub governing: String,
    pub collector_lb: f64,
    /// Where along the line that is, ft from its start.
    #[serde(default)]
    pub collector_at_ft: f64,
    /// Length of the diaphragm edge on the line, ft.
    #[serde(default)]
    pub depth_ft: f64,
    /// Clips from the drag to the wall that this force needs.
    #[serde(default)]
    pub clips: f64,
    /// Reaction / wall length, plf: the unit shear the shear walls see.
    #[serde(default)]
    pub wall_shear_plf: Option<f64>,
    /// Strength-level wind into the line, lb: the largest 0.6W reaction
    /// over the distribution bases, divided by 0.6. What a shear wall on
    /// this line takes as its wind story shear.
    #[serde(default)]
    pub wind_lb: f64,
    /// Strength-level seismic into the line's walls, lb, from the story
    /// force Fx (0.7E reaction / 0.7).
    #[serde(default)]
    pub seismic_lb: f64,
    /// The same from the diaphragm force Fpx: what the drag is worked from.
    #[serde(default)]
    pub seismic_fpx_lb: f64,
    /// Largest ASD reaction of the diaphragm, lb: seismic from Fpx.
    #[serde(default)]
    pub diaphragm_reaction_lb: f64,
}

/// One ASD combination under one distribution basis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComboRow {
    pub name: String,
    pub basis: String,
    /// Wall-line reactions in input order, lb.
    pub reactions_lb: Vec<f64>,
    pub v_max_plf: f64,
    pub chord_lb: f64,
    /// Sheathing demand / allowable.
    pub ratio: f64,
}

/// The governing combination drawn as a free body: loads, wall-line
/// reactions, and the shear and moment along the length.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FreeBody {
    pub combo: String,
    pub basis: String,
    /// Wall lines, sorted by x.
    pub xs: Vec<f64>,
    pub labels: Vec<String>,
    pub reactions: Vec<f64>,
    pub loads: Loads,
    pub stations: Vec<Station>,
    #[serde(default)]
    pub x_rigidity: Option<f64>,
    #[serde(default)]
    pub x_load: Option<f64>,
}

/// The most loaded drag line, drawn as a member along the line: the
/// diaphragm's shear pushes on it, the walls hold it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DragBody {
    pub label: String,
    pub combo: String,
    pub reaction_lb: f64,
    pub length_ft: f64,
    pub walls: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WoodDiaphragmResult {
    pub passes: bool,
    pub demand_capacity_ratio: f64,
    pub vn_plf: f64,
    pub ga_kip_in: f64,
    pub v_wind_plf: f64,
    pub v_seismic_plf: f64,
    #[serde(default)]
    pub v_earth_plf: f64,
    pub v_allow_wind_plf: f64,
    pub v_allow_seismic_plf: f64,
    #[serde(default)]
    pub v_allow_earth_plf: f64,
    /// Name of the ASD combination that governed the reported D/C.
    #[serde(default)]
    pub governing_combination: String,
    #[serde(default)]
    pub distribution: Distribution,
    /// The sheathing and nailing in words, for a schedule.
    #[serde(default)]
    pub schedule: String,
    /// The plate splice, the drag's clips and its nails.
    #[serde(default)]
    pub joints: Joints,
    pub chord_force_lb: f64,
    /// The chord force that governs with its load duration, and what the
    /// member is good for then, lb.
    #[serde(default)]
    pub chord_governs_lb: f64,
    #[serde(default)]
    pub chord_cap_lb: f64,
    /// What the drag member is good for under `joints.drag_lb`, lb.
    #[serde(default)]
    pub drag_cap_lb: f64,
    /// Collector force at each wall line (same order as input wall_lines), lb.
    #[serde(default)]
    pub collector_forces_lb: Vec<f64>,
    /// First wall-line collector (convenience for older summaries).
    pub collector_left_lb: f64,
    /// Last wall-line collector (convenience for older summaries).
    pub collector_right_lb: f64,
    pub deflection_simple_in: f64,
    pub deflection_cantilever_in: f64,
    pub zone_a_required_ft: f64,
    /// Per wall line, input order.
    #[serde(default)]
    pub lines: Vec<LineResult>,
    #[serde(default)]
    pub combos: Vec<ComboRow>,
    /// Straps, blocking and sub-diaphragm at each opening, input order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<OpeningResult>,
    /// Drawn on the page; not stored (rebuilt from the inputs).
    #[serde(skip)]
    pub free_body: FreeBody,
    #[serde(skip)]
    pub drag_body: DragBody,
    pub steps: Vec<Step>,
    pub assumptions: Vec<String>,
}

/// Which seismic force the wall lines hand down, said on the sheet.
fn wall_force_note(input: &WoodDiaphragmInput) -> String {
    let typed = input.seismic.iter().filter(|s| s.story_coef.is_some()).count();
    let points = input.point_loads.iter().any(|p| p.kind == LineLoadKind::Seismic);
    let mut note = match (typed, input.seismic.len()) {
        (_, 0) => String::new(),
        (0, _) => " Fx/w is blank, so the shear walls are given Fpx too, which is usually more than the story force Fx they need (12.8.3).".to_string(),
        (t, n) if t < n => format!(" The shear walls take the story force Fx (12.8.3). Fx/w is blank on {} of {n} rows; those give the walls Fpx, which is usually more.", n - t),
        _ => " The shear walls take the story force Fx (12.8.3), w = (Fx/w)·(q_D·W + w_walls); the diaphragm, its chords and its drags take Fpx.".to_string(),
    };
    if input.seismic.iter().any(|s| s.wall_coef() > s.coef * (1.0 + 1e-9)) {
        note.push_str(" Fx/w is more than Cp on a row, so the walls get more than the diaphragm and its drags are designed for. Fpx is usually the larger: check that the two are not swapped.");
    }
    if points {
        note.push_str(" A seismic point load goes to the diaphragm and the walls as typed.");
    }
    note
}

/// Line `i`'s largest reaction in combination `name` over every basis,
/// back to strength level.
fn strength(rows: &[ComboRow], name: &str, factor: f64, i: usize) -> f64 {
    rows.iter()
        .filter(|r| r.name == name)
        .filter_map(|r| r.reactions_lb.get(i))
        .fold(0.0_f64, |m, r| m.max(r.abs()))
        / factor
}

#[derive(Clone, Copy)]
enum AllowKind {
    Wind,
    Seismic,
    Earth,
}

struct ComboSpec {
    name: String,
    /// Factor on strength-level wind (negative: wind opposes earth).
    f_w: f64,
    /// Factor on strength-level seismic.
    f_e: f64,
    /// Factor on earth (service H).
    f_h: f64,
    allow: AllowKind,
    /// Chord / collector CD for this combination (shortest duration).
    cd: f64,
    /// Apply Ω0 to the seismic share of collector force.
    omega_on_seis: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Basis {
    Flexible,
    /// Rigid with accidental torsion of this sign (0: none).
    Rigid(i8),
}

impl Basis {
    /// `offset`: accidental torsion as a part of the length.
    fn name(self, offset: f64) -> String {
        match self {
            Basis::Flexible => "flexible".into(),
            Basis::Rigid(0) => "rigid".into(),
            Basis::Rigid(s) => format!("rigid, {}{}% torsion", if s > 0 { "+" } else { "−" }, short(offset * 100.0)),
        }
    }
}

/// The table row of this sheathing, near the wall lines.
fn table_key(input: &WoodDiaphragmInput) -> Key {
    Key {
        grade: input.panel_grade,
        material: input.panel_material,
        thickness: input.thickness,
        nail: input.nail,
        blocked: input.blocked,
        case: input.panel_case,
        face: input.framing_face,
        spacing: input.boundary_spacing,
        high_load: input.high_load,
    }
}

/// The table's row with the engineer's own vn and Ga in it. A row the
/// table does not have needs both.
fn entry_of(key: Key, vn: Option<f64>, ga: Option<f64>) -> Result<TableEntry, CalcError> {
    match (lookup(key), vn, ga) {
        (Ok(e), ..) => Ok(TableEntry { vn: vn.unwrap_or(e.vn), ga: ga.unwrap_or(e.ga), ..e }),
        (Err(_), Some(vn), Some(ga)) => Ok(TableEntry { vn, ga, table: if key.high_load { "SDPWS 2021 Table 4.2B" } else if key.blocked { "SDPWS 2021 Table 4.2A" } else { "SDPWS 2021 Table 4.2C" } }),
        (Err(e), ..) => Err(e),
    }
}

pub fn evaluate(input: &WoodDiaphragmInput) -> Result<WoodDiaphragmResult, CalcError> {
    let left_out = input.left_out();
    let input = &input.live();
    own::refuse(&input.own).map_err(CalcError::Invalid)?;
    let set = own::replaced(input);
    let length = input.length_ft;
    let depth = input.depth_ft;
    if !(length.is_finite() && length > 0.0) {
        return Err(CalcError::Invalid("Diaphragm length must be greater than zero".into()));
    }
    if !(depth.is_finite() && depth > 0.0) {
        return Err(CalcError::Invalid("Depth must be greater than zero".into()));
    }
    let labels = input.labels();
    for (i, a) in labels.iter().enumerate() {
        if labels[..i].contains(a) {
            return Err(CalcError::Invalid(format!("Two wall lines are named {a}")));
        }
    }
    let input_xs: Vec<f64> = input.wall_lines.iter().map(|w| w.x_ft).collect();
    let order = lines::sorted_lines(&input_xs)?;
    if order[0].1 < -1e-9 || order[order.len() - 1].1 > length + 1e-9 {
        return Err(CalcError::Invalid("Wall lines must lie on the diaphragm length".into()));
    }
    let n = order.len();
    let xs: Vec<f64> = order.iter().map(|o| o.1).collect();
    let sorted_labels: Vec<String> = order.iter().map(|o| labels[o.0].clone()).collect();

    let mut line_depth = Vec::with_capacity(n);
    for (w, label) in input.wall_lines.iter().zip(&labels) {
        let d = w.depth_ft.filter(|d| *d > 0.0).unwrap_or(depth);
        if d > depth + 1e-9 {
            return Err(CalcError::Invalid(format!("Line {label} is longer than the diaphragm depth")));
        }
        line_depth.push(d);
    }

    // Shear walls by line (each segment links to its line by label).
    let mut segs: Vec<Vec<statics::WallSegment>> = vec![Vec::new(); n];
    for s in &input.wall_segments {
        let Some(i) = labels.iter().position(|l| l == s.line.trim()) else {
            return Err(CalcError::Invalid(format!(
                "A shear wall names line \"{}\", which is not a wall line ({})",
                s.line,
                labels.join(", ")
            )));
        };
        segs[i].push(statics::WallSegment { y_ft: s.y_ft, length_ft: s.length_ft });
    }
    let wall_len: Vec<f64> = segs.iter().map(|v| v.iter().map(|s| s.length_ft).sum()).collect();
    let k_input: Vec<f64> = input
        .wall_lines
        .iter()
        .enumerate()
        .map(|(i, w)| w.rigidity.unwrap_or(if wall_len[i] > 0.0 { wall_len[i] } else { line_depth[i] }))
        .collect();
    let k_sorted: Vec<f64> = order.iter().map(|o| k_input[o.0]).collect();

    let wind = input.loads_of(LineLoadKind::Wind)?;
    let seis = input.loads_of(LineLoadKind::Seismic)?;
    let earth = input.loads_of(LineLoadKind::Earth)?;
    // The shear walls take the story force Fx (12.8.3); the diaphragm, its
    // chords and its drags take Fpx (12.10.1.1).
    for (k, s) in input.seismic.iter().enumerate() {
        let Some(c) = s.story_coef else { continue };
        if !c.is_finite() || c < 0.0 || (c == 0.0 && s.w_plf(depth) != 0.0) {
            return Err(CalcError::Invalid(format!("Seismic row {}: Fx/w must be more than zero. Leave it blank to give the shear walls Cp's force.", k + 1)));
        }
    }
    let walls_from_fx = input.seismic.iter().any(|s| s.wall_coef() != s.coef);
    let seis_walls = if walls_from_fx { input.wall_seismic()? } else { seis.clone() };
    let has_w = !wind.is_empty();
    let has_e = !seis.is_empty();
    let has_h = !earth.is_empty();

    for o in &input.openings {
        if !(o.length_ft > 0.0 && o.width_ft > 0.0) {
            return Err(CalcError::Invalid("Opening length and width must be greater than zero".into()));
        }
        if o.width_ft >= depth {
            return Err(CalcError::Invalid("Opening width must be less than the diaphragm depth".into()));
        }
        if o.x_ft < 0.0 || o.x_ft + o.length_ft > length + 1e-9 {
            return Err(CalcError::Invalid("Opening must lie within the diaphragm length".into()));
        }
        if xs.iter().any(|x| *x > o.x_ft + 1e-9 && *x < o.x_ft + o.length_ft - 1e-9) {
            return Err(CalcError::Invalid("Opening must not cross a wall line".into()));
        }
    }
    let net = |x: f64| -> f64 {
        let open: f64 = input
            .openings
            .iter()
            .filter(|o| x >= o.x_ft && x <= o.x_ft + o.length_ft)
            .map(|o| o.width_ft)
            .sum();
        (depth - open).max(0.0)
    };
    let opening_edges: Vec<f64> = input
        .openings
        .iter()
        .flat_map(|o| [o.x_ft, o.x_ft + o.length_ft / 2.0, o.x_ft + o.length_ft])
        .collect();

    let factors = Factors::of(input).map_err(CalcError::Invalid)?;
    let Factors { cd_perm, cd_short, omega_h, .. } = factors;
    let v = values(input.framing_species, input.framing_grade);
    let g = input.g_override.unwrap_or(v.g);
    let key = table_key(input);
    let entry = entry_of(key, input.own.vn, input.own.ga)?;
    let (vn_adj, v_allow_w, v_allow_e) = asd_capacities(entry.vn, &factors);
    let v_allow_h = earth_allowable(vn_adj, omega_h, cd_perm, cd_short);
    let zone_b = if input.zone_mode == NailingZoneMode::TwoZone {
        // Zone B's own vn is enough: its Ga is not used.
        let entry_b = entry_of(Key { spacing: input.zone_b_spacing.unwrap_or(NailSpacing::S6), ..key }, input.own.vn_b, Some(entry.ga))?;
        let (vn_b, w_b, e_b) = asd_capacities(entry_b.vn, &factors);
        Some((w_b, e_b, earth_allowable(vn_b, omega_h, cd_perm, cd_short)))
    } else {
        None
    };

    // The sub-diaphragms around openings are nailed as near the wall lines,
    // all over, and may be blocked where the rest is not.
    let blocked_there = input.blocked || input.block_openings;
    let allow_there = if input.block_openings && !input.blocked {
        let (vn, w, e) = asd_capacities(lookup(Key { blocked: true, ..key })?.vn, &factors);
        (w, e, earth_allowable(vn, omega_h, cd_perm, cd_short))
    } else {
        (v_allow_w, v_allow_e, v_allow_h)
    };
    let mut opening_cases = Vec::new();

    // ASCE 7-22 2.4.1 / 2.4.5: H at 1.0 where it adds to W or E, 0.6 where it
    // resists them (it is permanent). Sign matters once loads are partial.
    let Factors { f_w, f_e, f_h, f_h_resist, .. } = factors;
    let (w, e, h, hr) = (factor(f_w), factor(f_e), factor(f_h), factor(f_h_resist));
    let combos = [
        ComboSpec { name: format!("{w}W"), f_w, f_e: 0.0, f_h: 0.0, allow: AllowKind::Wind, cd: cd_short, omega_on_seis: false },
        ComboSpec { name: format!("{e}E"), f_w: 0.0, f_e, f_h: 0.0, allow: AllowKind::Seismic, cd: cd_short, omega_on_seis: true },
        ComboSpec { name: format!("{h}H"), f_w: 0.0, f_e: 0.0, f_h, allow: AllowKind::Earth, cd: cd_perm, omega_on_seis: false },
        ComboSpec { name: format!("{w}W + {h}H"), f_w, f_e: 0.0, f_h, allow: AllowKind::Wind, cd: cd_short, omega_on_seis: false },
        ComboSpec { name: format!("{hr}H − {w}W"), f_w: -f_w, f_e: 0.0, f_h: f_h_resist, allow: AllowKind::Wind, cd: cd_short, omega_on_seis: false },
        ComboSpec { name: format!("{e}E + {h}H"), f_w: 0.0, f_e, f_h, allow: AllowKind::Seismic, cd: cd_short, omega_on_seis: true },
        ComboSpec { name: format!("{hr}H − {e}E"), f_w: 0.0, f_e: -f_e, f_h: f_h_resist, allow: AllowKind::Seismic, cd: cd_short, omega_on_seis: true },
    ];
    let omega0 = if input.omega0.is_finite() && input.omega0 > 0.0 { input.omega0 } else { 1.0 };
    // 12.3.3.4: forces that already hold Ω0 do not take the 25% too.
    let omega = if omega0 > 1.0 { omega0 } else if input.irregular { omega0.max(factors.irregular) } else { omega0 };
    let torsion_of = |e: &Loads| factors.torsion * length * e.total().abs();
    let acc_t = torsion_of(&seis);

    // Reactions (sorted order) for a load set under one basis, with the
    // accidental torsion of the seismic in the set.
    let share = |loads: &Loads, basis: Basis, torsion: f64| -> Result<(Vec<f64>, Option<lines::RigidShare>), CalcError> {
        match basis {
            Basis::Flexible => Ok((lines::flexible_reactions(&xs, loads), None)),
            Basis::Rigid(s) => {
                let rs = lines::rigid_reactions(&xs, &k_sorted, loads, s as f64 * torsion)?;
                Ok((rs.reactions.clone(), Some(rs)))
            }
        }
    };
    let bases_for = |with_e: bool| -> Vec<Basis> {
        let rigid: Vec<Basis> = if with_e && input.accidental_torsion {
            vec![Basis::Rigid(1), Basis::Rigid(-1)]
        } else {
            vec![Basis::Rigid(0)]
        };
        match input.distribution {
            Distribution::Flexible => vec![Basis::Flexible],
            Distribution::Rigid => rigid,
            Distribution::Envelope => std::iter::once(Basis::Flexible).chain(rigid).collect(),
        }
    };
    let to_input_order = |r: &[f64]| -> Vec<f64> {
        let mut out = vec![0.0; n];
        for (j, o) in order.iter().enumerate() {
            out[o.0] = r[j];
        }
        out
    };

    let mut passes = true;
    let mut gov = 0.0_f64;
    let mut gov_combo_ratio = -1.0_f64;
    let mut governing_combination = String::from("—");
    let mut free_body = FreeBody::default();
    let mut chord_force = 0.0_f64;
    let mut chord_best: (f64, f64) = (0.0, cd_short);
    let mut opening_chord_max = 0.0_f64;
    let mut collector_forces = vec![0.0_f64; n];
    let mut collector_at = vec![0.0_f64; n];
    let mut splice_best: (f64, f64, String) = (0.0, cd_short, String::new());
    let mut drag_best: (f64, f64, usize) = (0.0, cd_short, 0);
    let mut edge_best: (f64, f64, usize) = (0.0, cd_short, 0);
    let mut drag_body = DragBody::default();
    let mut line_best: Vec<(f64, String)> = vec![(0.0, String::new()); n];
    let mut line_diaphragm = vec![0.0_f64; n];
    let mut line_seismic = vec![0.0_f64; n];
    let mut zone_a_req = 0.0_f64;
    let mut combo_rows = Vec::new();
    let mut pure = [0.0_f64; 3]; // v for 0.6W, 0.7E, 1.0H
    let mut rigid_note: Option<lines::RigidShare> = None;

    for combo in &combos {
        if (combo.f_w != 0.0 && !has_w) || (combo.f_e != 0.0 && !has_e) || (combo.f_h != 0.0 && !has_h) {
            continue;
        }
        let e_part = seis.scaled(combo.f_e);
        let load = wind.scaled(combo.f_w).plus(&e_part).plus(&earth.scaled(combo.f_h));
        if load.is_empty() {
            continue;
        }
        let v_allow = match combo.allow {
            AllowKind::Wind => v_allow_w,
            AllowKind::Seismic => v_allow_e,
            AllowKind::Earth => v_allow_h,
        };
        for basis in bases_for(combo.f_e != 0.0) {
            let (r, rs) = share(&load, basis, acc_t * combo.f_e.abs())?;
            if rigid_note.is_none() {
                rigid_note = rs.clone();
            }
            let stations = lines::diagram(length, &xs, &r, &load, &opening_edges, 24);
            let mut v_max = 0.0_f64;
            let mut m_max = 0.0_f64;
            for s in &stations {
                let b = net(s.x);
                let vu = if b > 0.0 { s.v.abs() / b } else { f64::INFINITY };
                v_max = v_max.max(vu);
                m_max = m_max.max(s.m.abs());
            }
            // Where a line's own edge is shorter than the depth, the shear
            // each side of it crosses that length.
            for (j, x) in xs.iter().enumerate() {
                let b = (line_depth[order[j].0] - (depth - net(*x))).max(1e-9);
                for left in [true, false] {
                    v_max = v_max.max(lines::shear_at(&xs, &r, &load, *x, left).abs() / b);
                }
            }
            if !input.openings.is_empty() {
                opening_cases.push(openings::Case {
                    name: combo.name.clone(),
                    cd: combo.cd,
                    allow_plf: match combo.allow {
                        AllowKind::Wind => allow_there.0,
                        AllowKind::Seismic => allow_there.1,
                        AllowKind::Earth => allow_there.2,
                    },
                    reactions: r.clone(),
                    loads: load.clone(),
                });
            }
            // Beside an opening each strip bends on its own between the
            // opening's edges, with no moment at mid-opening: a strip h deep
            // takes V h / Σh, so its edges carry V (a/2) / Σh on top of the
            // chord force there.
            let mut opening_chord = 0.0_f64;
            for o in &input.openings {
                let (x0, x1) = (o.x_ft, o.x_ft + o.length_ft);
                let xm = (x0 + x1) / 2.0;
                let own = lines::shear_at(&xs, &r, &load, xm, false).abs() * (o.length_ft / 2.0) / net(xm).max(1e-9);
                let whole = stations.iter().filter(|s| s.x >= x0 - 1e-9 && s.x <= x1 + 1e-9).map(|s| s.m.abs()).fold(0.0, f64::max) / depth;
                opening_chord = opening_chord.max(whole + own);
            }
            opening_chord_max = opening_chord_max.max(opening_chord);
            if let Some((w_b, e_b, h_b)) = zone_b {
                let allow_b = match combo.allow {
                    AllowKind::Wind => w_b,
                    AllowKind::Seismic => e_b,
                    AllowKind::Earth => h_b,
                };
                for s in &stations {
                    if s.v.abs() / net(s.x).max(1e-9) > allow_b + 1e-9 {
                        let d = xs.iter().map(|x| (s.x - x).abs()).fold(f64::INFINITY, f64::min);
                        zone_a_req = zone_a_req.max(d);
                    }
                }
            }

            let sheath_r = if v_allow > 0.0 { v_max / v_allow } else if v_max > 0.0 { f64::INFINITY } else { 0.0 };
            passes &= v_max <= 0.0 || sheath_r <= 1.0;
            gov = gov.max(sheath_r);
            let label = format!("{} ({})", combo.name, basis.name(factors.torsion));
            let mut combo_worst = sheath_r;

            let force_chord = (m_max / depth).max(opening_chord);
            if force_chord / combo.cd > splice_best.0 / splice_best.1 {
                splice_best = (force_chord, combo.cd, format!("chord, {}", combo.name));
            }
            chord_force = chord_force.max(force_chord);
            if force_chord / combo.cd > chord_best.0 / chord_best.1 {
                chord_best = (force_chord, combo.cd);
            }
            let chord = check_chord_or_collector("Chord", "4.2", &ChordCheckInput {
                species: input.framing_species,
                grade: input.framing_grade,
                nominal: input.chord_nominal,
                hole_area_in2: input.chord_hole_area_in2,
                force_lb: force_chord,
                g_override: input.g_override,
                cd: combo.cd,
                own: &input.own,
            });
            passes &= chord.passes;
            gov = gov.max(chord.ratio);
            combo_worst = combo_worst.max(chord.ratio);

            let r_in = to_input_order(&r);
            let r_e_in = if combo.omega_on_seis && omega != 1.0 && !e_part.is_empty() {
                Some(to_input_order(&share(&e_part, basis, acc_t * combo.f_e.abs())?.0))
            } else {
                None
            };
            // The same combination with Fx in place of Fpx, for the walls.
            let r_walls = if walls_from_fx && combo.f_e != 0.0 {
                let load = wind.scaled(combo.f_w).plus(&seis_walls.scaled(combo.f_e)).plus(&earth.scaled(combo.f_h));
                to_input_order(&share(&load, basis, torsion_of(&seis_walls) * combo.f_e.abs())?.0)
            } else {
                r_in.clone()
            };
            for i in 0..n {
                let mut r_line = r_in[i];
                if let Some(re) = &r_e_in {
                    r_line = (r_line - re[i]) + re[i] * omega;
                }
                line_diaphragm[i] = line_diaphragm[i].max(r_in[i].abs());
                if r_walls[i].abs() > line_best[i].0.abs() + 1e-9 {
                    line_best[i] = (r_walls[i], label.clone());
                }
                if combo.f_e != 0.0 && combo.f_w == 0.0 && combo.f_h == 0.0 {
                    line_seismic[i] = line_seismic[i].max(r_walls[i].abs());
                }
                let (at, f) = collector_along(line_depth[i], r_line, &segs[i])?;
                if f > collector_forces[i] {
                    collector_forces[i] = f;
                    collector_at[i] = at;
                }
                if f / combo.cd > drag_best.0 / drag_best.1 {
                    drag_best = (f, combo.cd, i);
                    drag_body = DragBody {
                        label: labels[i].clone(),
                        combo: combo.name.clone(),
                        reaction_lb: r_line.abs(),
                        length_ft: line_depth[i],
                        walls: segs[i].iter().map(|s| (s.y_ft, s.length_ft)).collect(),
                    };
                }
                if f / combo.cd > splice_best.0 / splice_best.1 {
                    splice_best = (f, combo.cd, format!("drag on line {}, {}", labels[i], combo.name));
                }
                if r_line.abs() / line_depth[i] / combo.cd > edge_best.0 / line_depth[edge_best.2] / edge_best.1 {
                    edge_best = (r_line.abs(), combo.cd, i);
                }
                let coll = check_chord_or_collector("Collector", "4.3", &ChordCheckInput {
                    species: input.framing_species,
                    grade: input.framing_grade,
                    nominal: input.chord_nominal,
                    hole_area_in2: input.chord_hole_area_in2,
                    force_lb: f,
                    g_override: input.g_override,
                    cd: combo.cd,
                    own: &input.own,
                });
                passes &= coll.passes;
                gov = gov.max(coll.ratio);
                combo_worst = combo_worst.max(coll.ratio);
            }

            // One load on its own.
            let alone = [combo.f_w != 0.0, combo.f_e != 0.0, combo.f_h != 0.0];
            if alone.iter().filter(|a| **a).count() == 1
                && let Some(k) = alone.iter().position(|a| *a)
            {
                pure[k] = pure[k].max(v_max);
            }
            if combo_worst > gov_combo_ratio {
                gov_combo_ratio = combo_worst;
                governing_combination = combo.name.to_string();
                free_body = FreeBody {
                    combo: combo.name.to_string(),
                    basis: basis.name(factors.torsion),
                    xs: xs.clone(),
                    labels: sorted_labels.clone(),
                    reactions: r.clone(),
                    loads: load.clone(),
                    stations: stations.clone(),
                    x_rigidity: rs.as_ref().map(|s| s.x_r),
                    x_load: load.centroid(),
                };
            }
            combo_rows.push(ComboRow {
                name: combo.name.to_string(),
                basis: basis.name(factors.torsion),
                reactions_lb: r_in,
                v_max_plf: v_max,
                chord_lb: force_chord,
                ratio: sheath_r,
            });
        }
    }
    let [v_wind_plf, v_seis_plf, v_earth_plf] = pure;

    // ---- steps -------------------------------------------------------------
    let mut steps = Vec::new();
    let mut load_lines: Vec<String> = Vec::new();
    for w in &input.wind {
        if w.p_psf * w.h_ft == 0.0 {
            load_lines.push(format!("w_wind = {:.1} plf ({} to {} ft)", w.w_plf(), short(w.from_ft.unwrap_or(0.0)), short(w.to_ft.unwrap_or(length))));
            continue;
        }
        load_lines.push(format!("wind: {:.1} psf × {:.2} ft + {:.0} = {:.1} plf", w.p_psf, w.h_ft, w.add_plf, w.w_plf()));
    }
    for s in &input.seismic {
        if s.dead_psf == 0.0 {
            load_lines.push(format!("seismic: {:.3} × {:.0} plf = {:.1} plf", s.coef, s.wall_plf, s.w_plf(depth)));
            continue;
        }
        load_lines.push(format!(
            "seismic: {:.3} × ({:.1} psf × {:.1} ft + {:.0} plf) = {:.1} plf",
            s.coef, s.dead_psf, depth, s.wall_plf, s.w_plf(depth)
        ));
    }
    for s in input.seismic.iter().filter(|s| s.story_coef.is_some()) {
        load_lines.push(format!("seismic to the walls: {:.3} × {:.1} plf = {:.1} plf", s.wall_coef(), s.dead_psf * depth + s.wall_plf, s.wall_w_plf(depth)));
    }
    for e in &input.earth {
        load_lines.push(format!(
            "earth: {:.0} pcf × {:.2}³ / (6 × {:.2}) + {:.0} psf × {:.2}² / (2 × {:.2}) + {:.0} = {:.1} plf",
            e.gamma_pcf, e.h_ft, e.span_ft, e.q_psf, e.h_ft, e.span_ft, e.add_plf, e.w_plf().unwrap_or(0.0)
        ));
    }
    for p in &input.point_loads {
        load_lines.push(format!("{}: P = {:.0} lb at x = {:.1} ft", p.kind.label(), p.p_lb, p.x_ft));
    }
    let walls_note = wall_force_note(input);
    steps.push(Step {
        n: "1.1".into(),
        title: "Diaphragm geometry and loads".into(),
        refs: vec![
            awc_confirm("NDS 2024 1.1.1.4", "Diaphragm design per SDPWS"),
            awc_confirm("ASCE 7-22 2.4.1", "ASD combinations including wind and earth pressure H"),
            awc_confirm("ASCE 7-22 2.4.5", "ASD combinations with seismic load effects"),
            awc_confirm("ASCE 7-22 12.10.1.1", "Diaphragm design forces"),
            awc_confirm("ASCE 7-22 12.8.3", "Vertical distribution of seismic forces"),
            awc_confirm("NDS 2024 Table 2.3.2", "Load duration factor"),
        ],
        formula: "w_wind = p·h; w_seismic = Cp·(q_D·W + w_walls); w_earth = γh³/(6L) + qh²/(2L)".into(),
        subst: format!(
            "{}",
            if load_lines.is_empty() { "no loads".into() } else { load_lines.join("; ") }
        ),
        result: format!(
            "wind {:.0} lb, seismic {:.0} lb, earth {:.0} lb, unfactored",
            wind.total() + 0.0, seis.total() + 0.0, earth.total() + 0.0
        ),
        check: None,
        note: format!("{length:.1} ft long and {depth:.1} ft deep, wall lines at {} ft. Earth is the top reaction of a wall spanning from its base to the diaphragm. Combinations: {w}W, {e}E, {h}H, {w}W + {h}H, {e}E + {h}H, and {hr}H − {w}W or {hr}H − {e}E where wind or seismic acts against the soil. CD = {} for earth alone, {} otherwise. Seismic Cp is the diaphragm force coefficient Fpx/wpx (12.10.1.1 bounds it between 0.2 and 0.4 SDS·Ie); enter it from the seismic sheet.{walls_note}", sorted_labels.iter().zip(&xs).map(|(l, x)| format!("{l}: {x:.1}")).collect::<Vec<_>>().join(", "), short(cd_perm), short(cd_short)),
    });

    let dist_note = match input.distribution {
        Distribution::Flexible => "Flexible: each load goes to the wall lines either side of it (simple spans; overhangs as cantilevers). Typical for wood structural panels (ASCE 7-22 12.3.1.1).".to_string(),
        Distribution::Rigid | Distribution::Envelope => {
            let mut s = String::from("Rigid: R_i = V·k_i/Σk + T·k_i·d_i/J, d_i = x_i − x_R, J = Σk·d², T = V·(x_load − x_R)");
            if input.accidental_torsion && has_e {
                s.push_str(&format!(" ± {}·L·V_E (accidental, ±{acc_t:.0} lb-ft at 1.0E)", short(factors.torsion)));
            }
            s.push_str(". Walls in the other direction are not counted in J (conservative for these lines).");
            if input.distribution == Distribution::Envelope {
                s.push_str(" Envelope: every force is the larger of flexible and rigid.");
            }
            s
        }
    };
    steps.push(Step {
        n: "1.2".into(),
        title: "Load to the wall lines".into(),
        refs: vec![
            awc_confirm("ASCE 7-22 12.3.1", "Diaphragm flexibility"),
            awc_confirm("ASCE 7-22 12.8.4.1", "Inherent torsion"),
            awc_confirm("ASCE 7-22 12.8.4.2", "Accidental torsion"),
        ],
        formula: input.distribution.label().into(),
        subst: format!(
            "Rigidity k: {}; x_R = {}",
            sorted_labels.iter().zip(&k_sorted).map(|(l, k)| format!("line {l} {k:.1}")).collect::<Vec<_>>().join(", "),
            rigid_note.as_ref().map(|r| format!("{:.2} ft", r.x_r)).unwrap_or_else(|| "—".into())
        ),
        result: format!(
            "{} ({}) governs, R in lb: {}",
            free_body.combo,
            free_body.basis,
            free_body.labels.iter().zip(&free_body.reactions).map(|(l, r)| format!("line {l} {r:.0}")).collect::<Vec<_>>().join(", ")
        ),
        check: None,
        note: dist_note,
    });

    steps.push(Step {
        n: "1.3".into(),
        title: "Unit shear and chord force".into(),
        refs: vec![awc_confirm("SDPWS 2021 4.2", "Sheathed wood-frame diaphragms — beam analogy")],
        formula: "V(x) = ΣR left of x − load left of x; v = V / b_net; M(x) likewise; T = M / W".into(),
        subst: format!(
            "Wind {w}W v = {v_wind_plf:.1} plf; seismic {e}E v = {v_seis_plf:.1} plf; earth {h}H v = {v_earth_plf:.1} plf"
        ),
        result: format!("Chord force T = {chord_force:.0} lb (largest over combinations)"),
        check: None,
        note: if input.openings.is_empty() {
            "No openings: b_net is the whole depth.".into()
        } else {
            format!("Openings reduce b_net where they sit. Beside one, each strip bends between the opening's edges: T = M/W + V (a/2) / b_net = {opening_chord_max:.0} lb at most, with V at mid-opening and a its length.")
        },
    });
    if !set.is_empty() {
        let (title, formula, subst, result) = crate::own::own_step(&set, &input.own.why);
        steps.push(Step { n: "1.4".into(), title, refs: vec![], formula, subst, result, check: None, note: "The steps below work with these.".into() });
    }

    // Aspect ratio on each bay.
    let statics_lines: Vec<statics::WallLine> =
        xs.iter().map(|x| statics::WallLine { x_ft: *x, segments: Vec::new() }).collect();
    let bays = bay_geometries(length, depth, &statics_lines)?;
    for (i, bay) in bays.iter().enumerate() {
        let mut aspect = check_aspect(&bay.geom, input.blocked, input.own.aspect);
        aspect.n = format!("2.{}", i + 1);
        aspect.title = format!(
            "Diaphragm aspect ratio — bay {}–{} ({:.1} to {:.1} ft)",
            sorted_labels[i],
            sorted_labels[i + 1],
            xs[i],
            xs[i + 1]
        );
        if let Some(c) = &aspect.check {
            passes &= c.ok;
            gov = gov.max(c.ratio.unwrap_or(0.0));
        }
        steps.push(aspect);
    }

    let (cap_step, _) = sheathing_capacity_step(&entry, g, &factors);
    steps.push(cap_step);
    let basis = if input.own.omega_h.is_some() { "set by the engineer" } else { input.earth_basis.label() };
    for (has, label, n_, v_d, v_a, formula, title) in [
        (has_w, "Wind", "3.2", v_wind_plf, v_allow_w, format!("v_allow,wind = vn,adj / {}; demand from {w}W", factor(factors.omega_w)), "ASD reduction factor 2.0 for wind"),
        (has_e, "Seismic", "3.3", v_seis_plf, v_allow_e, format!("v_allow,seis = vn,adj / {}; demand from {e}E", factor(factors.omega_e)), "ASD reduction factor 2.8 for seismic"),
        (
            has_h,
            "Earth",
            "3.4",
            v_earth_plf,
            v_allow_h,
            format!(
                "v_allow,earth = (vn,adj / {om}) × (CD_perm / CD_short) = ({vn_adj:.0} / {om}) × ({cd_perm} / {cd_short}), {basis}; demand from {h}H",
                om = factor(omega_h)
            ),
            "ASD reduction for permanent earth pressure (basis chosen by the engineer; SDPWS 4.1.4 gives 2.0 wind, 2.8 seismic)",
        ),
    ] {
        if !has {
            continue;
        }
        let (s, r, ok) = sheathing_demand_step(&SheathingDemand {
            label,
            step_n: n_,
            v_demand_plf: v_d,
            v_allow_plf: v_a,
            formula,
            ref_title: title,
        });
        steps.push(s);
        passes &= ok;
        gov = gov.max(r);
    }

    if input.zone_mode == NailingZoneMode::TwoZone {
        let b = input.zone_b_spacing.unwrap_or(NailSpacing::S6);
        // Zone B is the field: its nails may not be closer than Zone A's.
        let b_denser = b.inches() < input.boundary_spacing.inches();
        let ok = input.zone_a_length_ft + 1e-9 >= zone_a_req && !b_denser;
        let ratio = if input.zone_a_length_ft > 0.0 {
            zone_a_req / input.zone_a_length_ft
        } else if zone_a_req > 0.0 {
            f64::INFINITY
        } else {
            0.0
        };
        passes &= ok;
        gov = gov.max(if zone_a_req > 0.0 { ratio.min(10.0) } else { 0.0 });
        steps.push(Step {
            n: "3.5".into(),
            title: "Nailing Zone A length".into(),
            refs: vec![awc_confirm("SDPWS 2021 4.2", "Boundary nailing zones")],
            formula: "Zone A covers every x where v(x) > v_allow of the Zone B schedule, measured from the nearest wall line".into(),
            subst: format!("required = {:.2} ft; provided = {:.2} ft", zone_a_req, input.zone_a_length_ft),
            result: format!("{zone_a_req:.2} ft required"),
            check: Some(Check {
                ok,
                text: if b_denser {
                    format!(
                        "Zone B ({}) is closer than Zone A ({}): Zone A is the dense nailing near the wall lines, Zone B the lighter field nailing",
                        b.label(),
                        input.boundary_spacing.label()
                    )
                } else {
                    format!("provided {:.2} ft ≥ required {:.2} ft", input.zone_a_length_ft, zone_a_req)
                },
                ratio: Some(ratio),
            }),
            note: format!(
                "Zone A ({}) runs {:.2} ft out from each wall line, Zone B ({}) is the rest. Changing Zone A's nailing does not move this check: the length comes from where v(x) exceeds Zone B's capacity. Read off the shear diagram of every combination and basis, so partial loads and overhangs are covered.",
                input.boundary_spacing.label(),
                input.zone_a_length_ft,
                b.label()
            ),
        });
    }

    let collector_force_lb = collector_forces.iter().cloned().fold(0.0_f64, f64::max);
    steps.push(Step {
        n: "4.1".into(),
        title: "Collector forces".into(),
        refs: vec![
            awc_confirm("ASCE 7-22 12.10.2.1", "Collector elements and connections"),
            awc_confirm("ASCE 7-22 12.3.3.4", "25% more force for irregularities in SDC D to F"),
        ],
        formula: format!("F(y) = v·y − Σ v_wall·(wall length before y); v = R / ℓ_edge; v_wall = R / ℓ_walls; seismic share × {}", if omega0 > 1.0 { "Ω0" } else if omega > 1.0 { "1.25 (irregular)" } else { "Ω0" }),
        subst: format!(
            "{}; seismic × {}",
            (0..n).map(|i| format!("line {}: {:.0} lb at {:.1} of {:.1} ft", labels[i], collector_forces[i], collector_at[i], line_depth[i])).collect::<Vec<_>>().join(", "),
            short(omega)
        ),
        result: format!("Governing collector force {collector_force_lb:.0} lb"),
        check: None,
        note: "Buildings braced entirely by light-frame shear walls need no Ω0 on collectors (12.10.2.1, exception): enter 1. In SDC D to F a re-entrant corner or another irregularity named in 12.3.3.4 adds 25% to the seismic force in collectors and their connections, unless Ω0 is already there.".into(),
    });

    // Each at the combination that governs with its own load duration: a
    // smaller force under earth alone can be the harder one.
    let chord_input = |(force, cd): (f64, f64)| ChordCheckInput {
        species: input.framing_species,
        grade: input.framing_grade,
        nominal: input.chord_nominal,
        hole_area_in2: input.chord_hole_area_in2,
        force_lb: force,
        g_override: input.g_override,
        cd,
        own: &input.own,
    };
    let chord = check_chord_or_collector("Chord", "4.2", &chord_input(chord_best));
    let collector = check_chord_or_collector("Collector", "4.3", &chord_input((drag_best.0, drag_best.1)));
    let (chord_cap_lb, drag_cap_lb) = (chord.capacity_lb, collector.capacity_lb);
    steps.push(chord.step);
    steps.push(collector.step);

    let mut joints = Joints::default();
    let splice = joints::splice(
        &joints::Splice {
            kind: input.splice,
            force_lb: splice_best.0,
            from: &splice_best.2,
            cd: splice_best.1,
            cd_short,
            g,
            nail: &input.splice_nail,
            nails: input.splice_nails,
            lap_ft: input.splice_lap_ft,
            strap: Some(&input.splice_strap),
        },
        &mut joints,
    )
    .map_err(CalcError::Invalid)?;
    let drag = joints::drag(
        &joints::Drag { line: &labels[drag_best.2], force_lb: drag_best.0, clip: input.drag_clip, clips: input.drag_clips, g, cd_ratio: drag_best.1 / cd_short },
        &mut joints,
    );
    let edge = joints::edge(
        &joints::Edge {
            line: &labels[edge_best.2],
            reaction_lb: edge_best.0,
            length_ft: line_depth[edge_best.2],
            panel_in: input.thickness.inches(),
            panel_g: if input.panel_material == PanelMaterial::Osb || input.panel_grade == PanelGrade::StructuralI { 0.50 } else { 0.42 },
            nail: input.nail.label(),
            spacing_in: input.boundary_spacing.inches(),
            rows: input.drag_rows.max(1.0),
            g,
            cd: edge_best.1,
        },
        &mut joints,
    )
    .map_err(CalcError::Invalid)?;
    for s in [splice, drag, edge] {
        if let Some(c) = &s.check {
            passes &= c.ok;
            gov = gov.max(c.ratio.unwrap_or(0.0));
        }
        steps.push(s);
    }

    // ---- deflection (flexible beam per bay; SDPWS 4.2-1 to 4.2-3) -----------
    let e_mod = input.chord_e_psi.unwrap_or(v.e);
    let area = (SawnSection::from_nominal(input.chord_nominal).area - input.chord_hole_area_in2).max(0.1);
    let deflections = |loads: &Loads| -> (f64, f64) {
        if loads.is_empty() {
            return (0.0, 0.0);
        }
        let r = lines::flexible_reactions(&xs, loads);
        let mut simple = 0.0_f64;
        for j in 0..n - 1 {
            let va = lines::shear_at(&xs, &r, loads, xs[j], false).abs();
            let vb = lines::shear_at(&xs, &r, loads, xs[j + 1], true).abs();
            let vu = va.max(vb) / depth;
            simple = simple.max(deflection_simple(vu, xs[j + 1] - xs[j], depth, e_mod, area, entry.ga, &input.chord_splices));
        }
        let mut cant = 0.0_f64;
        for (a, b) in [(0.0, xs[0]), (xs[n - 1], length)] {
            let lp = b - a;
            if lp <= 1e-9 {
                continue;
            }
            let uni: f64 = loads
                .pieces
                .iter()
                .map(|p| p.w * ((p.x1.min(b) - p.x0.max(a)).max(0.0)))
                .sum();
            let pts: f64 = loads.points.iter().filter(|p| p.x >= a - 1e-9 && p.x <= b + 1e-9).map(|p| p.p).sum();
            let mut d = 0.0;
            if uni.abs() > 0.0 {
                d += deflection_cantilever_uniform(uni.abs() / depth, lp, depth, e_mod, area, entry.ga, &input.chord_splices);
            }
            if pts.abs() > 0.0 {
                d += deflection_cantilever_point(pts.abs() / depth, lp, depth, e_mod, area, entry.ga, &[]);
            }
            cant = cant.max(d);
        }
        (simple, cant)
    };
    let (dw_s, dw_c) = deflections(&wind.scaled(f_w));
    let (de_s, de_c) = deflections(&seis);
    let defl_simple = dw_s.max(de_s);
    let defl_cant = dw_c.max(de_c);
    steps.push(Step {
        n: "5.1".into(),
        title: "Diaphragm deflection (three-term)".into(),
        refs: vec![awc_confirm("SDPWS 2021 Table 4.2.3", "Diaphragm deflection equations")],
        formula: "Δ = 5vL³/(8EAW) + 0.25vL/(1000Ga) + Σ(xΔc)/(2W)".into(),
        subst: format!("E = {e_mod:.0} psi; A = {area:.2} in²; Ga = {:.1} kip/in", entry.ga),
        result: format!(
            "Bays: Δ_wind = {dw_s:.4} in, Δ_seismic = {de_s:.4} in; overhangs: Δ_wind = {dw_c:.4} in, Δ_seismic = {de_c:.4} in"
        ),
        check: None,
        note: format!("Equation 4.2-1 for each bay; overhangs use Equations 4.2-2 and 4.2-3. Each bay as a simple span with the flexible (tributary) shear. Wind uses {w}W; seismic uses strength-level E, as drift is checked at strength."),
    });

    // Flexible or rigid? (ASCE 7-22 12.3.1.3)
    let mdd = if has_e { de_s.max(de_c) } else { dw_s.max(dw_c) };
    let (flex_text, flex_note) = match input.wall_deflection_in.filter(|d| *d > 0.0) {
        Some(adve) => {
            let ratio = mdd / adve;
            (
                format!("δ_MDD / ADVE = {mdd:.3} / {adve:.3} = {ratio:.2}"),
                if ratio > 2.0 {
                    "More than 2: calculated flexible. Flexible distribution fits.".to_string()
                } else {
                    "Not more than 2: not calculated flexible. Unless 12.3.1.1 lets you idealize it as flexible, use rigid or the envelope.".to_string()
                },
            )
        }
        None => (
            format!("δ_MDD = {mdd:.3} in; enter the walls' average drift to compare"),
            "Light-frame wood panel diaphragms may be idealized flexible when topping is at most 1-1/2 in of nonstructural concrete and each wall line meets the allowable story drift (12.3.1.1). Otherwise compare δ_MDD with 2 × ADVE (12.3.1.3).".to_string(),
        ),
    };
    steps.push(Step {
        n: "5.2".into(),
        title: "Flexible or rigid?".into(),
        refs: vec![
            awc_confirm("ASCE 7-22 12.3.1.1", "Flexible diaphragm condition"),
            awc_confirm("ASCE 7-22 12.3.1.3", "Calculated flexible diaphragm condition"),
        ],
        formula: "Flexible when δ_MDD > 2 × ADVE".into(),
        subst: flex_text,
        result: format!("This run uses: {}", input.distribution.label()),
        check: None,
        note: flex_note,
    });

    let open_geom = Geometry {
        depth_ft: depth,
        span_ft: (xs[n - 1] - xs[0]).max(1e-9),
        cantilever_left_ft: xs[0].max(0.0),
        cantilever_right_ft: (length - xs[n - 1]).max(0.0),
    };
    let open = check_open_front(&open_geom, &OpenFrontInput {
        seismic_present: has_e,
        torsionally_irregular: input.torsionally_irregular,
        multi_story: input.multi_story,
        cd: input.cd,
        ie: input.ie,
        allowable_drift_in: input.allowable_drift_in,
        wall_deflection_in: input.wall_deflection_in,
        diaphragm_deflection_in: defl_cant.max(defl_simple),
        length_limit_ft: input.own.cantilever_ft,
        aspect_limit: input.own.cantilever_aspect,
    });
    steps.extend(open.steps);
    if open.applies {
        passes &= open.passes;
        gov = gov.max(open.governing_ratio);
    }

    let (openings, opening_steps) = openings::Around {
        openings: &input.openings,
        depth_ft: depth,
        length_ft: length,
        xs: &xs,
        cases: &opening_cases,
        cd_short,
        g,
        strap: &input.opening_strap,
        member: &chord_input((0.0, cd_short)),
        sheathing: openings::sheathing_words(input.nail.label(), input.boundary_spacing.label(), blocked_there),
    }
    .work()?;
    for s in opening_steps {
        if let Some(c) = &s.check {
            passes &= c.ok;
            gov = gov.max(c.ratio.unwrap_or(0.0));
        }
        steps.push(s);
    }

    let lines_out: Vec<LineResult> = (0..n)
        .map(|i| LineResult {
            label: labels[i].clone(),
            x_ft: input.wall_lines[i].x_ft,
            rigidity: k_input[i],
            wall_length_ft: wall_len[i],
            reaction_lb: line_best[i].0,
            governing: line_best[i].1.clone(),
            collector_lb: collector_forces[i],
            collector_at_ft: collector_at[i],
            depth_ft: line_depth[i],
            clips: joints::count(collector_forces[i], {
                let (df, spf) = input.drag_clip.loads();
                if joints::dense(g) { df } else { spf }
            }),
            wall_shear_plf: (wall_len[i] > 0.0).then(|| line_best[i].0.abs() / wall_len[i]),
            wind_lb: strength(&combo_rows, &format!("{w}W"), f_w, i),
            seismic_lb: line_seismic[i] / f_e,
            seismic_fpx_lb: strength(&combo_rows, &format!("{e}E"), f_e, i),
            diaphragm_reaction_lb: line_diaphragm[i],
        })
        .collect();

    let mut assumptions = vec![
        format!("Distribution: {}.", input.distribution.label()),
        "Beam analogy (SDPWS 4.2): shear and moment come from equilibrium with the wall-line reactions; unit shear v = V/b_net, chord T = M/W.".into(),
        "One load direction per run; swap length and depth for the orthogonal direction.".into(),
        format!("ASD combinations per ASCE 7-22 §2.4 with H at {h} where it adds and {hr} where it resists. Sheathing allowables vn/{} (wind), vn/{} (seismic), (vn/{})×({cd_perm}/{cd_short}) (earth).", factor(factors.omega_w), factor(factors.omega_e), factor(omega_h)),
        "Earth is the top reaction of a wall spanning from a pinned base to this diaphragm (triangular soil plus uniform surcharge pressure).".into(),
        format!("Earth pressure uses permanent load duration CD = {cd_perm} (NDS Table 2.3.2); wind and seismic use CD = {cd_short}. The shortest duration in a combination governs lumber checks."),
        "Table vn and Ga values are transcribed aids and carry confirm flags until checked against the printed SDPWS.".into(),
        "Net section at bolts, CLT and lumber sheathing are not designed.".into(),
        "Design aid only. A licensed engineer must review before relying on these values.".into(),
    ];
    if !set.is_empty() {
        assumptions.push(crate::own::own_note(&set, &input.own.why));
    }
    for (_, label, typed_for) in &left_out {
        assumptions.push(format!("{label}: the value you entered is for {typed_for}, so it is not used here."));
    }

    // The words name the edition the factors came from.
    if input.asce7 == "asce-7-16" {
        let old = |t: &mut String| *t = t.replace("ASCE 7-22", "ASCE 7-16").replace("IBC 2024", "IBC 2021").replace("2308.8.4.1", "2308.4.4.1").replace("2308.11.5.1", "2308.7.6.1");
        for s in &mut steps {
            for r in &mut s.refs {
                old(&mut r.loc);
            }
            old(&mut s.note);
        }
        assumptions.iter_mut().for_each(old);
    }

    Ok(WoodDiaphragmResult {
        passes,
        openings,
        demand_capacity_ratio: gov,
        vn_plf: vn_adj,
        ga_kip_in: entry.ga,
        v_wind_plf,
        v_seismic_plf: v_seis_plf,
        v_earth_plf,
        v_allow_wind_plf: v_allow_w,
        v_allow_seismic_plf: v_allow_e,
        v_allow_earth_plf: v_allow_h,
        governing_combination,
        distribution: input.distribution,
        schedule: input.nailing(),
        joints,
        chord_force_lb: chord_force,
        chord_governs_lb: chord_best.0,
        chord_cap_lb,
        drag_cap_lb,
        collector_left_lb: collector_forces.first().copied().unwrap_or(0.0),
        collector_right_lb: collector_forces.last().copied().unwrap_or(0.0),
        collector_forces_lb: collector_forces,
        deflection_simple_in: defl_simple,
        deflection_cantilever_in: defl_cant,
        zone_a_required_ft: zone_a_req,
        lines: lines_out,
        combos: combo_rows,
        free_body,
        drag_body,
        steps,
        assumptions,
    })
}

/// What the wind sheet gave the Bailey blocks on 2026-12-24.
#[cfg(test)]
pub(crate) const BAILEY_W: [f64; 6] = [200.0, 163.0, 195.0, 240.0, 189.0, 132.0];

/// Cp, Fx/wpx and wpx, kips, the seismic sheet gave them the same day.
#[cfg(test)]
pub(crate) const BAILEY_E: [(f64, f64, f64); 6] = [(0.104, 0.08, 33.842), (0.104, 0.08, 33.554), (0.104, 0.08, 10.313), (0.104, 0.08, 48.397), (0.104, 0.08, 26.505), (0.104, 0.08, 12.057)];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_reports_its_strength_level_wind_and_seismic() {
        // 120 plf wind and 80 plf seismic over 40 ft, flexible, two lines:
        // each line takes half, at strength level.
        let r = evaluate(&WoodDiaphragmInput::simple_example()).unwrap();
        for line in &r.lines {
            assert!((line.wind_lb - 120.0 * 40.0 / 2.0).abs() < 1e-6, "{line:?}");
            assert!((line.seismic_lb - 80.0 * 40.0 / 2.0).abs() < 1e-6, "{line:?}");
        }
        assert_eq!(r.lines[0].label, "A");
    }

    #[test]
    fn simple_example_runs() {
        let r = evaluate(&WoodDiaphragmInput::simple_example()).unwrap();
        // 40×30 ft, 120 plf W / 80 plf E → ASD 0.6W=72, 0.7E=56
        // v = wL/(2W): wind 72*40/60 = 48 plf; seis 56*40/60 ≈ 37.3 plf
        assert!((r.v_wind_plf - 48.0).abs() < 0.1, "{}", r.v_wind_plf);
        assert!((r.v_seismic_plf - 56.0 * 40.0 / 60.0).abs() < 0.1);
        assert!((r.vn_plf - 810.0).abs() < 1.0);
        assert!((r.v_allow_seismic_plf - 810.0 / 2.8).abs() < 0.1);
        // Earth on the wind basis by default (aj's practice), seismic on request.
        assert!((r.v_allow_earth_plf - 810.0 / 2.0 * 0.9 / 1.6).abs() < 0.1);
        let seis = evaluate(&WoodDiaphragmInput {
            earth_basis: EarthBasis::Seismic,
            ..WoodDiaphragmInput::simple_example()
        })
        .unwrap();
        assert!((seis.v_allow_earth_plf - 810.0 / 2.8 * 0.9 / 1.6).abs() < 0.1);
        // M = 72·40²/8 = 14400 lb-ft; T = 480 lb.
        assert!((r.chord_force_lb - 480.0).abs() < 0.5, "{}", r.chord_force_lb);
        assert!(r.passes);
        assert_eq!(r.lines.len(), 2);
        assert!((r.lines[0].reaction_lb - 1440.0).abs() < 0.5);
    }

    #[test]
    fn open_front_example_runs() {
        let r = evaluate(&WoodDiaphragmInput::open_front_example()).unwrap();
        assert!(r.deflection_cantilever_in > 0.0);
    }

    #[test]
    fn earth_from_soil_is_the_wall_top_reaction() {
        let e = EarthLoad { gamma_pcf: 60.0, h_ft: 6.0, span_ft: 9.0, q_psf: 0.0, add_plf: 0.0, from_ft: None, to_ft: None };
        assert!((e.w_plf().unwrap() - 60.0 * 216.0 / 54.0).abs() < 1e-9);
        let mut inp = WoodDiaphragmInput::simple_example();
        inp.wind.clear();
        inp.seismic.clear();
        inp.earth = vec![EarthLoad { add_plf: 100.0, h_ft: 0.0, ..e }];
        let r = evaluate(&inp).unwrap();
        assert!((r.v_earth_plf - 100.0 * 40.0 / 60.0).abs() < 0.1);
        assert_eq!(r.governing_combination, "1.0H");
    }

    #[test]
    fn three_wall_lines_reduce_shear() {
        let mut inp = WoodDiaphragmInput::simple_example();
        inp.length_ft = 60.0;
        inp.wall_lines = vec![line(0.0), line(30.0), line(60.0)];
        inp.seismic.clear();
        inp.wind = vec![WindLoad { p_psf: 0.0, h_ft: 0.0, add_plf: 100.0, from_ft: None, to_ft: None }];
        let r = evaluate(&inp).unwrap();
        // Each bay 30 ft: v = 0.6*100*30/(2*30) = 30 plf
        assert!((r.v_wind_plf - 30.0).abs() < 0.1);
        assert_eq!(r.collector_forces_lb.len(), 3);
        assert!((r.lines[1].reaction_lb - 1800.0).abs() < 0.5);
    }

    #[test]
    fn partial_earth_loads_the_first_bay_only_when_flexible() {
        let inp = WoodDiaphragmInput { wind: vec![], seismic: vec![], ..WoodDiaphragmInput::three_lines_earth_example() };
        let r = evaluate(&inp).unwrap();
        assert!(r.lines[2].reaction_lb.abs() < 1e-6, "{:?}", r.lines);
        let rigid = evaluate(&WoodDiaphragmInput { distribution: Distribution::Rigid, ..inp.clone() }).unwrap();
        // Rigid: line C (stiffest, 30 ft of wall) picks some up through the diaphragm.
        assert!(rigid.lines[2].reaction_lb.abs() > 1.0);
        let env = evaluate(&WoodDiaphragmInput { distribution: Distribution::Envelope, ..inp }).unwrap();
        for i in 0..3 {
            assert!(env.lines[i].reaction_lb.abs() + 1e-6 >= r.lines[i].reaction_lb.abs());
            assert!(env.lines[i].reaction_lb.abs() + 1e-6 >= rigid.lines[i].reaction_lb.abs());
        }
    }

    #[test]
    fn rigid_seismic_adds_accidental_torsion() {
        let base = WoodDiaphragmInput { distribution: Distribution::Rigid, wind: vec![], ..WoodDiaphragmInput::simple_example() };
        let with = evaluate(&base).unwrap();
        let without = evaluate(&WoodDiaphragmInput { accidental_torsion: false, ..base }).unwrap();
        assert!(with.lines[0].reaction_lb > without.lines[0].reaction_lb + 1.0);
    }

    #[test]
    fn segments_link_to_lines_by_label() {
        let mut inp = WoodDiaphragmInput::open_front_example();
        inp.wall_segments[0].line = "Q".into();
        assert!(evaluate(&inp).is_err());
    }

    /// Bailey line 2 at x = 30.5 ft, strength level, by hand. Wind: 200 ×
    /// 27.2 × 13.6/30.5 + 163 × 30.5/2 + 195 × 6.2 × 37.4/40.5 + 240 × 34.3 ×
    /// 17.15/40.5 = 9,514 lb. Seismic the same way 6,969 lb from Fpx for the
    /// drag, and 6,969 × 0.080/0.104 = 5,361 lb from Fx for the walls. The drag is at
    /// the wall, 27.3 ft up a 47.2 ft line: 0.6W gives 5,708 × 27.3/47.2 =
    /// 3,302 lb, and 0.7E with 25% more (12.3.3.4) 6,098 × 27.3/47.2 = 3,527
    /// lb governs. Line 3: 0.6 × 6,829 = 4,097 lb; 0.7 × 1.25 × 4,988 × 21.3
    /// /41.7 = 2,229 lb. The plans give 3.9 k and 3.2 k.
    #[test]
    fn bailey_drags_by_hand() {
        let r = evaluate(&WoodDiaphragmInput::bailey_example(BAILEY_W, BAILEY_E)).unwrap();
        let near = |a: f64, b: f64| assert!((a - b).abs() < 3.0, "{a} against {b}");
        near(r.lines[1].wind_lb, 9514.0);
        near(r.lines[1].seismic_fpx_lb, 6969.0);
        near(r.lines[1].seismic_lb, 5361.0);
        near(r.lines[1].reaction_lb, 5708.0);
        near(r.lines[1].collector_lb, 3527.0);
        near(r.lines[2].reaction_lb, 4097.0);
        near(r.lines[2].collector_lb, 2229.0);
        assert!((r.lines[1].collector_at_ft - 27.3).abs() < 1e-9);
    }

    /// 8 ft of a 30 ft deep, 40 ft span is cut away beside mid-span, 10 ft
    /// long: by hand at 0.6W = 72 plf, x = 5 to 15: V(10) = 720 lb, net 22 ft,
    /// strip chord 720 × 5 / 22 = 163.6 lb; M(15) = 1440 × 15 − 72 × 15²/2 =
    /// 13,500 lb-ft, /30 = 450 lb; 613.6 lb in all, over the 480 at mid-span.
    #[test]
    fn an_opening_bends_the_strips_beside_it() {
        let mut i = WoodDiaphragmInput::simple_example();
        i.openings = vec![Opening { x_ft: 5.0, length_ft: 10.0, width_ft: 8.0, y_ft: 10.0, ..Default::default() }];
        let r = evaluate(&i).unwrap();
        assert!((r.chord_force_lb - 613.6).abs() < 0.2, "{}", r.chord_force_lb);
    }

    /// Fx/w moves only what the walls get, by either distribution, torsion
    /// included; blank leaves every number alone. A seismic point load stays
    /// as typed.
    #[test]
    fn the_story_force_reaches_the_walls_and_nothing_else() {
        for distribution in [Distribution::Flexible, Distribution::Rigid, Distribution::Envelope] {
            let mut i = WoodDiaphragmInput { distribution, ..WoodDiaphragmInput::open_front_example() };
            i.wind.clear();
            let a = evaluate(&i).unwrap();
            i.seismic[0].story_coef = Some(i.seismic[0].coef * 0.75);
            let b = evaluate(&i).unwrap();
            for (x, y) in a.lines.iter().zip(&b.lines) {
                assert!((x.seismic_lb - x.seismic_fpx_lb).abs() < 1e-6 && (x.reaction_lb.abs() - x.diaphragm_reaction_lb).abs() < 1e-6);
                assert!((y.seismic_lb - 0.75 * x.seismic_lb).abs() < 1e-6 && (y.reaction_lb - 0.75 * x.reaction_lb).abs() < 1e-6, "{y:?}");
                assert_eq!((x.seismic_fpx_lb, x.diaphragm_reaction_lb, x.collector_lb), (y.seismic_fpx_lb, y.diaphragm_reaction_lb, y.collector_lb));
            }
            assert_eq!((a.chord_force_lb, a.v_seismic_plf, a.demand_capacity_ratio, a.combos), (b.chord_force_lb, b.v_seismic_plf, b.demand_capacity_ratio, b.combos));
            assert!(a.steps[0].note.contains("Fx/w is blank") && !b.steps[0].note.contains("blank"));
        }
        let mut i = WoodDiaphragmInput::simple_example();
        i.wind.clear();
        i.seismic[0] = SeismicLoad { coef: 0.2, story_coef: Some(0.0), dead_psf: 0.0, wall_plf: 0.0, from_ft: None, to_ft: None };
        i.point_loads = vec![PointLoad { kind: LineLoadKind::Seismic, x_ft: 10.0, p_lb: 1000.0 }];
        let r = evaluate(&i).unwrap();
        assert!((r.lines[0].seismic_lb - 750.0).abs() < 1e-6 && (r.lines[1].seismic_lb - 250.0).abs() < 1e-6, "{:?}", r.lines);
    }

    /// A zero, negative or missing number for Fx/w would hand the walls too
    /// little without a word.
    #[test]
    fn a_story_coefficient_that_gives_the_walls_nothing_is_refused() {
        let run = |c| {
            let mut i = WoodDiaphragmInput::simple_example();
            i.seismic[0].story_coef = Some(c);
            evaluate(&i)
        };
        for c in [0.0, -0.1, f64::NAN, f64::INFINITY] {
            assert!(run(c).is_err_and(|e| e.to_string().contains("Fx/w")), "{c}");
        }
        assert!(!run(0.15).unwrap().steps[0].note.contains("swapped"));
        assert!(run(0.3).unwrap().steps[0].note.contains("swapped"));
    }

    /// 12.3.3.4 raises the drag and not the chord, and not on top of Ω0.
    #[test]
    fn an_irregular_building_raises_seismic_collectors_only() {
        let base = WoodDiaphragmInput { wind: Vec::new(), ..WoodDiaphragmInput::open_front_example() };
        let run = |irregular, omega0| evaluate(&WoodDiaphragmInput { irregular, omega0, ..base.clone() }).unwrap();
        let (a, b, c) = (run(false, 1.0), run(true, 1.0), run(true, 2.5));
        assert!((b.collector_forces_lb[1] / a.collector_forces_lb[1] - 1.25).abs() < 1e-9);
        assert!((c.collector_forces_lb[1] / a.collector_forces_lb[1] - 2.5).abs() < 1e-9);
        assert_eq!(a.chord_force_lb, b.chord_force_lb);
    }

    #[test]
    fn free_body_balances() {
        let r = evaluate(&WoodDiaphragmInput::three_lines_earth_example()).unwrap();
        let fb = &r.free_body;
        let sum_r: f64 = fb.reactions.iter().sum();
        assert!((sum_r - fb.loads.total()).abs() < 1e-6);
        let last = fb.stations.last().unwrap();
        assert!(last.v.abs() < 1e-6 && last.m.abs() < 1e-3, "{last:?}");
    }
}
