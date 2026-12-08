//! Tolerance: how close two lengths must be to count as the same.
//!
//! Separate from storage, which is always far finer (one quantum is about
//! 0.00006"). The tolerance drives snap rounding, when two faces count as
//! coincident and when a loop of relationships counts as closed. The user
//! sets it; the presets are starting points by kind of work.

use serde::{Deserialize, Serialize};

use crate::length::Length;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Tolerance(pub Length);

impl Tolerance {
    pub fn new(len: Length) -> Self {
        Tolerance(len.abs())
    }

    /// True when `a` and `b` differ by no more than the tolerance.
    pub fn same(self, a: Length, b: Length) -> bool {
        (a - b).abs() <= self.0
    }

    /// Starting points by kind of work. Users change them freely.
    pub fn presets() -> [(&'static str, Tolerance); 6] {
        [
            ("Rough framing", Tolerance(Length::inch_fraction(1, 16))),
            ("Finish carpentry", Tolerance(Length::inch_fraction(1, 64))),
            ("Structural steel", Tolerance(Length::inch_fraction(1, 16))),
            ("Machined parts", Tolerance(Length::from_in_f64(0.0001))),
            ("Metric general", Tolerance(Length::mm(1))),
            ("Metric fine", Tolerance(Length::from_mm_f64(0.01))),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_within_tolerance() {
        let t = Tolerance::new(Length::inch_fraction(1, 16));
        let a = Length::feet(10);
        assert!(t.same(a, a + Length::inch_fraction(1, 32)));
        assert!(!t.same(a, a + Length::inch_fraction(1, 8)));
        // Machined tolerance is still several quanta: storage stays finer.
        assert!(Tolerance::presets()[3].1.0.quanta() >= 1);
    }
}
