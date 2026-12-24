//! SDPWS 2021 Tables 4.2A / 4.2B / 4.2C lookup.
//!
//! Values are transcribed from AWC's published 2015 chapter 4 and compared
//! row by row with APA Form L350 (ASD); they carry `confirm: true` until
//! checked against the printed 2021 book. Nominal unit shear `vn` is the
//! single 2021 value (wind ASD = vn/2.0, seismic ASD = vn/2.8).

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

    /// Nailing of the other panel edges that goes with this boundary spacing
    /// (Table 4.2A heading), in.
    pub fn other_edges(self) -> f64 {
        match self {
            Self::S6 | Self::S4 => 6.0,
            Self::S2_5 => 4.0,
            Self::S2 => 3.0,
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
    /// High-load diaphragm with two or more lines of nails (Table 4.2B).
    pub high_load: bool,
}

/// Look up vn and Ga. Combinations the tables do not list return an error.
pub fn lookup(key: LookupKey) -> Result<TableEntry, CalcError> {
    if key.high_load {
        return lookup_high_load();
    }
    if key.blocked {
        lookup_blocked(key)
    } else {
        lookup_unblocked(key)
    }
}

/// One row of Table 4.2A: grade, nail, thickness, framing face, then
/// (vn, Ga OSB, Ga plywood) at 6, 4, 2-1/2 and 2 in boundary spacing.
type Blocked = (PanelGrade, CommonNail, PanelThickness, FramingFace, [(f64, f64, f64); 4]);

/// One row of Table 4.2C: the same, for Case 1 and then Cases 2 to 6.
type Unblocked = (PanelGrade, CommonNail, PanelThickness, FramingFace, [(f64, f64, f64); 2]);

use CommonNail::{N6d, N8d, N10d};
use FramingFace::{ThreeInch, TwoInch};
use PanelGrade::{RatedSheathing, StructuralI};
use PanelThickness::{T3_8, T7_16, T15_32, T19_32};

/// Table 4.2A, blocked. vn is the wind column of SDPWS 2015, which the 2021
/// edition keeps as its one nominal value; vn/2.8 gives the ASD seismic
/// values APA prints (Form L350), which every row was compared with.
const BLOCKED: &[Blocked] = &[
    (StructuralI, N8d, T3_8, TwoInch, [(755.0, 14.0, 11.0), (1010.0, 9.0, 7.5), (1485.0, 13.0, 10.0), (1680.0, 21.0, 15.0)]),
    (StructuralI, N8d, T3_8, ThreeInch, [(840.0, 12.0, 10.0), (1120.0, 7.5, 6.5), (1680.0, 10.0, 9.0), (1890.0, 18.0, 13.0)]),
    (StructuralI, N10d, T15_32, TwoInch, [(895.0, 24.0, 17.0), (1190.0, 15.0, 12.0), (1790.0, 20.0, 15.0), (2045.0, 31.0, 21.0)]),
    (StructuralI, N10d, T15_32, ThreeInch, [(1010.0, 20.0, 15.0), (1345.0, 12.0, 9.5), (2015.0, 16.0, 13.0), (2295.0, 26.0, 18.0)]),
    (RatedSheathing, N6d, T3_8, TwoInch, [(520.0, 13.0, 9.5), (700.0, 7.0, 6.0), (1050.0, 10.0, 8.0), (1175.0, 18.0, 12.0)]),
    (RatedSheathing, N6d, T3_8, ThreeInch, [(590.0, 10.0, 8.0), (785.0, 5.5, 5.0), (1175.0, 8.5, 7.0), (1330.0, 14.0, 10.0)]),
    (RatedSheathing, N8d, T3_8, TwoInch, [(670.0, 15.0, 11.0), (895.0, 9.5, 7.5), (1345.0, 13.0, 9.5), (1525.0, 21.0, 13.0)]),
    (RatedSheathing, N8d, T3_8, ThreeInch, [(755.0, 12.0, 9.5), (1010.0, 7.5, 6.0), (1510.0, 11.0, 8.5), (1710.0, 18.0, 12.0)]),
    (RatedSheathing, N8d, T7_16, TwoInch, [(715.0, 14.0, 10.0), (950.0, 8.5, 7.0), (1415.0, 12.0, 9.5), (1610.0, 20.0, 13.0)]),
    (RatedSheathing, N8d, T7_16, ThreeInch, [(800.0, 11.0, 9.0), (1065.0, 7.0, 6.0), (1595.0, 10.0, 8.0), (1805.0, 17.0, 12.0)]),
    (RatedSheathing, N8d, T15_32, TwoInch, [(755.0, 13.0, 9.5), (1010.0, 7.5, 6.5), (1485.0, 11.0, 8.5), (1680.0, 19.0, 13.0)]),
    (RatedSheathing, N8d, T15_32, ThreeInch, [(840.0, 10.0, 8.5), (1120.0, 6.0, 5.5), (1680.0, 9.0, 7.5), (1890.0, 15.0, 11.0)]),
    (RatedSheathing, N10d, T15_32, TwoInch, [(810.0, 25.0, 15.0), (1080.0, 15.0, 11.0), (1610.0, 21.0, 14.0), (1835.0, 33.0, 18.0)]),
    (RatedSheathing, N10d, T15_32, ThreeInch, [(910.0, 21.0, 14.0), (1205.0, 12.0, 9.5), (1820.0, 17.0, 12.0), (2060.0, 28.0, 16.0)]),
    (RatedSheathing, N10d, T19_32, TwoInch, [(895.0, 21.0, 14.0), (1190.0, 13.0, 9.5), (1790.0, 18.0, 12.0), (2045.0, 28.0, 17.0)]),
    (RatedSheathing, N10d, T19_32, ThreeInch, [(1010.0, 17.0, 12.0), (1345.0, 10.0, 8.0), (2015.0, 14.0, 11.0), (2295.0, 24.0, 15.0)]),
];

/// Table 4.2C, unblocked, 6 in at supported edges.
const UNBLOCKED: &[Unblocked] = &[
    (StructuralI, N8d, T3_8, TwoInch, [(670.0, 8.5, 7.0), (505.0, 6.0, 4.5)]),
    (StructuralI, N8d, T3_8, ThreeInch, [(740.0, 7.5, 6.0), (560.0, 5.0, 4.0)]),
    (StructuralI, N10d, T15_32, TwoInch, [(800.0, 14.0, 10.0), (600.0, 9.5, 7.0)]),
    (StructuralI, N10d, T15_32, ThreeInch, [(895.0, 12.0, 9.0), (670.0, 8.0, 6.0)]),
    (RatedSheathing, N6d, T3_8, TwoInch, [(460.0, 7.5, 5.5), (350.0, 5.0, 4.0)]),
    (RatedSheathing, N6d, T3_8, ThreeInch, [(520.0, 6.0, 4.5), (390.0, 4.0, 3.0)]),
    (RatedSheathing, N8d, T3_8, TwoInch, [(600.0, 9.0, 6.5), (450.0, 6.0, 4.5)]),
    (RatedSheathing, N8d, T3_8, ThreeInch, [(670.0, 7.5, 5.5), (505.0, 5.0, 3.5)]),
    (RatedSheathing, N8d, T7_16, TwoInch, [(645.0, 8.5, 6.0), (475.0, 5.5, 4.0)]),
    (RatedSheathing, N8d, T7_16, ThreeInch, [(715.0, 7.0, 5.5), (530.0, 4.5, 3.5)]),
    (RatedSheathing, N8d, T15_32, TwoInch, [(670.0, 7.5, 5.5), (505.0, 5.0, 4.0)]),
    (RatedSheathing, N8d, T15_32, ThreeInch, [(740.0, 6.5, 5.0), (560.0, 4.0, 3.5)]),
    (RatedSheathing, N10d, T15_32, TwoInch, [(715.0, 15.0, 9.0), (530.0, 10.0, 6.0)]),
    (RatedSheathing, N10d, T15_32, ThreeInch, [(810.0, 12.0, 8.0), (600.0, 8.0, 5.5)]),
    (RatedSheathing, N10d, T19_32, TwoInch, [(800.0, 13.0, 8.5), (600.0, 8.5, 5.5)]),
    (RatedSheathing, N10d, T19_32, ThreeInch, [(895.0, 10.0, 7.5), (670.0, 7.0, 5.0)]),
];

/// The table's grade of a panel and nail. Structural I has its own rows
/// only at the thinnest panel for each nail; a thicker Structural I panel
/// is at least as strong, so it reads its thinner Structural I row or the
/// sheathing row of its own thickness, whichever is higher.
fn best<'a, const N: usize>(
    rows: &'a [(PanelGrade, CommonNail, PanelThickness, FramingFace, [(f64, f64, f64); N])],
    key: &LookupKey,
    col: usize,
) -> Option<&'a (f64, f64, f64)> {
    rows.iter()
        .filter(|r| r.1 == key.nail && r.3 == key.face)
        .filter(|r| match (key.grade, r.0) {
            (StructuralI, StructuralI) => r.2.inches() <= key.thickness.inches(),
            (_, RatedSheathing) => r.2 == key.thickness,
            _ => false,
        })
        .map(|r| &r.4[col])
        .max_by(|a, b| a.0.total_cmp(&b.0))
}

fn entry(row: &(f64, f64, f64), material: PanelMaterial, table: &'static str) -> TableEntry {
    let ga = match material {
        PanelMaterial::Osb => row.1,
        PanelMaterial::Plywood => row.2,
    };
    TableEntry { vn: row.0, ga, table }
}

fn lookup_blocked(key: LookupKey) -> Result<TableEntry, CalcError> {
    // Close nailing splits 2x framing. Said first, with what to change.
    if key.face == TwoInch && matches!(key.spacing, NailSpacing::S2 | NailSpacing::S2_5) {
        return Err(CalcError::Invalid(format!(
            "{} nailing needs 3 in nominal framing at panel edges (SDPWS 4.2.7.1): set Framing width to 3 in nominal",
            key.spacing.label()
        )));
    }
    let col = match key.spacing {
        NailSpacing::S6 => 0,
        NailSpacing::S4 => 1,
        NailSpacing::S2_5 => 2,
        NailSpacing::S2 => 3,
    };
    best(BLOCKED, &key, col).map(|r| entry(r, key.material, "SDPWS 2021 Table 4.2A")).ok_or_else(|| {
        CalcError::Invalid(format!(
            "SDPWS Table 4.2A has no blocked entry for {} {} {} {} on {} framing at {}",
            key.grade.label(),
            key.thickness.label(),
            key.material.label(),
            key.nail.label(),
            key.face.label(),
            key.spacing.label(),
        ))
    })
}

fn lookup_unblocked(key: LookupKey) -> Result<TableEntry, CalcError> {
    if key.spacing != NailSpacing::S6 {
        return Err(CalcError::Invalid(
            "Unblocked diaphragms are tabulated at 6 in nail spacing only (SDPWS Table 4.2C)".into(),
        ));
    }
    let col = match key.case.unblocked_group() {
        UnblockedGroup::Case1 => 0,
        UnblockedGroup::Cases2to6 => 1,
    };
    best(UNBLOCKED, &key, col).map(|r| entry(r, key.material, "SDPWS 2021 Table 4.2C")).ok_or_else(|| {
        CalcError::Invalid(format!(
            "SDPWS Table 4.2C has no unblocked entry for {} {} {} {} {}",
            key.grade.label(),
            key.thickness.label(),
            key.nail.label(),
            key.case.label(),
            key.spacing.label(),
        ))
    })
}

/// Table 4.2B lists high-load diaphragms by lines of nails and width of the
/// nailed face, which this sheet does not ask for. The engineer types vn
/// and Ga from the printed table.
fn lookup_high_load() -> Result<TableEntry, CalcError> {
    Err(CalcError::Invalid(
        "High-load diaphragms: type vn and Ga from SDPWS Table 4.2B in Sheathing capacity factors".into(),
    ))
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

    /// APA Form L350, "Recommended shear" (ASD, seismic), sheathing on 2x
    /// and 3x framing: vn / 2.8 lands within the tables' rounding.
    #[test]
    fn asd_seismic_values_match_apa() {
        let apa = [
            (N8d, T7_16, TwoInch, [255.0, 340.0, 505.0, 575.0]),
            (N8d, T7_16, ThreeInch, [285.0, 380.0, 570.0, 645.0]),
            (N8d, T15_32, TwoInch, [270.0, 360.0, 530.0, 600.0]),
            (N8d, T15_32, ThreeInch, [300.0, 400.0, 600.0, 675.0]),
            (N10d, T15_32, TwoInch, [290.0, 385.0, 575.0, 655.0]),
            (N10d, T15_32, ThreeInch, [325.0, 430.0, 650.0, 735.0]),
            (N10d, T19_32, TwoInch, [320.0, 425.0, 640.0, 730.0]),
            (N10d, T19_32, ThreeInch, [360.0, 480.0, 720.0, 820.0]),
        ];
        for (nail, t, face, asd) in apa {
            let row = BLOCKED.iter().find(|r| r.0 == RatedSheathing && r.1 == nail && r.2 == t && r.3 == face).unwrap();
            for (e, a) in row.4.iter().zip(asd) {
                assert!((e.0 / 2.8 - a).abs() < 1.5, "{nail:?} {t:?} {face:?}: {} against {a}", e.0 / 2.8);
            }
        }
    }

    #[test]
    fn a_thicker_structural_i_panel_is_never_weaker_than_sheathing() {
        let s = LookupKey { thickness: T19_32, ..blocked_10d_15_32() };
        let one = LookupKey { grade: StructuralI, ..s };
        assert!(lookup(one).unwrap().vn >= lookup(s).unwrap().vn);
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
