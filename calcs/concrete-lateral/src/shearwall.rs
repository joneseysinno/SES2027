//! Method `concrete.special_shearwall`: one special structural wall. Shear
//! and moment come from typed strength-level forces (wind, seismic, earth),
//! or from a linked diaphragm, plus optional seismic self-weight. Each load
//! type is its own case. Openings are cut into piers and lintels.
//!
//! The sheet has three jobs: the wall (geometry), the loads on it, and its
//! construction. Construction defaults to the code minimum (web, cover, end
//! zones) and the sheet shows what it chose and why. See ADR 0045.

mod design;
pub(crate) mod forces;
pub(crate) mod gravity;
pub(crate) mod own;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ses_calc::{Governing, Inputs, LinkField, Method, MethodVersion, Port, PortKind};
pub use ses_check::Step;
use ses_check::{CalcError, Check, CodeRef};
use ses_concrete::rebar::Bar;
use ses_concrete::wall::{
    BoundaryMethod, Demand, DirectionStrength, EdgeNeed, EndBars, LintelStm, SectionStrength,
    WallProblem, evaluate as wall_evaluate,
};

use crate::describe::{self, GOVERNING};
pub use design::DesignView;
use ses_calc::own::{own_note, own_step};
use ses_concrete::wall::Factors;
pub use ses_concrete::wall::own::OwnValues;
use own::{one, short, two};
use forces::CheckedSegment;

pub const ID: &str = "concrete.special_shearwall";
/// 9.1.0 (2026-12-23): every factor and limit is an input ([`own`]).
/// 7.0.0 (2026-12-15): point-load snow factors from the project's ASCE 7
/// edition (7-22: 1.0S, 0.3S, 0.15S with E). Lr and S are factored each
/// by its own row instead of the larger of the two at one factor.
pub const VERSION: MethodVersion = MethodVersion::new(9, 2, 0);

const PORTS: &[Port] = &[
    Port::CRITERIA,
    Port::optional("diaphragm", PortKind::Json, "Wood diaphragm"),
];

const LINKS: &[LinkField] = &[
    LinkField::new("/fc_psi", "f′c", "concrete.fc", "psi"),
    LinkField::new("/fy_psi", "fy", "rebar.fy", "psi"),
    LinkField::new("/fyt_psi", "fyt", "rebar.fy", "psi"),
    LinkField::new("/cs", "Cs", "seismic.cs", ""),
];

/// How many curtains of web reinforcement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Curtains {
    One,
    Two,
}

impl Curtains {
    pub(crate) fn count(self) -> u32 {
        match self {
            Curtains::One => 1,
            Curtains::Two => 2,
        }
    }
}

/// Vertical bars gathered at one end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EndInput {
    pub length_in: f64,
    /// Thicker than the web for a barbell. Absent: the web thickness.
    #[serde(default)]
    pub thickness_in: Option<f64>,
    pub count: f64,
    pub bar: Bar,
}

/// Where the in-plane shear comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadSource {
    /// Strength-level forces typed on the sheet. They are not divided.
    Point,
    /// A wall line on a linked wood diaphragm. The stored reaction is ASD.
    Diaphragm,
}

impl Default for LoadSource {
    fn default() -> Self {
        Self::Point
    }
}

/// What a lateral force on the wall is. Each kind is its own load case:
/// wind, seismic and earth are not combined with each other on this sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadKind {
    Wind,
    Seismic,
    Earth,
}

impl LoadKind {
    pub fn label(self) -> &'static str {
        match self {
            LoadKind::Wind => "Wind",
            LoadKind::Seismic => "Seismic",
            LoadKind::Earth => "Earth",
        }
    }

    /// The combination letter the diaphragm names (0.6W, 0.7E, 1.0H).
    pub fn letter(self) -> &'static str {
        match self {
            LoadKind::Wind => "W",
            LoadKind::Seismic => "E",
            LoadKind::Earth => "H",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            LoadKind::Wind => "wind",
            LoadKind::Seismic => "seismic",
            LoadKind::Earth => "earth",
        }
    }

    pub fn from_id(id: &str) -> Option<LoadKind> {
        match id {
            "wind" => Some(LoadKind::Wind),
            "seismic" => Some(LoadKind::Seismic),
            "earth" => Some(LoadKind::Earth),
            _ => None,
        }
    }
}

/// One lateral force on the wall, strength level, in the plane of the wall.
///
/// `cases` empty keeps `kind` and `kips`. A list is one force per type, in
/// the unit stored on the case (`kips`, or `lb` / `psf` converted with the
/// wall length and `width_ft`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WallLoad {
    #[serde(default)]
    pub name: String,
    pub kind: LoadKind,
    pub kips: f64,
    /// Height above the base. Absent: the top of the wall.
    #[serde(default)]
    pub height_ft: Option<f64>,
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

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl Default for WallLoad {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: LoadKind::Wind,
            kips: 0.0,
            height_ft: None,
            source: String::new(),
            surface_id: String::new(),
            diaphragm_id: String::new(),
            line: String::new(),
            width_ft: 0.0,
            cases: Vec::new(),
        }
    }
}

/// Which row of Table 20.5.1.3.1 the cover comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverCondition {
    /// Weather or ground.
    Exposed,
    /// An ICF core, protected by its forms: not exposed.
    Icf,
}

impl Default for CoverCondition {
    fn default() -> Self {
        Self::Icf
    }
}

/// Whether the sheet chooses the web reinforcement or checks what is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebMode {
    /// The code minimum for this wall: bars, spacing, curtains.
    Minimum,
    Entered,
}

impl Default for WebMode {
    fn default() -> Self {
        Self::Minimum
    }
}

/// Whether the sheet sizes the end zones or checks what is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtentMode {
    /// cover + s/2, or the length 18.10.6 asks for when that is more.
    Auto,
    Entered,
}

impl Default for ExtentMode {
    fn default() -> Self {
        Self::Auto
    }
}

/// One rectangular opening, from the left end and from the base.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpeningInput {
    #[serde(default)]
    pub name: String,
    pub x_ft: f64,
    pub sill_ft: f64,
    pub width_ft: f64,
    pub height_ft: f64,
    /// Bars each side of the opening.
    #[serde(default = "two_bars")]
    pub jamb_count: f64,
    #[serde(default = "bar_five")]
    pub jamb_bar: Bar,
    /// Bars above the opening, and the same count below it.
    #[serde(default = "two_bars")]
    pub lintel_count: f64,
    #[serde(default = "bar_five")]
    pub lintel_bar: Bar,
    /// C-hooks over the opening: vertical ties of the strut-and-tie model,
    /// hooked around the top and bottom lintel bars. Spacing 0: none.
    #[serde(default = "bar_four")]
    pub hook_bar: Bar,
    #[serde(default = "eight_in")]
    pub hook_spacing_in: f64,
}

/// A concentrated gravity load on the top of the wall: a girder, beam or
/// post bearing on the core. Service kips per type; the sheet factors them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PointLoadInput {
    #[serde(default)]
    pub name: String,
    /// Centre of the bearing from the left end, ft.
    pub x_ft: f64,
    /// Bearing length along the wall, in.
    #[serde(default = "bearing_len")]
    pub bearing_in: f64,
    /// Bearing depth across the wall, in. Absent: the full core.
    #[serde(default)]
    pub bearing_depth_in: Option<f64>,
    #[serde(default)]
    pub dead_kips: f64,
    #[serde(default)]
    pub live_kips: f64,
    #[serde(default)]
    pub roof_live_kips: f64,
    #[serde(default)]
    pub snow_kips: f64,
}

fn bearing_len() -> f64 {
    3.5
}

/// Whether the concrete over the openings is part of the lateral system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LintelRole {
    /// Coupling beams (18.10.7): they tie the piers into one wall and carry
    /// the overturning couple as shear.
    #[default]
    Coupling,
    /// Not counted in the lateral system: a drag link only. Each pier is its
    /// own cantilever; the lintel carries gravity only.
    Gravity,
}

/// How the wall is held at its top and bottom, for k in 11.5.3.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WallEnds {
    /// Braced top and bottom, restrained against rotation at one or both ends: k = 0.8.
    Restrained,
    /// Braced top and bottom, free to rotate at both ends: k = 1.0.
    #[default]
    Pinned,
    /// Not braced against lateral translation: k = 2.0.
    Unbraced,
}

impl WallEnds {
    pub fn k(self) -> f64 {
        match self {
            WallEnds::Restrained => 0.8,
            WallEnds::Pinned => 1.0,
            WallEnds::Unbraced => 2.0,
        }
    }
}

fn two_bars() -> f64 {
    2.0
}

fn bar_five() -> Bar {
    Bar::N5
}

fn bar_four() -> Bar {
    Bar::N4
}

fn eight_in() -> f64 {
    8.0
}

fn default_pcf() -> f64 {
    150.0
}

/// What the sheet stores. Lengths of the wall are feet; thicknesses, cover
/// and bar spacing are inches; stresses are psi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpecialWallInput {
    pub hw_ft: f64,
    pub lw_ft: f64,
    pub tw_in: f64,
    /// Absent: the specified minimum for `cover_condition`.
    #[serde(default)]
    pub cover_in: Option<f64>,
    #[serde(default)]
    pub cover_condition: CoverCondition,
    #[serde(default)]
    pub web_mode: WebMode,
    /// Used when `web_mode` is entered.
    pub curtains: Curtains,
    pub fc_psi: f64,
    pub fy_psi: f64,
    pub fyt_psi: f64,
    pub lambda: f64,
    pub vertical_bar: Bar,
    pub vertical_spacing_in: f64,
    pub horizontal_bar: Bar,
    pub horizontal_spacing_in: f64,
    #[serde(default)]
    pub extent_mode: ExtentMode,
    pub symmetric: bool,
    pub left: EndInput,
    pub right: EndInput,
    pub tie_bar: Bar,
    pub tie_spacing_in: f64,
    pub legs_through_thickness: f64,
    pub legs_along_length: f64,
    pub hx_in: f64,
    pub confinement_ft: f64,
    pub hu_ft: f64,
    /// δu/hw. Absent: the stress check is used.
    #[serde(default)]
    pub drift: Option<f64>,
    #[serde(default)]
    pub openings: Vec<OpeningInput>,
    #[serde(default)]
    pub load_source: LoadSource,
    /// Strength-level forces, used when the source is typed loads.
    #[serde(default)]
    pub loads: Vec<WallLoad>,
    /// Wall line on the linked diaphragm.
    #[serde(default)]
    pub line_label: String,
    /// Calc node id of the wood diaphragm run. The store reads it.
    #[serde(default)]
    pub diaphragm_id: String,
    /// Add Cs times the net concrete weight to the seismic case.
    #[serde(default)]
    pub include_self_weight: bool,
    #[serde(default)]
    pub cs: f64,
    #[serde(default = "default_pcf")]
    pub unit_weight_pcf: f64,
    /// Gravity axial, compression positive. Absent: zero.
    #[serde(default)]
    pub pu_kips: Option<f64>,
    /// Concentrated gravity loads on the top of the wall.
    #[serde(default)]
    pub point_loads: Vec<PointLoadInput>,
    /// Coupling beams over the openings, or lintels for gravity only.
    #[serde(default)]
    pub lintel_role: LintelRole,
    /// End conditions for the simplified axial check under a point load.
    #[serde(default)]
    pub wall_ends: WallEnds,
    /// ASCE 7 edition key of the load combinations (`asce-7-22`): the
    /// project's. Empty means the SES default.
    #[serde(default)]
    pub asce7: String,
    /// The engineer's own values, in place of the calculator's.
    #[serde(default, skip_serializing_if = "ses_concrete::wall::own::is_blank")]
    pub own: OwnValues,
}

/// The snow factors of the wall's ASCE 7 edition, from the code library.
pub(crate) fn snow(i: &SpecialWallInput) -> ses_codes::combos::SnowFactors {
    ses_codes::combos::snow_factors(&i.asce7).expect("ASCE 7 strength rows in the code library")
}

impl Default for SpecialWallInput {
    fn default() -> Self {
        Self::example()
    }
}

impl SpecialWallInput {
    /// What the checks read: the code's factors, or the engineer's.
    pub fn factors(&self) -> Factors {
        Factors::from(&self.own)
    }

    /// A 6 in ICF core, 10 ft by 12 ft with one window, where the sheet
    /// chooses the web, the cover and the end zones. A new calculation starts
    /// here.
    pub fn starter() -> Self {
        let end = EndInput {
            length_in: 0.0,
            thickness_in: None,
            count: 2.0,
            bar: Bar::N5,
        };
        Self {
            hw_ft: 10.0,
            lw_ft: 12.0,
            tw_in: 6.0,
            cover_in: None,
            cover_condition: CoverCondition::Icf,
            web_mode: WebMode::Minimum,
            curtains: Curtains::One,
            fc_psi: 3000.0,
            fy_psi: 60_000.0,
            fyt_psi: 60_000.0,
            lambda: 1.0,
            vertical_bar: Bar::N4,
            vertical_spacing_in: 12.0,
            horizontal_bar: Bar::N4,
            horizontal_spacing_in: 12.0,
            extent_mode: ExtentMode::Auto,
            symmetric: true,
            left: end.clone(),
            right: end,
            tie_bar: Bar::N3,
            tie_spacing_in: 3.5,
            legs_through_thickness: 2.0,
            legs_along_length: 2.0,
            hx_in: 6.0,
            confinement_ft: 10.0,
            hu_ft: 10.0,
            drift: None,
            openings: vec![OpeningInput {
                name: "W1".into(),
                x_ft: 4.0,
                sill_ft: 3.0,
                width_ft: 4.0,
                height_ft: 4.0,
                jamb_count: 2.0,
                jamb_bar: Bar::N5,
                lintel_count: 2.0,
                lintel_bar: Bar::N5,
                hook_bar: Bar::N4,
                hook_spacing_in: 8.0,
            }],
            load_source: LoadSource::Point,
            loads: vec![WallLoad {
                name: "Roof diaphragm".into(),
                kind: LoadKind::Seismic,
                kips: 8.0,
                height_ft: None,
                ..WallLoad::default()
            }],
            line_label: String::new(),
            diaphragm_id: String::new(),
            include_self_weight: true,
            cs: 0.15,
            unit_weight_pcf: 150.0,
            pu_kips: None,
            point_loads: Vec::new(),
            lintel_role: LintelRole::Coupling,
            wall_ends: WallEnds::Pinned,
            asce7: String::new(),
            own: OwnValues::default(),
        }
    }

    /// A 20 ft by 12 in wall, 40 ft tall, with #5 at 12 in and boundary zones
    /// that the checks below are written against. Numbers are derived here,
    /// not copied from a published example. Every design choice is typed.
    pub fn example() -> Self {
        let end = EndInput {
            length_in: 36.0,
            thickness_in: None,
            count: 6.0,
            bar: Bar::N9,
        };
        Self {
            hw_ft: 40.0,
            lw_ft: 20.0,
            tw_in: 12.0,
            cover_in: Some(0.75),
            cover_condition: CoverCondition::Icf,
            web_mode: WebMode::Entered,
            curtains: Curtains::Two,
            fc_psi: 2500.0,
            fy_psi: 60_000.0,
            fyt_psi: 60_000.0,
            lambda: 1.0,
            vertical_bar: Bar::N5,
            vertical_spacing_in: 12.0,
            horizontal_bar: Bar::N5,
            horizontal_spacing_in: 12.0,
            extent_mode: ExtentMode::Entered,
            symmetric: true,
            left: end.clone(),
            right: end,
            tie_bar: Bar::N4,
            tie_spacing_in: 4.0,
            legs_through_thickness: 2.0,
            legs_along_length: 4.0,
            hx_in: 8.0,
            confinement_ft: 20.0,
            hu_ft: 12.0,
            // At δu/hw = 0.010 the limit ℓw/(600 · 1.5 δu/hw) is 26.7 in and c
            // is about 24.6 in, so no special element is triggered. The end bars
            // are above 400/fy, so 18.10.6.5 ties are still checked. Raise the
            // drift to see the special path (a test below does).
            drift: Some(0.010),
            openings: Vec::new(),
            load_source: LoadSource::Point,
            loads: vec![WallLoad {
                name: "Top force".into(),
                kind: LoadKind::Seismic,
                kips: 80.0,
                height_ft: None,
                ..WallLoad::default()
            }],
            line_label: String::new(),
            diaphragm_id: String::new(),
            include_self_weight: true,
            cs: 0.1,
            unit_weight_pcf: 150.0,
            pu_kips: None,
            point_loads: Vec::new(),
            lintel_role: LintelRole::Coupling,
            wall_ends: WallEnds::Pinned,
            asce7: String::new(),
            own: OwnValues::default(),
        }
    }
}

/// One combination as the result page reads it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComboView {
    pub name: String,
    pub pu_kips: f64,
    pub mu_kip_ft: f64,
    pub vu_kips: f64,
    pub c_in: f64,
    pub phi: f64,
    pub phi_mn_kip_ft: f64,
    pub phi_pn_max_kips: f64,
    pub phi_vn_kips: f64,
    pub alpha_c: f64,
    pub flexure_ratio: f64,
    pub axial_ratio: f64,
    pub shear_ratio: f64,
    pub reinforcement_ratio: f64,
    pub boundary_ratio: f64,
    pub development_ratio: f64,
    pub boundary_required: bool,
    /// "special", "ordinary" or "none": what 18.10.6 asks of the edges.
    #[serde(default)]
    pub boundary_need: String,
    /// The provision that decided the trigger, with its numbers.
    #[serde(default)]
    pub boundary_trigger: String,
    pub equilibrated: bool,
}

/// A pier or a lintel, with the stresses and the section check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SegmentView {
    pub name: String,
    pub role: String,
    pub shape: String,
    /// The load case that governs this segment.
    #[serde(default)]
    pub case: String,
    pub length_in: f64,
    pub vu_kips: f64,
    pub mu_kip_ft: f64,
    pub pu_kips: f64,
    /// Gravity on the segment, kips: pier axial (entered Pu and point
    /// loads), or a lintel's end shear from point loads over its opening.
    #[serde(default)]
    pub gravity_kips: f64,
    pub shear_stress_psi: f64,
    pub sigma_max_psi: f64,
    pub sigma_min_psi: f64,
    pub flexure_ratio: f64,
    pub shear_ratio: f64,
    pub axial_ratio: f64,
    /// 18.10.2.2 on a wall segment with one curtain: demand over the limit.
    #[serde(default)]
    pub curtain_ratio: f64,
    /// 18.10.6.3 at the pier edge: σ over 0.2 f′c.
    #[serde(default)]
    pub edge_ratio: f64,
    pub note: String,
    /// Where the segment sits, ft from the left end and the base.
    #[serde(default)]
    pub x0_ft: f64,
    #[serde(default)]
    pub x1_ft: f64,
    #[serde(default)]
    pub y0_ft: f64,
    #[serde(default)]
    pub y1_ft: f64,
    /// Strut-and-tie model of a lintel.
    #[serde(default)]
    pub stm: Option<StmView>,
}

/// The lintel's strut-and-tie model, for the sheet and the pictures.
/// Forces are kips, lengths inches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StmView {
    pub panels: u32,
    pub panel_in: f64,
    pub d_prime_in: f64,
    pub z_in: f64,
    pub theta_deg: f64,
    pub angle_ok: bool,
    pub strut_kips: f64,
    pub strut_width_in: f64,
    pub beta_s: f64,
    pub fce_psi: f64,
    pub phi_fns_kips: f64,
    pub strut_ratio: f64,
    pub chord_kips: f64,
    pub chord_area_in2: f64,
    pub phi_fnt_kips: f64,
    pub chord_ratio: f64,
    pub hook_kips: f64,
    pub hook_area_in2: f64,
    pub hook_ratio: f64,
    pub distributed_ok: bool,
    pub anchorage_in: f64,
    pub span_over_depth: f64,
    pub v_diagonal_kips: f64,
    pub diagonal_required: bool,
}

impl StmView {
    fn of(s: &LintelStm) -> Self {
        Self {
            panels: s.panels,
            panel_in: s.a,
            d_prime_in: s.d_prime,
            z_in: s.z,
            theta_deg: s.theta_deg,
            angle_ok: s.angle_ok,
            strut_kips: s.strut_force / 1000.0,
            strut_width_in: s.strut_width,
            beta_s: s.beta_s,
            fce_psi: s.fce,
            phi_fns_kips: s.phi_fns / 1000.0,
            strut_ratio: s.strut_ratio,
            chord_kips: s.chord_force / 1000.0,
            chord_area_in2: s.chord_area,
            phi_fnt_kips: s.phi_fnt / 1000.0,
            chord_ratio: s.chord_ratio,
            hook_kips: s.hook_force / 1000.0,
            hook_area_in2: s.hook_area,
            hook_ratio: s.hook_ratio,
            distributed_ok: s.distributed_ok,
            anchorage_in: s.anchorage,
            span_over_depth: s.span_over_depth,
            v_diagonal_kips: s.v_diagonal / 1000.0,
            diagonal_required: s.diagonal_required,
        }
    }
}

/// The local checks under one point load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PointLoadView {
    pub name: String,
    pub x_ft: f64,
    /// Gravity combination that governs, and its force.
    pub combo: String,
    pub pu_kips: f64,
    /// Entered wall axial inside the effective length, kips.
    pub pu_wall_kips: f64,
    /// 11.2.3.1 effective length, in.
    pub be_in: f64,
    pub phi_pn_kips: f64,
    pub axial_ratio: f64,
    pub bearing_in: f64,
    pub depth_in: f64,
    pub root: f64,
    pub phi_bn_kips: f64,
    pub bearing_ratio: f64,
    pub near_opening: bool,
}

/// One force of a load case, as the free body diagram draws it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForceView {
    pub name: String,
    pub kips: f64,
    pub height_ft: f64,
    pub note: String,
}

/// One load type acting alone, with the shear and moment it puts on the wall.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseView {
    pub name: String,
    pub kind: LoadKind,
    pub forces: Vec<ForceView>,
    /// Cs times the net concrete weight, kips. Seismic only.
    pub cs_w_kips: f64,
    pub vu_kips: f64,
    pub mu_kip_ft: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpecialWallResult {
    pub passes: bool,
    pub hw_over_lw: f64,
    pub acv_in2: f64,
    pub rho_l: f64,
    pub rho_t: f64,
    /// Largest sum of the forces typed for one load type, kips.
    pub top_vu_kips: f64,
    pub weight_kips: f64,
    pub y_cg_ft: f64,
    pub seismic_kips: f64,
    /// Where the section is checked: "base" or a height.
    pub station: String,
    /// True when a horizontal cut of the wall is solid and that section is checked.
    pub full_section: bool,
    pub warnings: Vec<String>,
    pub cases: Vec<CaseView>,
    /// What the sheet chose, or what was typed.
    pub design: DesignView,
    pub combos: Vec<ComboView>,
    pub segments: Vec<SegmentView>,
    /// Bearing and effective-length checks under each point load.
    #[serde(default)]
    pub point_loads: Vec<PointLoadView>,
    pub steps: Vec<Step>,
}

/// The concrete and bars of the designed wall section, for the pictures of
/// the flexure steps. The loads are not needed for the section itself.
pub(crate) fn section_pieces(
    input: &SpecialWallInput,
    r: &SpecialWallResult,
) -> Option<(Vec<ses_concrete::wall::ConcreteSlice>, Vec<ses_concrete::wall::BarAt>)> {
    let designed = input.with_design(&r.design);
    let loads = forces::loads(&designed, None).ok()?;
    let a = wall_evaluate(&problem(&designed, &loads)).ok()?;
    Some((a.slices, a.bars))
}

/// The wall worked: what the steps, and the values shown in the blank
/// boxes, are read from.
pub(crate) struct Worked {
    pub loads: forces::Loads,
    pub facts: forces::Facts,
    pub eff: design::Effective,
    pub answer: ses_concrete::wall::WallAnswer,
    pub segments: Vec<CheckedSegment>,
    pub local: Vec<gravity::LocalCheck>,
}

pub(crate) fn worked(input: &SpecialWallInput, diaphragm: Option<&Value>) -> Result<Worked, CalcError> {
    ses_concrete::wall::own::refuse(&input.own).map_err(CalcError::Invalid)?;
    let loads = forces::loads(input, diaphragm).map_err(CalcError::Invalid)?;
    let facts = loads.facts(input);
    let mut eff = design::effective(input, &facts);
    let mut answer = wall_evaluate(&problem(&eff.input, &loads)).map_err(CalcError::Invalid)?;
    for _ in 0..4 {
        let Some(next) = design::grown(&eff.input, &answer) else {
            break;
        };
        eff.input = next;
        answer = wall_evaluate(&problem(&eff.input, &loads)).map_err(CalcError::Invalid)?;
    }
    let segments = forces::segments(&eff.input, &loads);
    let local = gravity::local_checks(&eff.input, &forces::rects_of(&eff.input));
    Ok(Worked { loads, facts, eff, answer, segments, local })
}

pub fn evaluate(
    input: &SpecialWallInput,
    diaphragm: Option<&Value>,
) -> Result<SpecialWallResult, CalcError> {
    let Worked { loads, facts, eff, answer, segments: checked, local } = worked(input, diaphragm)?;
    let design = design::view(input, &eff, &facts, &answer);
    let i = &eff.input;
    let mut warnings = loads.warnings.clone();
    if input.fc_psi < 3000.0 {
        warnings.push(format!(
            "Analysis used f′c of {:.0} psi. The drawings and the specification shall require not less than 3000 psi for a special structural wall (18.2.5).",
            input.fc_psi
        ));
    }
    if design.web_minimum && design.web_tight {
        warnings.push(
            "The minimum web reinforcement needs a bar spacing under 12 in. or a bar above #5 on this thickness. Consider a thicker core.".into(),
        );
    }
    let mut combos = Vec::new();
    let mut steps = geometry_steps(i, &answer);
    let set = own::replaced(input, diaphragm);
    if !set.is_empty() {
        let (title, formula, was, now) = own_step(&set, &input.own.why);
        steps.insert(1, step("1.1", title, Vec::new(), &formula, &was, &now, None, ""));
        warnings.push(own_note(&set, &input.own.why));
    }
    steps.extend(design::steps(input, &design, &facts, &answer));
    steps.push(load_step(i, &loads));
    steps.extend(segment_steps(i, &checked));
    for (k, c) in answer.combos.iter().enumerate() {
        let reinforcement = if loads.full_section {
            c.reinforcement.ratio
        } else {
            c.reinforcement.ratio_without_curtains()
        };
        let view = ComboView {
            name: c.name.clone(),
            pu_kips: c.pu_lb / 1000.0,
            mu_kip_ft: c.mu_lb_in / 12_000.0,
            vu_kips: c.vu_lb / 1000.0,
            c_in: weaker(&c.section).c,
            phi: weaker(&c.section).phi,
            phi_mn_kip_ft: weaker(&c.section).phi_mn_lb_in / 12_000.0,
            phi_pn_max_kips: c.section.phi_pn_max / 1000.0,
            phi_vn_kips: c.shear.phi_vn / 1000.0,
            alpha_c: c.shear.alpha_c,
            flexure_ratio: c.flexure_ratio,
            axial_ratio: c.axial_ratio,
            shear_ratio: c.shear.ratio,
            reinforcement_ratio: reinforcement.max(c.boundary.development_ratio),
            boundary_ratio: c.boundary.ratio,
            development_ratio: c.boundary.development_ratio,
            boundary_required: c.boundary.required,
            boundary_need: need_label(c.boundary.need).into(),
            boundary_trigger: trigger_text(&c.boundary, &i.factors()),
            equilibrated: c.section.from_start.equilibrated || c.section.from_end.equilibrated,
        };
        steps.extend(combo_steps(8 + k, i, &answer, c));
        combos.push(view);
    }
    let segments: Vec<SegmentView> = checked.iter().map(segment_view).collect();
    steps.extend(point_steps(8 + answer.combos.len(), i, &local));
    let point_loads: Vec<PointLoadView> = local
        .iter()
        .map(|c| PointLoadView {
            name: c.name.clone(),
            x_ft: c.x_in / 12.0,
            combo: c.combo.clone(),
            pu_kips: c.pu_lb / 1000.0,
            pu_wall_kips: c.pu_wall_lb / 1000.0,
            be_in: c.be_in,
            phi_pn_kips: c.axial.phi_pn / 1000.0,
            axial_ratio: c.axial.ratio,
            bearing_in: c.bearing.a1 / c.depth_in.max(1e-9),
            depth_in: c.depth_in,
            root: c.bearing.root,
            phi_bn_kips: c.bearing.phi_bn / 1000.0,
            bearing_ratio: c.bearing.ratio,
            near_opening: c.near_opening,
        })
        .collect();
    let gov = governing_of(&combos, &segments, loads.full_section, &design, &point_loads);
    let passes = gov.iter().all(|g| g.ok);
    let cases = loads
        .cases
        .iter()
        .map(|c| CaseView {
            name: c.name.clone(),
            kind: c.kind,
            forces: c
                .forces
                .iter()
                .map(|f| ForceView {
                    name: f.name.clone(),
                    kips: f.kips,
                    height_ft: f.height_in / 12.0,
                    note: f.note.clone(),
                })
                .collect(),
            cs_w_kips: c.cs_w_lb / 1000.0,
            vu_kips: c.vu_lb / 1000.0,
            mu_kip_ft: c.mu_lb_in / 12_000.0,
        })
        .collect();
    let seismic_kips = loads.cases.iter().map(|c| c.cs_w_lb).sum::<f64>() / 1000.0;
    Ok(SpecialWallResult {
        passes,
        hw_over_lw: answer.hw_over_lw,
        acv_in2: answer.acv,
        rho_l: answer.rho_l,
        rho_t: answer.rho_t,
        top_vu_kips: loads.top_vu_kips(),
        weight_kips: loads.weight_kips,
        y_cg_ft: loads.y_cg_in / 12.0,
        seismic_kips,
        station: loads.station_name(),
        full_section: loads.full_section,
        warnings,
        cases,
        design,
        combos,
        segments,
        point_loads,
        steps,
    })
}

fn segment_view(s: &CheckedSegment) -> SegmentView {
    SegmentView {
        name: s.name.clone(),
        role: s.role.clone(),
        shape: s.shape.clone(),
        case: s.case.clone(),
        length_in: s.length_in,
        vu_kips: s.vu_kips,
        mu_kip_ft: s.mu_kip_ft,
        pu_kips: s.pu_kips,
        gravity_kips: s.gravity_kips,
        shear_stress_psi: s.shear_stress_psi,
        sigma_max_psi: s.sigma_max_psi,
        sigma_min_psi: s.sigma_min_psi,
        flexure_ratio: s.flexure_ratio,
        shear_ratio: s.shear_ratio,
        axial_ratio: s.axial_ratio,
        curtain_ratio: s.curtain_ratio,
        edge_ratio: s.edge_ratio,
        note: s.note.clone(),
        x0_ft: s.x0 / 12.0,
        x1_ft: s.x1 / 12.0,
        y0_ft: s.y0 / 12.0,
        y1_ft: s.y1 / 12.0,
        stm: s.stm.as_ref().map(StmView::of),
    }
}

pub fn governing(result: &SpecialWallResult) -> Vec<Governing> {
    governing_of(
        &result.combos,
        &result.segments,
        result.full_section,
        &result.design,
        &result.point_loads,
    )
}

fn governing_of(
    combos: &[ComboView],
    segments: &[SegmentView],
    full_section: bool,
    design: &DesignView,
    points: &[PointLoadView],
) -> Vec<Governing> {
    let mut shear = segments
        .iter()
        .map(|s| s.shear_ratio)
        .fold(0.0_f64, f64::max);
    let mut flex = segments
        .iter()
        .map(|s| s.flexure_ratio)
        .fold(0.0_f64, f64::max);
    // Bearing and the wall under a point load are axial checks.
    let mut axial = segments
        .iter()
        .map(|s| s.axial_ratio)
        .chain(points.iter().map(|p| p.axial_ratio.max(p.bearing_ratio)))
        .fold(0.0_f64, f64::max);
    let mut reinf = segments
        .iter()
        .map(|s| s.curtain_ratio)
        .fold(design.cover_ratio.max(design.curtain_ratio), f64::max);
    let mut boundary = segments
        .iter()
        .map(|s| s.edge_ratio)
        .fold(0.0_f64, f64::max);
    for c in combos {
        if full_section {
            shear = shear.max(c.shear_ratio);
            flex = flex.max(c.flexure_ratio);
            axial = axial.max(c.axial_ratio);
        }
        reinf = reinf.max(c.reinforcement_ratio);
        boundary = boundary.max(c.boundary_ratio);
    }
    GOVERNING
        .iter()
        .map(|label| {
            let ratio = match *label {
                "Shear" => shear,
                "Flexure" => flex,
                "Axial" => axial,
                "Reinforcement" => reinf,
                "Boundary" => boundary,
                _ => 0.0,
            };
            Governing::ratio(*label, ratio)
        })
        .collect()
}

fn problem(i: &SpecialWallInput, loads: &forces::Loads) -> WallProblem {
    let end = |e: &EndInput| EndBars {
        length_in: e.length_in.max(0.0),
        thickness_in: e.thickness_in.unwrap_or(0.0).max(0.0),
        count: count(e.count),
        bar: e.bar,
    };
    WallProblem {
        lw_in: i.lw_ft * 12.0,
        tw_in: i.tw_in,
        hw_in: i.hw_ft * 12.0,
        hu_in: i.hu_ft.max(0.0) * 12.0,
        cover_in: i.cover_in.unwrap_or(0.0).max(0.0),
        fc_psi: i.fc_psi,
        fy_psi: i.fy_psi,
        fyt_psi: i.fyt_psi,
        lambda: i.lambda,
        curtains: i.curtains.count(),
        vertical_bar: i.vertical_bar,
        vertical_spacing_in: i.vertical_spacing_in,
        horizontal_bar: i.horizontal_bar,
        horizontal_spacing_in: i.horizontal_spacing_in,
        left: end(&i.left),
        right: end(&i.right),
        tie_bar: i.tie_bar,
        tie_spacing_in: i.tie_spacing_in,
        legs_through_thickness: count(i.legs_through_thickness),
        legs_along_length: count(i.legs_along_length),
        hx_in: i.hx_in.max(0.0),
        confinement_in: i.confinement_ft.max(0.0) * 12.0,
        drift: i.drift.filter(|d| d.is_finite() && *d >= 0.0),
        factors: i.factors(),
        demands: loads
            .cases
            .iter()
            .flat_map(|c| {
                if i.point_loads.is_empty() {
                    return vec![Demand {
                        name: c.name.clone(),
                        pu_lb: loads.pu_lb,
                        mu_lb_in: c.mu_lb_in,
                        vu_lb: c.vu_lb,
                    }];
                }
                // Point loads: most and least compression with this case.
                // Their in-plane moment about the middle adds to the lateral one.
                let lw = i.lw_ft * 12.0;
                [(true, "most gravity"), (false, "least gravity")]
                    .into_iter()
                    .map(|(most, tag)| {
                        let pts = if most { &c.points_max } else { &c.points_min };
                        Demand {
                            name: format!("{}, {tag}", c.name),
                            pu_lb: loads.pu_lb + c.point_total(most),
                            mu_lb_in: c.mu_lb_in + gravity::moment_about_middle(pts, lw),
                            vu_lb: c.vu_lb,
                        }
                    })
                    .collect()
            })
            .collect(),
    }
}

fn count(v: f64) -> u32 {
    if v.is_finite() && v > 0.0 {
        v.round() as u32
    } else {
        0
    }
}

fn weaker(s: &SectionStrength) -> &DirectionStrength {
    match (s.from_start.equilibrated, s.from_end.equilibrated) {
        (true, true) if s.from_end.phi_mn_lb_in < s.from_start.phi_mn_lb_in => &s.from_end,
        (false, true) => &s.from_end,
        _ => &s.from_start,
    }
}

fn geometry_steps(i: &SpecialWallInput, a: &ses_concrete::wall::WallAnswer) -> Vec<Step> {
    let f = i.factors();
    vec![
        step(
            "1",
            "Wall section",
            vec![aci("18.10.3", "Vu is the shear from analysis")],
            "Acv = ℓw × tw",
            &format!(
                "hw = {:.1} ft, ℓw = {:.1} ft, tw = {:.2} in, hw/ℓw = {:.2}",
                i.hw_ft, i.lw_ft, i.tw_in, a.hw_over_lw
            ),
            &format!("Acv = {:.0} in² (web only)", a.acv),
            None,
            "A barbell flange is not shear area. Chapter 18 provisions on this sheet are flagged until they are checked against a printed ACI 318-19.",
        ),
        step(
            "2",
            "Materials",
            vec![
                aci("18.2.5", "f′c for special structural walls"),
                aci("18.2.6", "fy for special structural walls"),
            ],
            &format!("3000 psi ≤ f′c ≤ {:.0} psi; fy ≤ {} ksi", f.fc_max, short(f.fy_max / 1000.0)),
            &format!(
                "f′c = {:.0} psi, fy = {:.0} psi, fyt = {:.0} psi, λ = {:.2}",
                i.fc_psi, i.fy_psi, i.fyt_psi, i.lambda
            ),
            &format!(
                "f′c {} {:.0} psi; fy {} {} ksi{}",
                if i.fc_psi > f.fc_max {
                    "exceeds"
                } else {
                    "does not exceed"
                },
                f.fc_max,
                if i.fy_psi <= f.fy_max {
                    "does not exceed"
                } else {
                    "exceeds"
                },
                short(f.fy_max / 1000.0),
                if i.fc_psi < 3000.0 {
                    ". f′c is below 3000 psi: the analysis uses the entered value, and the drawings shall require not less than 3000 psi"
                } else {
                    ""
                }
            ),
            Some(chk(
                i.fc_psi <= f.fc_max && i.fy_psi <= f.fy_max,
                "Material limits for a normalweight special wall",
                material_ratio(i),
            )),
            &format!(
                "f′c below 3000 psi does not fail the run. The fy used in Vn is capped at {} ksi (20.2.2.4), separately from the {} ksi cap.",
                short(f.fy_v / 1000.0),
                short(f.fy_max / 1000.0)
            ),
        ),
    ]
}

fn combo_steps(
    n: usize,
    i: &SpecialWallInput,
    a: &ses_concrete::wall::WallAnswer,
    c: &ses_concrete::wall::ComboReport,
) -> Vec<Step> {
    let w = weaker(&c.section);
    let f = i.factors();
    let flex = step(
        &format!("{n}.1"),
        format!("Flexure — {}", c.name),
        vec![
            aci("18.10.5", "Flexure and axial force"),
            aci("22.2.2.4.1", "Whitney stress block"),
            aci("Table 21.2.2", "φ for moment and axial force"),
        ],
        "find c where φ(εt) · Pn(c) = Pu ;  φMn = φ · Mn(c)",
        &format!(
            "Mu = {:.1} kip-ft, Pu = {:.1} kip, c = {:.2} in, εt = {:.5}, φ = {:.2}, Pn = {:.1} kip, Mn = {:.1} kip-ft",
            c.mu_lb_in / 12_000.0,
            c.pu_lb / 1000.0,
            w.c,
            w.eps_t,
            w.phi,
            w.pn / 1000.0,
            w.mn_lb_in / 12_000.0
        ),
        &format!("φMn = {:.1} kip-ft", w.phi_mn_lb_in / 12_000.0),
        Some(chk(c.flexure_ratio <= 1.0, "Mu / φMn", c.flexure_ratio)),
        &if w.equilibrated {
            format!("The weaker direction governs. Plane sections, εcu = {}, elastic-plastic bars. The point sits on the design (φ-reduced) interaction diagram at φPn = Pu, as a column is checked; the boundary check (18.10.6.2) uses its own c at Pn = Pu.", short(f.ecu))
        } else {
            "No neutral axis equilibrates this axial force.".into()
        },
    );
    let axial_cap = if c.pu_lb < 0.0 {
        c.section.phi_pn_tension
    } else {
        c.section.phi_pn_max
    };
    let axial = step(
        &format!("{n}.2"),
        format!("Axial — {}", c.name),
        vec![
            aci("Eq. 22.4.2.2", "Po"),
            aci("Table 22.4.2.1", "Pn,max = 0.80 Po for ties"),
            aci("Table 21.2.2", "φ = 0.65 compression-controlled"),
        ],
        &format!("φPn,max = {} × {} Po; tension uses {} Σ fy As", two(f.phi_c), two(f.cap), two(f.phi_t)),
        &format!(
            "Po = {:.1} kip, φPn,max = {:.1} kip, φPn,tension = {:.1} kip",
            c.section.po / 1000.0,
            c.section.phi_pn_max / 1000.0,
            c.section.phi_pn_tension / 1000.0
        ),
        &format!(
            "Pu = {:.1} kip against {:.1} kip",
            c.pu_lb / 1000.0,
            axial_cap / 1000.0
        ),
        Some(chk(c.axial_ratio <= 1.0, "Pu / φPn", c.axial_ratio)),
        if i.pu_kips.unwrap_or(0.0).abs() < 1e-9 && i.point_loads.is_empty() {
            "Gravity axial is neglected. Out-of-plane flexure and gravity axial are another sheet. Overturning axial in the piers beside an opening is calculated with the openings."
        } else {
            "Pu is the axial entered here (or carried on the diaphragm) plus the point loads, factored with this case: most and least compression are separate combinations. Overturning axial beside an opening is separate, on the pier steps."
        },
    );
    let shear = step(
        &format!("{n}.3"),
        format!("Shear — {}", c.name),
        vec![
            aci("18.10.4.1", "Nominal in-plane shear"),
            aci("18.10.4.4", "Upper limit on Vn"),
            aci("21.2.4.1", "φ of 0.60 when Vn is below the shear at Mn"),
            aci("20.2.2.4", "fy in Vn not above 60 ksi"),
        ],
        &format!("Vn = (αc λ √f′c + ρt fy) Acv ≤ {} Acv √f′c", short(f.vn_max)),
        &format!(
            "αc = {:.2}, fy used = {:.0} psi, Vn = {:.1} kip, cap = {:.1} kip, φ = {:.2}",
            c.shear.alpha_c,
            c.shear.fy_used,
            c.shear.vn / 1000.0,
            c.shear.vn_cap / 1000.0,
            c.shear.phi
        ),
        &format!(
            "φVn = {:.1} kip, Vu = {:.1} kip",
            c.shear.phi_vn / 1000.0,
            c.vu_lb / 1000.0
        ),
        Some(chk(c.shear.ratio <= 1.0, "Vu / φVn", c.shear.ratio)),
        &format!(
            "Shear that develops Mn is {:.1} kip (Vu · Mn/Mu).",
            c.shear.v_at_mn / 1000.0
        ),
    );
    let r = &c.reinforcement;
    let reinf = step(
        &format!("{n}.4"),
        format!("Web reinforcement — {}", c.name),
        vec![
            aci("18.10.2.1", "ρℓ, ρt and 18 in spacing"),
            aci("18.10.2.2", "Two curtains"),
            aci("18.10.4.3", "ρℓ at least ρt when hw/ℓw ≤ 2"),
            aci("Table 11.6.1", "Lower minimum when Vu is small"),
        ],
        &format!("ρℓ ≥ ρℓ,min and ρt ≥ ρt,min; s ≤ {} in", short(f.s_max)),
        &format!(
            "required ρℓ = {:.5}, ρt = {:.5}; provided ρℓ = {:.5}, ρt = {:.5}",
            r.rho_l_req, r.rho_t_req, a.rho_l, a.rho_t
        ),
        &format!(
            "spacing D/C = {:.2} and {:.2}; {}",
            r.spacing_l_ratio,
            r.spacing_t_ratio,
            two_curtains(i, r, a, c)
        ),
        Some(chk(r.ratio <= 1.0, "Web reinforcement", r.ratio)),
        if f.rho_l.is_some() || f.rho_t.is_some() {
            "A minimum ratio is set by the engineer."
        } else if r.low_shear {
            "Vu does not exceed Acv λ √f′c, so Table 11.6.1 may replace 0.0025."
        } else if r.squat {
            "hw/ℓw ≤ 2, so ρℓ is not taken below ρt."
        } else {
            ""
        },
    );
    let (trigger, detailing) = boundary_steps(n, i, c);
    let b = &c.boundary;
    let (left, right) = (&b.ends[0], &b.ends[1]);
    let develop = step(
        &format!("{n}.7"),
        format!("Development — {}", c.name),
        vec![
            aci("Eq. 25.4.2.4a", "Development length"),
            aci("Table 25.5.2.1", "Lap splice class"),
        ],
        if f.ld.is_some() { "ℓd as set by the engineer, inside the confined core" } else { "ℓd of the horizontal bar, not less than 12 in, inside the confined core" },
        &format!("ℓd = {:.1} in", b.ld),
        &format!(
            "shorter core {:.1} in",
            left.core_length.min(right.core_length)
        ),
        Some(chk(
            b.development_ratio <= 1.0,
            "ℓd / confined core",
            b.development_ratio,
        )),
        "Lap class is reported, not designed. A splice is Class B (1.3 ℓd) unless it qualifies as Class A.",
    );
    vec![flex, axial, shear, reinf, trigger, detailing, develop]
}

/// 18.10.6 in the order the code asks it: is a special element triggered
/// (18.10.6.2 or 18.10.6.3), then what the edge needs (18.10.6.4 or 18.10.6.5).
fn boundary_steps(
    n: usize,
    i: &SpecialWallInput,
    c: &ses_concrete::wall::ComboReport,
) -> (Step, Step) {
    let b = &c.boundary;
    let f = i.factors();
    let lw = i.lw_ft * 12.0;
    let hw_lw = if lw > 0.0 { i.hw_ft * 12.0 / lw } else { 0.0 };
    let verdict = if b.required {
        "special boundary elements ARE required"
    } else {
        "special boundary elements are NOT required"
    };
    let trigger = match b.method {
        BoundaryMethod::Displacement { delta, c_limit } => {
            let entered = i.drift.unwrap_or(0.0);
            let floor = if entered < f.delta_min {
                format!(" (entered {entered:.4}, raised to the {} floor)", short(f.delta_min))
            } else {
                String::new()
            };
            step(
                &format!("{n}.5"),
                format!("Boundary trigger, displacement method — {}", c.name),
                vec![
                    aci("18.10.6.1", "Two ways to decide: 18.10.6.2 or 18.10.6.3"),
                    aci(
                        "18.10.6.2",
                        "Displacement method, hw/ℓw ≥ 2, one critical section",
                    ),
                ],
                &format!("Required where c ≥ ℓw / ({} · {} δu/hw), with δu/hw ≥ {}", short(f.c_over), short(f.drift_x), short(f.delta_min)),
                &format!(
                    "hw/ℓw = {hw_lw:.2} ≥ 2. δu/hw = {delta:.4}{floor}. c limit = {lw:.1} / ({} × {} × {delta:.4}) = {c_limit:.2} in. c = {:.2} in (deeper of the two directions, at Pu and Mn)",
                    short(f.c_over),
                    short(f.drift_x),
                    b.c_max
                ),
                &format!(
                    "c = {:.2} in {} {:.2} in: {verdict}{}",
                    b.c_max,
                    if b.required { "≥" } else { "<" },
                    c_limit,
                    if b.required {
                        String::new()
                    } else {
                        format!(
                            ". c may grow {:.2} in before the trigger",
                            (c_limit - b.c_max).max(0.0)
                        )
                    }
                ),
                None,
                "Why: at the design drift the wall rotates about its neutral axis. The deeper c is, the more strain the compression edge takes for the same rotation. 18.10.6.2 asks for confinement only when that edge strain could pass the crushing strain of plain concrete, so a lightly reinforced wall with a short c does not need it. The 1.5 on δu/hw is the 318-19 allowance for drift scatter. This method needs a wall that is continuous from the base to the top and designed for one critical section; if that is not true, leave δu/hw blank and the stress method is used.",
            )
        }
        BoundaryMethod::Stress {
            sigma,
            sigma_need,
            sigma_stop,
        } => {
            let (need, stop) = (short(f.sigma), short(0.75 * f.sigma));
            let why_stress = if hw_lw >= 2.0 - 1e-9 {
                format!(
                    "hw/ℓw = {hw_lw:.2} ≥ 2 but δu/hw is blank, so the stress method is used. Entering δu/hw from the analysis lets 18.10.6.2 decide instead; for a slender wall it is usually less conservative."
                )
            } else {
                format!(
                    "hw/ℓw = {hw_lw:.2} < 2, so 18.10.6.2 does not apply and the stress method is the code path."
                )
            };
            step(
                &format!("{n}.5"),
                format!("Boundary trigger, stress method — {}", c.name),
                vec![
                    aci("18.10.6.1", "Two ways to decide: 18.10.6.2 or 18.10.6.3"),
                    aci("18.10.6.3", "Stress method: 0.2 f′c on the gross section"),
                ],
                &format!("σ = Pu/Ag + Mu·y/Ig (gross, linear elastic). Required where σ > {need} f′c; may stop where σ < {stop} f′c"),
                &format!(
                    "Pu = {:.1} kip, Mu = {:.1} kip-ft, σ = {sigma:.0} psi, {need} f′c = {sigma_need:.0} psi, {stop} f′c = {sigma_stop:.0} psi",
                    c.pu_lb / 1000.0,
                    c.mu_lb_in / 12_000.0
                ),
                &format!(
                    "σ = {sigma:.0} psi {} {sigma_need:.0} psi: {verdict}",
                    if b.required { ">" } else { "≤" }
                ),
                None,
                &format!(
                    "{why_stress} Why: {need} f′c on an uncracked elastic section is a stand-in for a compression edge that will be worked hard in an earthquake. It is a screen, not a strain calculation, so it is more conservative than 18.10.6.2."
                ),
            )
        }
    };

    let (left, right) = (&b.ends[0], &b.ends[1]);
    let edge = if f.rho_edge.is_some() { "limit set by the engineer" } else { "400/fy" };
    let rho_line = format!(
        "ρ at the ends: left {:.4}, right {:.4}; {edge} = {:.4}",
        left.rho, right.rho, b.rho_limit
    );
    let thin = if i.tw_in <= 8.0 + 1e-9 {
        let t = i.tw_in;
        let c_max_width = if lw > 0.0 { t * t / (0.025 * lw) } else { 0.0 };
        format!(
            " Thin wall (tw = {t:.1} in): if a special element were required here, b ≥ hu/16 holds only for hu ≤ {:.1} ft, 18.10.6.2(b)(ii) needs c ≤ tw²/(0.025 ℓw) = {c_max_width:.1} in, and hx ≤ 2b/3 = {:.1} in. A thin or ICF wall is normally proportioned to stay under the trigger. For ICF, tw is the concrete core; the foam is not structure.",
            16.0 * t / 12.0,
            2.0 * t / 3.0
        )
    } else {
        String::new()
    };
    let hooks = if b.edge_hooks {
        " Vu ≥ λ √f′c Acv, so horizontal bars that end at an edge without a special element need a standard hook around the edge bars, or the edge bars need U-stirrups of the same size and spacing spliced to the horizontals (18.10.6.5(b))."
    } else if !b.required {
        " Vu < λ √f′c Acv, so 18.10.6.5(b) does not ask for hooks or U-stirrups on the horizontal bars."
    } else {
        ""
    };
    let detailing = match b.need {
        EdgeNeed::Special => {
            let drift = match b.drift_capacity {
                Some(d) => format!(
                    " 18.10.6.2(b): b = {:.1} in against √(0.025 c ℓw) = {:.2} in, or δc/hw = {:.4} against {} δu/hw = {:.4} (either one satisfies it; Vu stands in for Ve).",
                    d.width, d.width_req, d.capacity, short(f.drift_x), d.demand
                ),
                None => String::new(),
            };
            step(
                &format!("{n}.6"),
                format!("Special boundary element detailing — {}", c.name),
                vec![
                    aci(
                        "18.10.6.4",
                        "Length, width, hx, height of a special element",
                    ),
                    aci(
                        "18.10.6.2",
                        "Width or drift capacity when 18.10.6.2 governs",
                    ),
                    aci("Eq. 18.7.5.4a", "Confinement Ash"),
                    aci("Eq. 18.7.5.4b", "Confinement Ash, minimum"),
                    aci("18.7.5.3", "Tie spacing so"),
                ],
                &special_rule(&f),
                &format!(
                    "left ℓbe {:.1}/{:.1} in, b {:.1}/{:.1} in; right ℓbe {:.1}/{:.1} in, b {:.1}/{:.1} in (provided/required). hx ≤ {:.1} in, s ≤ {:.2} in.{}{drift}",
                    left.length_prov,
                    left.length_req,
                    left.thickness,
                    left.thickness_req,
                    right.length_prov,
                    right.length_req,
                    right.thickness,
                    right.thickness_req,
                    left.hx_max.min(right.hx_max),
                    left.spacing_max.min(right.spacing_max),
                    if b.twelve_inch && f.b.is_none() {
                        " c/ℓw ≥ 3/8, so b ≥ 12 in."
                    } else {
                        ""
                    }
                ),
                &format!(
                    "Confined height {:.1} ft provided, {:.1} ft required. {rho_line}",
                    i.confinement_ft,
                    b.height_req / 12.0
                ),
                Some(chk(b.ratio <= 1.0, "Special boundary element", b.ratio)),
                &format!(
                    "The element is confined like a column so the edge can keep strain past crushing of unconfined concrete.{thin}"
                ),
            )
        }
        EdgeNeed::Ordinary => step(
            &format!("{n}.6"),
            format!("Edge ties without a special element — {}", c.name),
            vec![
                aci("18.10.6.5", "Edges where special elements are not required"),
                aci("Table 18.10.6.5(b)", "Tie spacing at an ordinary edge"),
                aci("18.7.5.2", "Hoop and crosstie layout, hx ≤ 14 in"),
            ],
            &format!(
                "Where ρ at an end > {edge}: hoops or crossties per 18.7.5.2(a)-(e), hx ≤ {}, s {}, over {}. No Ash is required.",
                f.hx_max.map_or("14 in".into(), |v| format!("{} in", short(v))),
                f.s_tie.map_or("per Table 18.10.6.5(b)".into(), |v| format!("≤ {} in", short(v))),
                f.be.map_or("max(c − 0.1ℓw, c/2)".into(), |v| format!("{} in", short(v)))
            ),
            &format!(
                "{rho_line}. Ties {} @ {:.1} in, hx {:.1} in. Left s ≤ {:.2} in, ties run {:.1} in from the edge; right s ≤ {:.2} in, ties run {:.1} in",
                i.tie_bar.label(),
                i.tie_spacing_in,
                i.hx_in,
                left.spacing_max,
                left.length_req,
                right.spacing_max,
                right.length_req
            ),
            &format!(
                "Not a special element. Ties are required at the {} only, because ρ there exceeds {}",
                match (left.confinement, right.confinement) {
                    (true, true) => "both ends",
                    (true, false) => "left end",
                    _ => "right end",
                },
                if f.rho_edge.is_some() { "the limit" } else { "400/fy" }
            ),
            Some(chk(b.ratio <= 1.0, "Edge ties (18.10.6.5)", b.ratio)),
            &format!(
                "Why: heavily reinforced edge bars can buckle after they yield in compression, so they are tied even when the concrete does not need confining. The spacing is the near-critical-section value (6db and 6 in for Grade 60); 8db and 8 in is allowed farther up. ρ is taken over the end zone length entered on the sheet (see Fig. R18.10.6.5), so spreading the same bars over a longer zone can bring ρ under 400/fy.{hooks}{thin}"
            ),
        ),
        EdgeNeed::None => step(
            &format!("{n}.6"),
            format!("Edge detailing — {}", c.name),
            vec![aci(
                "18.10.6.5",
                "Edges where special elements are not required",
            )],
            &format!("No special element, and ρ at each end ≤ {edge}: no boundary ties are required"),
            &rho_line,
            "Neither a special boundary element nor 18.10.6.5(a) ties are required",
            Some(chk(true, "Edge detailing", 0.0)),
            &format!("The tie inputs on this sheet are not used.{hooks}{thin}"),
        ),
    };
    (trigger, detailing)
}

/// 18.10.2.2 with the reason, so a single-curtain ICF wall can see why.
fn two_curtains(
    i: &SpecialWallInput,
    r: &ses_concrete::wall::ReinforcementReport,
    a: &ses_concrete::wall::WallAnswer,
    c: &ses_concrete::wall::ComboReport,
) -> String {
    let v_two = i.factors().v_two;
    let four = short(v_two);
    let v2 = v_two * a.acv * i.lambda * i.fc_psi.max(0.0).sqrt();
    let mut why = Vec::new();
    if a.hw_over_lw >= 2.0 - 1e-9 {
        why.push(format!("hw/ℓw = {:.2} ≥ 2", a.hw_over_lw));
    }
    if c.vu_lb > v2 {
        why.push(format!(
            "Vu = {:.1} kip > {four}λ√f′c Acv = {:.1} kip",
            c.vu_lb / 1000.0,
            v2 / 1000.0
        ));
    }
    if r.two_required {
        format!("two curtains are required ({})", why.join("; "))
    } else {
        format!(
            "one curtain is permitted (hw/ℓw = {:.2} < 2 and Vu ≤ {four}λ√f′c Acv = {:.1} kip)",
            a.hw_over_lw,
            v2 / 1000.0
        )
    }
}

fn need_label(n: EdgeNeed) -> &'static str {
    match n {
        EdgeNeed::Special => "special",
        EdgeNeed::Ordinary => "ordinary",
        EdgeNeed::None => "none",
    }
}

fn trigger_text(b: &ses_concrete::wall::BoundaryReport, f: &Factors) -> String {
    match b.method {
        BoundaryMethod::Displacement { c_limit, .. } => format!(
            "18.10.6.2: c = {:.1} in {} limit {:.1} in",
            b.c_max,
            if b.required { "≥" } else { "<" },
            c_limit
        ),
        BoundaryMethod::Stress {
            sigma, sigma_need, ..
        } => format!(
            "18.10.6.3: σ = {:.0} psi {} {}f′c = {:.0} psi",
            sigma,
            if b.required { ">" } else { "≤" },
            short(f.sigma),
            sigma_need
        ),
    }
}

fn load_step(i: &SpecialWallInput, l: &forces::Loads) -> Step {
    let mut lines: Vec<String> = Vec::new();
    for c in &l.cases {
        let mut parts: Vec<String> = c
            .forces
            .iter()
            .map(|f| {
                format!(
                    "{} {:.2} kip at {:.2} ft",
                    if f.name.is_empty() { "force" } else { f.name.as_str() },
                    f.kips,
                    f.height_in / 12.0
                )
            })
            .collect();
        if c.cs_w_lb > 0.0 {
            parts.push(format!(
                "Cs·W = {:.3} × {:.2} kip = {:.2} kip at {:.2} ft",
                i.cs,
                l.weight_kips,
                c.cs_w_lb / 1000.0,
                l.y_cg_in / 12.0
            ));
        }
        if parts.is_empty() {
            parts.push("no force".into());
        }
        lines.push(format!(
            "{}: {} gives Vu = {:.2} kip, Mu = {:.1} kip-ft",
            c.name,
            parts.join(" + "),
            c.vu_lb / 1000.0,
            c.mu_lb_in / 12_000.0
        ));
    }
    let weight = if i.include_self_weight {
        format!(
            "Net concrete weight {:.2} kip (openings removed) acts at {:.2} ft above the base. Cs comes from the design criteria and is applied to that weight as an inertial force in the seismic case only.",
            l.weight_kips,
            l.y_cg_in / 12.0
        )
    } else {
        "Wall self-weight is not included.".into()
    };
    for (n, p) in i.point_loads.iter().enumerate() {
        lines.push(format!(
            "{}: D {:.2}, L {:.2}, Lr {:.2}, S {:.2} kip at {:.2} ft",
            if p.name.trim().is_empty() {
                format!("Point load {}", n + 1)
            } else {
                p.name.trim().to_string()
            },
            p.dead_kips,
            p.live_kips,
            p.roof_live_kips,
            p.snow_kips,
            p.x_ft
        ));
    }
    let basis = if i.load_source == LoadSource::Diaphragm {
        format!("{} ", l.notes.join(" "))
    } else {
        String::new()
    };
    let note = format!(
        "{weight} Wind, seismic and earth are separate cases: each is a strength-level force, none is combined with another, and every case is checked on its own. A typed force is not divided. A diaphragm reaction is ASD and is divided by {} for wind or {} for seismic.{}",
        short(i.own.asd_w.unwrap_or(own::ASD_W)),
        short(i.own.asd_e.unwrap_or(own::ASD_E)),
        if i.point_loads.is_empty() {
            String::new()
        } else {
            let q = gravity::LoadFactors::of(i);
            let used: Vec<String> = l.cases.iter().map(|c| gravity::label_with(c.kind, &q)).collect();
            format!(
            " Point loads are service loads, factored with each case for the most and the least compression: {}. The {} on L with wind and seismic is the ASCE 7 exception for L₀ ≤ 100 psf; Ev is not added. Their in-plane moment about the middle of the wall is added to the lateral moment. Each pier takes the loads above it, and a load over an opening splits to the piers beside it by the lever rule.", used.join("; "), short(q.live))
        }
    );
    step(
        "6",
        "Loads and demands",
        vec![aci("18.10.3", "Vu is the shear from analysis")],
        "V(y) = Σ F above y + Cs·W above y; M(y) = Σ F (h − y) + Cs·W (ycg − y)",
        &format!("{basis}Section at {}. {}", l.station_name(), lines.join(". ")),
        &format!(
            "{} case{}, checked one at a time",
            l.cases.len(),
            if l.cases.len() == 1 { "" } else { "s" }
        ),
        None,
        &note,
    )
}

/// Under each point load: the wall length that carries it and its axial
/// strength (11.2.3.1, 11.5.3.1), then bearing (22.8).
fn point_steps(n: usize, i: &SpecialWallInput, checks: &[gravity::LocalCheck]) -> Vec<Step> {
    let f = i.factors();
    let mut out = Vec::new();
    for (k, c) in checks.iter().enumerate() {
        let spacing = c
            .spacing_in
            .map(|s| format!("{s:.1} in to the next load"))
            .unwrap_or_else(|| "no other load".into());
        let mut note = format!(
            "Gravity alone, {}. The load is taken centred on the core: a beam pocket at one face puts the resultant outside the middle third, and that is an out-of-plane design. k = {} ({}); ℓc = {:.1} ft.",
            c.combo,
            one(c.k),
            if i.own.k.is_some() { "set by the engineer" } else { match i.wall_ends {
                WallEnds::Restrained => "braced, restrained against rotation at an end",
                WallEnds::Pinned => "braced top and bottom, free to rotate",
                WallEnds::Unbraced => "not braced against sway",
            } },
            c.lc_in / 12.0
        );
        if c.near_opening {
            note.push_str(" An opening is inside the effective length: the pier and lintel steps carry this load too.");
        }
        out.push(step(
            &format!("{n}.{}", 2 * k + 1),
            format!("{} — wall under the load", c.name),
            vec![
                aci("11.2.3.1", "Effective length for a concentrated load"),
                aci("11.5.3.1", "Simplified axial strength of a wall"),
                aci("Table 11.5.3.2", "Effective length factor k"),
            ],
            &format!("be = min(b + {} tw, spacing); φPn = {} · {} f′c be tw [1 − (k ℓc / 32 tw)²]", short(f.spread), two(f.phi_w), two(f.wall)),
            &format!(
                "b = {:.1} in, tw = {:.1} in, {spacing}; be = {:.1} in. Pu = {:.2} + {:.2} kip (entered Pu over be) at x = {:.2} ft",
                c.bearing.a1 / c.depth_in.max(1e-9),
                i.tw_in,
                c.be_in,
                c.pu_lb / 1000.0,
                c.pu_wall_lb / 1000.0,
                c.x_in / 12.0
            ),
            &format!(
                "φPn = {:.1} kip (slenderness term {:.3})",
                c.axial.phi_pn / 1000.0,
                c.axial.slender
            ),
            Some(chk(c.axial.ratio <= 1.0, "Pu / φPn", c.axial.ratio)),
            &note,
        ));
        out.push(step(
            &format!("{n}.{}", 2 * k + 2),
            format!("{} — bearing", c.name),
            vec![
                aci("22.8.3.2", "Design bearing strength"),
                aci("Table 21.2.1", "φ = 0.65 for bearing"),
            ],
            &format!("φBn = {} · {} · 0.85 f′c A1", two(f.phi_b), if f.root.is_some() { "(increase set by the engineer)" } else { "min(√(A2/A1), 2)" }),
            &format!(
                "A1 = {:.1} × {:.1} = {:.1} in², A2 = {:.1} in², √(A2/A1) = {:.2}",
                c.bearing.a1 / c.depth_in.max(1e-9),
                c.depth_in,
                c.bearing.a1,
                c.bearing.a2,
                c.bearing.root
            ),
            &format!(
                "φBn = {:.1} kip, Pu = {:.2} kip",
                c.bearing.phi_bn / 1000.0,
                c.pu_lb / 1000.0
            ),
            Some(chk(c.bearing.ratio <= 1.0, "Pu / φBn", c.bearing.ratio)),
            "A2 grows the same amount on every side of A1 (a 1:2 frustum inside the wall), so a bearing as deep as the core gets no increase. A steel bearing plate is its own design.",
        ));
    }
    out
}

fn segment_steps(i: &SpecialWallInput, segments: &[CheckedSegment]) -> Vec<Step> {
    let mut out = Vec::new();
    for (k, s) in segments.iter().enumerate() {
        let n = format!("7.{}", k + 1);
        if let Some(stm) = &s.stm {
            out.extend(lintel_steps(&n, i, s, stm));
            continue;
        }
        let refs = if s.shape == "wall pier" {
            vec![aci("18.10.8", "Wall piers")]
        } else {
            vec![aci("18.10.4.1", "Nominal in-plane shear")]
        };
        let ratio = s.flexure_ratio.max(s.shear_ratio).max(s.axial_ratio);
        out.push(step(
            &n,
            format!(
                "{}{}",
                s.name,
                if s.shape.is_empty() {
                    String::new()
                } else {
                    format!(" — {}", s.shape)
                }
            ),
            refs,
            "τ = V/(tw·L); σ = P/A ± Mc/I",
            &format!(
                "Vu = {:.2} kip, Mu = {:.1} kip-ft, Pu = {:.2} kip",
                s.vu_kips, s.mu_kip_ft, s.pu_kips
            ),
            &format!(
                "τ = {:.1} psi, σ from {:.1} to {:.1} psi",
                s.shear_stress_psi, s.sigma_min_psi, s.sigma_max_psi
            ),
            Some(chk(ratio <= 1.0, "Section of this segment", ratio)),
            &s.note,
        ));
    }
    out
}

/// A lintel: what 18.10.7 calls it, then the strut-and-tie model (Ch. 23).
fn lintel_steps(n: &str, i: &SpecialWallInput, s: &CheckedSegment, m: &LintelStm) -> Vec<Step> {
    let ln = s.x1 - s.x0;
    let h = s.y1 - s.y0;
    let f = i.factors();
    let four = short(f.v_diag);
    let (seis, block) = (short(f.fce_e), two(f.phi_s));
    let opening = i
        .openings
        .iter()
        .find(|o| (o.x_ft * 12.0 - s.x0).abs() < 1e-2);
    let (chord_label, hook_label) = match opening {
        Some(o) => (
            format!(
                "{:.0} {} top and {:.0} bottom",
                o.lintel_count,
                o.lintel_bar.label(),
                o.lintel_count
            ),
            if o.hook_spacing_in > 0.0 {
                format!(
                    "{} C-hooks @ {:.0} in",
                    o.hook_bar.label(),
                    o.hook_spacing_in
                )
            } else {
                "no C-hooks".into()
            },
        ),
        None => (String::new(), String::new()),
    };
    let class_text = if m.diagonal_required {
        "Diagonal bars required (18.10.7.2), unless the exception in 18.10.7.2 is shown to apply"
    } else if m.span_over_depth >= 4.0 {
        "ℓn/h ≥ 4: a special moment frame beam (18.10.7.1, 18.6)"
    } else {
        "No diagonal bars required (18.10.7.3)"
    };
    let seismic = s.shape != "gravity lintel";
    let class = if !seismic {
        step(
            n,
            format!("{} — not in the lateral system", s.name),
            vec![
                aci("18.10.7", "Coupling beams"),
                aci("18.14", "Members not designated as part of the seismic-force-resisting system"),
            ],
            "Lintel role = gravity only → no coupling force: Vu = gravity end shear",
            &format!(
                "ℓn = {ln:.1} in, h = {h:.1} in, ℓn/h = {:.2}; Vu = {:.2} kip (gravity)",
                m.span_over_depth, s.vu_kips
            ),
            "A gravity lintel: 18.10.7 does not apply",
            None,
            "Chosen on the input (Concrete over openings). The piers carry the whole overturning as separate cantilevers, so nothing pulls this lintel up or down from the earthquake. It must still go along with the wall's drift (18.14); its ends will crack, which does not matter for gravity as long as the chord bars are anchored past the jambs.",
        )
    } else { step(
        n,
        format!("{} — coupling beam class", s.name),
        vec![
            aci("18.10.7", "Coupling beams"),
            aci(
                "18.10.7.2",
                "Diagonal bars when ℓn/h < 2 and Vu > 4λ√f′c Acw",
            ),
            aci("18.10.7.3", "Other coupling beams"),
        ],
        &format!("ℓn/h < 2 and Vu > {four} λ √f′c Acw → diagonal bars; otherwise diagonal or conventional"),
        &format!(
            "ℓn = {ln:.1} in, h = {h:.1} in, ℓn/h = {:.2}; Vu = {:.2} kip; {four}λ√f′c Acw = {four} × {:.2} × √{:.0} × {:.1} × {:.1} = {:.1} kip",
            m.span_over_depth,
            s.vu_kips,
            i.lambda,
            i.fc_psi,
            h,
            i.tw_in,
            m.v_diagonal / 1000.0
        ),
        class_text,
        Some(chk(
            !m.diagonal_required,
            "Coupling beam may be built without diagonal bars",
            if m.diagonal_required {
                2.0
            } else {
                s.vu_kips * 1000.0 / m.v_diagonal.max(1e-9)
            },
        )),
        "Vu is the lintel shear from the wall couple (the left piers' overturning axial). The 18.10.7.2 exception: diagonals may be omitted if losing this beam's stiffness and strength does not impair vertical load carrying, egress, or the nonstructural parts. Strictly, 18.10.7.3 conventional beams also take the 18.6 beam hoops; a single-curtain 6 in wall cannot make a closed hoop, so the C-hooks here are an engineering judgment for a lintel that is a minor part of the system. A lintel not counted in the lateral system is not a coupling beam at all: choose \"Lintels for gravity only\" on the input.",
    ) };
    let strut = step(
        &format!("{n}.1"),
        format!("{} — strut and nodes", s.name),
        vec![
            aci("23.2.7", "Strut-to-tie angle not less than 25°"),
            aci("Eq. 23.4.3", "fce = 0.85 βc βs f′c"),
            aci("Table 23.4.3(a)", "βs"),
            aci("Table 23.9.2", "βn"),
            aci("23.5.1", "Distributed reinforcement for βs = 0.75"),
            aci("23.11", "Earthquake-resistant strut-and-tie"),
            aci("Table 21.2.1", "φ = 0.75 for strut-and-tie"),
        ],
        &if seismic {
            format!("C = Vu / sin θ; φFns = {block} × {seis} × 0.85 min(βs, βn) f′c × ws × t; ws = wt cos θ + ℓb sin θ")
        } else {
            format!("C = Vu / sin θ; φFns = {block} × 0.85 min(βs, βn) f′c × ws × t; ws = wt cos θ + ℓb sin θ")
        },
        &format!(
            "d′ = {:.2} in, z = h − 2d′ = {:.2} in, {} panel(s) of {:.1} in, θ = atan(z/a) = {:.1}°. βs = {:.2} ({}), βn = {} (C-C-T), fce = {:.0} psi. ws = {:.2} in, t = {:.1} in",
            m.d_prime,
            m.z,
            m.panels,
            m.a,
            m.theta_deg,
            m.beta_s,
            if f.beta_s.is_some() {
                "set by the engineer"
            } else if m.distributed_ok {
                "web ρ ≥ 0.0025 both ways"
            } else {
                "web ρ < 0.0025: 0.4"
            },
            two(f.beta_n),
            m.fce,
            m.strut_width,
            i.tw_in
        ),
        &format!(
            "C = {:.1} kip, φFns = {:.1} kip{}",
            m.strut_force / 1000.0,
            m.phi_fns / 1000.0,
            if m.angle_ok {
                String::new()
            } else {
                ". The angle limit is not met: deepen the lintel".into()
            }
        ),
        Some(chk(
            m.strut_ratio <= 1.0 && m.angle_ok,
            "Diagonal strut",
            m.strut_ratio.max(if m.angle_ok { 0.0 } else { 2.0 }),
        )),
        &format!("Why: the shear crosses the lintel as a diagonal compression strut from the top of one jamb to the bottom of the other; the top and bottom bars hold its ends together. Node faces are taken as 2d′ tall at the chord and 2d′ long at the jamb, which is conservative. 23.11 reduces fce to {seis} of the static value for SDC D-F."),
    );
    let ties = step(
        &format!("{n}.2"),
        format!("{} — ties, C-hooks and anchorage", s.name),
        vec![
            aci("23.7", "Strength of ties"),
            aci("23.8", "Tie anchorage"),
            aci("23.11", "Ties develop 1.25 fy in SDC D-F"),
            aci("Eq. 25.4.2.4a", "Development length"),
        ],
        &format!("T = Vu (ℓn + a) / (2z); φFnt = {block} As fy; C-hooks carry Vu at each panel point"),
        &format!(
            "Chords {chord_label}: T = {:.1} kip, As = {:.2} in², φFnt = {:.1} kip. {}{}",
            m.chord_force / 1000.0,
            m.chord_area,
            m.phi_fnt / 1000.0,
            if m.panels > 1 {
                format!(
                    "Vertical ties ({hook_label}): {:.1} kip each, {:.2} in² in a {:.1} in panel. ",
                    m.hook_force / 1000.0,
                    m.hook_area,
                    m.a
                )
            } else {
                format!("One strut: no vertical tie is needed ({hook_label} hold the bars). ")
            },
            format!(
                "Extend each chord {:.0} in past the jamb ({})",
                m.anchorage,
                if f.anchor.is_some() {
                    "set by the engineer".into()
                } else if seismic {
                    format!("straight ℓd at {} fy", short(f.fy_e))
                } else {
                    "straight ℓd at fy".into()
                }
            )
        ),
        &format!(
            "Chord D/C {:.2}{}",
            m.chord_ratio,
            if m.panels > 1 {
                format!(", C-hook D/C {:.2}", m.hook_ratio)
            } else {
                String::new()
            }
        ),
        Some(chk(
            m.chord_ratio <= 1.0 && m.hook_ratio <= 1.0,
            "Ties",
            m.chord_ratio.max(m.hook_ratio),
        )),
        "Shear reverses, so the top and bottom chords are the same bars and each is anchored at both jambs. A C-hook wraps the top and bottom lintel bars in the single curtain; it is the vertical tie. A standard hook may replace part of the straight extension.",
    );
    vec![class, strut, ties]
}

/// The special element's limits, with the engineer's where set.
fn special_rule(f: &Factors) -> String {
    let inch = |v: Option<f64>, code: &str| v.map_or(code.to_string(), |v| format!("{} in", short(v)));
    format!(
        "ℓbe ≥ {}; b ≥ {}; hx ≤ {}; s ≤ {}; Ash/s ≥ Eq. 18.7.5.4{}; height ≥ {}",
        inch(f.be, "max(c − 0.1ℓw, c/2)"),
        inch(f.b, "hu/16 (and ≥ 12 in when hw/ℓw ≥ 2 and c/ℓw ≥ 3/8)"),
        inch(f.hx_max, "min(14, 2b/3)"),
        inch(f.s_tie, "min(b/3, 6db, so)"),
        if (f.ash_area, f.ash_min) == (0.3, 0.09) { String::new() } else { format!(" with {} and {}", short(f.ash_area), short(f.ash_min)) },
        inch(f.zone, "max(ℓw, Mu/4Vu)"),
    )
}

fn material_ratio(i: &SpecialWallInput) -> f64 {
    let f = i.factors();
    let fc = if i.fc_psi > f.fc_max {
        i.fc_psi / f.fc_max
    } else {
        0.0
    };
    let fy = if i.fy_psi > f.fy_max {
        i.fy_psi / f.fy_max
    } else {
        0.0
    };
    fc.max(fy)
}

fn aci(loc: &str, title: &str) -> CodeRef {
    let mut r = ses_check::aci(loc, title);
    // These provisions are marked `?` in the library until a printed 318-19 is compared.
    r.confirm = loc.starts_with("18")
        || loc.starts_with("Eq. 18")
        || loc.starts_with("Table 18")
        || loc.starts_with("21.2.4")
        || loc == "Table 11.6.1"
        || loc == "Eq. 25.4.2.4a";
    r
}

fn chk(ok: bool, text: &str, ratio: f64) -> Check {
    Check {
        ok,
        text: text.into(),
        ratio: Some(ses_concrete::wall::finite(ratio)),
    }
}

fn step(
    n: &str,
    title: impl Into<String>,
    refs: Vec<CodeRef>,
    formula: &str,
    subst: &str,
    result: &str,
    check: Option<Check>,
    note: &str,
) -> Step {
    Step {
        n: n.into(),
        title: title.into(),
        refs,
        formula: formula.into(),
        subst: subst.into(),
        result: result.into(),
        check,
        note: note.into(),
    }
}

/// 1 → 2: the demand table became one typed force.
fn migrate_v2(input: Value) -> Result<Value, CalcError> {
    let Value::Object(mut obj) = input else {
        return Err(CalcError::Invalid(
            "special wall migrate expected an object".into(),
        ));
    };
    let mut best = 0.0_f64;
    let mut pu = 0.0_f64;
    let mut found = false;
    if let Some(Value::Array(rows)) = obj.get("demands").cloned() {
        for row in rows {
            let v = row.get("vu_kips").and_then(Value::as_f64).unwrap_or(0.0);
            if !found || v.abs() >= best {
                best = v.abs();
                pu = row.get("pu_kips").and_then(Value::as_f64).unwrap_or(0.0);
                found = true;
            }
        }
    }
    obj.insert("load_source".into(), json!("point"));
    obj.insert("vu_kips".into(), json!(best));
    if found {
        obj.insert("pu_kips".into(), json!(pu));
    }
    obj.entry("include_self_weight".to_string())
        .or_insert(json!(false));
    obj.entry("cs".to_string()).or_insert(json!(0.0));
    obj.entry("unit_weight_pcf".to_string())
        .or_insert(json!(150.0));
    obj.entry("openings".to_string()).or_insert(json!([]));
    obj.entry("line_label".to_string()).or_insert(json!(""));
    obj.entry("diaphragm_id".to_string()).or_insert(json!(""));
    obj.remove("demands");
    Ok(Value::Object(obj))
}

/// 4 → 5 (ADR 0045): one point load became a list of typed loads, cover got a
/// condition, and every design choice that was typed stays typed. The numbers
/// of the stored wall do not change.
fn migrate_v5(input: Value) -> Result<Value, CalcError> {
    let Value::Object(mut obj) = input else {
        return Err(CalcError::Invalid(
            "special wall migrate expected an object".into(),
        ));
    };
    let hw = obj.get("hw_ft").and_then(Value::as_f64).unwrap_or(0.0);
    let vu = obj.remove("vu_kips").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let height = obj.remove("load_height_ft").and_then(|v| v.as_f64());
    let source = obj
        .get("load_source")
        .and_then(Value::as_str)
        .unwrap_or("point")
        .to_string();
    let seismic = obj
        .get("include_self_weight")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let loads = if source == "point" && vu.abs() > 0.0 {
        let at = height.filter(|h| *h > 0.0 && *h < hw - 1e-9);
        vec![json!({
            "name": "Migrated load",
            "kind": if seismic { "seismic" } else { "wind" },
            "kips": vu,
            "height_ft": at,
        })]
    } else {
        Vec::new()
    };
    obj.entry("loads".to_string()).or_insert(json!(loads));
    let cover = obj.get("cover_in").and_then(Value::as_f64).unwrap_or(0.75);
    obj.entry("cover_condition".to_string())
        .or_insert(json!(if cover >= 1.5 - 1e-9 { "exposed" } else { "icf" }));
    obj.entry("web_mode".to_string()).or_insert(json!("entered"));
    obj.entry("extent_mode".to_string())
        .or_insert(json!("entered"));
    Ok(Value::Object(obj))
}

fn refresh_wall_loads(input: &mut SpecialWallInput, inputs: &Inputs<'_>) {
    let criteria = inputs.port::<ses_criteria::DesignCriteria>("criteria").ok();
    let doc = inputs
        .bound
        .get("diaphragms")
        .or(inputs.bound.get("diaphragm"));
    for load in &mut input.loads {
        if load.source == ses_calc::loads::source_diaphragm() {
            if let Some(doc) = doc {
                if let Ok(forces) = ses_calc::loads::line_forces(doc, &load.diaphragm_id, &load.line) {
                    if load.name.is_empty() {
                        load.name = format!("Line {}", load.line.trim());
                    }
                    load.cases = vec![
                        ses_calc::loads::CaseAmount::new("wind", forces.wind_lb, "lb"),
                        ses_calc::loads::CaseAmount::new("seismic", forces.seismic_lb, "lb"),
                        ses_calc::loads::CaseAmount::new("earth", forces.earth_lb, "lb"),
                    ];
                }
            }
        }
        if load.source == ses_calc::loads::source_building() {
            if let Some(c) = &criteria {
                let mut typed = ses_calc::loads::TypedLoad {
                    label: load.name.clone(),
                    source: load.source.clone(),
                    surface_id: load.surface_id.clone(),
                    width_ft: load.width_ft,
                    cases: load.cases.clone(),
                    ..ses_calc::loads::TypedLoad::default()
                };
                ses_criteria::loads::refresh_building(&mut typed, c);
                if load.name.is_empty() {
                    load.name = typed.label;
                }
                load.cases = typed.cases;
            }
        }
    }
}

/// The method the registry holds.
#[derive(Debug, Clone, Copy)]
pub struct SpecialShearwall;

impl Method for SpecialShearwall {
    fn id(&self) -> &'static str {
        ID
    }
    fn version(&self) -> MethodVersion {
        VERSION
    }
    fn name(&self) -> &'static str {
        "Special concrete shear wall"
    }
    fn description(&self) -> &'static str {
        "ACI 318-19 special structural wall. Wind, seismic and earth forces, or a linked diaphragm, act on a wall with openings. Web reinforcement, cover and end zones default to the code minimum, with the reasons shown."
    }
    fn ports(&self) -> &'static [Port] {
        PORTS
    }
    fn links(&self) -> &'static [LinkField] {
        LINKS
    }
    fn blank(&self) -> Value {
        serde_json::to_value(SpecialWallInput::starter()).unwrap_or(json!({}))
    }
    /// The shear and moment of each load type at the section checked, at
    /// strength level, and the wall's weight (ADR 0170).
    fn gives(&self, _input: &Value, result: &Value) -> Vec<ses_calc::Give> {
        let mut g = ses_calc::Gives::new();
        let Ok(r) = serde_json::from_value::<SpecialWallResult>(result.clone()) else { return g.list() };
        let group = format!("Wall at {}", if r.station.is_empty() { "base" } else { &r.station });
        for c in &r.cases {
            let (id, word) = (c.kind.id(), c.kind.label());
            g.add(format!("shear_{id}"), &group, format!("{word} shear, strength level"), c.vu_kips, "kips");
            g.add(format!("moment_{id}"), &group, format!("{word} moment, strength level"), c.mu_kip_ft, "kip-ft");
        }
        g.add("weight", "Wall", "Weight of the concrete, openings out", r.weight_kips, "kips");
        g.list()
    }
    fn evaluate(&self, inputs: Inputs<'_>) -> Result<ses_calc::Outcome, CalcError> {
        let mut input = inputs.parse::<SpecialWallInput>()?;
        if let Some(k) = ses_criteria::bound_asce7(&inputs) {
            input.asce7 = k;
        }
        refresh_wall_loads(&mut input, &inputs);
        let diaphragm = inputs
            .bound
            .get("diaphragms")
            .or(inputs.bound.get("diaphragm"));
        let result = evaluate(&input, diaphragm)?;
        let gov = governing(&result);
        let passes = result.passes;
        let mut outcome = ses_calc::Outcome::of(&result)?
            .governing(gov)
            .passes(passes);
        outcome.warnings = result.warnings.clone();
        Ok(outcome)
    }
    fn migrate(&self, from: MethodVersion, input: Value) -> Result<Value, CalcError> {
        let mut input = input;
        if from.major < 2 {
            input = migrate_v2(input)?;
        }
        if from.major < 5 {
            input = migrate_v5(input)?;
        }
        Ok(input)
    }
    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(describe::schema())
    }
    fn in_use(&self, input: &Value) -> Vec<ses_calc::schema::InUse> {
        use ses_calc::schema::InUse;
        thread_local!(static LAST: ses_calc::recent::Recent<Vec<InUse>> = const { ses_calc::recent::Recent::new() });
        LAST.with(|l| {
            l.get(input, || {
                let Ok(i) = serde_json::from_value::<SpecialWallInput>(input.clone()) else { return Vec::new() };
                let mut out = ses_calc::own_form::in_use(own::assumed(&i, None), &[]);
                let mut t = i.clone();
                t.cover_in = None;
                if let Some(cover) = worked(&t, None).ok().and_then(|w| w.eff.input.cover_in) {
                    out.push(InUse::new("/cover_in", cover, "ACI Table 20.5.1.3.1".to_string()));
                }
                for side in ["left", "right"] {
                    out.push(InUse::new(&format!("/{side}/thickness_in"), i.tw_in, "the web thickness".to_string()));
                }
                out
            })
        })
    }
    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        describe::views_value(input)
    }
    fn work(&self, input: &Value, outcome: &ses_calc::Outcome) -> ses_calc::work::Work {
        crate::work::work(input, outcome)
    }
    fn edit(&self, input: &mut Value, path: &str, value: Value) {
        ses_calc::schema::set(input, path, value);
        let symmetric = input
            .get("symmetric")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if path == "/symmetric" && symmetric {
            if let Some(left) = input.get("left").cloned() {
                if let Some(obj) = input.as_object_mut() {
                    obj.insert("right".into(), left);
                }
            }
        } else if let Some(field) = path.strip_prefix("/left/") {
            if symmetric {
                if let Some(v) = input.pointer(path).cloned() {
                    ses_calc::schema::set(input, &format!("/right/{field}"), v);
                }
            }
        } else if path.starts_with("/right/") {
            ses_calc::schema::set(input, "/symmetric", Value::Bool(false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_derives_base_shear_and_warns_on_fc() {
        let i = SpecialWallInput::example();
        let r = evaluate(&i, None).unwrap();
        let labels: Vec<_> = governing(&r)
            .into_iter()
            .map(|g| g.label)
            .collect::<Vec<_>>();
        assert_eq!(
            labels,
            ["Shear", "Flexure", "Axial", "Reinforcement", "Boundary"]
        );
        let w_kip = 20.0 * 40.0 * 1.0 * 150.0 / 1000.0;
        let cs_w = 0.1 * w_kip;
        let base = &r.combos[0];
        assert!(
            (base.vu_kips - (i.loads[0].kips + cs_w)).abs() < 0.05,
            "{}",
            base.vu_kips
        );
        assert!(
            (base.mu_kip_ft - (i.loads[0].kips * i.hw_ft + cs_w * i.hw_ft / 2.0)).abs() < 0.5,
            "{}",
            base.mu_kip_ft
        );
        assert!(
            r.warnings.iter().any(|w| w.contains("3000 psi")),
            "{:?}",
            r.warnings
        );
        assert!(base.equilibrated, "{:?}", r.combos);
        for g in governing(&r) {
            assert!(g.ratio.is_finite(), "{} {}", g.label, g.ratio);
        }
        let over: Vec<_> = governing(&r)
            .into_iter()
            .filter(|g| !g.ok)
            .map(|g| format!("{} {:.3}", g.label, g.ratio))
            .collect();
        assert!(over.is_empty(), "example exceeds: {}", over.join(", "));
    }

    fn icf() -> SpecialWallInput {
        let mut i = SpecialWallInput::example();
        i.hw_ft = 10.0;
        i.lw_ft = 12.0;
        i.tw_in = 6.0;
        i.cover_in = Some(1.5);
        i.curtains = Curtains::One;
        i.vertical_bar = Bar::N5;
        i.vertical_spacing_in = 12.0;
        i.horizontal_bar = Bar::N4;
        i.horizontal_spacing_in = 16.0;
        let end = EndInput {
            length_in: 16.0,
            thickness_in: None,
            count: 2.0,
            bar: Bar::N5,
        };
        i.left = end.clone();
        i.right = end;
        i.loads[0].kips = 15.0;
        i.drift = None;
        i.hu_ft = 10.0;
        i.include_self_weight = false;
        i
    }

    #[test]
    fn example_does_not_trigger_a_special_element_but_ties_its_heavy_ends() {
        let r = evaluate(&SpecialWallInput::example(), None).unwrap();
        let c = &r.combos[0];
        assert!(!c.boundary_required, "{}", c.boundary_trigger);
        assert_eq!(c.boundary_need, "ordinary");
        assert!(c.boundary_trigger.starts_with("18.10.6.2"));
        assert!(r.passes);
    }

    #[test]
    fn more_drift_triggers_the_special_element_and_its_width_check() {
        let mut i = SpecialWallInput::example();
        i.drift = Some(0.020);
        let r = evaluate(&i, None).unwrap();
        let c = &r.combos[0];
        assert!(c.boundary_required);
        assert_eq!(c.boundary_need, "special");
        let detail = r
            .steps
            .iter()
            .find(|s| s.title.starts_with("Special boundary element detailing"))
            .unwrap();
        assert!(detail.subst.contains("√(0.025 c ℓw)"), "{}", detail.subst);
        // 12 in is just under √(0.025 · 24.6 · 240) = 12.15 in, and δc/hw
        // cannot reach 1.5 × 0.020, so 18.10.6.2(b) fails by about 1 percent.
        assert!(
            c.boundary_ratio > 1.0 && c.boundary_ratio < 1.05,
            "{}",
            c.boundary_ratio
        );
    }

    #[test]
    fn six_inch_icf_wall_needs_no_boundary_when_bars_are_spread() {
        let r = evaluate(&icf(), None).unwrap();
        let c = &r.combos[0];
        assert!(!c.boundary_required, "{}", c.boundary_trigger);
        assert!(c.boundary_trigger.starts_with("18.10.6.3"));
        // 2 #5 over 16 in × 6 in is ρ = 0.0065, under 400/60000 = 0.0067.
        assert_eq!(c.boundary_need, "none");
        assert_eq!(c.boundary_ratio, 0.0);
        let boundary = governing(&r)
            .into_iter()
            .find(|g| g.label == "Boundary")
            .unwrap();
        assert!(boundary.ok);
        assert!(r.passes, "{:?}", governing(&r));
    }

    #[test]
    fn six_inch_icf_wall_with_bunched_end_bars_gets_ordinary_ties_not_ash() {
        let mut i = icf();
        i.left.length_in = 6.0;
        i.right.length_in = 6.0;
        i.tie_bar = Bar::N3;
        i.tie_spacing_in = 3.5;
        i.hx_in = 4.0;
        let r = evaluate(&i, None).unwrap();
        let c = &r.combos[0];
        assert!(!c.boundary_required);
        assert_eq!(c.boundary_need, "ordinary");
        // 6 db of a #5 is 3.75 in; 3.5 in ties pass with no Ash check.
        assert!(c.boundary_ratio <= 1.0, "{}", c.boundary_ratio);
        i.tie_spacing_in = 8.0;
        let r = evaluate(&i, None).unwrap();
        assert!((r.combos[0].boundary_ratio - 8.0 / 3.75).abs() < 1e-6);
    }

    #[test]
    fn a_slender_icf_wall_shows_two_curtains_and_the_thin_wall_limits() {
        let mut i = icf();
        i.hw_ft = 20.0;
        i.lw_ft = 8.0;
        let r = evaluate(&i, None).unwrap();
        let reinf = r
            .steps
            .iter()
            .find(|s| s.title.starts_with("Web reinforcement —"))
            .unwrap();
        assert!(reinf.result.contains("hw/ℓw"), "{}", reinf.result);
        let edge = r
            .steps
            .iter()
            .find(|s| s.n.ends_with(".6") && s.n.starts_with('8'))
            .unwrap();
        assert!(edge.note.contains("Thin wall"), "{}", edge.note);
    }

    #[test]
    fn one_opening_matches_the_pier_and_lintel_free_body() {
        let mut i = SpecialWallInput::example();
        i.include_self_weight = false;
        i.loads[0].kips = 100.0;
        i.fc_psi = 5000.0;
        i.openings = vec![OpeningInput {
            name: "A".into(),
            x_ft: 8.0,
            sill_ft: 3.0,
            width_ft: 4.0,
            height_ft: 6.0,
            jamb_count: 2.0,
            jamb_bar: Bar::N5,
            lintel_count: 2.0,
            lintel_bar: Bar::N5,
            hook_bar: Bar::N4,
            hook_spacing_in: 8.0,
        }];
        let r = evaluate(&i, None).unwrap();
        let piers: Vec<_> = r.segments.iter().filter(|s| s.role == "pier").collect();
        let lintels: Vec<_> = r.segments.iter().filter(|s| s.role == "lintel").collect();
        assert_eq!(piers.len(), 2);
        assert_eq!(lintels.len(), 1);
        for p in &piers {
            assert!((p.vu_kips - 50.0).abs() < 0.05, "{}", p.vu_kips);
            assert!((p.mu_kip_ft - 150.0).abs() < 0.2, "{}", p.mu_kip_ft);
        }
        assert!(
            (piers[0].pu_kips + 283.333).abs() < 0.2,
            "{}",
            piers[0].pu_kips
        );
        assert!(
            (lintels[0].vu_kips - 283.333).abs() < 0.2,
            "{}",
            lintels[0].vu_kips
        );
        assert!(
            (lintels[0].mu_kip_ft - 566.667).abs() < 0.5,
            "{}",
            lintels[0].mu_kip_ft
        );
        assert_eq!(lintels[0].shape, "coupling beam");
        assert!(
            r.steps
                .iter()
                .any(|s| s.refs.iter().any(|c| c.loc.contains("18.10.7")))
        );
    }

    #[test]
    fn gravity_lintels_leave_the_piers_as_cantilevers() {
        let mut i = SpecialWallInput::example();
        i.include_self_weight = false;
        i.loads[0].kips = 100.0;
        i.fc_psi = 5000.0;
        i.lintel_role = LintelRole::Gravity;
        i.openings = vec![OpeningInput {
            name: "A".into(),
            x_ft: 8.0,
            sill_ft: 3.0,
            width_ft: 4.0,
            height_ft: 6.0,
            jamb_count: 2.0,
            jamb_bar: Bar::N5,
            lintel_count: 2.0,
            lintel_bar: Bar::N5,
            hook_bar: Bar::N4,
            hook_spacing_in: 8.0,
        }];
        let r = evaluate(&i, None).unwrap();
        let piers: Vec<_> = r.segments.iter().filter(|s| s.role == "pier").collect();
        let lintel = r.segments.iter().find(|s| s.role == "lintel").unwrap();
        // No couple: the two piers share the whole moment at the sill.
        let total: f64 = piers.iter().map(|p| p.mu_kip_ft).sum();
        let h_load = i.loads[0].height_ft.unwrap_or(i.hw_ft);
        assert!((total - 100.0 * (h_load - 3.0)).abs() < 0.5, "{total}");
        assert!(piers.iter().all(|p| p.pu_kips.abs() < 1e-6));
        assert_eq!(lintel.shape, "gravity lintel");
        assert!(lintel.vu_kips.abs() < 1e-6);
        assert!(r.steps.iter().any(|s| s.title.contains("not in the lateral system")));
    }

    #[test]
    fn a_diaphragm_line_is_divided_and_a_missing_line_is_not_invented() {
        let mut i = SpecialWallInput::example();
        i.load_source = LoadSource::Diaphragm;
        i.include_self_weight = false;
        i.line_label = "A".into();
        let doc = json!({
            "lines": [{ "label": "A", "reaction_lb": 7000.0, "governing": "0.7E (flexible)" }]
        });
        let r = evaluate(&i, Some(&doc)).unwrap();
        assert!((r.top_vu_kips - 10.0).abs() < 0.01, "{}", r.top_vu_kips);
        assert!(r.steps.iter().any(|s| s.subst.contains("/ 0.7")));
        i.line_label = "missing".into();
        let missing = evaluate(&i, Some(&doc)).unwrap();
        assert!(missing.top_vu_kips.abs() < 1e-9);
        assert!(
            missing
                .warnings
                .iter()
                .any(|w| w.contains("not on the linked"))
        );
    }

    #[test]
    fn migrate_from_1_0_0_keeps_the_largest_vu_and_its_pu() {
        let mut v = serde_json::to_value(SpecialWallInput::example()).unwrap();
        let obj = v.as_object_mut().unwrap();
        for key in [
            "loads",
            "cover_condition",
            "web_mode",
            "extent_mode",
            "load_source",
            "openings",
            "include_self_weight",
            "cs",
            "unit_weight_pcf",
            "pu_kips",
            "line_label",
            "diaphragm_id",
            "load_height_ft",
        ] {
            obj.remove(key);
        }
        obj.insert(
            "demands".into(),
            json!([
                {"name": "a", "pu_kips": 100.0, "mu_kip_ft": 1.0, "vu_kips": 40.0},
                {"name": "b", "pu_kips": 50.0, "mu_kip_ft": 2.0, "vu_kips": 90.0}
            ]),
        );
        let out = SpecialShearwall
            .migrate(MethodVersion::new(1, 0, 0), v)
            .unwrap();
        assert_eq!(out["loads"][0]["kips"], json!(90.0));
        assert_eq!(out["loads"][0]["kind"], json!("wind"));
        assert_eq!(out["pu_kips"], json!(50.0));
        assert_eq!(out["web_mode"], json!("entered"));
        assert_eq!(out["extent_mode"], json!("entered"));
        assert!(out.get("vu_kips").is_none());
        assert_eq!(out["load_source"], json!("point"));
        assert!(out.get("demands").is_none());
        let parsed: SpecialWallInput = serde_json::from_value(out).unwrap();
        assert!(evaluate(&parsed, None).is_ok());
    }

    #[test]
    fn the_starter_is_a_six_inch_icf_wall_at_the_code_minimum() {
        let r = evaluate(&SpecialWallInput::starter(), None).unwrap();
        let d = &r.design;
        assert!(d.web_minimum);
        assert_eq!(d.curtains, 1, "{}", d.web_text);
        assert!(d.low_shear, "{}", d.web_text);
        assert!(d.rho_t >= 0.0020 - 1e-9 && d.rho_l >= 0.0012 - 1e-9, "{}", d.web_text);
        assert!((d.cover_in - 0.75).abs() < 1e-9, "{}", d.cover_text);
        assert!(!d.cover_entered && !d.cover_exposed);
        assert!(r.passes, "{:?}", governing(&r));
    }

    #[test]
    fn high_shear_removes_the_low_shear_relief() {
        let mut i = SpecialWallInput::starter();
        i.loads[0].kips = 60.0;
        let r = evaluate(&i, None).unwrap();
        assert!(!r.design.low_shear);
        assert!(r.design.rho_l >= 0.0025 - 1e-9, "{}", r.design.web_text);
        assert!(r.design.rho_t >= 0.0025 - 1e-9, "{}", r.design.web_text);
    }

    #[test]
    fn a_thick_or_slender_wall_gets_two_curtains() {
        let mut i = SpecialWallInput::starter();
        i.tw_in = 12.0;
        assert_eq!(evaluate(&i, None).unwrap().design.curtains, 2);
        let mut i = SpecialWallInput::starter();
        i.openings.clear();
        i.hw_ft = 20.0;
        i.lw_ft = 8.0;
        let r = evaluate(&i, None).unwrap();
        assert_eq!(r.design.curtains, 2);
        assert!(r.steps.iter().any(|s| s.n == "4" && s.subst.contains("18.10.2.2")));
    }

    #[test]
    fn cover_follows_the_condition_and_an_entered_cover_is_checked() {
        let mut i = SpecialWallInput::starter();
        i.cover_condition = CoverCondition::Exposed;
        let r = evaluate(&i, None).unwrap();
        assert!((r.design.cover_in - 1.5).abs() < 1e-9, "{}", r.design.cover_text);
        i.cover_in = Some(0.5);
        let r = evaluate(&i, None).unwrap();
        assert!((r.design.cover_ratio - 3.0).abs() < 1e-9);
        assert!(!r.passes);
        let reinf = governing(&r).into_iter().find(|g| g.label == "Reinforcement").unwrap();
        assert!(!reinf.ok);
    }

    #[test]
    fn the_default_end_zone_is_cover_plus_half_the_spacing() {
        let r = evaluate(&SpecialWallInput::starter(), None).unwrap();
        let d = &r.design;
        assert!((d.default_extent_in - (0.75 + d.vertical_spacing_in / 2.0)).abs() < 1e-9);
        assert!(d.left_extent_in >= d.default_extent_in - 1e-9, "{}", d.extent_text);
        assert!(d.extent_auto);
    }

    #[test]
    fn each_load_type_is_its_own_case() {
        let mut i = SpecialWallInput::starter();
        i.loads.push(WallLoad {
            name: "Gust".into(),
            kind: LoadKind::Wind,
            kips: 6.0,
            height_ft: Some(8.0),
            ..WallLoad::default()
        });
        let r = evaluate(&i, None).unwrap();
        let names: Vec<_> = r.cases.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Wind", "Seismic"]);
        assert_eq!(r.combos.len(), 2);
        let wind = &r.cases[0];
        assert!((wind.vu_kips - 6.0).abs() < 1e-6, "{}", wind.vu_kips);
        assert!((wind.mu_kip_ft - 48.0).abs() < 0.05, "{}", wind.mu_kip_ft);
        assert!(wind.cs_w_kips == 0.0 && r.cases[1].cs_w_kips > 0.0);
    }

    #[test]
    fn migrate_from_4_keeps_the_numbers_of_a_stored_wall() {
        let mut v = serde_json::to_value(SpecialWallInput::example()).unwrap();
        let obj = v.as_object_mut().unwrap();
        for key in ["loads", "cover_condition", "web_mode", "extent_mode"] {
            obj.remove(key);
        }
        obj.insert("vu_kips".into(), json!(80.0));
        obj.insert("load_height_ft".into(), json!(null));
        obj.insert("cover_in".into(), json!(1.5));
        let out = SpecialShearwall
            .migrate(MethodVersion::new(4, 2, 0), v)
            .unwrap();
        assert_eq!(out["loads"][0]["kind"], json!("seismic"));
        assert_eq!(out["cover_condition"], json!("exposed"));
        assert!(out.get("load_height_ft").is_none());
        let parsed: SpecialWallInput = serde_json::from_value(out).unwrap();
        assert_eq!(parsed.cover_in, Some(1.5));
        let now = evaluate(&parsed, None).unwrap();
        assert!((now.cases[0].vu_kips - (80.0 + now.seismic_kips)).abs() < 0.05);
    }

    #[test]
    fn an_auto_end_zone_grows_to_the_code_length_where_a_special_element_applies() {
        let mut i = SpecialWallInput::example();
        i.extent_mode = ExtentMode::Auto;
        i.drift = Some(0.020);
        let r = evaluate(&i, None).unwrap();
        let d = &r.design;
        assert!(r.combos[0].boundary_required);
        assert!(d.left_extent_in > d.default_extent_in + 1.0, "{}", d.extent_text);
        assert!(d.extent_text.contains("18.10.6.4(a)"), "{}", d.extent_text);
        let lbe = r.combos[0].c_in - 0.1 * i.lw_ft * 12.0;
        assert!(d.left_extent_in + 1e-6 >= lbe.max(r.combos[0].c_in / 2.0));
    }

    #[test]
    fn gives_each_load_types_shear_and_moment() {
        let i = SpecialWallInput::example();
        let r = evaluate(&i, None).unwrap();
        let g = SpecialShearwall.gives(&json!({}), &serde_json::to_value(&r).unwrap());
        let of = |k: String| g.iter().find(|g| g.key == k).map(|g| (g.value, g.unit));
        assert!(!r.cases.is_empty());
        for c in &r.cases {
            assert_eq!(of(format!("shear_{}", c.kind.id())), Some((c.vu_kips, "kips")));
            assert_eq!(of(format!("moment_{}", c.kind.id())), Some((c.mu_kip_ft, "kip-ft")));
        }
        assert_eq!(of("weight".into()), Some((r.weight_kips, "kips")));
    }
}
