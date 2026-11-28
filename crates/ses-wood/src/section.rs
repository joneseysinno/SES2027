//! Sawn lumber section properties (actual dressed sizes).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Nominal {
    N2x4,
    N2x6,
    N2x8,
    N2x10,
    N2x12,
    N4x4,
}

impl Nominal {
    pub fn label(self) -> &'static str {
        match self {
            Self::N2x4 => "2x4",
            Self::N2x6 => "2x6",
            Self::N2x8 => "2x8",
            Self::N2x10 => "2x10",
            Self::N2x12 => "2x12",
            Self::N4x4 => "4x4",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SawnSection {
    pub b: f64,
    pub d: f64,
    pub area: f64,
    pub s: f64,
    pub i: f64,
}

impl SawnSection {
    pub fn from_nominal(nom: Nominal) -> Self {
        let (b, d): (f64, f64) = match nom {
            Nominal::N2x4 => (1.5, 3.5),
            Nominal::N2x6 => (1.5, 5.5),
            Nominal::N2x8 => (1.5, 7.25),
            Nominal::N2x10 => (1.5, 9.25),
            Nominal::N2x12 => (1.5, 11.25),
            Nominal::N4x4 => (3.5, 3.5),
        };
        let area = b * d;
        let i = b * d.powi(3) / 12.0;
        let s = b * d.powi(2) / 6.0;
        Self { b, d, area, s, i }
    }
}
