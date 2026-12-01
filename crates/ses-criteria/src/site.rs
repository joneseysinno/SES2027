//! Project design criteria: site, seismic, wind, snow, and building live loads.
//!
//! Pure types and sheet math. The analysis suite stores these as graph nodes
//! and passes a [`DesignCriteria`] value into every calculator.

use serde::{Deserialize, Serialize};
use ses_check::CalcError;

/// Legacy single-sheet id; routes redirect to [`SITE_ID`].
pub const ID: &str = "design_criteria";
pub const VERSION: u32 = 2;

pub const SITE_ID: &str = "site_criteria";
pub const SEISMIC_ID: &str = "seismic_criteria";
pub const SNOW_ID: &str = "snow_criteria";
pub const WIND_SITE_ID: &str = "wind_site_criteria";
pub const WIND_BUILDING_ID: &str = "wind_building_criteria";
pub const BUILDING_LOADS_ID: &str = "building_loads";

/// Every design-criteria calculator id (ribbon / tree leaves).
pub const CRITERIA_SHEET_IDS: &[&str] = &[
    SITE_ID,
    SEISMIC_ID,
    SNOW_ID,
    WIND_SITE_ID,
    WIND_BUILDING_ID,
    BUILDING_LOADS_ID,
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
        }
    }
}

/// Site wind speed and exposure (ASCE 7-22 Ch. 26 inputs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindSiteCriteria {
    pub wind_speed_mph: f64,
    pub wind_exposure: WindExposure,
}

impl Default for WindSiteCriteria {
    fn default() -> Self {
        Self {
            wind_speed_mph: 115.0,
            wind_exposure: WindExposure::B,
        }
    }
}

/// Building wind directional-procedure inputs (ASCE 7-22 Ch. 27). Stub for now.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WindBuildingCriteria {}

/// Ground snow and flat-roof factors (ASCE 7-22 Ch. 7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnowCriteria {
    pub ground_snow_psf: f64,
    pub snow_ce: f64,
    pub snow_ct: f64,
    pub snow_is: f64,
    /// Override for flat-roof snow; when set, marked entered on the sheet.
    pub flat_roof_snow_psf: Option<f64>,
}

impl Default for SnowCriteria {
    fn default() -> Self {
        Self {
            ground_snow_psf: 0.0,
            snow_ce: 1.0,
            snow_ct: 1.0,
            snow_is: RiskCategory::II.snow_importance(),
            flat_roof_snow_psf: None,
        }
    }
}

impl SnowCriteria {
    /// Flat-roof snow before the engineer override: 0.7 Ce Ct Is pg, then §7.3 minimum.
    pub fn computed_flat_roof_psf(&self) -> f64 {
        let formula = 0.7 * self.snow_ce * self.snow_ct * self.snow_is * self.ground_snow_psf;
        let minimum = if self.ground_snow_psf <= 20.0 {
            self.snow_is * self.ground_snow_psf
        } else {
            self.snow_is * 20.0
        };
        formula.max(minimum)
    }

    pub fn flat_roof_psf(&self) -> f64 {
        self.flat_roof_snow_psf
            .unwrap_or_else(|| self.computed_flat_roof_psf())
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
}

impl LiveLoadOccupancy {
    pub const ALL: [LiveLoadOccupancy; 8] = [
        Self::AtticNoStorage,
        Self::AtticWithStorage,
        Self::Sleeping,
        Self::DwellingOther,
        Self::OrdinaryRoof,
        Self::DwellingStairs,
        Self::PassengerGarage,
        Self::Deck,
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
}

impl SurfaceKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Roof => "roof",
            Self::Floor => "floor",
            Self::Deck => "deck",
            Self::Garage => "garage",
            Self::Stairs => "stairs",
            Self::Attic => "attic",
            Self::Other => "other",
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
        }
    }
}

impl DesignCriteria {
    pub fn residential_preset() -> Self {
        let mut c = Self::default();
        c.surfaces = vec![
            BuildingSurface {
                id: "roof".into(),
                name: "Roof".into(),
                kind: SurfaceKind::Roof,
                dead_psf: 0.0,
                occupancy: LiveLoadOccupancy::OrdinaryRoof,
                live_override_psf: None,
                serves: None,
            },
            BuildingSurface {
                id: "main".into(),
                name: "Main floor".into(),
                kind: SurfaceKind::Floor,
                dead_psf: 0.0,
                occupancy: LiveLoadOccupancy::DwellingOther,
                live_override_psf: None,
                serves: None,
            },
            BuildingSurface {
                id: "sleep".into(),
                name: "Sleeping".into(),
                kind: SurfaceKind::Floor,
                dead_psf: 0.0,
                occupancy: LiveLoadOccupancy::Sleeping,
                live_override_psf: None,
                serves: None,
            },
            BuildingSurface {
                id: "deck".into(),
                name: "Deck".into(),
                kind: SurfaceKind::Deck,
                dead_psf: 0.0,
                occupancy: LiveLoadOccupancy::Deck,
                live_override_psf: None,
                serves: Some("main".into()),
            },
        ];
        c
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
    pub governing_roof_psf: Option<f64>,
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
        seismic: input.seismic.clone(),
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
    validate_snow(&input.snow)?;
    let snow = &input.snow;
    let flat = snow.flat_roof_psf();
    let flat_source = if snow.flat_roof_snow_psf.is_some() {
        "entered"
    } else {
        "ASCE 7-22 §7.3"
    };
    Ok(SnowSheet {
        ground_snow_psf: snow.ground_snow_psf,
        snow_ce: snow.snow_ce,
        snow_ct: snow.snow_ct,
        snow_is: snow.snow_is,
        flat_roof_psf: flat,
        flat_roof_source: flat_source.to_string(),
        assumptions: vec![
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
            "Snow drift, unbalanced snow, and sliding snow are not included.".into(),
            "Is defaults from Risk Category (Table 1.5-2) when not overridden.".into(),
        ],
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
    let _ = validate_snow(&input.snow);
    let flat = input.snow.flat_roof_psf();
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
        let governing = if s.occupancy == LiveLoadOccupancy::OrdinaryRoof {
            Some(flat.max(live))
        } else {
            None
        };
        surfaces.push(SurfaceLine {
            id: s.id.clone(),
            name: s.name.clone(),
            kind: s.kind.id().to_string(),
            dead_psf: s.dead_psf,
            live_psf: live,
            occupancy_label: s.occupancy.label().to_string(),
            live_source,
            concentrated_note: s.occupancy.concentrated_note().map(str::to_string),
            governing_roof_psf: governing,
        });
    }
    Ok(BuildingLoadsSheet {
        surfaces,
        flat_roof_psf: flat,
        assumptions: vec![
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
            "Live-load reduction (§4.7 / §4.8.2) is not applied.".into(),
            "Deck live load follows Table 4.3-1 (1.5 × area served, not over 100 psf).".into(),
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
    fn flat_roof_applies_section_7_3_minimum() {
        let mut c = DesignCriteria::default();
        c.snow.ground_snow_psf = 30.0;
        c.snow.snow_is = 1.0;
        assert!((c.snow.flat_roof_psf() - 21.0).abs() < 1e-9);
        c.snow.ground_snow_psf = 10.0;
        assert!((c.snow.flat_roof_psf() - 10.0).abs() < 1e-9);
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
        assert_eq!(r.surfaces.len(), 4);
        assert!(r.flat_roof_psf > 0.0);
        let roof = r.surfaces.iter().find(|s| s.id == "roof").unwrap();
        assert_eq!(roof.governing_roof_psf, Some(r.flat_roof_psf.max(20.0)));
    }

    #[test]
    fn site_save_does_not_require_wind() {
        let mut c = DesignCriteria::default();
        c.wind_site.wind_speed_mph = 0.0;
        assert!(evaluate_site(&c).is_ok());
        assert!(validate_wind_site(&c.wind_site).is_err());
    }
}
