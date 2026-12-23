//! A concentrated gravity load on a wall: bearing under it (ACI 318-19
//! 22.8) and the wall length that carries it (11.2.3.1), checked by the
//! simplified axial method (11.5.3.1).
//!
//! The load is taken centred on the core thickness. A beam pocket at one
//! face puts the resultant outside the middle third, and 11.5.3.1 no
//! longer applies: that is an out-of-plane wall design.

use super::demand_ratio;
use super::own::Factors;

/// φ for bearing on concrete (Table 21.2.1).
pub const PHI_BEARING: f64 = 0.65;
/// φ for a compression-controlled wall by the simplified method (11.5.3.1).
pub const PHI_WALL_AXIAL: f64 = 0.65;

/// Bearing of a plate or beam end on the top of the wall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bearing {
    /// Loaded area A1 = length × depth, in².
    pub a1: f64,
    /// Lower base of the largest 1:2 frustum that fits in the wall, in².
    pub a2: f64,
    /// √(A2/A1), not above 2.
    pub root: f64,
    /// φBn = φ · root · 0.85 f′c A1, lb.
    pub phi_bn: f64,
    pub ratio: f64,
}

/// 22.8.3.2: `len` along the wall and `depth` across it, in. `left` and
/// `right` are the concrete beyond each side of the bearing along the wall.
/// The frustum grows the same amount on every side, so a bearing as deep as
/// the core gets no increase.
pub fn bearing(fc: f64, len: f64, depth: f64, tw: f64, left: f64, right: f64, pu: f64, f: &Factors) -> Bearing {
    let len = len.max(0.0);
    let depth = depth.max(0.0).min(tw.max(0.0));
    let a1 = len * depth;
    let across = ((tw - depth) / 2.0).max(0.0);
    let grow = left.max(0.0).min(right.max(0.0)).min(across);
    let a2 = (len + 2.0 * grow) * (depth + 2.0 * grow);
    let root = if let Some(r) = f.root { r } else if a1 > 0.0 { (a2 / a1).sqrt().clamp(1.0, 2.0) } else { 1.0 };
    let phi_bn = f.phi_b * root * 0.85 * fc.max(0.0) * a1;
    Bearing {
        a1,
        a2,
        root,
        phi_bn,
        ratio: demand_ratio(pu.max(0.0), phi_bn),
    }
}

/// 11.2.3.1: the wall length that carries one concentrated load is the
/// lesser of the centre-to-centre distance to the next load and the bearing
/// length plus four wall thicknesses. It is also kept inside the wall: half
/// of it each side of the load, cut at the wall ends.
pub fn effective_length(len: f64, tw: f64, spacing: Option<f64>, left_room: f64, right_room: f64, f: &Factors) -> f64 {
    let mut be = len.max(0.0) + f.spread * tw.max(0.0);
    if let Some(s) = spacing.filter(|s| s.is_finite() && *s > 0.0) {
        be = be.min(s);
    }
    (be / 2.0).min(left_room.max(0.0)) + (be / 2.0).min(right_room.max(0.0))
}

/// Simplified wall axial strength over a length `be` (11.5.3.1):
/// φPn = φ 0.55 f′c Ag [1 − (k ℓc / 32 h)²].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallAxial {
    pub ag: f64,
    pub slender: f64,
    pub phi_pn: f64,
    pub ratio: f64,
}

pub fn simplified_axial(fc: f64, be: f64, tw: f64, k: f64, lc: f64, pu: f64, f: &Factors) -> WallAxial {
    let ag = be.max(0.0) * tw.max(0.0);
    let slender = if tw > 0.0 {
        (1.0 - (k * lc / (32.0 * tw)).powi(2)).max(0.0)
    } else {
        0.0
    };
    let phi_pn = f.phi_w * f.wall * fc.max(0.0) * ag * slender;
    WallAxial {
        ag,
        slender,
        phi_pn,
        ratio: demand_ratio(pu.max(0.0), phi_pn),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_depth_bearing_gets_no_increase() {
        let b = bearing(2500.0, 3.5, 6.0, 6.0, 20.0, 20.0, 10_000.0, &Factors::default());
        assert!((b.root - 1.0).abs() < 1e-12);
        // 0.65 × 0.85 × 2500 × 21 = 29 006 lb
        assert!((b.phi_bn - 29_006.25).abs() < 0.01, "{}", b.phi_bn);
    }

    #[test]
    fn narrow_plate_in_a_wide_wall_is_capped_at_two() {
        let b = bearing(4000.0, 4.0, 2.0, 12.0, 40.0, 40.0, 0.0, &Factors::default());
        // grows 5 in each side: A2 = 14 × 12 = 168, A1 = 8, √21 > 2
        assert!((b.root - 2.0).abs() < 1e-12);
        let b = bearing(4000.0, 4.0, 4.0, 6.0, 40.0, 40.0, 0.0, &Factors::default());
        // grows 1 in: A2 = 36, A1 = 16, root 1.5
        assert!((b.root - 1.5).abs() < 1e-12, "{}", b.root);
    }

    #[test]
    fn effective_length_takes_the_least() {
        assert!((effective_length(3.5, 6.0, None, 100.0, 100.0, &Factors::default()) - 27.5).abs() < 1e-12);
        assert!((effective_length(3.5, 6.0, Some(20.0), 100.0, 100.0, &Factors::default()) - 20.0).abs() < 1e-12);
        // 6 in from the end: 6 + 13.75
        assert!((effective_length(3.5, 6.0, None, 6.0, 100.0, &Factors::default()) - 19.75).abs() < 1e-12);
    }

    #[test]
    fn simplified_axial_matches_hand() {
        // 6 in wall, 9 ft, k = 1: 1 − (108/192)² = 0.68359
        let a = simplified_axial(2500.0, 27.5, 6.0, 1.0, 108.0, 20_000.0, &Factors::default());
        let hand = 0.65 * 0.55 * 2500.0 * 165.0 * (1.0 - (108.0_f64 / 192.0).powi(2));
        assert!((a.phi_pn - hand).abs() < 1e-6);
        assert!((a.phi_pn - 100_808.8).abs() < 1.0, "{}", a.phi_pn);
    }
}
