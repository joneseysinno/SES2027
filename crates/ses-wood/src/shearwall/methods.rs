//! Shear wall geometry, pier layout, perforated Co, and force-transfer straps.

use serde::{Deserialize, Serialize};
use ses_check::CalcError;

use super::tables::perforated_co;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesignMethod {
    Segmented,
    Perforated,
    ForceTransfer,
}

impl DesignMethod {
    pub fn label(self) -> &'static str {
        match self {
            Self::Segmented => "Segmented",
            Self::Perforated => "Perforated",
            Self::ForceTransfer => "Force transfer around openings",
        }
    }
}

/// An opening in a shear-wall check. Check geometry for the method, not
/// a window element. A window in the building is
/// `ses_building::Thing::Opening` on the wall system.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    /// Distance from left end of wall to left edge of opening, ft.
    pub x_ft: f64,
    pub width_ft: f64,
    /// Height from bottom of wall to sill, ft.
    pub sill_ft: f64,
    pub height_ft: f64,
}

impl Opening {
    pub fn right_ft(&self) -> f64 {
        self.x_ft + self.width_ft
    }

    pub fn head_ft(&self, wall_height: f64) -> f64 {
        (self.sill_ft + self.height_ft).min(wall_height)
    }

    pub fn is_full_height(&self, wall_height: f64) -> bool {
        self.sill_ft <= 1e-6 && (wall_height - self.height_ft).abs() <= 1e-3
    }

    pub fn has_header_zone(&self, wall_height: f64) -> bool {
        self.head_ft(wall_height) + 1e-6 < wall_height
    }

    pub fn has_sill_zone(&self) -> bool {
        self.sill_ft > 1e-6
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Geometry {
    pub length_ft: f64,
    pub height_ft: f64,
    pub openings: Vec<Opening>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pier {
    pub x_ft: f64,
    pub width_ft: f64,
    pub index: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransferStrap {
    pub opening_index: usize,
    pub zone: TransferZone,
    pub zone_height_ft: f64,
    pub zone_length_ft: f64,
    pub vertical_lb: f64,
    pub horizontal_lb: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferZone {
    Header,
    Sill,
}

impl TransferZone {
    pub fn label(self) -> &'static str {
        match self {
            Self::Header => "Header",
            Self::Sill => "Sill",
        }
    }
}

impl Geometry {
    pub fn validate(&self) -> Result<(), CalcError> {
        if self.length_ft <= 0.0 || self.height_ft <= 0.0 {
            return Err(CalcError::Invalid(
                "Wall length and height must be positive".into(),
            ));
        }
        let mut sorted = self.openings.clone();
        sorted.sort_by(|a, b| a.x_ft.partial_cmp(&b.x_ft).unwrap_or(std::cmp::Ordering::Equal));
        for (i, o) in sorted.iter().enumerate() {
            if o.width_ft <= 0.0 || o.height_ft <= 0.0 {
                return Err(CalcError::Invalid(
                    "Opening width and height must be positive".into(),
                ));
            }
            if o.x_ft < -1e-9 || o.right_ft() > self.length_ft + 1e-9 {
                return Err(CalcError::Invalid(
                    "Opening must lie within the wall length".into(),
                ));
            }
            if o.sill_ft < -1e-9 || o.head_ft(self.height_ft) > self.height_ft + 1e-9 {
                return Err(CalcError::Invalid(
                    "Opening must lie within the wall height".into(),
                ));
            }
            if i > 0 {
                let prev = &sorted[i - 1];
                if o.x_ft < prev.right_ft() - 1e-9 {
                    return Err(CalcError::Invalid(
                        "Openings must not overlap".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Full-height sheathed pier segments (gaps between openings).
    pub fn piers(&self) -> Result<Vec<Pier>, CalcError> {
        self.validate()?;
        let mut sorted = self.openings.clone();
        sorted.sort_by(|a, b| a.x_ft.partial_cmp(&b.x_ft).unwrap_or(std::cmp::Ordering::Equal));
        let mut piers = Vec::new();
        let mut cursor = 0.0_f64;
        let mut idx = 0usize;
        for o in &sorted {
            if o.x_ft - cursor > 1e-6 {
                piers.push(Pier {
                    x_ft: cursor,
                    width_ft: o.x_ft - cursor,
                    index: idx,
                });
                idx += 1;
            }
            cursor = o.right_ft();
        }
        if self.length_ft - cursor > 1e-6 {
            piers.push(Pier {
                x_ft: cursor,
                width_ft: self.length_ft - cursor,
                index: idx,
            });
        }
        if piers.is_empty() {
            return Err(CalcError::Invalid(
                "Wall has no full-height sheathed length".into(),
            ));
        }
        Ok(piers)
    }

    pub fn sum_pier_width(&self) -> Result<f64, CalcError> {
        Ok(self.piers()?.iter().map(|p| p.width_ft).sum())
    }

    pub fn max_opening_height_ratio(&self) -> f64 {
        self.openings
            .iter()
            .map(|o| o.height_ft / self.height_ft)
            .fold(0.0_f64, f64::max)
    }

    pub fn require_segmented_full_height(&self) -> Result<(), CalcError> {
        for o in &self.openings {
            if !o.is_full_height(self.height_ft) {
                return Err(CalcError::Invalid(
                    "Segmented design requires full-height openings (doors). Use perforated or force-transfer for windows / partial-height openings."
                        .into(),
                ));
            }
        }
        Ok(())
    }
}

/// Aspect ratio limit from SDPWS Table 4.3.4 / 4.3.3.
pub fn aspect_limit(kind_blocked_wsp_or_fiberboard: bool) -> f64 {
    if kind_blocked_wsp_or_fiberboard {
        3.5
    } else {
        2.0
    }
}

/// Seismic capacity reduction for blocked WSP piers with h/b > 2 (and ≤ 3.5): 2b/h.
pub fn seismic_aspect_factor(height_ft: f64, pier_width_ft: f64, is_blocked_wsp: bool) -> f64 {
    if !is_blocked_wsp || pier_width_ft <= 0.0 {
        return 1.0;
    }
    let ratio = height_ft / pier_width_ft;
    if ratio > 2.0 + 1e-9 && ratio <= 3.5 + 1e-9 {
        2.0 * pier_width_ft / height_ft
    } else {
        1.0
    }
}

pub fn perforated_adjustment(
    geom: &Geometry,
) -> Result<(f64 /*Co*/, f64 /*percent*/, f64 /*max ho/h*/), CalcError> {
    let sum_b = geom.sum_pier_width()?;
    let percent = sum_b / geom.length_ft;
    let max_ratio = geom.max_opening_height_ratio().max(0.0);
    // When there are no openings, Co = 1.
    let co = if geom.openings.is_empty() {
        1.0
    } else {
        perforated_co(percent, max_ratio)?
    };
    Ok((co, percent, max_ratio))
}

/// Force-transfer corner demands for each sheathed header/sill zone.
pub fn force_transfer_straps(
    geom: &Geometry,
    unit_shear_plf: f64,
) -> Result<Vec<TransferStrap>, CalcError> {
    geom.validate()?;
    let mut straps = Vec::new();
    for (i, o) in geom.openings.iter().enumerate() {
        if o.is_full_height(geom.height_ft) {
            // Full-height openings behave as segmented gaps: no transfer zone.
            continue;
        }
        if o.has_header_zone(geom.height_ft) {
            let h_zone = geom.height_ft - o.head_ft(geom.height_ft);
            straps.push(TransferStrap {
                opening_index: i,
                zone: TransferZone::Header,
                zone_height_ft: h_zone,
                zone_length_ft: o.width_ft,
                vertical_lb: unit_shear_plf * h_zone,
                horizontal_lb: unit_shear_plf * o.width_ft,
            });
        }
        if o.has_sill_zone() {
            let h_zone = o.sill_ft;
            straps.push(TransferStrap {
                opening_index: i,
                zone: TransferZone::Sill,
                zone_height_ft: h_zone,
                zone_length_ft: o.width_ft,
                vertical_lb: unit_shear_plf * h_zone,
                horizontal_lb: unit_shear_plf * o.width_ft,
            });
        }
    }
    Ok(straps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_piers_two_doors() {
        let g = Geometry {
            length_ft: 20.0,
            height_ft: 10.0,
            openings: vec![
                Opening {
                    x_ft: 4.0,
                    width_ft: 3.0,
                    sill_ft: 0.0,
                    height_ft: 10.0,
                },
                Opening {
                    x_ft: 12.0,
                    width_ft: 4.0,
                    sill_ft: 0.0,
                    height_ft: 10.0,
                },
            ],
        };
        let piers = g.piers().unwrap();
        assert_eq!(piers.len(), 3);
        assert!((piers[0].width_ft - 4.0).abs() < 1e-9);
        assert!((piers[1].width_ft - 5.0).abs() < 1e-9);
        assert!((piers[2].width_ft - 4.0).abs() < 1e-9);
        assert!((g.sum_pier_width().unwrap() - 13.0).abs() < 1e-9);
    }

    #[test]
    fn seismic_aspect_3_to_1() {
        let f = seismic_aspect_factor(9.0, 3.0, true);
        assert!((f - 2.0 / 3.0).abs() < 1e-9);
        assert!((seismic_aspect_factor(9.0, 3.0, false) - 1.0).abs() < 1e-9);
        assert!((seismic_aspect_factor(9.0, 5.0, true) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn ftao_strap_forces() {
        let g = Geometry {
            length_ft: 16.0,
            height_ft: 10.0,
            openings: vec![Opening {
                x_ft: 4.0,
                width_ft: 4.0,
                sill_ft: 3.0,
                height_ft: 4.0,
            }],
        };
        let straps = force_transfer_straps(&g, 100.0).unwrap();
        assert_eq!(straps.len(), 2);
        let header = straps.iter().find(|s| s.zone == TransferZone::Header).unwrap();
        assert!((header.zone_height_ft - 3.0).abs() < 1e-9);
        assert!((header.vertical_lb - 300.0).abs() < 1e-9);
        assert!((header.horizontal_lb - 400.0).abs() < 1e-9);
        let sill = straps.iter().find(|s| s.zone == TransferZone::Sill).unwrap();
        assert!((sill.vertical_lb - 300.0).abs() < 1e-9);
    }
}
