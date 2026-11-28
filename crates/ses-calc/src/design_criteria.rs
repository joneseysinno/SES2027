//! Project design criteria: site (seismic, wind, snow) and building live loads.
//!
//! Pure types and sheet math. The analysis suite stores these as graph nodes
//! and passes a [`DesignCriteria`] value into every calculator.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{CalcError, Calculator};

pub const ID: &str = "design_criteria";
pub const VERSION: u32 = 1;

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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiteCriteria {
    pub address: String,
    pub matched_address: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub risk_category: RiskCategory,
    pub site_class: SiteClass,
    pub seismic: Option<SeismicSnapshot>,
    pub wind_speed_mph: f64,
    pub wind_exposure: WindExposure,
    pub ground_snow_psf: f64,
    pub snow_ce: f64,
    pub snow_ct: f64,
    pub snow_is: f64,
    /// Override for flat-roof snow; when set, marked entered on the sheet.
    pub flat_roof_snow_psf: Option<f64>,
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
            seismic: None,
            wind_speed_mph: 115.0,
            wind_exposure: WindExposure::B,
            ground_snow_psf: 0.0,
            snow_ce: 1.0,
            snow_ct: 1.0,
            snow_is: RiskCategory::II.snow_importance(),
            flat_roof_snow_psf: None,
        }
    }
}

impl SiteCriteria {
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
    pub site: SiteCriteria,
    pub surfaces: Vec<BuildingSurface>,
}

impl Default for DesignCriteria {
    fn default() -> Self {
        Self {
            revision: 0,
            site: SiteCriteria::default(),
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

pub fn evaluate_design_criteria(input: &DesignCriteria) -> Result<DesignCriteriaResult, CalcError> {
    let site = &input.site;
    if !site.wind_speed_mph.is_finite() || site.wind_speed_mph <= 0.0 {
        return Err(CalcError::Invalid(
            "Base wind speed must be greater than zero".into(),
        ));
    }
    for label_val in [
        ("Snow exposure factor Ce", site.snow_ce),
        ("Snow thermal factor Ct", site.snow_ct),
        ("Snow importance Is", site.snow_is),
    ] {
        if !label_val.1.is_finite() || label_val.1 <= 0.0 {
            return Err(CalcError::Invalid(format!(
                "{} must be greater than zero",
                label_val.0
            )));
        }
    }
    if !site.ground_snow_psf.is_finite() || site.ground_snow_psf < 0.0 {
        return Err(CalcError::Invalid(
            "Ground snow must be zero or more".into(),
        ));
    }
    if site.site_class == SiteClass::F && site.seismic.is_some() {
        return Err(CalcError::Invalid(
            "Site Class F cannot use USGS design values; enter a geotech report".into(),
        ));
    }

    let flat = site.flat_roof_psf();
    let flat_source = if site.flat_roof_snow_psf.is_some() {
        "entered"
    } else {
        "ASCE 7-22 §7.3"
    };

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

    Ok(DesignCriteriaResult {
        risk_category: site.risk_category.id().to_string(),
        site_class: site.site_class.id().to_string(),
        address: site.address.clone(),
        matched_address: site.matched_address.clone(),
        latitude: site.latitude,
        longitude: site.longitude,
        seismic: site.seismic.clone(),
        wind_speed_mph: site.wind_speed_mph,
        wind_exposure: site.wind_exposure.id().to_string(),
        ground_snow_psf: site.ground_snow_psf,
        snow_ce: site.snow_ce,
        snow_ct: site.snow_ct,
        snow_is: site.snow_is,
        flat_roof_psf: flat,
        flat_roof_source: flat_source.to_string(),
        surfaces,
        assumptions: vec![
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
            "Seismic multi-period values are taken from the USGS ASCE 7-22 service and frozen on save.".into(),
            "Site Class Default is the envelope of C, CD, and D (ASCE 7-22 §§11.4.2.1, 20.1), not class D.".into(),
            "Site Class F is excluded from the USGS lookup.".into(),
            "Base wind speed is entered; confirm against the ASCE 7-22 wind maps for the Risk Category.".into(),
            "Snow drift, unbalanced snow, and sliding snow are not included.".into(),
            "Live-load reduction (§4.7 / §4.8.2) is not applied.".into(),
            "Deck live load follows Table 4.3-1 (1.5 × area served, not over 100 psf).".into(),
        ],
    })
}

pub struct DesignCriteriaCalc;

impl Calculator for DesignCriteriaCalc {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Design criteria"
    }

    fn description(&self) -> &'static str {
        "Site seismic, wind, and snow, plus building live loads from ASCE 7-22 Chapter 4."
    }

    fn version(&self) -> u32 {
        VERSION
    }

    fn evaluate(&self, input: &Value, _criteria: &DesignCriteria) -> Result<Value, CalcError> {
        let parsed: DesignCriteria = serde_json::from_value(input.clone())
            .map_err(|e| CalcError::Invalid(format!("inputs could not be read: {e}")))?;
        let result = evaluate_design_criteria(&parsed)?;
        serde_json::to_value(result).map_err(|e| CalcError::Invalid(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_roof_applies_section_7_3_minimum() {
        let mut c = DesignCriteria::default();
        c.site.ground_snow_psf = 30.0;
        c.site.snow_is = 1.0;
        // formula 0.7*30 = 21, minimum Is*20 = 20 → 21
        assert!((c.site.flat_roof_psf() - 21.0).abs() < 1e-9);
        c.site.ground_snow_psf = 10.0;
        // formula 7, minimum 10 → 10
        assert!((c.site.flat_roof_psf() - 10.0).abs() < 1e-9);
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
        c.site.ground_snow_psf = 40.0;
        let r = evaluate_design_criteria(&c).unwrap();
        assert_eq!(r.surfaces.len(), 4);
        assert!(r.flat_roof_psf > 0.0);
        let roof = r.surfaces.iter().find(|s| s.id == "roof").unwrap();
        assert_eq!(roof.governing_roof_psf, Some(r.flat_roof_psf.max(20.0)));
    }
}
