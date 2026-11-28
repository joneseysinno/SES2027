//! ASTM A615 bar sizes.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bar {
    N3,
    N4,
    N5,
    N6,
    N7,
    N8,
    N9,
    N10,
    N11,
}

impl Bar {
    pub const ALL: [Bar; 9] = [
        Bar::N3,
        Bar::N4,
        Bar::N5,
        Bar::N6,
        Bar::N7,
        Bar::N8,
        Bar::N9,
        Bar::N10,
        Bar::N11,
    ];

    pub fn number(self) -> u32 {
        match self {
            Bar::N3 => 3,
            Bar::N4 => 4,
            Bar::N5 => 5,
            Bar::N6 => 6,
            Bar::N7 => 7,
            Bar::N8 => 8,
            Bar::N9 => 9,
            Bar::N10 => 10,
            Bar::N11 => 11,
        }
    }
    pub fn from_number(n: u32) -> Option<Bar> {
        Bar::ALL.iter().copied().find(|b| b.number() == n)
    }
    /// Nominal diameter, in.
    pub fn dia(self) -> f64 {
        match self {
            Bar::N3 => 0.375,
            Bar::N4 => 0.5,
            Bar::N5 => 0.625,
            Bar::N6 => 0.75,
            Bar::N7 => 0.875,
            Bar::N8 => 1.0,
            Bar::N9 => 1.128,
            Bar::N10 => 1.27,
            Bar::N11 => 1.41,
        }
    }
    /// Nominal area, in^2.
    pub fn area(self) -> f64 {
        match self {
            Bar::N3 => 0.11,
            Bar::N4 => 0.20,
            Bar::N5 => 0.31,
            Bar::N6 => 0.44,
            Bar::N7 => 0.60,
            Bar::N8 => 0.79,
            Bar::N9 => 1.00,
            Bar::N10 => 1.27,
            Bar::N11 => 1.56,
        }
    }
    pub fn label(self) -> String {
        format!("#{}", self.number())
    }
}

/// A layer of bars at a spacing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub bar: Bar,
    /// Center-to-center spacing, in.
    pub spacing: f64,
}

impl Layer {
    /// Steel area per foot of wall, in^2/ft.
    pub fn as_per_ft(self) -> f64 {
        if self.spacing > 0.0 {
            self.bar.area() * 12.0 / self.spacing
        } else {
            0.0
        }
    }
    pub fn label(self) -> String {
        format!("{} @ {} in. o.c.", self.bar.label(), trim(self.spacing))
    }
}

pub(crate) fn trim(v: f64) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
