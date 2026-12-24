//! Portal frame with hold-downs: APA Technical Topic TT-100, Table 1 and
//! Figure 1. A tested assembly, so its value is a table and its details are
//! conditions, not a sum of parts.

use serde::{Deserialize, Serialize};

use super::{Pier, WoodShearwallInput};

/// Width in., height ft, ASD shear lb, deflection in. at that shear, for one
/// leg on a rigid base, Douglas fir-larch or southern pine framing ?.
pub const LEGS: [(f64, f64, f64, f64); 4] =
    [(16.0, 8.0, 850.0, 0.33), (16.0, 10.0, 625.0, 0.44), (24.0, 8.0, 1675.0, 0.38), (24.0, 10.0, 1125.0, 0.51)];

pub const MIN_LEG_IN: f64 = 16.0;
pub const MAX_LEG_IN: f64 = 24.0;
pub const MAX_HEIGHT_FT: f64 = 10.0;
pub const MAX_TOTAL_FT: f64 = 12.0;
pub const OPENING_FT: (f64, f64) = (2.0, 18.0);
/// Each of a leg's two strap hold-downs, lb.
pub const HOLDOWN_LB: f64 = 3500.0;
/// Strap from header to jack stud, each side of the opening, lb.
pub const HEADER_STRAP_LB: f64 = 1000.0;
/// Table 1 footnote for wind.
pub const WIND: f64 = 1.4;

/// One leg's ASD shear (lb) and deflection (in.): straight lines between the
/// table's widths and heights; a wider or shorter leg takes the table's edge.
pub fn leg(width_ft: f64, height_ft: f64) -> Option<(f64, f64)> {
    let w = width_ft * 12.0;
    if w + 1e-9 < MIN_LEG_IN || height_ft > MAX_HEIGHT_FT + 1e-9 {
        return None;
    }
    let a = ((w.min(MAX_LEG_IN) - MIN_LEG_IN) / (MAX_LEG_IN - MIN_LEG_IN)).max(0.0);
    let b = ((height_ft.max(8.0) - 8.0) / 2.0).clamp(0.0, 1.0);
    let at = |pick: fn(&(f64, f64, f64, f64)) -> f64| {
        let v: Vec<f64> = LEGS.iter().map(pick).collect();
        let (narrow, wide) = (v[0] + b * (v[1] - v[0]), v[2] + b * (v[3] - v[2]));
        narrow + a * (wide - narrow)
    };
    Some((at(|r| r.2), at(|r| r.3)))
}

/// Each leg's stiffness, its table load over its table deflection, lb/in.
pub(super) fn stiffness(input: &WoodShearwallInput, piers: &[Pier], species: f64) -> Vec<f64> {
    let height = input.portal_height_ft.unwrap_or(input.height_ft).min(input.height_ft);
    piers.iter().map(|p| leg(p.width_ft, height).map_or(0.0, |(v, by)| input.own.portal_v.unwrap_or(v) * species / by)).collect()
}

/// The portal frame as checked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Portal {
    pub height_ft: f64,
    /// Each leg: width ft, ASD shear seismic lb.
    pub legs: Vec<(f64, f64)>,
    pub allow_wind_lb: f64,
    pub allow_seismic_lb: f64,
    /// Each leg's stiffness, lb/in.
    #[serde(default)]
    pub stiff: Vec<f64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_and_what_is_between() {
        assert_eq!(leg(16.0 / 12.0, 8.0).unwrap().0, 850.0);
        assert_eq!(leg(2.0, 10.0).unwrap().0, 1125.0);
        assert_eq!(leg(3.5, 9.0).unwrap().0, 1400.0);
        assert!((leg(20.0 / 12.0, 9.0).unwrap().0 - 1068.75).abs() < 1e-9);
        assert!(leg(1.2, 8.0).is_none() && leg(2.0, 10.5).is_none());
    }
}
