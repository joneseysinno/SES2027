//! Step ladders: the grid's levels and the readouts' honest precision.
//!
//! Each ladder is chosen so that every step divides the next one evenly.
//! Then any three neighbouring steps nest (every coarse line is also a
//! middle and a fine line) and the grid's levels never fight.

use serde::{Deserialize, Serialize};

use crate::format::Precision;
use crate::length::{Length, Q_PER_FT, Q_PER_IN, Q_PER_M, Q_PER_MM};

/// Imperial or metric. Only changes what is printed and which ladder the
/// grid uses; stored lengths are the same either way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum System {
    #[default]
    Imperial,
    Metric,
}

const fn inch_frac(den: i64) -> Length {
    Length::from_quanta(Q_PER_IN / den)
}

/// 1/64" up to 100'-0": ×2 up to 1", then ×3, ×2, ×2, ×5, ×2, ×5, ×2.
/// The 1" → 3" → 6" → 1'-0" run reads like a tape: inches, quarter feet,
/// half feet, feet.
pub const IMPERIAL: [Length; 14] = [
    inch_frac(64),
    inch_frac(32),
    inch_frac(16),
    inch_frac(8),
    inch_frac(4),
    inch_frac(2),
    Length::from_quanta(Q_PER_IN),
    Length::from_quanta(3 * Q_PER_IN),
    Length::from_quanta(6 * Q_PER_IN),
    Length::from_quanta(Q_PER_FT),
    Length::from_quanta(5 * Q_PER_FT),
    Length::from_quanta(10 * Q_PER_FT),
    Length::from_quanta(50 * Q_PER_FT),
    Length::from_quanta(100 * Q_PER_FT),
];

/// 0.1 mm up to 100 m, ×5 and ×2 alternating.
pub const METRIC: [Length; 13] = [
    Length::from_quanta(Q_PER_MM / 10),
    Length::from_quanta(Q_PER_MM / 2),
    Length::from_quanta(Q_PER_MM),
    Length::from_quanta(5 * Q_PER_MM),
    Length::from_quanta(10 * Q_PER_MM),
    Length::from_quanta(50 * Q_PER_MM),
    Length::from_quanta(100 * Q_PER_MM),
    Length::from_quanta(500 * Q_PER_MM),
    Length::from_quanta(Q_PER_M),
    Length::from_quanta(5 * Q_PER_M),
    Length::from_quanta(10 * Q_PER_M),
    Length::from_quanta(50 * Q_PER_M),
    Length::from_quanta(100 * Q_PER_M),
];

impl System {
    /// The step ladder, fine to coarse.
    pub fn ladder(self) -> &'static [Length] {
        match self {
            System::Imperial => &IMPERIAL,
            System::Metric => &METRIC,
        }
    }

    /// Three neighbouring steps (fine, middle, coarse) for a zoom where one
    /// pixel covers `per_px`: the fine step is the smallest whose lines sit
    /// at least `min_px` apart on screen. Clamped to the ends of the ladder.
    pub fn grid_levels(self, per_px: Length, min_px: f64) -> [Length; 3] {
        let ladder = self.ladder();
        let px = per_px.quanta().max(1) as f64;
        let i = ladder
            .iter()
            .position(|s| s.quanta() as f64 / px >= min_px)
            .unwrap_or(ladder.len() - 1)
            .min(ladder.len() - 3);
        [ladder[i], ladder[i + 1], ladder[i + 2]]
    }

    /// The finest ladder step that spans at least `min_px` pixels, so a
    /// readout never claims more than the mouse can place (`min_px` = 2).
    pub fn honest_step(self, per_px: Length, min_px: f64) -> Length {
        let ladder = self.ladder();
        let px = per_px.quanta().max(1) as f64;
        *ladder
            .iter()
            .find(|s| s.quanta() as f64 / px >= min_px)
            .unwrap_or(&ladder[ladder.len() - 1])
    }

    /// The precision a cursor readout should print at this zoom: the honest
    /// step, never finer than what the user set.
    pub fn readout_precision(self, per_px: Length, user: Precision) -> Precision {
        let step = self.honest_step(per_px, 2.0);
        user.coarsest(Precision::for_step(self, step))
    }
}

/// How strongly a grid level shows, 0 to 1, from how far apart its lines
/// are on screen: gone below 8 px, full above 32 px, smooth between. The
/// shader does the same per pixel; this copy is for tests and the CPU.
pub fn level_alpha(step: Length, per_px: Length) -> f64 {
    let spacing = step.quanta() as f64 / per_px.quanta().max(1) as f64;
    smoothstep(8.0, 32.0, spacing)
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_divides_the_next() {
        for sys in [System::Imperial, System::Metric] {
            for w in sys.ladder().windows(2) {
                assert_eq!(w[1].quanta() % w[0].quanta(), 0, "{sys:?} {w:?}");
                assert!(w[1] > w[0]);
            }
        }
    }

    #[test]
    fn grid_levels_follow_zoom() {
        // A 3" grid at 32 px per inch: 1/4" lines are 8 px apart.
        let per_px = Length::inch_fraction(1, 32);
        assert_eq!(
            System::Imperial.grid_levels(per_px, 8.0),
            [
                Length::inch_fraction(1, 4),
                Length::inch_fraction(1, 2),
                Length::inches(1)
            ]
        );
        // Zoomed far out: clamps to the three coarsest.
        let far = Length::feet(100);
        assert_eq!(System::Metric.grid_levels(far, 8.0)[2], Length::metres(100));
    }

    #[test]
    fn readout_precision_is_honest_and_capped() {
        // 1 px = 1/32": the finest step spanning 2 px is 1/16".
        let per_px = Length::inch_fraction(1, 32);
        assert_eq!(
            System::Imperial.honest_step(per_px, 2.0),
            Length::inch_fraction(1, 16)
        );
        assert_eq!(
            System::Imperial.readout_precision(per_px, Precision::Fraction(64)),
            Precision::Fraction(16)
        );
        // The user's coarser setting wins.
        assert_eq!(
            System::Imperial.readout_precision(per_px, Precision::Fraction(8)),
            Precision::Fraction(8)
        );
    }

    #[test]
    fn levels_fade_between_8_and_32_px() {
        let per_px = Length::mm(1);
        assert_eq!(level_alpha(Length::mm(5), per_px), 0.0);
        assert_eq!(level_alpha(Length::mm(50), per_px), 1.0);
        let mid = level_alpha(Length::mm(20), per_px);
        assert!(mid > 0.0 && mid < 1.0);
    }
}
