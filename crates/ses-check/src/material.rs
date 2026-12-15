//! Material traits answered by ses-concrete, ses-wood, ses-steel, and ses-cfs.

use serde::{Deserialize, Serialize};

use crate::cases::CaseLoads;
use crate::sheet::Step;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialId {
    Concrete,
    Wood,
    Steel,
    ColdFormed,
}

impl MaterialId {
    pub fn label(self) -> &'static str {
        match self {
            Self::Concrete => "Concrete",
            Self::Wood => "Wood",
            Self::Steel => "Structural steel",
            Self::ColdFormed => "Cold-formed steel",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesignMethod {
    /// Strength design (LRFD / ACI φ).
    Strength,
    /// Allowable stress design (ASD / Ω).
    Asd,
}

impl DesignMethod {
    pub fn label(self) -> &'static str {
        match self {
            Self::Strength => "LRFD / strength",
            Self::Asd => "ASD",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemberOption {
    pub material: MaterialId,
    pub method: DesignMethod,
    pub section: String,
    pub message: String,
    pub passes: bool,
    /// Governing demand / capacity.
    pub ratio: f64,
    /// Extra dead load from the chosen section, same units as the demand axial
    /// (lb for a beam reaction path, lb/ft for a wall strip). Reported so the
    /// engineer can update dead load; not folded back into the link.
    pub self_weight: f64,
    pub steps: Vec<Step>,
    /// Unfactored support reactions this option would produce.
    pub link: CaseLoads,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BeamDemand {
    /// Span, ft.
    pub span_ft: f64,
    /// Unfactored line loads by case, plf (already including tributary).
    pub loads_plf: CaseLoads,
    /// Unbraced length for lateral-torsional buckling, ft. Zero means fully braced.
    pub unbraced_ft: f64,
    /// ASCE 7 edition key of the load combinations (`asce-7-22`): the
    /// project's. Empty means the SES default.
    #[serde(default)]
    pub asce7: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BeamOption {
    pub option: MemberOption,
    pub max_moment: f64,
    pub max_shear: f64,
    pub deflection_in: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WallDemand {
    /// Height as the out-of-plane span, ft.
    pub height_ft: f64,
    /// Strip width, ft (usually 1.0).
    pub width_ft: f64,
    /// Unfactored loads on the strip (axial, out-of-plane shear, moment) by case.
    pub loads: CaseLoads,
    /// ASCE 7 edition key of the load combinations (`asce-7-22`): the
    /// project's. Empty means the SES default.
    #[serde(default)]
    pub asce7: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WallOption {
    pub option: MemberOption,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnDemand {
    /// Unbraced length, ft.
    pub length_ft: f64,
    /// Unfactored axial, shear, and moment at the top from framing members.
    pub loads: CaseLoads,
    /// ASCE 7 edition key of the load combinations (`asce-7-22`): the
    /// project's. Empty means the SES default.
    #[serde(default)]
    pub asce7: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnOption {
    pub option: MemberOption,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiaphragmDemand {
    pub span_ft: f64,
    pub depth_ft: f64,
    pub shear_plf: CaseLoads,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiaphragmOption {
    pub option: MemberOption,
}

fn unsupported(material: MaterialId, kind: &str) -> MemberOption {
    MemberOption {
        material,
        method: DesignMethod::Strength,
        section: String::new(),
        message: format!("{}: no {kind} check in this build", material.label()),
        passes: false,
        ratio: 0.0,
        self_weight: 0.0,
        steps: Vec::new(),
        link: CaseLoads::default(),
    }
}

pub trait BeamMaterial: Send + Sync {
    fn material(&self) -> MaterialId;
    fn design_beam(&self, demand: &BeamDemand) -> Vec<BeamOption> {
        let _ = demand;
        vec![BeamOption {
            option: unsupported(self.material(), "beam"),
            max_moment: 0.0,
            max_shear: 0.0,
            deflection_in: 0.0,
        }]
    }
}

pub trait WallMaterial: Send + Sync {
    fn material(&self) -> MaterialId;
    fn design_wall(&self, demand: &WallDemand) -> Vec<WallOption> {
        let _ = demand;
        vec![WallOption {
            option: unsupported(self.material(), "wall"),
        }]
    }
}

pub trait ColumnMaterial: Send + Sync {
    fn material(&self) -> MaterialId;
    fn design_column(&self, demand: &ColumnDemand) -> Vec<ColumnOption> {
        let _ = demand;
        vec![ColumnOption {
            option: unsupported(self.material(), "column"),
        }]
    }
}

pub trait DiaphragmMaterial: Send + Sync {
    fn material(&self) -> MaterialId;
    fn design_diaphragm(&self, demand: &DiaphragmDemand) -> Vec<DiaphragmOption> {
        let _ = demand;
        vec![DiaphragmOption {
            option: unsupported(self.material(), "diaphragm"),
        }]
    }
}
