//! Ground (soil) and rain/ice values for the site sheet.
//!
//! Allowable bearing stays stored as `materials.soil_bearing_psf` (its value
//! node key `material/q_allow` is what calculators already link to); the
//! Soil pod shows and edits it.

use serde::{Deserialize, Serialize};

use crate::frame::{Cited, Frame};

/// Where the soil values come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoilSource {
    /// IBC Table 1806.2 presumptive values for a material class.
    #[default]
    Presumptive,
    /// A geotechnical report; every value is entered.
    Geotech,
}

impl SoilSource {
    pub fn id(self) -> &'static str {
        match self {
            Self::Presumptive => "presumptive",
            Self::Geotech => "geotech",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "geotech" => Self::Geotech,
            _ => Self::Presumptive,
        }
    }
}

/// The IBC Table 1806.2 row aj's office default (1500 psf) comes from.
pub const DEFAULT_SOIL_CLASS: &str = "clay_silt_CL_ML_MH_CH";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoilCriteria {
    #[serde(default)]
    pub source: SoilSource,
    /// Table 1806.2 row key when presumptive.
    #[serde(default = "default_class")]
    pub presumptive_class: String,
    /// Report title / date when from a geotech report.
    #[serde(default)]
    pub report: String,
    /// Allowable lateral bearing per foot of depth, pcf.
    #[serde(default)]
    pub lateral_bearing_pcf: Option<f64>,
    /// Sliding friction coefficient.
    #[serde(default)]
    pub friction: Option<f64>,
    /// Equivalent fluid pressures, pcf.
    #[serde(default)]
    pub active_efp_pcf: Option<f64>,
    #[serde(default)]
    pub at_rest_efp_pcf: Option<f64>,
    #[serde(default)]
    pub passive_efp_pcf: Option<f64>,
    #[serde(default)]
    pub unit_weight_pcf: Option<f64>,
    /// Frost depth, in.
    #[serde(default)]
    pub frost_depth_in: Option<f64>,
    #[serde(default)]
    pub expansive: bool,
}

fn default_class() -> String {
    DEFAULT_SOIL_CLASS.into()
}

impl Default for SoilCriteria {
    fn default() -> Self {
        Self {
            source: SoilSource::Presumptive,
            presumptive_class: default_class(),
            report: String::new(),
            lateral_bearing_pcf: None,
            friction: None,
            active_efp_pcf: None,
            at_rest_efp_pcf: None,
            passive_efp_pcf: None,
            unit_weight_pcf: None,
            frost_depth_in: None,
            expansive: false,
        }
    }
}

/// Presumptive values of one Table 1806.2 row in the adopted IBC.
#[derive(Debug, Clone, PartialEq)]
pub struct Presumptive {
    pub qa: Option<Cited>,
    pub qlat: Option<Cited>,
    pub mu: Option<Cited>,
}

impl SoilCriteria {
    /// Table 1806.2 values for the chosen class (None for a geotech source).
    pub fn presumptive(&self, frame: &Frame) -> Option<Presumptive> {
        if self.source != SoilSource::Presumptive {
            return None;
        }
        let keys = [self.presumptive_class.as_str()];
        Some(Presumptive {
            qa: frame.lookup("IBC", "qa", &keys).ok(),
            qlat: frame.lookup("IBC", "qlat", &keys).ok(),
            mu: frame.lookup("IBC", "mu", &keys).ok(),
        })
    }
}

/// A readable name for a Table 1806.2 row key.
pub fn soil_class_label(key: &str) -> String {
    match key {
        "crystalline_bedrock" => "Crystalline bedrock".into(),
        "sedimentary_foliated_rock" => "Sedimentary and foliated rock".into(),
        "sandy_gravel_GW_GP" => "Sandy gravel, gravel (GW, GP)".into(),
        "sand_silty_clayey_sand_SW_SP_SM_SC_GM_GC" => {
            "Sand, silty sand, clayey sand (SW, SP, SM, SC, GM, GC)".into()
        }
        "clay_silt_CL_ML_MH_CH" => "Clay, sandy/silty clay, silt (CL, ML, MH, CH)".into(),
        other => other.replace('_', " "),
    }
}

/// Rain and atmospheric ice for the site (entered from the hazard tool).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RainIceCriteria {
    /// 15-minute design rainfall intensity, in/h.
    #[serde(default)]
    pub rain_intensity_in_hr: Option<f64>,
    /// Nominal ice thickness, in.
    #[serde(default)]
    pub ice_thickness_in: Option<f64>,
    /// Concurrent 3-s gust with ice, mph.
    #[serde(default)]
    pub ice_wind_mph: Option<f64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Adoption;

    #[test]
    fn default_class_gives_the_office_1500_psf() {
        let p = SoilCriteria::default()
            .presumptive(&Frame::release(Adoption::Ibc2024))
            .unwrap();
        assert_eq!(p.qa.unwrap().value, 1500.0);
        assert_eq!(p.qlat.unwrap().value, 100.0);
        assert!(p.mu.is_none(), "clay rows use cohesion, not friction");
    }
}
