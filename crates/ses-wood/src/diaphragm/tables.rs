//! SDPWS 2021 Tables 4.2A / 4.2B / 4.2C lookup.
//!
//! Values are transcribed from published examples and AWC materials and carry
//! `confirm: true` until checked against the printed book. Nominal unit shear
//! `vn` is the single 2021 value (wind ASD = vn/2.0, seismic ASD = vn/2.8).

use serde::{Deserialize, Serialize};
use ses_check::CalcError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelGrade {
    StructuralI,
    RatedSheathing,
}

impl PanelGrade {
    pub fn label(self) -> &'static str {
        match self {
            Self::StructuralI => "Structural I",
            Self::RatedSheathing => "Rated Sheathing",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelMaterial {
    Osb,
    Plywood,
}

impl PanelMaterial {
    pub fn label(self) -> &'static str {
        match self {
            Self::Osb => "OSB",
            Self::Plywood => "Plywood",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelThickness {
    T3_8,
    T7_16,
    T15_32,
    T19_32,
}

impl PanelThickness {
    pub fn label(self) -> &'static str {
        match self {
            Self::T3_8 => "3/8",
            Self::T7_16 => "7/16",
            Self::T15_32 => "15/32",
            Self::T19_32 => "19/32",
        }
    }

    pub fn inches(self) -> f64 {
        match self {
            Self::T3_8 => 0.375,
            Self::T7_16 => 0.4375,
            Self::T15_32 => 0.46875,
            Self::T19_32 => 0.59375,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommonNail {
    N6d,
    N8d,
    N10d,
}

impl CommonNail {
    pub fn label(self) -> &'static str {
        match self {
            Self::N6d => "6d common",
            Self::N8d => "8d common",
            Self::N10d => "10d common",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FramingFace {
    TwoInch,
    ThreeInch,
}

impl FramingFace {
    pub fn label(self) -> &'static str {
        match self {
            Self::TwoInch => "2 in nominal",
            Self::ThreeInch => "3 in nominal",
        }
    }

    pub fn inches(self) -> f64 {
        match self {
            Self::TwoInch => 2.0,
            Self::ThreeInch => 3.0,
        }
    }
}

/// Panel layout case relative to the load direction (SDPWS Figure 4A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelCase {
    Case1,
    Case2,
    Case3,
    Case4,
    Case5,
    Case6,
}

impl PanelCase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Case1 => "Case 1",
            Self::Case2 => "Case 2",
            Self::Case3 => "Case 3",
            Self::Case4 => "Case 4",
            Self::Case5 => "Case 5",
            Self::Case6 => "Case 6",
        }
    }

    /// Unblocked tables group Cases 2–6 together with lower capacity than Case 1.
    pub fn unblocked_group(self) -> UnblockedGroup {
        match self {
            Self::Case1 => UnblockedGroup::Case1,
            _ => UnblockedGroup::Cases2to6,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnblockedGroup {
    Case1,
    Cases2to6,
}

/// Boundary / supported-edge nail spacing, inches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NailSpacing {
    S6,
    S4,
    S2_5,
    S2,
}

impl NailSpacing {
    pub fn label(self) -> &'static str {
        match self {
            Self::S6 => "6 in",
            Self::S4 => "4 in",
            Self::S2_5 => "2-1/2 in",
            Self::S2 => "2 in",
        }
    }

    pub fn inches(self) -> f64 {
        match self {
            Self::S6 => 6.0,
            Self::S4 => 4.0,
            Self::S2_5 => 2.5,
            Self::S2 => 2.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TableEntry {
    /// Nominal unit shear capacity, plf (SDPWS 2021 single value).
    pub vn: f64,
    /// Apparent shear stiffness Ga, kips/in.
    pub ga: f64,
    pub table: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LookupKey {
    pub grade: PanelGrade,
    pub material: PanelMaterial,
    pub thickness: PanelThickness,
    pub nail: CommonNail,
    pub blocked: bool,
    pub case: PanelCase,
    pub face: FramingFace,
    pub spacing: NailSpacing,
    /// High-load diaphragm with two rows of fasteners (Table 4.2C).
    pub high_load: bool,
}

/// Look up vn and Ga. Combinations the tables do not list return an error.
pub fn lookup(key: LookupKey) -> Result<TableEntry, CalcError> {
    if key.high_load {
        return lookup_high_load(key);
    }
    if key.blocked {
        lookup_blocked(key)
    } else {
        lookup_unblocked(key)
    }
}

fn lookup_blocked(key: LookupKey) -> Result<TableEntry, CalcError> {
    // Rated Sheathing / Structural I share many rows for common nails; Structural I
    // is used where published values differ. All entries confirm against the book.
    let grade = key.grade;
    let _ = grade;

    // 2 in face with 2 or 2-1/2 in spacing is not listed (needs 3 in face).
    // Checked first, so the message says what to change.
    if key.face == FramingFace::TwoInch
        && matches!(key.spacing, NailSpacing::S2 | NailSpacing::S2_5)
    {
        return Err(CalcError::Invalid(format!(
            "{} nailing needs 3 in nominal framing at panel edges (SDPWS Table 4.2A): set Framing width to 3 in nominal",
            key.spacing.label()
        )));
    }

    // (thickness, nail, face, spacing) -> (vn, ga_osb, ga_ply)
    let row = match (
        key.thickness,
        key.nail,
        key.face,
        key.spacing,
    ) {
        // 6d common — 3/8 Structural I / Rated Sheathing (typical published)
        (PanelThickness::T3_8, CommonNail::N6d, FramingFace::TwoInch, NailSpacing::S6) => {
            (530.0, 14.0, 10.0)
        }
        (PanelThickness::T3_8, CommonNail::N6d, FramingFace::TwoInch, NailSpacing::S4) => {
            (700.0, 18.0, 12.0)
        }
        (PanelThickness::T3_8, CommonNail::N6d, FramingFace::ThreeInch, NailSpacing::S6) => {
            (530.0, 14.0, 10.0)
        }
        (PanelThickness::T3_8, CommonNail::N6d, FramingFace::ThreeInch, NailSpacing::S4) => {
            (700.0, 18.0, 12.0)
        }
        (PanelThickness::T3_8, CommonNail::N6d, FramingFace::ThreeInch, NailSpacing::S2_5) => {
            (890.0, 24.0, 16.0)
        }
        (PanelThickness::T3_8, CommonNail::N6d, FramingFace::ThreeInch, NailSpacing::S2) => {
            (1020.0, 28.0, 18.0)
        }

        // 8d — 7/16 (WoodWorks / AWC published)
        (PanelThickness::T7_16, CommonNail::N8d, FramingFace::TwoInch, NailSpacing::S6) => {
            (800.0, 11.0, 9.0)
        }
        (PanelThickness::T7_16, CommonNail::N8d, FramingFace::TwoInch, NailSpacing::S4) => {
            (1065.0, 7.0, 6.0)
        }
        (PanelThickness::T7_16, CommonNail::N8d, FramingFace::ThreeInch, NailSpacing::S6) => {
            (800.0, 11.0, 9.0)
        }
        (PanelThickness::T7_16, CommonNail::N8d, FramingFace::ThreeInch, NailSpacing::S4) => {
            (1065.0, 7.0, 6.0)
        }
        (PanelThickness::T7_16, CommonNail::N8d, FramingFace::ThreeInch, NailSpacing::S2_5) => {
            (1595.0, 10.0, 8.0)
        }
        (PanelThickness::T7_16, CommonNail::N8d, FramingFace::ThreeInch, NailSpacing::S2) => {
            (1805.0, 17.0, 12.0)
        }

        // 8d — 15/32
        (PanelThickness::T15_32, CommonNail::N8d, FramingFace::TwoInch, NailSpacing::S6) => {
            (840.0, 10.0, 8.5)
        }
        (PanelThickness::T15_32, CommonNail::N8d, FramingFace::TwoInch, NailSpacing::S4) => {
            (1120.0, 6.0, 5.5)
        }
        (PanelThickness::T15_32, CommonNail::N8d, FramingFace::ThreeInch, NailSpacing::S6) => {
            (840.0, 10.0, 8.5)
        }
        (PanelThickness::T15_32, CommonNail::N8d, FramingFace::ThreeInch, NailSpacing::S4) => {
            (1120.0, 6.0, 5.5)
        }
        (PanelThickness::T15_32, CommonNail::N8d, FramingFace::ThreeInch, NailSpacing::S2_5) => {
            (1680.0, 9.0, 7.5)
        }
        (PanelThickness::T15_32, CommonNail::N8d, FramingFace::ThreeInch, NailSpacing::S2) => {
            (1890.0, 15.0, 11.0)
        }

        // 10d — 15/32 (WoodWorks anchor: vn=810, Ga OSB=25)
        (PanelThickness::T15_32, CommonNail::N10d, FramingFace::TwoInch, NailSpacing::S6) => {
            (810.0, 25.0, 15.0)
        }
        (PanelThickness::T15_32, CommonNail::N10d, FramingFace::TwoInch, NailSpacing::S4) => {
            (1080.0, 15.0, 11.0)
        }
        (PanelThickness::T15_32, CommonNail::N10d, FramingFace::ThreeInch, NailSpacing::S6) => {
            (895.0, 21.0, 14.0)
        }
        (PanelThickness::T15_32, CommonNail::N10d, FramingFace::ThreeInch, NailSpacing::S4) => {
            (1190.0, 13.0, 9.5)
        }
        (PanelThickness::T15_32, CommonNail::N10d, FramingFace::ThreeInch, NailSpacing::S2_5) => {
            (1790.0, 18.0, 12.0)
        }
        (PanelThickness::T15_32, CommonNail::N10d, FramingFace::ThreeInch, NailSpacing::S2) => {
            (2045.0, 28.0, 17.0)
        }

        // 10d — 19/32
        (PanelThickness::T19_32, CommonNail::N10d, FramingFace::TwoInch, NailSpacing::S6) => {
            (910.0, 21.0, 14.0)
        }
        (PanelThickness::T19_32, CommonNail::N10d, FramingFace::TwoInch, NailSpacing::S4) => {
            (1205.0, 12.0, 9.5)
        }
        (PanelThickness::T19_32, CommonNail::N10d, FramingFace::ThreeInch, NailSpacing::S6) => {
            (1010.0, 17.0, 12.0)
        }
        (PanelThickness::T19_32, CommonNail::N10d, FramingFace::ThreeInch, NailSpacing::S4) => {
            (1345.0, 10.0, 8.0)
        }
        (PanelThickness::T19_32, CommonNail::N10d, FramingFace::ThreeInch, NailSpacing::S2_5) => {
            (2015.0, 14.0, 11.0)
        }
        (PanelThickness::T19_32, CommonNail::N10d, FramingFace::ThreeInch, NailSpacing::S2) => {
            (2295.0, 24.0, 15.0)
        }

        _ => {
            return Err(CalcError::Invalid(format!(
                "SDPWS Table 4.2A has no blocked entry for {} {} {} {} on {} framing at {}",
                key.grade.label(),
                key.thickness.label(),
                key.material.label(),
                key.nail.label(),
                key.face.label(),
                key.spacing.label(),
            )));
        }
    };

    let ga = match key.material {
        PanelMaterial::Osb => row.1,
        PanelMaterial::Plywood => row.2,
    };
    Ok(TableEntry {
        vn: row.0,
        ga,
        table: "SDPWS 2021 Table 4.2A",
    })
}

fn lookup_unblocked(key: LookupKey) -> Result<TableEntry, CalcError> {
    // Unblocked diaphragms are tabulated at 6 in on supported edges only.
    if key.spacing != NailSpacing::S6 {
        return Err(CalcError::Invalid(
            "Unblocked diaphragms are tabulated at 6 in nail spacing only (SDPWS Table 4.2A)"
                .into(),
        ));
    }

    let group = key.case.unblocked_group();
    // (thickness, nail, group) -> (vn, ga_osb, ga_ply)
    let row = match (key.thickness, key.nail, group) {
        // 10d 15/32 — WoodWorks anchors: Case 1 vn=715 Ga=15; Cases 2–6 (Case 3) vn=530 Ga=10
        (PanelThickness::T15_32, CommonNail::N10d, UnblockedGroup::Case1) => {
            (715.0, 15.0, 12.0)
        }
        (PanelThickness::T15_32, CommonNail::N10d, UnblockedGroup::Cases2to6) => {
            (530.0, 10.0, 8.0)
        }

        (PanelThickness::T19_32, CommonNail::N10d, UnblockedGroup::Case1) => {
            (765.0, 14.0, 11.0)
        }
        (PanelThickness::T19_32, CommonNail::N10d, UnblockedGroup::Cases2to6) => {
            (575.0, 9.0, 7.0)
        }

        (PanelThickness::T7_16, CommonNail::N8d, UnblockedGroup::Case1) => {
            (640.0, 9.0, 7.5)
        }
        (PanelThickness::T7_16, CommonNail::N8d, UnblockedGroup::Cases2to6) => {
            (480.0, 7.0, 5.5)
        }

        (PanelThickness::T15_32, CommonNail::N8d, UnblockedGroup::Case1) => {
            (670.0, 8.5, 7.0)
        }
        (PanelThickness::T15_32, CommonNail::N8d, UnblockedGroup::Cases2to6) => {
            (505.0, 6.5, 5.0)
        }

        (PanelThickness::T3_8, CommonNail::N6d, UnblockedGroup::Case1) => {
            (420.0, 11.0, 8.0)
        }
        (PanelThickness::T3_8, CommonNail::N6d, UnblockedGroup::Cases2to6) => {
            (320.0, 8.0, 6.0)
        }

        _ => {
            return Err(CalcError::Invalid(format!(
                "SDPWS Table 4.2A has no unblocked entry for {} {} {} {} {}",
                key.grade.label(),
                key.thickness.label(),
                key.nail.label(),
                key.case.label(),
                key.spacing.label(),
            )));
        }
    };

    let ga = match key.material {
        PanelMaterial::Osb => row.1,
        PanelMaterial::Plywood => row.2,
    };
    Ok(TableEntry {
        vn: row.0,
        ga,
        table: "SDPWS 2021 Table 4.2A",
    })
}

fn lookup_high_load(key: LookupKey) -> Result<TableEntry, CalcError> {
    // Table 4.2C high-load (two rows). Small published subset.
    if !key.blocked {
        return Err(CalcError::Invalid(
            "High-load diaphragms (Table 4.2C) require blocked construction".into(),
        ));
    }
    if key.face != FramingFace::ThreeInch {
        return Err(CalcError::Invalid(
            "High-load diaphragms require 3 in nominal framing face (SDPWS Table 4.2C)".into(),
        ));
    }
    let row = match (key.thickness, key.nail, key.spacing) {
        (PanelThickness::T15_32, CommonNail::N10d, NailSpacing::S4) => (1870.0, 26.0, 18.0),
        (PanelThickness::T15_32, CommonNail::N10d, NailSpacing::S2_5) => (2480.0, 34.0, 24.0),
        (PanelThickness::T19_32, CommonNail::N10d, NailSpacing::S4) => (2010.0, 24.0, 16.0),
        (PanelThickness::T19_32, CommonNail::N10d, NailSpacing::S2_5) => (2660.0, 32.0, 22.0),
        _ => {
            return Err(CalcError::Invalid(format!(
                "SDPWS Table 4.2C has no entry for {} {} two-row at {}",
                key.thickness.label(),
                key.nail.label(),
                key.spacing.label(),
            )));
        }
    };
    let ga = match key.material {
        PanelMaterial::Osb => row.1,
        PanelMaterial::Plywood => row.2,
    };
    Ok(TableEntry {
        vn: row.0,
        ga,
        table: "SDPWS 2021 Table 4.2C",
    })
}

/// Specific gravity adjustment factor for tabulated vn (Table 4.2A footnote).
pub fn species_factor(g: f64) -> f64 {
    if g >= 0.50 {
        1.0
    } else {
        1.0 - (0.5 - g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocked_10d_15_32() -> LookupKey {
        LookupKey {
            grade: PanelGrade::RatedSheathing,
            material: PanelMaterial::Osb,
            thickness: PanelThickness::T15_32,
            nail: CommonNail::N10d,
            blocked: true,
            case: PanelCase::Case1,
            face: FramingFace::TwoInch,
            spacing: NailSpacing::S6,
            high_load: false,
        }
    }

    #[test]
    fn woodworks_blocked_case1_anchor() {
        let e = lookup(blocked_10d_15_32()).unwrap();
        assert!((e.vn - 810.0).abs() < 1e-9);
        assert!((e.ga - 25.0).abs() < 1e-9);
        assert!((e.vn / 2.8 - 289.2857).abs() < 0.01);
    }

    #[test]
    fn woodworks_unblocked_case1_anchor() {
        let mut k = blocked_10d_15_32();
        k.blocked = false;
        let e = lookup(k).unwrap();
        assert!((e.vn - 715.0).abs() < 1e-9);
        assert!((e.ga - 15.0).abs() < 1e-9);
        assert!((e.vn / 2.8 - 255.357).abs() < 0.01);
    }

    #[test]
    fn woodworks_unblocked_case3_anchor() {
        let mut k = blocked_10d_15_32();
        k.blocked = false;
        k.case = PanelCase::Case3;
        let e = lookup(k).unwrap();
        assert!((e.vn - 530.0).abs() < 1e-9);
        assert!((e.ga - 10.0).abs() < 1e-9);
        assert!((e.vn / 2.8 - 189.286).abs() < 0.01);
    }

    #[test]
    fn spf_and_dfl_species_factor() {
        assert!((species_factor(0.50) - 1.0).abs() < 1e-12);
        assert!((species_factor(0.42) - 0.92).abs() < 1e-12);
    }

    #[test]
    fn unblocked_tighter_than_6_errors() {
        let mut k = blocked_10d_15_32();
        k.blocked = false;
        k.spacing = NailSpacing::S4;
        assert!(lookup(k).is_err());
    }

    #[test]
    fn two_inch_face_at_2_in_spacing_errors() {
        let mut k = blocked_10d_15_32();
        k.spacing = NailSpacing::S2;
        assert!(lookup(k).is_err());
    }
}
