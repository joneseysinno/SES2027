//! Code references. Every calculation step carries one or more of these so the
//! output can be checked against the printed source.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Source {
    /// ACI 318-19, Building Code Requirements for Structural Concrete.
    Aci,
    /// Bowles, Foundation Analysis and Design, 5th ed. (McGraw-Hill, 1996).
    Bowles,
    /// ASCE/SEI 7, Minimum Design Loads (load combinations, Chapter 2).
    Asce,
    /// International Building Code (retaining wall safety factors, Chapter 18).
    Ibc,
}

impl Source {
    pub fn short(self) -> &'static str {
        match self {
            Source::Aci => "ACI 318-19",
            Source::Bowles => "Bowles 5e",
            Source::Asce => "ASCE 7",
            Source::Ibc => "IBC",
        }
    }
    pub fn long(self) -> &'static str {
        match self {
            Source::Aci => "ACI 318-19, Building Code Requirements for Structural Concrete",
            Source::Bowles => {
                "J. E. Bowles, Foundation Analysis and Design, 5th ed., McGraw-Hill, 1996"
            }
            Source::Asce => {
                "ASCE/SEI 7, Minimum Design Loads and Associated Criteria for Buildings and Other Structures"
            }
            Source::Ibc => "International Building Code",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CodeRef {
    pub source: Source,
    /// Where to look: section, table or equation number.
    pub loc: String,
    /// What is found there.
    pub title: String,
    /// True when the equation/table number has not been checked against the
    /// printed book (the section itself is confirmed from the contents list).
    pub confirm: bool,
}

pub fn aci(loc: &str, title: &str) -> CodeRef {
    CodeRef {
        source: Source::Aci,
        loc: loc.into(),
        title: title.into(),
        confirm: false,
    }
}

/// Bowles reference whose section number is confirmed against the 5th ed. contents.
pub fn bowles(loc: &str, title: &str) -> CodeRef {
    CodeRef {
        source: Source::Bowles,
        loc: loc.into(),
        title: title.into(),
        confirm: false,
    }
}

/// Bowles reference that names an equation or table number recalled from the
/// text and not yet confirmed against the printed page.
pub fn bowles_confirm(loc: &str, title: &str) -> CodeRef {
    CodeRef {
        source: Source::Bowles,
        loc: loc.into(),
        title: title.into(),
        confirm: true,
    }
}

pub fn asce(loc: &str, title: &str) -> CodeRef {
    CodeRef {
        source: Source::Asce,
        loc: loc.into(),
        title: title.into(),
        confirm: false,
    }
}

pub fn ibc(loc: &str, title: &str) -> CodeRef {
    CodeRef {
        source: Source::Ibc,
        loc: loc.into(),
        title: title.into(),
        confirm: false,
    }
}
