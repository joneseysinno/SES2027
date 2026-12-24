//! Sizing the wall: the schedule of wall types, each worked in full on this
//! wall, and the four ways past its openings side by side.

use serde_json::Value;
use ses_calc::Method;

use super::{
    CommonNail, DesignMethod, EdgeSpacing, FramingFace, PanelGrade, PanelMaterial, PanelThickness, SheathingFace, WoodShearwall,
    WoodShearwallInput, WoodShearwallResult, evaluate_wood_shearwall, governing,
};

/// The types a shear wall schedule lists, cheapest first: nails and one or
/// two sides, marked as plans mark them.
pub const SCHEDULE: [(&str, EdgeSpacing, bool); 7] = [
    ("SW6", EdgeSpacing::S6, false),
    ("SW4", EdgeSpacing::S4, false),
    ("SW3", EdgeSpacing::S3, false),
    ("SW2", EdgeSpacing::S2, false),
    ("SW4B", EdgeSpacing::S4, true),
    ("SW3B", EdgeSpacing::S3, true),
    ("SW2B", EdgeSpacing::S2, true),
];

/// One wall type on this wall.
#[derive(Debug, Clone, PartialEq)]
pub struct WallType {
    pub mark: String,
    pub label: String,
    pub allow_wind_plf: f64,
    pub allow_seismic_plf: f64,
    pub holdown: String,
    pub bolts: String,
    pub ratio: f64,
    pub governs: String,
    pub passes: bool,
    /// The first of the schedule that passes.
    pub suggested: bool,
    /// Its [`Method::choice`].
    pub choice: Value,
}

/// The panel the schedule nails: the sheet's own, or 7/16 in. OSB with 8d.
fn panel(i: &WoodShearwallInput) -> (PanelGrade, PanelMaterial, PanelThickness, CommonNail, bool) {
    match &i.side_a {
        SheathingFace::WoodStructuralPanel { grade, material, thickness, nail, inside_face_holdown, .. } => (*grade, *material, *thickness, *nail, *inside_face_holdown),
        _ => (PanelGrade::RatedSheathing, PanelMaterial::Osb, PanelThickness::T7_16, CommonNail::N8d, false),
    }
}

/// The wall with one type of the schedule on it.
pub fn with_type(i: &WoodShearwallInput, spacing: EdgeSpacing, both: bool) -> WoodShearwallInput {
    let (grade, material, thickness, nail, inside_face_holdown) = panel(i);
    // Panels on both faces meet on the same studs, so those are 3x too.
    let wide = both || matches!(spacing, EdgeSpacing::S3 | EdgeSpacing::S2);
    let face = SheathingFace::WoodStructuralPanel {
        grade,
        material,
        thickness,
        nail,
        spacing,
        face: if wide { FramingFace::ThreeInch } else { FramingFace::TwoInch },
        blocked: true,
        inside_face_holdown,
    };
    WoodShearwallInput { side_b: both.then(|| face.clone()), side_a: face, ..i.clone() }
}

/// "SW4: 7/16 in OSB, 8d common at 4 in, one side", or the sheathing itself
/// when it is not one of the schedule's.
pub fn type_label(i: &WoodShearwallInput) -> String {
    let known = SCHEDULE.iter().find(|(_, spacing, both)| {
        let t = with_type(i, *spacing, *both);
        t.side_a.label() == i.side_a.label() && t.side_b.as_ref().map(|b| b.label()) == i.side_b.as_ref().map(|b| b.label())
    });
    match known {
        Some((mark, spacing, both)) => {
            let (_, material, thickness, nail, _) = panel(i);
            format!("{mark}: {} {}, {} at {}, {}", thickness.label(), material.label(), nail.label(), spacing.label(), if *both { "both sides" } else { "one side" })
        }
        None => i.sheathing(),
    }
}

fn worst(r: &WoodShearwallResult) -> (f64, String) {
    governing(r).into_iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)).map(|g| (g.ratio, g.label)).unwrap_or_default()
}

fn holdown(r: &WoodShearwallResult) -> String {
    r.holdown.as_ref().map_or("none".into(), |h| h.device.model.clone())
}

/// Every type of the schedule on this wall. A portal frame has its own
/// sheathing, so it has no schedule.
pub fn wall_types(i: &WoodShearwallInput) -> Vec<WallType> {
    if i.method == DesignMethod::PortalFrame {
        return Vec::new();
    }
    let mut out: Vec<WallType> = SCHEDULE
        .iter()
        .filter_map(|(mark, spacing, both)| {
            let t = with_type(i, *spacing, *both);
            let r = evaluate_wood_shearwall(&t).ok()?;
            let (ratio, governs) = worst(&r);
            Some(WallType {
                mark: mark.to_string(),
                label: type_label(&t),
                allow_wind_plf: r.v_allow_wind_plf,
                allow_seismic_plf: r.v_allow_seismic_plf,
                holdown: holdown(&r),
                bolts: r.bolts.as_ref().map_or(String::new(), |b| format!("{} in", b.spacing_in)),
                ratio,
                governs,
                passes: r.passes,
                suggested: false,
                choice: WoodShearwall.choice(&serde_json::to_value(&t).ok()?),
            })
        })
        .collect();
    if let Some(t) = out.iter_mut().find(|t| t.passes) {
        t.suggested = true;
    }
    out
}

/// One way past the openings.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    pub method: DesignMethod,
    /// Hold-downs it takes, each of `holdown`.
    pub holdowns: usize,
    pub holdown: String,
    pub tension_lb: f64,
    pub ratio: f64,
    pub governs: String,
    pub passes: bool,
    /// Why it cannot be used here.
    pub error: Option<String>,
}

/// The same wall and loads each way. A wall with no opening has one.
pub fn ways(i: &WoodShearwallInput) -> Vec<Way> {
    if i.openings.is_empty() {
        return Vec::new();
    }
    DesignMethod::ALL
        .into_iter()
        .map(|method| {
            let blank = Way { method, holdowns: 0, holdown: String::new(), tension_lb: 0.0, ratio: f64::INFINITY, governs: String::new(), passes: false, error: None };
            match evaluate_wood_shearwall(&WoodShearwallInput { method, ..i.clone() }) {
                Err(e) => Way { error: Some(e.to_string()), ..blank },
                Ok(r) => {
                    let (ratio, governs) = worst(&r);
                    let ends = match method {
                        DesignMethod::Perforated | DesignMethod::ForceTransfer => 2,
                        _ => 2 * r.piers.len(),
                    };
                    Way {
                        holdowns: if r.holdown.is_some() { ends } else { 0 },
                        holdown: holdown(&r),
                        tension_lb: r.governing_tension_lb,
                        ratio,
                        governs,
                        passes: r.passes,
                        ..blank
                    }
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_type_that_passes_is_suggested() {
        let mut i = WoodShearwallInput::garage_door_example();
        let rows = wall_types(&i);
        assert_eq!(rows.len(), 7);
        assert_eq!(rows.iter().find(|r| r.suggested).unwrap().mark, "SW6");
        assert!(rows.windows(2).take(3).all(|w| w[1].allow_wind_plf > w[0].allow_wind_plf));
        (i.studs_16, i.wind_lb) = (false, 4000.0);
        assert_eq!(wall_types(&i).iter().find(|r| r.suggested).unwrap().mark, "SW4");
        // The row on the sheet is one of the table's.
        let own = WoodShearwall.choice(&serde_json::to_value(&i).unwrap());
        assert!(rows.iter().any(|r| r.choice == own));
    }

    #[test]
    fn four_ways_past_a_window() {
        let w = ways(&WoodShearwallInput::force_transfer_example());
        assert_eq!(w.len(), 4);
        let of = |m| w.iter().find(|x| x.method == m).unwrap();
        assert_eq!((of(DesignMethod::Segmented).holdowns, of(DesignMethod::ForceTransfer).holdowns), (4, 2));
        // Holding the ends only, with no loss for the openings, pulls least.
        assert!(of(DesignMethod::ForceTransfer).tension_lb < of(DesignMethod::Perforated).tension_lb);
        assert!(of(DesignMethod::PortalFrame).error.is_some(), "a window is not a portal");
    }
}
