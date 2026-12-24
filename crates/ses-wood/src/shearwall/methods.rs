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
    PortalFrame,
}

impl DesignMethod {
    pub const ALL: [DesignMethod; 4] = [Self::Segmented, Self::Perforated, Self::ForceTransfer, Self::PortalFrame];

    pub fn label(self) -> &'static str {
        match self {
            Self::Segmented => "Segmented",
            Self::Perforated => "Perforated",
            Self::ForceTransfer => "Force transfer around openings",
            Self::PortalFrame => "Portal frame with hold-downs",
        }
    }

    /// For a table's narrow column.
    pub fn short(self) -> &'static str {
        match self {
            Self::Segmented => "segmented",
            Self::Perforated => "perforated",
            Self::ForceTransfer => "force transfer",
            Self::PortalFrame => "portal frame",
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

/// One opening of a force-transfer wall: the strap force on each side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransferStrap {
    pub opening_index: usize,
    /// Force across the opening above and below it, lb.
    pub force_lb: f64,
    /// Its share at the left and the right corners, lb.
    pub left_lb: f64,
    pub right_lb: f64,
}

/// Force transfer around openings, the Diekmann method as APA Technical Note
/// T555 lays it out for one or more openings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transfer {
    /// Overturning force at the wall's ends, V h / L, lb.
    pub end_lb: f64,
    /// Sheathing above and below the tallest opening, ft.
    pub band_ft: f64,
    /// Unit shear in it, plf.
    pub band_plf: f64,
    pub straps: Vec<TransferStrap>,
    /// Unit shear beside the openings, and in the corners above and below
    /// each pier, plf.
    pub pier_plf: Vec<f64>,
    pub corner_plf: Vec<f64>,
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

    /// The height a pier's aspect ratio is taken on: the wall's, or beside
    /// the openings of a force-transfer wall the taller opening's.
    pub fn aspect_height(&self, pier: &Pier, method: DesignMethod) -> f64 {
        if method != DesignMethod::ForceTransfer {
            return self.height_ft;
        }
        let (a, b) = (pier.x_ft, pier.x_ft + pier.width_ft);
        let beside = |o: &&Opening| (o.right_ft() - a).abs() < 1e-6 || (o.x_ft - b).abs() < 1e-6;
        let tallest = self.openings.iter().filter(beside).map(|o| o.height_ft).fold(0.0, f64::max);
        if tallest > 0.0 { tallest } else { self.height_ft }
    }

    pub fn max_opening_height_ratio(&self) -> f64 {
        self.openings
            .iter()
            .map(|o| o.height_ft / self.height_ft)
            .fold(0.0_f64, f64::max)
    }
}

/// Aspect ratio factor on strength, wind and seismic alike (SDPWS 4.3.3.2 ?).
pub fn strength_factor(kind: super::MaterialKind, blocked: bool, aspect: f64) -> f64 {
    match kind {
        super::MaterialKind::WoodStructuralPanel if blocked && aspect > 2.0 + 1e-9 => (1.25 - 0.125 * aspect).max(0.0),
        super::MaterialKind::Fiberboard if aspect > 1.0 + 1e-9 => (1.09 - 0.09 * aspect).max(0.0),
        _ => 1.0,
    }
}

/// The factor each pier's capacity takes (its length, in a perforated wall).
///
/// Piers of a line share its shear by equal deflection (SDPWS 4.3.5.5.1), so
/// the softness of a narrow one is already in its share and only the strength
/// factor cuts its capacity. The 2b/h cut stands in for that softness where
/// shear is shared by strength instead, which this sheet does not do. In a
/// perforated wall it shortens the narrow pieces that Co and ΣLi count, in
/// place of the strength factor.
pub fn pier_factors(geom: &Geometry, piers: &[Pier], method: DesignMethod, kind: super::MaterialKind, blocked: bool) -> Vec<f64> {
    let cut = method == DesignMethod::Perforated && kind.is_wsp() && blocked;
    piers
        .iter()
        .map(|p| geom.aspect_height(p, method) / p.width_ft)
        .map(|a| if cut && a > 2.0 + 1e-9 { 2.0 / a } else { strength_factor(kind, blocked, a) })
        .collect()
}

/// Co, the full-height share and the tallest opening's share. `widths` are
/// the piers' widths after the 2b/h cut on narrow ones.
pub fn perforated_adjustment(
    geom: &Geometry,
    widths: &[f64],
) -> Result<(f64 /*Co*/, f64 /*percent*/, f64 /*max ho/h*/), CalcError> {
    let percent = widths.iter().sum::<f64>() / geom.length_ft;
    let max_ratio = geom.max_opening_height_ratio().max(0.0);
    // When there are no openings, Co = 1.
    let co = if geom.openings.is_empty() {
        1.0
    } else {
        perforated_co(percent, max_ratio)?
    };
    Ok((co, percent, max_ratio))
}

/// Shear in every part of a force-transfer wall under `v_lb` at its top, each
/// opening shared by the piers beside it by width: APA T555's own split.
pub fn force_transfer(geom: &Geometry, v_lb: f64) -> Result<Transfer, CalcError> {
    let piers = geom.piers()?;
    let mut openings: Vec<&Opening> = geom.openings.iter().collect();
    openings.sort_by(|a, b| a.x_ft.total_cmp(&b.x_ft));
    let mut takes: Vec<f64> = piers.iter().map(|p| p.width_ft).collect();
    for (k, o) in openings.iter().enumerate().filter(|(k, _)| k + 1 < piers.len()) {
        let (a, b) = (piers[k].width_ft, piers[k + 1].width_ft);
        takes[k] += o.width_ft * a / (a + b);
        takes[k + 1] += o.width_ft * b / (a + b);
    }
    let all: f64 = takes.iter().sum();
    force_transfer_by(geom, v_lb, &takes.iter().map(|t| t / all).collect::<Vec<_>>())
}

/// The same with the part of the shear each pier takes (0 to 1, together 1)
/// given. Statics leaves that split open and settles the rest: a pier taking
/// V_i holds up V_i L / V of the wall's length, so what is more than its own
/// width is its length of the openings beside it, worked from the wall's end.
/// Each opening's strap force divides as its length does. A pier that takes
/// less than its own width's shear has a length below zero: its strap works
/// the other way, and the pier across the opening answers for more than all
/// of it.
pub fn force_transfer_by(geom: &Geometry, v_lb: f64, parts: &[f64]) -> Result<Transfer, CalcError> {
    let piers = geom.piers()?;
    let (l, h) = (geom.length_ft, geom.height_ft);
    let mut openings: Vec<(usize, &Opening)> = geom.openings.iter().enumerate().collect();
    openings.sort_by(|a, b| a.1.x_ft.total_cmp(&b.1.x_ft));
    if openings.is_empty() {
        return Err(CalcError::Invalid("Force transfer needs an opening. A wall with none is segmented.".into()));
    }
    if piers.len() != openings.len() + 1 {
        return Err(CalcError::Invalid("Force transfer needs a full-height pier on each side of every opening.".into()));
    }
    let band_ft = openings.iter().map(|(_, o)| h - o.height_ft).fold(f64::INFINITY, f64::min);
    if band_ft <= 1e-6 {
        return Err(CalcError::Invalid("Force transfer needs sheathing above or below every opening. For an opening as tall as the wall use segmented.".into()));
    }
    let end_lb = v_lb * h / l;
    let band_plf = end_lb / band_ft;
    let mut straps = Vec::new();
    let takes: Vec<f64> = parts.iter().map(|p| p * l).collect();
    let mut pulls = vec![0.0; piers.len()];
    // The last opening's length that its right-hand pier answers for.
    let mut before = 0.0;
    for (k, (index, o)) in openings.iter().enumerate() {
        let left = takes[k] - piers[k].width_ft - before;
        let right = o.width_ft - left;
        before = right;
        pulls[k] += left * band_plf;
        pulls[k + 1] += right * band_plf;
        straps.push(TransferStrap { opening_index: *index, force_lb: band_plf * o.width_ft, left_lb: left * band_plf, right_lb: right * band_plf });
    }
    let v = v_lb / l;
    let pier_plf: Vec<f64> = piers.iter().zip(&takes).map(|(p, t)| v * t / p.width_ft).collect();
    let corner_plf = piers.iter().zip(&pier_plf).zip(&pulls).map(|((p, vi), pull)| vi - pull / p.width_ft).collect();
    Ok(Transfer { end_lb, band_ft, band_plf, straps, pier_plf, corner_plf })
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
    }

    fn doors(widths: &[f64], h: f64) -> Geometry {
        let mut x = 0.0;
        let mut openings = Vec::new();
        for w in &widths[..widths.len() - 1] {
            openings.push(Opening { x_ft: x + w, width_ft: 3.0, sill_ft: 0.0, height_ft: h });
            x += w + 3.0;
        }
        Geometry { length_ft: x + widths[widths.len() - 1], height_ft: h, openings }
    }

    #[test]
    fn a_narrow_pier_is_cut_once() {
        let of = |w: &[f64], method| {
            let g = doors(w, 9.0);
            pier_factors(&g, &g.piers().unwrap(), method, super::super::MaterialKind::WoodStructuralPanel, true)
        };
        // 3:1: 1.25 - 0.125 x 3, whatever stands beside it.
        assert_eq!(of(&[3.0], DesignMethod::Segmented), vec![0.875]);
        assert_eq!(of(&[3.0, 6.0], DesignMethod::Segmented), vec![0.875, 1.0]);
        // Its length in a perforated wall: 2b/h, alike or not.
        assert_eq!(of(&[3.0, 3.0], DesignMethod::Perforated), vec![2.0 / 3.0, 2.0 / 3.0]);
    }

    /// Any split of the shear leaves every piece in balance.
    #[test]
    fn any_split_closes() {
        let o = |x_ft, width_ft| Opening { x_ft, width_ft, sill_ft: 3.0, height_ft: 5.0 };
        let g = Geometry { length_ft: 20.0, height_ft: 10.0, openings: vec![o(2.0, 4.0), o(10.5, 6.0)] };
        let (piers, by_width) = (g.piers().unwrap(), force_transfer(&g, 4000.0).unwrap());
        for parts in [[0.1, 0.5, 0.4], [0.05, 0.75, 0.2], [0.3, 0.3, 0.4]] {
            let t = force_transfer_by(&g, 4000.0, &parts).unwrap();
            for (k, p) in piers.iter().enumerate() {
                assert!((t.pier_plf[k] * p.width_ft - 4000.0 * parts[k]).abs() < 1e-6);
                // Every cut down the wall carries V h / L.
                assert!((t.pier_plf[k] * 5.0 + t.corner_plf[k] * t.band_ft - t.end_lb).abs() < 1e-6);
            }
            // A cut along the top band, through corners and openings, is V.
            let over: f64 = piers.iter().zip(&t.corner_plf).map(|(p, v)| p.width_ft * v).sum::<f64>() + t.straps.iter().map(|s| s.left_lb + s.right_lb).sum::<f64>();
            assert!((over - 4000.0).abs() < 1e-6 && t.band_plf == by_width.band_plf);
        }
    }

    /// APA T555 by hand: V = 4000 lb, 16 x 10 ft wall, 4 ft of window 4 ft
    /// tall between piers of 4 and 8 ft.
    #[test]
    fn force_transfer_by_hand() {
        let g = Geometry { length_ft: 16.0, height_ft: 10.0, openings: vec![Opening { x_ft: 4.0, width_ft: 4.0, sill_ft: 3.0, height_ft: 4.0 }] };
        let t = force_transfer(&g, 4000.0).unwrap();
        // H = 2500 lb over 6 ft of band; 4 ft of opening.
        assert!((t.band_plf - 416.667).abs() < 1e-3);
        assert!((t.straps[0].force_lb - 1666.667).abs() < 1e-3);
        assert!((t.straps[0].left_lb - 555.556).abs() < 1e-3);
        // Pier 1: 250 plf x (4 + 1.333) / 4.
        assert!((t.pier_plf[0] - 333.333).abs() < 1e-3);
        // The piers carry the whole shear, and every line down the wall
        // through a pier carries V h / L.
        let sum: f64 = t.pier_plf[0] * 4.0 + t.pier_plf[1] * 8.0;
        assert!((sum - 4000.0).abs() < 1e-6);
        for k in 0..2 {
            let down = t.corner_plf[k] * t.band_ft + t.pier_plf[k] * 4.0;
            assert!((down - t.end_lb).abs() < 1e-6, "{down} against {}", t.end_lb);
        }
        assert!(force_transfer(&doors(&[4.0, 4.0], 9.0), 1000.0).is_err());
    }
}
