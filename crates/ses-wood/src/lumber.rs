//! Reference design values for a short grade list (NDS Supplement).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Species {
    DougFirLarch,
    Spf,
}

impl Species {
    pub fn label(self) -> &'static str {
        match self {
            Self::DougFirLarch => "Douglas Fir-Larch",
            Self::Spf => "Spruce-Pine-Fir",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Grade {
    #[default]
    No2,
}

impl Grade {
    pub fn label(self) -> &'static str {
        match self {
            Self::No2 => "No.2",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Values {
    pub fb: f64,
    pub ft: f64,
    pub fv: f64,
    pub fc: f64,
    /// Compression perpendicular to grain (bearing on a plate).
    pub fc_perp: f64,
    pub e: f64,
    pub e_min: f64,
    /// Specific gravity for SDPWS diaphragm framing adjustment (NDS Supplement).
    pub g: f64,
    pub cm: f64,
    pub ct: f64,
}

/// Representative No.2 values, psi (dry service). Not a substitute for the
/// NDS Supplement table for the exact species/grade/size.
pub fn values(species: Species, grade: Grade) -> Values {
    let _ = grade;
    match species {
        Species::DougFirLarch => Values {
            fb: 900.0,
            ft: 575.0,
            fv: 180.0,
            fc: 1350.0,
            fc_perp: 625.0,
            e: 1_600_000.0,
            e_min: 580_000.0,
            g: 0.50,
            cm: 1.0,
            ct: 1.0,
        },
        Species::Spf => Values {
            fb: 875.0,
            ft: 450.0,
            fv: 135.0,
            fc: 1150.0,
            fc_perp: 425.0,
            e: 1_400_000.0,
            e_min: 510_000.0,
            g: 0.42,
            cm: 1.0,
            ct: 1.0,
        },
    }
}

/// NDS Table 4A tension size factor CF for visually graded dimension lumber.
pub fn tension_size_factor(nom: crate::section::Nominal) -> f64 {
    use crate::section::Nominal;
    match nom {
        Nominal::N2x4 | Nominal::N2x6 => 1.5,
        Nominal::N2x8 => 1.5,
        Nominal::N2x10 => 1.4,
        Nominal::N2x12 => 1.4,
        Nominal::N4x4 => 1.5,
    }
}
