//! Reference design values for a short grade list (NDS Supplement).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Species {
    DougFirLarch,
    Spf,
    HemFir,
}

impl Species {
    pub fn label(self) -> &'static str {
        match self {
            Self::DougFirLarch => "Douglas Fir-Larch",
            Self::Spf => "Spruce-Pine-Fir",
            Self::HemFir => "Hem-Fir",
        }
    }

    /// Short label for a section callout ("DF-L").
    pub fn short(self) -> &'static str {
        match self {
            Self::DougFirLarch => "DF-L",
            Self::Spf => "SPF",
            Self::HemFir => "HF",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Grade {
    SelectStructural,
    No1,
    #[default]
    No2,
}

impl Grade {
    pub fn label(self) -> &'static str {
        match self {
            Self::SelectStructural => "Sel.Str.",
            Self::No1 => "No.1",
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

/// Reference design values, psi, dry service, for 2 in. to 4 in. thick
/// dimension lumber (NDS Supplement Table 4A). Typed from the Supplement;
/// SPF No.1 and No.2 share one line there. Check against the printed
/// table for the edition in force.
pub fn values(species: Species, grade: Grade) -> Values {
    // (Fb, Ft, Fv, Fc⊥, Fc, E, Emin)
    let (fb, ft, fv, fc_perp, fc, e, e_min) = match (species, grade) {
        (Species::DougFirLarch, Grade::SelectStructural) => (1500.0, 1000.0, 180.0, 625.0, 1700.0, 1_900_000.0, 690_000.0),
        (Species::DougFirLarch, Grade::No1) => (1000.0, 675.0, 180.0, 625.0, 1500.0, 1_700_000.0, 620_000.0),
        (Species::DougFirLarch, Grade::No2) => (900.0, 575.0, 180.0, 625.0, 1350.0, 1_600_000.0, 580_000.0),
        (Species::HemFir, Grade::SelectStructural) => (1400.0, 925.0, 150.0, 405.0, 1500.0, 1_600_000.0, 580_000.0),
        (Species::HemFir, Grade::No1) => (975.0, 625.0, 150.0, 405.0, 1350.0, 1_500_000.0, 550_000.0),
        (Species::HemFir, Grade::No2) => (850.0, 525.0, 150.0, 405.0, 1300.0, 1_300_000.0, 470_000.0),
        (Species::Spf, Grade::SelectStructural) => (1250.0, 700.0, 135.0, 425.0, 1400.0, 1_500_000.0, 550_000.0),
        (Species::Spf, Grade::No1 | Grade::No2) => (875.0, 450.0, 135.0, 425.0, 1150.0, 1_400_000.0, 510_000.0),
    };
    let g = match species {
        Species::DougFirLarch => 0.50,
        Species::Spf => 0.42,
        Species::HemFir => 0.43,
    };
    Values { fb, ft, fv, fc, fc_perp, e, e_min, g, cm: 1.0, ct: 1.0 }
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
