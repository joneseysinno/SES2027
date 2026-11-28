//! General soil values by soil type.
//!
//! These are representative single values picked inside the ranges Bowles
//! tabulates, for preliminary work only. A geotechnical report always governs.

use crate::retaining_wall::inputs::SoilSources;
use crate::retaining_wall::refs::{CodeRef, bowles_confirm};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoilPreset {
    pub id: String,
    pub name: String,
    pub uscs: String,
    /// Moist unit weight, pcf.
    pub gamma: f64,
    /// Drained friction angle, degrees.
    pub phi: f64,
    /// Cohesion, psf (reported; not used to reduce lateral pressure).
    pub cohesion: f64,
    /// Presumptive allowable bearing pressure, psf.
    pub q_allow: f64,
    pub note: String,
    /// Source of each value for soils saved to the user's library. None for the
    /// built-in table values and for library soils saved before this existed.
    #[serde(default)]
    pub sources: Option<SoilSources>,
}

fn p(
    id: &str,
    name: &str,
    uscs: &str,
    gamma: f64,
    phi: f64,
    c: f64,
    qa: f64,
    note: &str,
) -> SoilPreset {
    SoilPreset {
        id: id.into(),
        name: name.into(),
        uscs: uscs.into(),
        gamma,
        phi,
        cohesion: c,
        q_allow: qa,
        note: note.into(),
        sources: None,
    }
}

pub fn presets() -> Vec<SoilPreset> {
    vec![
        p(
            "gravel-dense",
            "Sandy gravel, dense",
            "GW / GP",
            130.0,
            36.0,
            0.0,
            4000.0,
            "Free-draining; good backfill.",
        ),
        p(
            "sand-dense",
            "Clean sand, dense",
            "SW / SP",
            120.0,
            34.0,
            0.0,
            3000.0,
            "Free-draining; good backfill.",
        ),
        p(
            "sand-loose",
            "Clean sand, loose",
            "SW / SP",
            105.0,
            29.0,
            0.0,
            2000.0,
            "Free-draining.",
        ),
        p(
            "silty-sand",
            "Silty sand",
            "SM",
            120.0,
            30.0,
            0.0,
            2000.0,
            "Drains slowly; provide wall drainage.",
        ),
        p(
            "clayey-sand",
            "Clayey sand",
            "SC",
            120.0,
            28.0,
            0.0,
            2000.0,
            "Drains poorly; provide wall drainage.",
        ),
        p(
            "silt",
            "Silt / sandy silt",
            "ML",
            110.0,
            27.0,
            0.0,
            1500.0,
            "Frost- and moisture-sensitive.",
        ),
        p(
            "lean-clay",
            "Lean clay, stiff",
            "CL",
            120.0,
            24.0,
            0.0,
            1500.0,
            "Poor backfill; drained strength shown, cohesion neglected.",
        ),
        p(
            "fat-clay",
            "Fat clay",
            "CH",
            110.0,
            20.0,
            0.0,
            1000.0,
            "Not recommended as backfill (swelling pressure not covered here).",
        ),
    ]
}

/// Where the general values come from.
pub fn preset_refs() -> Vec<CodeRef> {
    vec![
        bowles_confirm(
            "Table 2-6",
            "Representative values for angle of internal friction",
        ),
        bowles_confirm(
            "Table 3-4",
            "Empirical values for friction angle, relative density and unit weight of granular soils",
        ),
        bowles_confirm("Table 4-8", "Presumptive bearing-capacity values"),
    ]
}
