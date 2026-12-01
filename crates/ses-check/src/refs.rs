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
    /// International Building Code.
    Ibc,
    /// AWC NDS / SDPWS.
    Awc,
    /// AISC 360 / 358 / 341.
    Aisc,
    /// AISI S100 / S240.
    Aisi,
    /// AASHTO LRFD Bridge Design Specifications (seismic earth pressure, §11.6.5).
    Aashto,
    /// NCHRP Report 611, seismic analysis and design of retaining walls.
    Nchrp611,
    /// Okabe (1926) and Mononobe & Matsuo (1929).
    MononobeOkabe,
    /// Seed & Whitman (1970).
    SeedWhitman,
    /// Wood (1973), nonyielding walls.
    Wood,
}

impl Source {
    pub fn short(self) -> &'static str {
        match self {
            Source::Aci => "ACI 318-19",
            Source::Bowles => "Bowles 5e",
            Source::Asce => "ASCE 7",
            Source::Ibc => "IBC",
            Source::Awc => "AWC NDS",
            Source::Aisc => "AISC 360",
            Source::Aisi => "AISI S100",
            Source::Aashto => "AASHTO LRFD",
            Source::Nchrp611 => "NCHRP 611",
            Source::MononobeOkabe => "Mononobe–Okabe",
            Source::SeedWhitman => "Seed & Whitman",
            Source::Wood => "Wood",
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
            Source::Awc => "AWC National Design Specification for Wood Construction",
            Source::Aisc => "AISC Specification for Structural Steel Buildings",
            Source::Aisi => "AISI North American Specification for the Design of Cold-Formed Steel Structural Members",
            Source::Aashto => {
                "AASHTO LRFD Bridge Design Specifications, 9th ed., 2020: §11.6.5 and Appendix A11 (seismic design of abutments and walls)"
            }
            Source::Nchrp611 => {
                "D. G. Anderson, G. R. Martin, I. P. Lam and J. N. Wang, Seismic Analysis and Design of Retaining Walls, Buried Structures, Slopes, and Embankments, NCHRP Report 611, Transportation Research Board, 2008"
            }
            Source::MononobeOkabe => {
                "S. Okabe, General theory of earth pressure, J. Japanese Society of Civil Engineers 12(1), 1926; N. Mononobe and H. Matsuo, On the determination of earth pressures during earthquakes, Proc. World Engineering Congress, Tokyo, 1929"
            }
            Source::SeedWhitman => {
                "H. B. Seed and R. V. Whitman, Design of earth retaining structures for dynamic loads, ASCE Specialty Conference on Lateral Stresses in the Ground and Design of Earth Retaining Structures, Cornell University, 1970, pp. 103–147"
            }
            Source::Wood => {
                "J. H. Wood, Earthquake-induced soil pressures on structures, Report EERL 73-05, Earthquake Engineering Research Laboratory, California Institute of Technology, 1973"
            }
        }
    }

    /// True for textbooks and papers (as opposed to building codes).
    pub fn literature(self) -> bool {
        matches!(
            self,
            Source::Bowles
                | Source::Nchrp611
                | Source::MononobeOkabe
                | Source::SeedWhitman
                | Source::Wood
        )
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

pub fn bowles(loc: &str, title: &str) -> CodeRef {
    CodeRef {
        source: Source::Bowles,
        loc: loc.into(),
        title: title.into(),
        confirm: false,
    }
}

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

pub fn awc(loc: &str, title: &str) -> CodeRef {
    CodeRef {
        source: Source::Awc,
        loc: loc.into(),
        title: title.into(),
        confirm: false,
    }
}

pub fn awc_confirm(loc: &str, title: &str) -> CodeRef {
    CodeRef {
        source: Source::Awc,
        loc: loc.into(),
        title: title.into(),
        confirm: true,
    }
}

pub fn aisc(loc: &str, title: &str) -> CodeRef {
    CodeRef {
        source: Source::Aisc,
        loc: loc.into(),
        title: title.into(),
        confirm: false,
    }
}

pub fn aisi(loc: &str, title: &str) -> CodeRef {
    CodeRef {
        source: Source::Aisi,
        loc: loc.into(),
        title: title.into(),
        confirm: false,
    }
}

/// Reference to any source by its enum (standards and papers).
pub fn cite(source: Source, loc: &str, title: &str) -> CodeRef {
    CodeRef {
        source,
        loc: loc.into(),
        title: title.into(),
        confirm: false,
    }
}
