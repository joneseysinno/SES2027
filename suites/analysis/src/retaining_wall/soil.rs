//! General soil values by soil type (Bowles ranges via ses-soil).

use crate::retaining_wall::inputs::SoilSources;
use serde::{Deserialize, Serialize};
use ses_check::CodeRef;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoilPreset {
    pub id: String,
    pub name: String,
    pub uscs: String,
    pub gamma: f64,
    pub phi: f64,
    pub cohesion: f64,
    pub q_allow: f64,
    pub note: String,
    #[serde(default)]
    pub sources: Option<SoilSources>,
}

pub fn presets() -> Vec<SoilPreset> {
    ses_soil::presets()
        .into_iter()
        .map(|p| SoilPreset {
            id: p.id,
            name: p.name,
            uscs: p.uscs,
            gamma: p.gamma,
            phi: p.phi,
            cohesion: p.cohesion,
            q_allow: p.q_allow,
            note: p.note,
            sources: None,
        })
        .collect()
}

pub fn preset_refs() -> Vec<CodeRef> {
    ses_soil::preset_refs()
}
