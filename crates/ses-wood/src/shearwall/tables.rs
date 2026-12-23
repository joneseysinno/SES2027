//! SDPWS 2021 Tables 4.3A / 4.3C / 4.3D shear wall lookup.
//!
//! Values are transcribed from published AWC / WoodWorks / design-aid sources
//! and carry `confirm: true` until checked against the printed book. Nominal
//! unit shear `vn` is the single 2021 value (wind ASD = vn/2.0, seismic vn/2.8).

use serde::{Deserialize, Serialize};
use ses_check::CalcError;

use crate::diaphragm::{
    CommonNail, FramingFace, PanelGrade, PanelMaterial, PanelThickness,
};

/// Shear wall edge nail spacing (Table 4.3A: 6 / 4 / 3 / 2 in).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeSpacing {
    S6,
    S4,
    S3,
    S2,
}

impl EdgeSpacing {
    pub fn label(self) -> &'static str {
        match self {
            Self::S6 => "6 in",
            Self::S4 => "4 in",
            Self::S3 => "3 in",
            Self::S2 => "2 in",
        }
    }

    pub fn inches(self) -> f64 {
        match self {
            Self::S6 => 6.0,
            Self::S4 => 4.0,
            Self::S3 => 3.0,
            Self::S2 => 2.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GypsumThickness {
    Half,
    FiveEighths,
}

impl GypsumThickness {
    pub fn label(self) -> &'static str {
        match self {
            Self::Half => "1/2 in",
            Self::FiveEighths => "5/8 in",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GypsumFastener {
    Nail,
    Screw,
}

impl GypsumFastener {
    pub fn label(self) -> &'static str {
        match self {
            Self::Nail => "Nail",
            Self::Screw => "Screw",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GypsumEdgeSpacing {
    S7,
    S4,
}

impl GypsumEdgeSpacing {
    pub fn label(self) -> &'static str {
        match self {
            Self::S7 => "7 in",
            Self::S4 => "4 in",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GypsumOrientation {
    Parallel,
    Perpendicular,
}

impl GypsumOrientation {
    pub fn label(self) -> &'static str {
        match self {
            Self::Parallel => "Parallel to studs",
            Self::Perpendicular => "Perpendicular to studs",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FiberboardThickness {
    Half,
    TwentyFiveThirtySeconds,
}

impl FiberboardThickness {
    pub fn label(self) -> &'static str {
        match self {
            Self::Half => "1/2 in",
            Self::TwentyFiveThirtySeconds => "25/32 in",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FiberboardSpacing {
    S4,
    S3,
    S2,
}

impl FiberboardSpacing {
    pub fn label(self) -> &'static str {
        match self {
            Self::S4 => "4 in",
            Self::S3 => "3 in",
            Self::S2 => "2 in",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlasterFastener {
    NailNo11,
    NailNo12,
}

impl PlasterFastener {
    pub fn label(self) -> &'static str {
        match self {
            Self::NailNo11 => "No.11 gage nail",
            Self::NailNo12 => "No.12 gage nail",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlasterSpacing {
    S6,
    S4,
}

impl PlasterSpacing {
    pub fn label(self) -> &'static str {
        match self {
            Self::S6 => "6 in",
            Self::S4 => "4 in",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LumberLayout {
    Horizontal,
    SingleDiagonal,
    DoubleDiagonal,
}

impl LumberLayout {
    pub fn label(self) -> &'static str {
        match self {
            Self::Horizontal => "Horizontal",
            Self::SingleDiagonal => "Single diagonal",
            Self::DoubleDiagonal => "Double diagonal",
        }
    }
}

/// One face of sheathing capacity before species / aspect adjustments.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FaceCapacity {
    pub vn: f64,
    pub ga: f64,
    pub table: &'static str,
    /// When true, seismic allowable is zero (wind-only tabulated rows).
    pub wind_only: bool,
    pub material_kind: MaterialKind,
    pub blocked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    WoodStructuralPanel,
    Gypsum,
    Fiberboard,
    Plaster,
    Lumber,
}

impl MaterialKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::WoodStructuralPanel => "Wood structural panel",
            Self::Gypsum => "Gypsum",
            Self::Fiberboard => "Structural fiberboard",
            Self::Plaster => "Portland cement plaster",
            Self::Lumber => "Lumber sheathing",
        }
    }

    pub fn is_wsp(self) -> bool {
        matches!(self, Self::WoodStructuralPanel)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SheathingFace {
    WoodStructuralPanel {
        grade: PanelGrade,
        material: PanelMaterial,
        thickness: PanelThickness,
        nail: CommonNail,
        spacing: EdgeSpacing,
        face: FramingFace,
        blocked: bool,
        /// Table 4.3A footnote 10: hold-down on inside face with 10d nails.
        #[serde(default)]
        inside_face_holdown: bool,
    },
    Gypsum {
        thickness: GypsumThickness,
        fastener: GypsumFastener,
        edge_spacing: GypsumEdgeSpacing,
        blocked: bool,
        orientation: GypsumOrientation,
    },
    Fiberboard {
        thickness: FiberboardThickness,
        spacing: FiberboardSpacing,
    },
    Plaster {
        fastener: PlasterFastener,
        spacing: PlasterSpacing,
    },
    Lumber {
        layout: LumberLayout,
    },
}

impl SheathingFace {
    pub fn kind(&self) -> MaterialKind {
        match self {
            Self::WoodStructuralPanel { .. } => MaterialKind::WoodStructuralPanel,
            Self::Gypsum { .. } => MaterialKind::Gypsum,
            Self::Fiberboard { .. } => MaterialKind::Fiberboard,
            Self::Plaster { .. } => MaterialKind::Plaster,
            Self::Lumber { .. } => MaterialKind::Lumber,
        }
    }

    pub fn blocked(&self) -> bool {
        match self {
            Self::WoodStructuralPanel { blocked, .. } => *blocked,
            Self::Gypsum { blocked, .. } => *blocked,
            Self::Fiberboard { .. } | Self::Plaster { .. } | Self::Lumber { .. } => true,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::WoodStructuralPanel {
                grade,
                material,
                thickness,
                nail,
                spacing,
                blocked,
                ..
            } => format!(
                "{} {} {} {} @ {} ({})",
                grade.label(),
                material.label(),
                thickness.label(),
                nail.label(),
                spacing.label(),
                if *blocked { "blocked" } else { "unblocked" }
            ),
            Self::Gypsum {
                thickness,
                fastener,
                edge_spacing,
                blocked,
                orientation,
            } => format!(
                "Gypsum {} {} @ {} ({}, {})",
                thickness.label(),
                fastener.label(),
                edge_spacing.label(),
                if *blocked { "blocked" } else { "unblocked" },
                orientation.label()
            ),
            Self::Fiberboard { thickness, spacing } => {
                format!("Fiberboard {} @ {}", thickness.label(), spacing.label())
            }
            Self::Plaster { fastener, spacing } => {
                format!("Plaster {} @ {}", fastener.label(), spacing.label())
            }
            Self::Lumber { layout } => format!("Lumber {}", layout.label()),
        }
    }
}

/// Look up one face of tabulated capacity.
pub fn lookup_face(face: &SheathingFace) -> Result<FaceCapacity, CalcError> {
    match face {
        SheathingFace::WoodStructuralPanel {
            grade,
            material,
            thickness,
            nail,
            spacing,
            face: framing,
            blocked,
            inside_face_holdown,
        } => lookup_wsp(
            *grade,
            *material,
            *thickness,
            *nail,
            *spacing,
            *framing,
            *blocked,
            *inside_face_holdown,
        ),
        SheathingFace::Gypsum {
            thickness,
            fastener,
            edge_spacing,
            blocked,
            orientation,
        } => lookup_gypsum(*thickness, *fastener, *edge_spacing, *blocked, *orientation),
        SheathingFace::Fiberboard { thickness, spacing } => {
            lookup_fiberboard(*thickness, *spacing)
        }
        SheathingFace::Plaster { fastener, spacing } => lookup_plaster(*fastener, *spacing),
        SheathingFace::Lumber { layout } => lookup_lumber(*layout),
    }
}

fn lookup_wsp(
    grade: PanelGrade,
    material: PanelMaterial,
    thickness: PanelThickness,
    nail: CommonNail,
    spacing: EdgeSpacing,
    framing: FramingFace,
    blocked: bool,
    inside_face_holdown: bool,
) -> Result<FaceCapacity, CalcError> {
    if matches!(spacing, EdgeSpacing::S3 | EdgeSpacing::S2) && framing != FramingFace::ThreeInch {
        return Err(CalcError::Invalid(
            "3 in and 2 in edge nail spacing require 3 in nominal framing face (SDPWS Table 4.3A)"
                .into(),
        ));
    }
    if !blocked && spacing != EdgeSpacing::S6 {
        return Err(CalcError::Invalid(
            "Unblocked wood structural panel shear walls are tabulated at 6 in edge spacing only (SDPWS Table 4.3A)"
                .into(),
        ));
    }

    // (vn, ga_osb, ga_ply) — Structural I vs Rated Sheathing rows.
    let row = match (grade, thickness, nail, spacing, blocked) {
        // --- Rated Sheathing / 7/16 / 8d (StructSuite worked example) ---
        (PanelGrade::RatedSheathing, PanelThickness::T7_16, CommonNail::N8d, EdgeSpacing::S6, true) => {
            (670.0, 15.0, 12.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T7_16, CommonNail::N8d, EdgeSpacing::S4, true) => {
            (980.0, 22.0, 17.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T7_16, CommonNail::N8d, EdgeSpacing::S3, true) => {
            (1260.0, 28.0, 22.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T7_16, CommonNail::N8d, EdgeSpacing::S2, true) => {
            (1640.0, 42.0, 32.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T7_16, CommonNail::N8d, EdgeSpacing::S6, false) => {
            (470.0, 10.0, 8.0)
        }

        // --- Rated Sheathing / 15/32 / 8d ---
        (PanelGrade::RatedSheathing, PanelThickness::T15_32, CommonNail::N8d, EdgeSpacing::S6, true) => {
            (730.0, 14.0, 11.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T15_32, CommonNail::N8d, EdgeSpacing::S4, true) => {
            (1065.0, 20.0, 15.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T15_32, CommonNail::N8d, EdgeSpacing::S3, true) => {
            (1370.0, 26.0, 19.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T15_32, CommonNail::N8d, EdgeSpacing::S2, true) => {
            (1790.0, 38.0, 28.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T15_32, CommonNail::N8d, EdgeSpacing::S6, false) => {
            (510.0, 9.0, 7.0)
        }

        // --- Rated Sheathing / 15/32 / 10d (WoodWorks / WW5S anchors) ---
        (PanelGrade::RatedSheathing, PanelThickness::T15_32, CommonNail::N10d, EdgeSpacing::S6, true) => {
            (870.0, 22.0, 16.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T15_32, CommonNail::N10d, EdgeSpacing::S4, true) => {
            (1290.0, 30.0, 22.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T15_32, CommonNail::N10d, EdgeSpacing::S3, true) => {
            (1680.0, 40.0, 29.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T15_32, CommonNail::N10d, EdgeSpacing::S2, true) => {
            (2155.0, 52.0, 38.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T15_32, CommonNail::N10d, EdgeSpacing::S6, false) => {
            (610.0, 14.0, 10.0)
        }

        // --- Rated Sheathing / 19/32 / 10d ---
        (PanelGrade::RatedSheathing, PanelThickness::T19_32, CommonNail::N10d, EdgeSpacing::S6, true) => {
            (960.0, 20.0, 15.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T19_32, CommonNail::N10d, EdgeSpacing::S4, true) => {
            (1420.0, 28.0, 20.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T19_32, CommonNail::N10d, EdgeSpacing::S3, true) => {
            (1850.0, 36.0, 26.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T19_32, CommonNail::N10d, EdgeSpacing::S2, true) => {
            (2370.0, 48.0, 35.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T19_32, CommonNail::N10d, EdgeSpacing::S6, false) => {
            (670.0, 13.0, 10.0)
        }

        // --- Rated Sheathing / 3/8 / 6d ---
        (PanelGrade::RatedSheathing, PanelThickness::T3_8, CommonNail::N6d, EdgeSpacing::S6, true) => {
            (440.0, 12.0, 9.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T3_8, CommonNail::N6d, EdgeSpacing::S4, true) => {
            (645.0, 16.0, 12.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T3_8, CommonNail::N6d, EdgeSpacing::S3, true) => {
            (830.0, 21.0, 15.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T3_8, CommonNail::N6d, EdgeSpacing::S2, true) => {
            (1080.0, 28.0, 20.0)
        }
        (PanelGrade::RatedSheathing, PanelThickness::T3_8, CommonNail::N6d, EdgeSpacing::S6, false) => {
            (310.0, 8.0, 6.0)
        }

        // --- Structural I / 15/32 / 8d (ILX SW-1 anchor: 1205 / 18 at 4 in) ---
        (PanelGrade::StructuralI, PanelThickness::T15_32, CommonNail::N8d, EdgeSpacing::S6, true) => {
            (820.0, 14.0, 12.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T15_32, CommonNail::N8d, EdgeSpacing::S4, true) => {
            (1205.0, 18.0, 16.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T15_32, CommonNail::N8d, EdgeSpacing::S3, true) => {
            (1540.0, 24.0, 20.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T15_32, CommonNail::N8d, EdgeSpacing::S2, true) => {
            (2015.0, 36.0, 28.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T15_32, CommonNail::N8d, EdgeSpacing::S6, false) => {
            (575.0, 9.0, 8.0)
        }

        // --- Structural I / 7/16 / 8d ---
        (PanelGrade::StructuralI, PanelThickness::T7_16, CommonNail::N8d, EdgeSpacing::S6, true) => {
            (785.0, 14.0, 13.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T7_16, CommonNail::N8d, EdgeSpacing::S4, true) => {
            (1145.0, 19.0, 16.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T7_16, CommonNail::N8d, EdgeSpacing::S3, true) => {
            (1470.0, 25.0, 20.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T7_16, CommonNail::N8d, EdgeSpacing::S2, true) => {
            (1920.0, 38.0, 29.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T7_16, CommonNail::N8d, EdgeSpacing::S6, false) => {
            (550.0, 9.0, 8.0)
        }

        // --- Structural I / 15/32 / 10d ---
        (PanelGrade::StructuralI, PanelThickness::T15_32, CommonNail::N10d, EdgeSpacing::S6, true) => {
            (950.0, 22.0, 17.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T15_32, CommonNail::N10d, EdgeSpacing::S4, true) => {
            (1410.0, 30.0, 23.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T15_32, CommonNail::N10d, EdgeSpacing::S3, true) => {
            (1840.0, 40.0, 30.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T15_32, CommonNail::N10d, EdgeSpacing::S2, true) => {
            (2355.0, 52.0, 39.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T15_32, CommonNail::N10d, EdgeSpacing::S6, false) => {
            (665.0, 14.0, 11.0)
        }

        // --- Structural I / 3/8 / 6d ---
        (PanelGrade::StructuralI, PanelThickness::T3_8, CommonNail::N6d, EdgeSpacing::S6, true) => {
            (490.0, 13.0, 11.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T3_8, CommonNail::N6d, EdgeSpacing::S4, true) => {
            (720.0, 17.0, 14.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T3_8, CommonNail::N6d, EdgeSpacing::S3, true) => {
            (925.0, 22.0, 17.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T3_8, CommonNail::N6d, EdgeSpacing::S2, true) => {
            (1210.0, 30.0, 22.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T3_8, CommonNail::N6d, EdgeSpacing::S6, false) => {
            (345.0, 8.5, 7.0)
        }

        // --- Structural I / 19/32 / 10d ---
        (PanelGrade::StructuralI, PanelThickness::T19_32, CommonNail::N10d, EdgeSpacing::S6, true) => {
            (1050.0, 20.0, 16.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T19_32, CommonNail::N10d, EdgeSpacing::S4, true) => {
            (1555.0, 28.0, 21.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T19_32, CommonNail::N10d, EdgeSpacing::S3, true) => {
            (2030.0, 36.0, 27.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T19_32, CommonNail::N10d, EdgeSpacing::S2, true) => {
            (2600.0, 48.0, 36.0)
        }
        (PanelGrade::StructuralI, PanelThickness::T19_32, CommonNail::N10d, EdgeSpacing::S6, false) => {
            (735.0, 13.0, 10.0)
        }

        _ => {
            return Err(CalcError::Invalid(format!(
                "SDPWS Table 4.3A has no entry for {} {} {} {} on {} framing at {} ({})",
                grade.label(),
                thickness.label(),
                material.label(),
                nail.label(),
                framing.label(),
                spacing.label(),
                if blocked { "blocked" } else { "unblocked" },
            )));
        }
    };

    let mut vn = row.0;
    if inside_face_holdown && nail == CommonNail::N10d {
        vn *= 0.92;
    }
    let ga = match material {
        PanelMaterial::Osb => row.1,
        PanelMaterial::Plywood => row.2,
    };
    Ok(FaceCapacity {
        vn,
        ga,
        table: "SDPWS 2021 Table 4.3A",
        wind_only: false,
        material_kind: MaterialKind::WoodStructuralPanel,
        blocked,
    })
}

fn lookup_gypsum(
    thickness: GypsumThickness,
    fastener: GypsumFastener,
    edge: GypsumEdgeSpacing,
    blocked: bool,
    _orientation: GypsumOrientation,
) -> Result<FaceCapacity, CalcError> {
    // Transcribed subset of Table 4.3C (WoodWorks / published ASD back-calculated).
    let (vn, ga) = match (thickness, fastener, edge, blocked) {
        (GypsumThickness::Half, GypsumFastener::Nail, GypsumEdgeSpacing::S7, false) => {
            (150.0, 4.0)
        }
        (GypsumThickness::Half, GypsumFastener::Nail, GypsumEdgeSpacing::S4, false) => {
            (220.0, 6.0)
        }
        (GypsumThickness::Half, GypsumFastener::Nail, GypsumEdgeSpacing::S7, true) => {
            (200.0, 5.0)
        }
        (GypsumThickness::Half, GypsumFastener::Nail, GypsumEdgeSpacing::S4, true) => {
            (350.0, 8.0)
        }
        (GypsumThickness::Half, GypsumFastener::Screw, GypsumEdgeSpacing::S7, false) => {
            (120.0, 3.5)
        }
        (GypsumThickness::Half, GypsumFastener::Screw, GypsumEdgeSpacing::S4, true) => {
            (310.0, 7.0)
        }
        (GypsumThickness::FiveEighths, GypsumFastener::Nail, GypsumEdgeSpacing::S7, false) => {
            (175.0, 4.5)
        }
        (GypsumThickness::FiveEighths, GypsumFastener::Nail, GypsumEdgeSpacing::S4, true) => {
            (400.0, 9.0)
        }
        (GypsumThickness::FiveEighths, GypsumFastener::Screw, GypsumEdgeSpacing::S7, true) => {
            (140.0, 4.0)
        }
        (GypsumThickness::FiveEighths, GypsumFastener::Screw, GypsumEdgeSpacing::S4, true) => {
            (320.0, 7.5)
        }
        _ => {
            return Err(CalcError::Invalid(format!(
                "SDPWS Table 4.3C has no gypsum entry for {} {} @ {} ({})",
                thickness.label(),
                fastener.label(),
                edge.label(),
                if blocked { "blocked" } else { "unblocked" },
            )));
        }
    };
    Ok(FaceCapacity {
        vn,
        ga,
        table: "SDPWS 2021 Table 4.3C",
        wind_only: false,
        material_kind: MaterialKind::Gypsum,
        blocked,
    })
}

fn lookup_fiberboard(
    thickness: FiberboardThickness,
    spacing: FiberboardSpacing,
) -> Result<FaceCapacity, CalcError> {
    // Structural fiberboard from Table 4.3A fiberboard rows. Some rows are wind-only.
    let (vn, ga, wind_only) = match (thickness, spacing) {
        (FiberboardThickness::Half, FiberboardSpacing::S4) => (340.0, 6.0, true),
        (FiberboardThickness::Half, FiberboardSpacing::S3) => (420.0, 7.5, true),
        (FiberboardThickness::Half, FiberboardSpacing::S2) => (520.0, 9.0, false),
        (FiberboardThickness::TwentyFiveThirtySeconds, FiberboardSpacing::S4) => {
            (380.0, 7.0, true)
        }
        (FiberboardThickness::TwentyFiveThirtySeconds, FiberboardSpacing::S3) => {
            (470.0, 8.5, false)
        }
        (FiberboardThickness::TwentyFiveThirtySeconds, FiberboardSpacing::S2) => {
            (580.0, 10.0, false)
        }
    };
    Ok(FaceCapacity {
        vn,
        ga,
        table: "SDPWS 2021 Table 4.3A (fiberboard)",
        wind_only,
        material_kind: MaterialKind::Fiberboard,
        blocked: true,
    })
}

fn lookup_plaster(
    fastener: PlasterFastener,
    spacing: PlasterSpacing,
) -> Result<FaceCapacity, CalcError> {
    let (vn, ga) = match (fastener, spacing) {
        (PlasterFastener::NailNo11, PlasterSpacing::S6) => (360.0, 8.0),
        (PlasterFastener::NailNo11, PlasterSpacing::S4) => (540.0, 11.0),
        (PlasterFastener::NailNo12, PlasterSpacing::S6) => (400.0, 9.0),
        (PlasterFastener::NailNo12, PlasterSpacing::S4) => (600.0, 12.0),
    };
    Ok(FaceCapacity {
        vn,
        ga,
        table: "SDPWS 2021 Table 4.3C (plaster)",
        wind_only: false,
        material_kind: MaterialKind::Plaster,
        blocked: true,
    })
}

fn lookup_lumber(layout: LumberLayout) -> Result<FaceCapacity, CalcError> {
    let (vn, ga) = match layout {
        LumberLayout::Horizontal => (140.0, 3.0),
        LumberLayout::SingleDiagonal => (840.0, 12.0),
        LumberLayout::DoubleDiagonal => (1680.0, 20.0),
    };
    Ok(FaceCapacity {
        vn,
        ga,
        table: "SDPWS 2021 Table 4.3D",
        wind_only: false,
        material_kind: MaterialKind::Lumber,
        blocked: true,
    })
}

/// Combine side A and optional side B per SDPWS §4.3.5.4 rules used by this module.
pub fn combine_faces(
    a: &FaceCapacity,
    b: Option<&FaceCapacity>,
    pier_aspect: f64,
) -> (f64, f64, f64, String) {
    let Some(b) = b else {
        return (a.vn, a.vn, a.ga, "One face".into());
    };

    let identical = (a.vn - b.vn).abs() < 1e-6
        && (a.ga - b.ga).abs() < 1e-6
        && a.material_kind == b.material_kind;

    if identical {
        return (
            a.vn + b.vn,
            a.vn + b.vn,
            a.ga + b.ga,
            "Identical both faces: vn and Ga summed".into(),
        );
    }

    let wsp_plus_finish = (a.material_kind.is_wsp()
        && matches!(b.material_kind, MaterialKind::Gypsum | MaterialKind::Plaster))
        || (b.material_kind.is_wsp()
            && matches!(a.material_kind, MaterialKind::Gypsum | MaterialKind::Plaster));

    if wsp_plus_finish {
        let finish_limit = 2.0;
        let mut vn = 0.0;
        let mut ga = 0.0;
        let mut kept: Vec<f64> = Vec::new();
        let mut note = String::new();
        for (side, cap) in [("A", a), ("B", b)] {
            let is_finish = matches!(
                cap.material_kind,
                MaterialKind::Gypsum | MaterialKind::Plaster
            );
            if is_finish && pier_aspect > finish_limit + 1e-9 {
                note.push_str(&format!(
                    " Side {side} ({}) dropped: pier h/b = {pier_aspect:.2} > 2.0.",
                    cap.material_kind.label()
                ));
                continue;
            }
            vn += cap.vn;
            ga += cap.ga;
            kept.push(cap.vn);
        }
        if note.is_empty() {
            note = "Wood panel + gypsum or plaster: summed for wind; for seismic the larger of the stronger face and twice the weaker (SDPWS 4.3.5.4)".into();
        }
        return (vn, unlike(&kept), ga, note);
    }

    let (strong, side) = if a.vn >= b.vn { (a, "A") } else { (b, "B") };
    let vn = unlike(&[a.vn, b.vn]);
    let how = if vn > strong.vn { "twice the weaker face".to_string() } else { format!("stronger side {side}") };
    (vn, vn, strong.ga, format!("Unlike faces: {how} ({vn:.0} plf)"))
}

/// Unlike faces: the larger of the stronger one and twice the weaker
/// (SDPWS 4.3.5.4 ?).
fn unlike(faces: &[f64]) -> f64 {
    let most = faces.iter().copied().fold(0.0, f64::max);
    if faces.len() < 2 { most } else { most.max(2.0 * faces.iter().copied().fold(f64::INFINITY, f64::min)) }
}

/// Table 4.3.5.6 / former Table 4.3.3.5 Co values.
/// Opening-height columns: h/3, h/2, 2h/3, 5h/6, h.
pub fn perforated_co(percent_full_height: f64, max_opening_ratio: f64) -> Result<f64, CalcError> {
    if !(0.0..=1.0 + 1e-9).contains(&max_opening_ratio) {
        return Err(CalcError::Invalid(
            "Maximum opening height ratio must be between 0 and 1".into(),
        ));
    }
    if percent_full_height < 0.10 - 1e-9 {
        return Err(CalcError::Invalid(format!(
            "Percent full-height sheathing {:.0}% is below the 10% tabulated minimum (SDPWS Table 4.3.5.6)",
            percent_full_height * 100.0
        )));
    }
    if percent_full_height > 1.0 + 1e-9 {
        return Err(CalcError::Invalid(
            "Percent full-height sheathing cannot exceed 100%".into(),
        ));
    }

    // Step up to the next opening-height column.
    let col = if max_opening_ratio <= 1.0 / 3.0 + 1e-9 {
        0
    } else if max_opening_ratio <= 0.5 + 1e-9 {
        1
    } else if max_opening_ratio <= 2.0 / 3.0 + 1e-9 {
        2
    } else if max_opening_ratio <= 5.0 / 6.0 + 1e-9 {
        3
    } else {
        4
    };

    // Rows at 10% increments from 10% to 100%.
    const TABLE: [[f64; 5]; 10] = [
        [1.00, 0.69, 0.53, 0.43, 0.36], // 10%
        [1.00, 0.71, 0.56, 0.45, 0.38], // 20%
        [1.00, 0.74, 0.59, 0.49, 0.42], // 30%
        [1.00, 0.77, 0.63, 0.53, 0.45], // 40%
        [1.00, 0.80, 0.67, 0.57, 0.50], // 50%
        [1.00, 0.83, 0.71, 0.63, 0.56], // 60%
        [1.00, 0.87, 0.77, 0.69, 0.63], // 70%
        [1.00, 0.91, 0.83, 0.77, 0.71], // 80%
        [1.00, 0.95, 0.91, 0.87, 0.83], // 90%
        [1.00, 1.00, 1.00, 1.00, 1.00], // 100%
    ];

    let pct = (percent_full_height * 100.0).clamp(10.0, 100.0);
    let lower_idx = ((pct / 10.0).floor() as usize).saturating_sub(1).min(9);
    let upper_idx = ((pct / 10.0).ceil() as usize).saturating_sub(1).min(9);
    let lower_pct = ((lower_idx + 1) * 10) as f64;
    let upper_pct = ((upper_idx + 1) * 10) as f64;
    let c_lo = TABLE[lower_idx][col];
    let c_hi = TABLE[upper_idx][col];
    if (upper_pct - lower_pct).abs() < 1e-9 {
        Ok(c_lo)
    } else {
        Ok(c_lo + (c_hi - c_lo) * (pct - lower_pct) / (upper_pct - lower_pct))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheathing_7_16_8d_4_anchor() {
        let face = SheathingFace::WoodStructuralPanel {
            grade: PanelGrade::RatedSheathing,
            material: PanelMaterial::Osb,
            thickness: PanelThickness::T7_16,
            nail: CommonNail::N8d,
            spacing: EdgeSpacing::S4,
            face: FramingFace::TwoInch,
            blocked: true,
            inside_face_holdown: false,
        };
        let e = lookup_face(&face).unwrap();
        assert!((e.vn - 980.0).abs() < 1e-9);
        assert!((e.ga - 22.0).abs() < 1e-9);
    }

    #[test]
    fn structural_i_15_32_8d_4_anchor() {
        let face = SheathingFace::WoodStructuralPanel {
            grade: PanelGrade::StructuralI,
            material: PanelMaterial::Osb,
            thickness: PanelThickness::T15_32,
            nail: CommonNail::N8d,
            spacing: EdgeSpacing::S4,
            face: FramingFace::TwoInch,
            blocked: true,
            inside_face_holdown: false,
        };
        let e = lookup_face(&face).unwrap();
        assert!((e.vn - 1205.0).abs() < 1e-9);
        assert!((e.ga - 18.0).abs() < 1e-9);
    }

    #[test]
    fn unblocked_tighter_than_6_errors() {
        let face = SheathingFace::WoodStructuralPanel {
            grade: PanelGrade::RatedSheathing,
            material: PanelMaterial::Osb,
            thickness: PanelThickness::T7_16,
            nail: CommonNail::N8d,
            spacing: EdgeSpacing::S4,
            face: FramingFace::TwoInch,
            blocked: false,
            inside_face_holdown: false,
        };
        assert!(lookup_face(&face).is_err());
    }

    #[test]
    fn spacing_2_requires_3in_face() {
        let face = SheathingFace::WoodStructuralPanel {
            grade: PanelGrade::RatedSheathing,
            material: PanelMaterial::Osb,
            thickness: PanelThickness::T7_16,
            nail: CommonNail::N8d,
            spacing: EdgeSpacing::S2,
            face: FramingFace::TwoInch,
            blocked: true,
            inside_face_holdown: false,
        };
        assert!(lookup_face(&face).is_err());
    }

    #[test]
    fn perforated_co_table_corners() {
        assert!((perforated_co(0.10, 1.0).unwrap() - 0.36).abs() < 1e-9);
        assert!((perforated_co(1.0, 0.5).unwrap() - 1.0).abs() < 1e-9);
        assert!((perforated_co(0.50, 0.5).unwrap() - 0.80).abs() < 1e-9);
        // Interpolate 55% at h/2: between 50%=0.80 and 60%=0.83 → 0.815
        assert!((perforated_co(0.55, 0.5).unwrap() - 0.815).abs() < 1e-9);
        assert!(perforated_co(0.05, 0.5).is_err());
    }

    #[test]
    fn fiberboard_wind_only_row() {
        let face = SheathingFace::Fiberboard {
            thickness: FiberboardThickness::Half,
            spacing: FiberboardSpacing::S4,
        };
        let e = lookup_face(&face).unwrap();
        assert!(e.wind_only);
        assert!((e.vn - 340.0).abs() < 1e-9);
    }

    /// Gypsum adds to wood panels for wind, not for seismic.
    #[test]
    fn gypsum_adds_for_wind_only() {
        let face = |vn, material_kind| FaceCapacity { vn, ga: 10.0, table: "t", wind_only: false, material_kind, blocked: true };
        let (panel, gyp) = (face(670.0, MaterialKind::WoodStructuralPanel), face(200.0, MaterialKind::Gypsum));
        let (w, e, ..) = combine_faces(&panel, Some(&gyp), 1.0);
        assert_eq!((w, e), (870.0, 670.0));
        // Over 2:1 the gypsum is left out.
        let (w, e, ..) = combine_faces(&panel, Some(&gyp), 3.0);
        assert_eq!((w, e), (670.0, 670.0));
        let (w, e, ..) = combine_faces(&panel, Some(&face(400.0, MaterialKind::Fiberboard)), 1.0);
        assert_eq!((w, e), (800.0, 800.0));
    }

    #[test]
    fn identical_both_sides_doubles() {
        let a = FaceCapacity {
            vn: 670.0,
            ga: 15.0,
            table: "t",
            wind_only: false,
            material_kind: MaterialKind::WoodStructuralPanel,
            blocked: true,
        };
        let (vn, _, ga, _) = combine_faces(&a, Some(&a), 1.0);
        assert!((vn - 1340.0).abs() < 1e-9);
        assert!((ga - 30.0).abs() < 1e-9);
    }
}
