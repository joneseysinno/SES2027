//! Project design criteria: site, seismic, wind, snow, and building live loads.
//!
//! Pure types and sheet math. The analysis suite stores these as graph nodes
//! and passes a [`DesignCriteria`] value into every calculator.

use serde::{Deserialize, Serialize};
use ses_check::CalcError;

/// Legacy single-sheet id; routes redirect to [`SITE_ID`].
pub const ID: &str = "design_criteria";
/// 4 (2026-12-05): seismic weight table as psf × area per part, with engineer-added components.
/// 5 (2026-12-14): Building criteria (ADR 0047); Ω0 takes Table 12.2-1
/// footnote g when every diaphragm is flexible (wood default: 3 -> 2.5).
/// 6 (2026-12-15): "Construction type" reads "Fire-resistance construction
/// type (IBC Ch. 6)" and is a row of IBC Table 601 in the code library
/// (ADR 0072); labels and verify marks change, no numbers.
/// 7 (2026-12-23): sliding snow on a lower roof under 15 ft wide is reduced
/// in proportion (7.9); trusses take the drift-shaped unbalanced case at any
/// width (7.6.1); building loads give governing totals by 2.3.1 and 2.4.1.
pub const VERSION: u32 = 7;

pub const SITE_ID: &str = "site_criteria";
pub const SEISMIC_ID: &str = "seismic_criteria";
pub const SNOW_ID: &str = "snow_criteria";
pub const WIND_SITE_ID: &str = "wind_site_criteria";
pub const WIND_BUILDING_ID: &str = "wind_building_criteria";
/// Wind on components and cladding (Ch. 30), its own sheet beside the
/// MWFRS one.
pub const WIND_CC_ID: &str = "wind_cc_criteria";
pub const BUILDING_LOADS_ID: &str = "building_loads";
/// Building geometry (blocks and roofs) the building sheets draw from.
pub const GEOMETRY_ID: &str = "building_geometry";
/// Project-wide building criteria (ADR 0047): diaphragms, the seismic
/// system, stories, occupancy, framing. Replaces Building geometry as the
/// criteria sheet; geometry is drawn in Drafting.
pub const BUILDING_CRITERIA_ID: &str = "building_criteria";
/// Seismic forces on the building (ELF 12.8, simplified 12.14).
pub const SEISMIC_BUILDING_ID: &str = "seismic_building";
/// The seismic building sheet's own major version.
/// 8 (2026-12-23, ADR 0149): the ASD base shear includes ρ; diaphragm forces
/// (12.10); Cs on 7-16 Site Class D by 11.4.8; typed ground motion.
/// 9 (2026-12-24, ADR 0184): each diaphragm also gives Fx/w, for the walls.
pub const SEISMIC_BUILDING_VERSION: u32 = 9;

/// Every design-criteria calculator id (ribbon / tree leaves).
pub const CRITERIA_SHEET_IDS: &[&str] = &[
    SITE_ID,
    SEISMIC_ID,
    SNOW_ID,
    WIND_SITE_ID,
    WIND_BUILDING_ID,
    WIND_CC_ID,
    BUILDING_LOADS_ID,
    GEOMETRY_ID,
    BUILDING_CRITERIA_ID,
    SEISMIC_BUILDING_ID,
];

/// True when `id` is a project criteria sheet (not an analysis run).
pub fn is_criteria_sheet(id: &str) -> bool {
    id == ID || CRITERIA_SHEET_IDS.contains(&id)
}

/// Which general building code's live-load table this project uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildingCode {
    #[default]
    Ibc,
    Irc,
}

impl BuildingCode {
    pub fn id(self) -> &'static str {
        match self {
            Self::Ibc => "ibc",
            Self::Irc => "irc",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "irc" => Self::Irc,
            _ => Self::Ibc,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ibc => "IBC (ASCE 7 live loads)",
            Self::Irc => "IRC Table R301.5",
        }
    }
}

/// Risk Category from ASCE 7-22 Table 1.5-1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum RiskCategory {
    I,
    #[default]
    II,
    III,
    IV,
}

impl RiskCategory {
    pub fn id(self) -> &'static str {
        match self {
            Self::I => "I",
            Self::II => "II",
            Self::III => "III",
            Self::IV => "IV",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim().to_uppercase().as_str() {
            "I" => Self::I,
            "III" => Self::III,
            "IV" => Self::IV,
            _ => Self::II,
        }
    }

    /// Seismic importance factor Ie from Table 1.5-2.
    pub fn seismic_importance(self) -> f64 {
        match self {
            Self::I | Self::II => 1.0,
            Self::III => 1.25,
            Self::IV => 1.5,
        }
    }

    /// Snow importance factor I_s from Table 1.5-2.
    pub fn snow_importance(self) -> f64 {
        match self {
            Self::I => 0.8,
            Self::II => 1.0,
            Self::III => 1.1,
            Self::IV => 1.2,
        }
    }
}

/// Site class for ASCE 7-22 Chapter 20 / USGS lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SiteClass {
    #[default]
    Default,
    A,
    B,
    BC,
    C,
    CD,
    D,
    DE,
    E,
    /// Needs a site response analysis; not sent to USGS.
    F,
}

impl SiteClass {
    pub fn id(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::A => "A",
            Self::B => "B",
            Self::BC => "BC",
            Self::C => "C",
            Self::CD => "CD",
            Self::D => "D",
            Self::DE => "DE",
            Self::E => "E",
            Self::F => "F",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim() {
            "A" => Self::A,
            "B" => Self::B,
            "BC" => Self::BC,
            "C" => Self::C,
            "CD" => Self::CD,
            "D" => Self::D,
            "DE" => Self::DE,
            "E" => Self::E,
            "F" => Self::F,
            _ => Self::Default,
        }
    }

    pub fn usgs_param(self) -> Option<&'static str> {
        match self {
            Self::F => None,
            other => Some(other.id()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WindExposure {
    #[default]
    B,
    C,
    D,
}

impl WindExposure {
    pub fn id(self) -> &'static str {
        match self {
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim().to_uppercase().as_str() {
            "C" => Self::C,
            "D" => Self::D,
            _ => Self::B,
        }
    }
}

/// USGS ASCE 7-22 scalars frozen onto the criteria node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeismicSnapshot {
    pub ss: f64,
    pub s1: f64,
    pub sds: f64,
    pub sd1: f64,
    pub sms: f64,
    pub sm1: f64,
    pub sdc: String,
    pub pgam: f64,
    pub tl: f64,
    pub ts: f64,
    pub t0: f64,
    pub request_url: String,
    pub response_date: String,
    /// What was typed (or, in ASCE 7-16, mapped) when the values above are to
    /// be worked in the adopted edition. Read through [`DesignCriteria::motion`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typed: Option<crate::seismic_motion::TypedMotion>,
}

/// Location and classification for the project site (no hazard numbers).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiteCriteria {
    pub address: String,
    pub matched_address: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub risk_category: RiskCategory,
    pub site_class: SiteClass,
    /// Ground elevation above sea level, ft (wind Ke, ASCE 26.9).
    #[serde(default)]
    pub elevation_ft: Option<f64>,
}

impl Default for SiteCriteria {
    fn default() -> Self {
        Self {
            address: String::new(),
            matched_address: String::new(),
            latitude: None,
            longitude: None,
            risk_category: RiskCategory::II,
            site_class: SiteClass::Default,
            elevation_ft: None,
        }
    }
}

/// Site wind speed and exposure (ASCE 7-22 Ch. 26 inputs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindSiteCriteria {
    pub wind_speed_mph: f64,
    pub wind_exposure: WindExposure,
    /// Topographic factor Kzt (Eq. 26.8-1); 1.0 on flat sites.
    #[serde(default = "one")]
    pub kzt: f64,
}

fn one() -> f64 {
    1.0
}

impl Default for WindSiteCriteria {
    fn default() -> Self {
        Self {
            wind_speed_mph: 115.0,
            wind_exposure: WindExposure::B,
            kzt: 1.0,
        }
    }
}

/// Building wind inputs live with the wind sheet.
pub use crate::wind_building::WindBuildingCriteria;

/// Ground snow and flat-roof factors (ASCE 7-22 Ch. 7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnowCriteria {
    pub ground_snow_psf: f64,
    pub snow_ce: f64,
    pub snow_ct: f64,
    /// Snow importance Is. Only ASCE 7-16 has it; 7-22 ignores it.
    pub snow_is: f64,
    /// Override for flat-roof snow; when set, marked entered on the sheet.
    pub flat_roof_snow_psf: Option<f64>,
    /// Winter wind parameter W2 (ASCE 7-22 Fig. 7.6-1), for drifts.
    #[serde(default)]
    pub winter_wind_w2: Option<f64>,
}

impl Default for SnowCriteria {
    fn default() -> Self {
        Self {
            ground_snow_psf: 0.0,
            snow_ce: 1.0,
            snow_ct: 1.0,
            snow_is: RiskCategory::II.snow_importance(),
            flat_roof_snow_psf: None,
            winter_wind_w2: None,
        }
    }
}


/// Occupancy row from ASCE 7-22 Table 4.3-1 used by this office.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveLoadOccupancy {
    AtticNoStorage,
    AtticWithStorage,
    Sleeping,
    DwellingOther,
    OrdinaryRoof,
    DwellingStairs,
    PassengerGarage,
    Deck,
    /// Walls and other surfaces that carry no floor or roof live load.
    NoLive,
}

impl LiveLoadOccupancy {
    pub const ALL: [LiveLoadOccupancy; 9] = [
        Self::AtticNoStorage,
        Self::AtticWithStorage,
        Self::Sleeping,
        Self::DwellingOther,
        Self::OrdinaryRoof,
        Self::DwellingStairs,
        Self::PassengerGarage,
        Self::Deck,
        Self::NoLive,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::AtticNoStorage => "attic_no_storage",
            Self::AtticWithStorage => "attic_with_storage",
            Self::Sleeping => "sleeping",
            Self::DwellingOther => "dwelling_other",
            Self::OrdinaryRoof => "ordinary_roof",
            Self::DwellingStairs => "dwelling_stairs",
            Self::PassengerGarage => "passenger_garage",
            Self::Deck => "deck",
            Self::NoLive => "no_live",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "attic_no_storage" => Self::AtticNoStorage,
            "attic_with_storage" => Self::AtticWithStorage,
            "sleeping" => Self::Sleeping,
            "ordinary_roof" => Self::OrdinaryRoof,
            "dwelling_stairs" => Self::DwellingStairs,
            "passenger_garage" => Self::PassengerGarage,
            "deck" => Self::Deck,
            "no_live" => Self::NoLive,
            _ => Self::DwellingOther,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AtticNoStorage => "Uninhabitable attic, no storage",
            Self::AtticWithStorage => "Uninhabitable attic, with storage",
            Self::Sleeping => "Habitable attic and sleeping areas",
            Self::DwellingOther => "Other dwelling areas except stairs",
            Self::OrdinaryRoof => "Ordinary flat, pitched, and curved roofs",
            Self::DwellingStairs => "Stairs, one- and two-family dwellings",
            Self::PassengerGarage => "Passenger vehicle garages",
            Self::Deck => "Balconies and decks",
            Self::NoLive => "No live load (walls)",
        }
    }

    /// Uniform Lo from Table 4.3-1. Deck uses the served surface instead.
    pub fn table_live_psf(self) -> Option<f64> {
        match self {
            Self::AtticNoStorage => Some(10.0),
            Self::AtticWithStorage => Some(20.0),
            Self::Sleeping => Some(30.0),
            Self::DwellingOther => Some(40.0),
            Self::OrdinaryRoof => Some(20.0),
            Self::DwellingStairs => Some(40.0),
            Self::PassengerGarage => Some(40.0),
            Self::Deck => None,
            Self::NoLive => Some(0.0),
        }
    }

    /// Its row of Table 4.3-1 in the code library.
    pub fn table_row(self) -> Option<&'static str> {
        match self {
            Self::AtticNoStorage => Some("dwelling_uninhabitable_attic_no_storage"),
            Self::AtticWithStorage => Some("dwelling_uninhabitable_attic_storage"),
            Self::Sleeping => Some("dwelling_habitable_attic_sleeping"),
            Self::DwellingOther => Some("dwelling_other"),
            Self::OrdinaryRoof => Some("roof_ordinary"),
            Self::DwellingStairs => Some("dwelling_stairs"),
            Self::PassengerGarage => Some("passenger_garage"),
            Self::Deck | Self::NoLive => None,
        }
    }

    pub fn concentrated_note(self) -> Option<&'static str> {
        match self {
            Self::DwellingStairs => Some("300 lb concentrated"),
            Self::PassengerGarage => Some("concentrated load per Table 4.3-1"),
            _ => None,
        }
    }
}

/// A load category on a criteria surface: the dead and live that help
/// determine the forces. `Wall` here is the exterior-wall load, not the
/// wall system (`ses_building::Thing::Wall`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceKind {
    Roof,
    Floor,
    #[default]
    Deck,
    Garage,
    Stairs,
    Attic,
    Other,
    Wall,
}

impl SurfaceKind {
    pub const ALL: [SurfaceKind; 8] = [
        Self::Roof,
        Self::Floor,
        Self::Deck,
        Self::Wall,
        Self::Garage,
        Self::Stairs,
        Self::Attic,
        Self::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Roof => "Roof",
            Self::Floor => "Floor",
            Self::Deck => "Deck / balcony",
            Self::Garage => "Garage",
            Self::Stairs => "Stairs",
            Self::Attic => "Attic",
            Self::Other => "Other",
            Self::Wall => "Wall",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Roof => "roof",
            Self::Floor => "floor",
            Self::Deck => "deck",
            Self::Garage => "garage",
            Self::Stairs => "stairs",
            Self::Attic => "attic",
            Self::Other => "other",
            Self::Wall => "wall",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "roof" => Self::Roof,
            "floor" => Self::Floor,
            "garage" => Self::Garage,
            "stairs" => Self::Stairs,
            "attic" => Self::Attic,
            "other" => Self::Other,
            "wall" => Self::Wall,
            _ => Self::Deck,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildingSurface {
    /// Stable id within a criteria revision (used by decks that serve another surface).
    pub id: String,
    pub name: String,
    pub kind: SurfaceKind,
    pub dead_psf: f64,
    pub occupancy: LiveLoadOccupancy,
    pub live_override_psf: Option<f64>,
    /// For a deck: id of the surface it serves.
    pub serves: Option<String>,
    /// Loads besides dead and live (snow, ice, rain, wind, seismic…).
    /// `None` means the defaults for the surface kind
    /// ([`crate::loads::default_loads`]); an empty list means none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loads: Option<Vec<crate::loads::SurfaceLoad>>,
}

impl BuildingSurface {
    pub fn resolved_live_psf(&self, surfaces: &[BuildingSurface]) -> f64 {
        if let Some(v) = self.live_override_psf {
            return v;
        }
        if self.occupancy == LiveLoadOccupancy::Deck {
            let served = self
                .serves
                .as_ref()
                .and_then(|id| surfaces.iter().find(|s| &s.id == id))
                .map(|s| s.resolved_live_psf(surfaces))
                .unwrap_or(40.0);
            return (1.5 * served).min(100.0);
        }
        self.occupancy.table_live_psf().unwrap_or(40.0)
    }

    pub fn live_is_entered(&self) -> bool {
        self.live_override_psf.is_some()
    }

    /// The extra loads this surface carries (its own list, or the kind's
    /// defaults when it never chose).
    pub fn extra_loads(&self) -> Vec<crate::loads::SurfaceLoad> {
        self.loads
            .clone()
            .unwrap_or_else(|| crate::loads::default_loads(self.kind))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignCriteria {
    /// Revision number on the criteria node; 0 means none saved yet.
    pub revision: u32,
    #[serde(default)]
    pub code: BuildingCode,
    pub site: SiteCriteria,
    #[serde(default)]
    pub seismic: Option<SeismicSnapshot>,
    #[serde(default)]
    pub wind_site: WindSiteCriteria,
    #[serde(default)]
    pub wind_building: WindBuildingCriteria,
    #[serde(default)]
    pub snow: SnowCriteria,
    #[serde(default)]
    pub surfaces: Vec<BuildingSurface>,
    /// Roofs typed on the roof snow sheet (ADR 0073), each its own node.
    #[serde(default)]
    pub roofs: Vec<crate::roof_snow::SnowRoof>,
    /// What the office starts projects with, as it was when this one was
    /// made (ADR 0218). Read with the criteria, never saved with them.
    #[serde(default)]
    pub office: crate::office::OfficeDefaults,
    /// Materials every calculator can link to.
    #[serde(default)]
    pub materials: crate::loads::MaterialCriteria,
    /// What a new sheet of the project starts with (ADR 0219).
    #[serde(default)]
    pub sheet_starts: ses_wood::SheetStarts,
    /// The code edition the project is designed under.
    #[serde(default)]
    pub adoption: crate::frame::Adoption,
    #[serde(default)]
    pub soil: crate::soil::SoilCriteria,
    #[serde(default)]
    pub rain_ice: crate::soil::RainIceCriteria,
    /// Blocks and roofs (stored as part nodes, like surfaces).
    #[serde(default)]
    pub building: crate::geometry::BuildingGeometry,
    /// System, procedure and weight sources for the seismic building sheet.
    #[serde(default)]
    pub seismic_building: crate::seismic_building::SeismicBuildingCriteria,
    /// Project-wide building criteria (ADR 0047): diaphragms, system,
    /// stories, occupancy, framing. Picks are stored as edges.
    #[serde(default)]
    pub building_criteria: crate::building_criteria::BuildingCriteria,
}

impl Default for DesignCriteria {
    fn default() -> Self {
        Self {
            revision: 0,
            code: BuildingCode::Ibc,
            site: SiteCriteria::default(),
            seismic: None,
            wind_site: WindSiteCriteria::default(),
            wind_building: WindBuildingCriteria::default(),
            snow: SnowCriteria::default(),
            surfaces: Vec::new(),
            roofs: Vec::new(),
            office: Default::default(),
            materials: crate::loads::MaterialCriteria::default(),
            sheet_starts: Default::default(),
            adoption: crate::frame::Adoption::default(),
            soil: crate::soil::SoilCriteria::default(),
            rain_ice: crate::soil::RainIceCriteria::default(),
            building: crate::geometry::BuildingGeometry::default(),
            seismic_building: Default::default(),
            building_criteria: Default::default(),
        }
    }
}

impl DesignCriteria {
    /// The adopted code frame over the shipped library.
    pub fn frame(&self) -> crate::frame::Frame<'static> {
        crate::frame::Frame::for_site(self.adoption.base(), &self.site)
    }

    /// The adopted ASCE 7 edition's key (`asce-7-22`), the edition every
    /// calculator's load combinations come from.
    pub fn asce7_key(&self) -> String {
        self.frame()
            .edition("ASCE 7")
            .map(|e| e.key.clone())
            .unwrap_or_else(|| ses_codes::combos::DEFAULT_ASCE7.to_string())
    }

    /// Flat-roof snow in the adopted edition (see [`crate::sheet::flat_roof`]).
    pub fn flat_roof_psf(&self) -> f64 {
        crate::sheet::flat_roof(self, &self.frame()).governing
    }

    /// Defaults with the residential surfaces. Only for a brand-new
    /// project: on an existing one use [`Self::use_residential_surfaces`],
    /// which leaves site, seismic, wind and snow alone.
    pub fn residential_preset() -> Self {
        let mut c = Self::default();
        c.use_residential_surfaces();
        c
    }

    /// Replace the building surfaces with the residential set. Nothing
    /// else changes. (The Building loads button used to replace the whole
    /// criteria with [`Self::residential_preset`], which wiped Site,
    /// Seismic and Snow; found in a real ledger on 2026-12-04.)
    pub fn use_residential_surfaces(&mut self) {
        let d = self.sheet_starts.clone();
        // 0 until it is typed, unless the office has said what is usual.
        let surface = |id: &str, name: &str, kind, occupancy, serves: Option<&str>, dead: Option<f64>| BuildingSurface {
            id: id.into(),
            name: name.into(),
            kind,
            dead_psf: dead.unwrap_or(0.0),
            occupancy,
            live_override_psf: None,
            serves: serves.map(str::to_string),
            loads: None,
        };
        self.surfaces = vec![
            surface("roof", "Roof", SurfaceKind::Roof, LiveLoadOccupancy::OrdinaryRoof, None, d.roof_dead_psf),
            surface("main", "Main floor", SurfaceKind::Floor, LiveLoadOccupancy::DwellingOther, None, d.floor_dead_psf),
            surface("sleep", "Sleeping", SurfaceKind::Floor, LiveLoadOccupancy::Sleeping, None, d.floor_dead_psf),
            surface("deck", "Deck", SurfaceKind::Deck, LiveLoadOccupancy::Deck, Some("main"), d.deck_dead_psf),
            surface("wall", "Exterior wall", SurfaceKind::Wall, LiveLoadOccupancy::NoLive, None, d.wall_dead_psf),
        ];
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceLine {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub dead_psf: f64,
    pub live_psf: f64,
    pub occupancy_label: String,
    pub live_source: String,
    pub concentrated_note: Option<String>,
    /// The largest gravity total on the surface, allowable stress (2.4.1).
    /// `None` on a wall, whose loads act across it.
    #[serde(default)]
    pub asd: Option<SurfaceTotal>,
    /// The same at strength (2.3.1).
    #[serde(default)]
    pub strength: Option<SurfaceTotal>,
    /// Each extra load with its value and where it came from.
    #[serde(default)]
    pub loads: Vec<crate::loads::LoadLine>,
}

/// A surface's loads added by the combination that gives the most. Snow under
/// ASCE 7-22 is strength level and roof live load is not, so the two are
/// compared here and never as they stand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfaceTotal {
    /// `D + 0.7S`, the terms that carry a load here.
    pub name: String,
    /// `15 + 0.7 × 53.76`.
    pub subst: String,
    pub psf: f64,
    /// `ASCE 7-22 2.4.1 (3 S)`.
    pub cite: String,
}

fn surface_total(key: &str, set: ses_codes::combos::Set, g: &ses_codes::combos::Loads) -> Option<SurfaceTotal> {
    let c = ses_codes::combos::governing(key, set, g).ok()?;
    let (mut name, mut subst) = (Vec::new(), Vec::new());
    for (f, sym, v) in [(c.d, "D", g.d), (c.l, "L", g.l), (c.lr, "Lr", g.lr), (c.s, "S", g.s), (c.r, "R", g.r)] {
        if f == 0.0 || (v == 0.0 && sym != "D") {
            continue;
        }
        let (n, v) = (ses_calc::page_sheet::fmt_num(f), ses_calc::page_sheet::fmt_num(v));
        name.push(if f == 1.0 { sym.to_string() } else { format!("{n}{sym}") });
        subst.push(if f == 1.0 { v } else { format!("{n} × {v}") });
    }
    Some(SurfaceTotal { name: name.join(" + "), subst: subst.join(" + "), psf: c.apply(g), cite: c.cite })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiteSheet {
    pub risk_category: String,
    pub site_class: String,
    pub address: String,
    pub matched_address: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub assumptions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeismicSheet {
    pub seismic: Option<SeismicSnapshot>,
    pub site_class: String,
    pub risk_category: String,
    pub assumptions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnowSheet {
    pub ground_snow_psf: f64,
    pub snow_ce: f64,
    pub snow_ct: f64,
    pub snow_is: f64,
    pub flat_roof_psf: f64,
    pub flat_roof_source: String,
    /// The sheet's cited lines.
    #[serde(default)]
    pub lines: Vec<crate::sheet::SheetLine>,
    /// Sloped roof snow ps of every roof: the sheet's headline.
    #[serde(default)]
    pub roofs: Vec<crate::roof_snow::RoofPs>,
    /// One pod per roof (balanced, unbalanced, parapet drift) and per
    /// roof step (drifts, sliding snow).
    #[serde(default)]
    pub pods: Vec<crate::sheet::SheetPod>,
    /// Sections with the snow drawn at its depth.
    #[serde(default)]
    pub views: Vec<ses_calc::sketch::View>,
    pub assumptions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindSiteSheet {
    pub wind_speed_mph: f64,
    pub wind_exposure: String,
    pub assumptions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildingLoadsSheet {
    pub surfaces: Vec<SurfaceLine>,
    pub flat_roof_psf: f64,
    pub assumptions: Vec<String>,
}

/// Combined sheet kept for history / older callers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignCriteriaResult {
    pub risk_category: String,
    pub site_class: String,
    pub address: String,
    pub matched_address: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub seismic: Option<SeismicSnapshot>,
    pub wind_speed_mph: f64,
    pub wind_exposure: String,
    pub ground_snow_psf: f64,
    pub snow_ce: f64,
    pub snow_ct: f64,
    pub snow_is: f64,
    pub flat_roof_psf: f64,
    pub flat_roof_source: String,
    pub surfaces: Vec<SurfaceLine>,
    pub assumptions: Vec<String>,
}

pub fn validate_site(site: &SiteCriteria) -> Result<(), CalcError> {
    let _ = site;
    Ok(())
}

pub fn validate_seismic(site: &SiteCriteria, seismic: &Option<SeismicSnapshot>) -> Result<(), CalcError> {
    if site.site_class == SiteClass::F && seismic.is_some() {
        return Err(CalcError::Invalid(
            "Site Class F cannot use USGS design values; enter a geotech report".into(),
        ));
    }
    Ok(())
}

pub fn validate_wind_site(wind: &WindSiteCriteria) -> Result<(), CalcError> {
    if !wind.wind_speed_mph.is_finite() || wind.wind_speed_mph <= 0.0 {
        return Err(CalcError::Invalid(
            "Base wind speed must be greater than zero".into(),
        ));
    }
    Ok(())
}

pub fn validate_snow(snow: &SnowCriteria) -> Result<(), CalcError> {
    for label_val in [
        ("Snow exposure factor Ce", snow.snow_ce),
        ("Snow thermal factor Ct", snow.snow_ct),
        ("Snow importance Is", snow.snow_is),
    ] {
        if !label_val.1.is_finite() || label_val.1 <= 0.0 {
            return Err(CalcError::Invalid(format!(
                "{} must be greater than zero",
                label_val.0
            )));
        }
    }
    if !snow.ground_snow_psf.is_finite() || snow.ground_snow_psf < 0.0 {
        return Err(CalcError::Invalid(
            "Ground snow must be zero or more".into(),
        ));
    }
    Ok(())
}

pub fn evaluate_site(input: &DesignCriteria) -> Result<SiteSheet, CalcError> {
    validate_site(&input.site)?;
    let site = &input.site;
    Ok(SiteSheet {
        risk_category: site.risk_category.id().to_string(),
        site_class: site.site_class.id().to_string(),
        address: site.address.clone(),
        matched_address: site.matched_address.clone(),
        latitude: site.latitude,
        longitude: site.longitude,
        assumptions: vec![
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
            "Site Class Default is the envelope of C, CD, and D (ASCE 7-22 §§11.4.2.1, 20.1), not class D.".into(),
            "Risk Category drives snow importance and seismic/wind map selection.".into(),
        ],
    })
}

pub fn evaluate_seismic(input: &DesignCriteria) -> Result<SeismicSheet, CalcError> {
    validate_seismic(&input.site, &input.seismic)?;
    Ok(SeismicSheet {
        seismic: input.motion().values,
        site_class: input.site.site_class.id().to_string(),
        risk_category: input.site.risk_category.id().to_string(),
        assumptions: vec![
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
            "Seismic multi-period values are taken from the USGS ASCE 7-22 service and frozen on save.".into(),
            "Site Class F is excluded from the USGS lookup.".into(),
        ],
    })
}

pub fn evaluate_snow(input: &DesignCriteria) -> Result<SnowSheet, CalcError> {
    evaluate_snow_in(input, &input.frame())
}

/// Roof snow in `frame`: the adopted edition decides whether Is applies and
/// where the low-slope minimum comes from (finding F1 fixed 2026-12-05).
pub fn evaluate_snow_in(input: &DesignCriteria, frame: &crate::frame::Frame) -> Result<SnowSheet, CalcError> {
    validate_snow(&input.snow)?;
    let snow = &input.snow;
    let f = crate::sheet::flat_roof(input, frame);
    let asce = frame.edition_id("ASCE 7");
    let mut assumptions = vec![
        "Design aid only. A licensed engineer must review before relying on these values.".into(),
        "Flat roof snow used for building surfaces is the larger of pf and pm (conservative for sloped roofs). Per roof, pm is a separate uniform case: drifts, sliding and unbalanced snow are added to the balanced load ps, not to pm.".into(),
        "Each roof has its own Ce, Ct and so its own pf; Cs from the curves of Fig. 7.4-1 for its Ct and surface (slippery only where unobstructed and the edition allows it).".into(),
        "Roofs are typed on this sheet or drawn in Drafting; a typed roof that follows a drawn part reads the numbers it leaves blank from the drawing.".into(),
        "Drifts on lower roofs and at parapets, unbalanced snow on hip and gable roofs, and sliding snow onto lower roofs follow the building geometry. Adjacent separate structures, roof projections other than parapets, and intersecting roofs are not covered.".into(),
    ];
    let rs = crate::roof_snow::roof_snow(input, frame);
    assumptions.extend(rs.notes.iter().cloned());
    if f.is.is_some() {
        assumptions.push(format!("{asce}: Is from Table 1.5-2 for the Risk Category unless changed."));
    } else {
        assumptions.push(format!("{asce}: no snow importance factor; ground snow is risk-targeted."));
        assumptions.push(format!("{asce}: every snow load here is strength level. It enters strength combinations at 1.0S and allowable stress combinations at 0.7S."));
    }
    Ok(SnowSheet {
        ground_snow_psf: snow.ground_snow_psf,
        snow_ce: snow.snow_ce,
        snow_ct: snow.snow_ct,
        snow_is: f.is.unwrap_or(1.0),
        flat_roof_psf: f.governing,
        flat_roof_source: if f.entered { "entered".to_string() } else { f.pf.cite.label() },
        lines: crate::sheet::roof_snow_lines(input, frame),
        roofs: rs.roofs,
        pods: rs.pods,
        views: rs.views,
        assumptions,
    })
}

pub fn evaluate_wind_site(input: &DesignCriteria) -> Result<WindSiteSheet, CalcError> {
    validate_wind_site(&input.wind_site)?;
    Ok(WindSiteSheet {
        wind_speed_mph: input.wind_site.wind_speed_mph,
        wind_exposure: input.wind_site.wind_exposure.id().to_string(),
        assumptions: vec![
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
            "Base wind speed is entered; confirm against the ASCE 7-22 wind maps for the Risk Category.".into(),
        ],
    })
}

pub fn evaluate_building_loads(input: &DesignCriteria) -> Result<BuildingLoadsSheet, CalcError> {
    let asce = input.frame().edition("ASCE 7").map(|e| e.key.clone()).unwrap_or_default();
    let _ = validate_snow(&input.snow);
    let flat = input.flat_roof_psf();
    let mut surfaces = Vec::new();
    for s in &input.surfaces {
        let live = s.resolved_live_psf(&input.surfaces);
        let live_source = if s.live_is_entered() {
            "entered".to_string()
        } else if s.occupancy == LiveLoadOccupancy::Deck {
            "Table 4.3-1 (1.5 × area served, ≤ 100 psf)".to_string()
        } else {
            "Table 4.3-1".to_string()
        };
        let loads = crate::loads::load_lines(s, input);
        let of = |t: crate::loads::LoadType| loads.iter().filter(|l| l.load == t).filter_map(|l| l.psf).sum::<f64>();
        // The live load of an ordinary roof is its roof live load Lr.
        let roof = s.occupancy == LiveLoadOccupancy::OrdinaryRoof;
        let lr = of(crate::loads::LoadType::RoofLive);
        let g = ses_codes::combos::Loads {
            d: s.dead_psf,
            l: if roof { 0.0 } else { live },
            lr: if roof { lr.max(live) } else { lr },
            s: of(crate::loads::LoadType::Snow),
            r: of(crate::loads::LoadType::Rain),
            ..Default::default()
        };
        let total = |set| (s.kind != SurfaceKind::Wall).then(|| surface_total(&asce, set, &g)).flatten();
        let (asd, strength) = (total(ses_codes::combos::Set::Asd), total(ses_codes::combos::Set::Strength));
        surfaces.push(SurfaceLine {
            id: s.id.clone(),
            name: s.name.clone(),
            kind: s.kind.id().to_string(),
            dead_psf: s.dead_psf,
            live_psf: live,
            occupancy_label: s.occupancy.label().to_string(),
            live_source,
            concentrated_note: s.occupancy.concentrated_note().map(str::to_string),
            asd,
            strength,
            loads,
        });
    }
    Ok(BuildingLoadsSheet {
        surfaces,
        flat_roof_psf: flat,
        assumptions: vec![
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
            "Live-load reduction (§4.7 / §4.8.2) is not applied.".into(),
            "Deck live load follows Table 4.3-1 (1.5 × area served, not over 100 psf).".into(),
            "Roof live load Lr is 20 psf (Table 4.3-1, ordinary roofs) unless entered; reduction (§4.8.2) is not applied.".into(),
            "Wall seismic is the out-of-plane force of §12.11.1, 0.4 SDS Ie times the wall weight, at least 0.1 times it.".into(),
            "Ice, rain and wind pressures are entered by the engineer.".into(),
            "Totals add gravity loads (D, L, Lr, S, R) by the basic combinations 2.3.1 and 2.4.1. Ice, wind and seismic are left to the member sheets, as are drift, unbalanced and sliding snow.".into(),
            "Dead load is on the horizontal projection. Enter a sloped roof's weight that way.".into(),
        ],
    })
}

/// Full combined evaluation. Used for history display; save uses per-slice validation.
pub fn evaluate_design_criteria(input: &DesignCriteria) -> Result<DesignCriteriaResult, CalcError> {
    let site = evaluate_site(input)?;
    let seismic = evaluate_seismic(input)?;
    let wind = evaluate_wind_site(input)?;
    let snow = evaluate_snow(input)?;
    let loads = evaluate_building_loads(input)?;
    let mut assumptions = site.assumptions.clone();
    assumptions.extend(seismic.assumptions.iter().cloned());
    assumptions.extend(wind.assumptions.iter().cloned());
    assumptions.extend(snow.assumptions.iter().cloned());
    assumptions.extend(loads.assumptions.iter().cloned());
    assumptions.sort();
    assumptions.dedup();
    Ok(DesignCriteriaResult {
        risk_category: site.risk_category,
        site_class: site.site_class,
        address: site.address,
        matched_address: site.matched_address,
        latitude: site.latitude,
        longitude: site.longitude,
        seismic: seismic.seismic,
        wind_speed_mph: wind.wind_speed_mph,
        wind_exposure: wind.wind_exposure,
        ground_snow_psf: snow.ground_snow_psf,
        snow_ce: snow.snow_ce,
        snow_ct: snow.snow_ct,
        snow_is: snow.snow_is,
        flat_roof_psf: snow.flat_roof_psf,
        flat_roof_source: snow.flat_roof_source,
        surfaces: loads.surfaces,
        assumptions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_roof_applies_the_low_slope_minimum() {
        // ASCE 7-22 §7.3.3 (library, still '?'): pm = min(pg, pm,max),
        // pm,max = 30 psf for Risk Category II. It governs over 0.7 pg.
        let mut c = DesignCriteria::default();
        c.snow.ground_snow_psf = 30.0;
        assert!((c.flat_roof_psf() - 30.0).abs() < 1e-9);
        c.snow.ground_snow_psf = 50.0;
        assert!((c.flat_roof_psf() - 35.0).abs() < 1e-9, "0.7 x 50 over pm 30");
        // ASCE 7-16 §7.3.4: pm = Is pg up to 20 psf, then 20 Is.
        c.adoption = crate::frame::Adoption::Ibc2021;
        c.snow.ground_snow_psf = 30.0;
        assert!((c.flat_roof_psf() - 21.0).abs() < 1e-9);
        c.snow.ground_snow_psf = 10.0;
        assert!((c.flat_roof_psf() - 10.0).abs() < 1e-9);
    }

    #[test]
    fn deck_is_one_point_five_times_served() {
        let c = DesignCriteria::residential_preset();
        let deck = c.surfaces.iter().find(|s| s.id == "deck").unwrap();
        assert!((deck.resolved_live_psf(&c.surfaces) - 60.0).abs() < 1e-9);
    }

    #[test]
    fn evaluate_writes_a_sheet() {
        let mut c = DesignCriteria::residential_preset();
        c.snow.ground_snow_psf = 40.0;
        let r = evaluate_design_criteria(&c).unwrap();
        assert_eq!(r.surfaces.len(), 5, "roof, two floors, deck, exterior wall");
        assert!(r.flat_roof_psf > 0.0);
        let roof = r.surfaces.iter().find(|s| s.id == "roof").unwrap();
        // Strength-level snow 28 (pm 30 governs) beats Lr 20 only after the
        // factors: 0.7 × 30 = 21.
        assert_eq!(r.flat_roof_psf, 30.0);
        let asd = roof.asd.as_ref().unwrap();
        assert_eq!((asd.name.as_str(), asd.psf), ("D + 0.7S", roof.dead_psf + 21.0));
        assert_eq!(asd.cite, "ASCE 7-22 2.4.1 (3 S)");
        // 1.2D + 1.6Lr = +32 beats 1.2D + S = +30.
        assert_eq!(roof.strength.as_ref().unwrap().name, "1.2D + 1.6Lr");
        assert!(r.surfaces.iter().find(|s| s.kind == "wall").unwrap().asd.is_none());
    }

    #[test]
    fn site_save_does_not_require_wind() {
        let mut c = DesignCriteria::default();
        c.wind_site.wind_speed_mph = 0.0;
        assert!(evaluate_site(&c).is_ok());
        assert!(validate_wind_site(&c.wind_site).is_err());
    }
}
