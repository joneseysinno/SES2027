//! Unfactored load cases carried on links between calculators.

use serde::{Deserialize, Serialize};

/// ASCE 7 load case identity. Links carry each case at its service (unfactored) value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadCase {
    Dead,
    Live,
    RoofLive,
    Snow,
    Rain,
    Wind,
    Seismic,
    /// Lateral earth pressure.
    Earth,
}

impl LoadCase {
    pub const ALL: [LoadCase; 8] = [
        Self::Dead,
        Self::Live,
        Self::RoofLive,
        Self::Snow,
        Self::Rain,
        Self::Wind,
        Self::Seismic,
        Self::Earth,
    ];

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Dead => "D",
            Self::Live => "L",
            Self::RoofLive => "Lr",
            Self::Snow => "S",
            Self::Rain => "R",
            Self::Wind => "W",
            Self::Seismic => "E",
            Self::Earth => "H",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Dead => "dead",
            Self::Live => "live",
            Self::RoofLive => "roof_live",
            Self::Snow => "snow",
            Self::Rain => "rain",
            Self::Wind => "wind",
            Self::Seismic => "seismic",
            Self::Earth => "earth",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == s)
    }

    /// Transient case that controls NDS load-duration factor CD when this case
    /// is the governing transient in a combination.
    pub fn wood_cd(self) -> f64 {
        match self {
            Self::Dead => 0.9,
            Self::Live | Self::RoofLive | Self::Rain => 1.0,
            Self::Snow => 1.15,
            Self::Wind | Self::Seismic => 1.6,
            Self::Earth => 1.0,
        }
    }
}

/// Unfactored effects for one load case at a support or section. Units are
/// consistent for a link (lb and lb-ft for a beam reaction; lb/ft and lb-ft/ft
/// for a wall strip).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CaseLoad {
    pub case: LoadCase,
    /// Axial force (compression positive for columns and foundations).
    pub axial: f64,
    pub shear: f64,
    pub moment: f64,
}

impl CaseLoad {
    pub fn new(case: LoadCase, axial: f64, shear: f64, moment: f64) -> Self {
        Self {
            case,
            axial,
            shear,
            moment,
        }
    }

    pub fn is_present(self) -> bool {
        self.axial != 0.0 || self.shear != 0.0 || self.moment != 0.0
    }
}

/// Full unfactored set handed from one calculator to another.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CaseLoads {
    pub loads: Vec<CaseLoad>,
}

impl CaseLoads {
    pub fn new(loads: Vec<CaseLoad>) -> Self {
        Self {
            loads: loads.into_iter().filter(|l| l.is_present()).collect(),
        }
    }

    pub fn get(&self, case: LoadCase) -> CaseLoad {
        self.loads
            .iter()
            .copied()
            .find(|l| l.case == case)
            .unwrap_or(CaseLoad::new(case, 0.0, 0.0, 0.0))
    }

    pub fn axial(&self, case: LoadCase) -> f64 {
        self.get(case).axial
    }

    pub fn shear(&self, case: LoadCase) -> f64 {
        self.get(case).shear
    }

    pub fn moment(&self, case: LoadCase) -> f64 {
        self.get(case).moment
    }

    pub fn push(&mut self, load: CaseLoad) {
        if !load.is_present() {
            return;
        }
        if let Some(existing) = self.loads.iter_mut().find(|l| l.case == load.case) {
            existing.axial += load.axial;
            existing.shear += load.shear;
            existing.moment += load.moment;
        } else {
            self.loads.push(load);
        }
    }

    pub fn merge(&mut self, other: &CaseLoads) {
        for load in &other.loads {
            self.push(*load);
        }
    }
}
