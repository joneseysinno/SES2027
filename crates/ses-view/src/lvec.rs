//! [`LVec3`]: an exact position or offset, three [`Length`]s.

use std::ops::{Add, Neg, Sub};

use glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};
use ses_units::Length;

use crate::MM_PER_Q;

/// An exact vector, relative to the focus part (positions) or free
/// (offsets). Subtraction is exact, which is what makes relative-to-eye
/// work at any distance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LVec3 {
    pub x: Length,
    pub y: Length,
    pub z: Length,
}

impl LVec3 {
    pub const ZERO: LVec3 = LVec3 {
        x: Length::ZERO,
        y: Length::ZERO,
        z: Length::ZERO,
    };

    pub const fn new(x: Length, y: Length, z: Length) -> Self {
        LVec3 { x, y, z }
    }

    /// From quanta in f64, rounded to the nearest quantum per axis.
    pub fn from_q(v: DVec3) -> Self {
        let r = |f: f64| Length::from_quanta(f.round() as i64);
        LVec3::new(r(v.x), r(v.y), r(v.z))
    }

    /// As f64 quanta. Exact below 2^53 quanta (about 14 000 km).
    pub fn q(self) -> DVec3 {
        DVec3::new(
            self.x.quanta() as f64,
            self.y.quanta() as f64,
            self.z.quanta() as f64,
        )
    }

    /// Relative to the eye, in f64 quanta: the subtraction is exact, so the
    /// result is precise however far both are from the focus.
    pub fn rel(self, eye: LVec3) -> DVec3 {
        (self - eye).q()
    }

    /// Relative to the eye, in f32 millimetres: what the GPU receives.
    pub fn rte_mm(self, eye: LVec3) -> Vec3 {
        (self.rel(eye) * MM_PER_Q).as_vec3()
    }
}

impl Add for LVec3 {
    type Output = LVec3;
    fn add(self, o: LVec3) -> LVec3 {
        LVec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for LVec3 {
    type Output = LVec3;
    fn sub(self, o: LVec3) -> LVec3 {
        LVec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Neg for LVec3 {
    type Output = LVec3;
    fn neg(self) -> LVec3 {
        LVec3::new(-self.x, -self.y, -self.z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn far_from_the_focus_stays_sharp() {
        // Two points 1/16" apart, 2 000 000 ft (survey distance) away.
        let far = Length::feet(2_000_000);
        let a = LVec3::new(far, far, Length::ZERO);
        let b = a + LVec3::new(Length::inch_fraction(1, 16), Length::ZERO, Length::ZERO);
        // The same thing as f32 feet cannot tell them apart...
        assert_eq!(a.x.to_ft_f64() as f32, b.x.to_ft_f64() as f32);
        // ...but relative to an eye beside them, the GPU sees 1.5875 mm.
        let d = b.rte_mm(a);
        assert!((d.x - 1.5875).abs() < 1e-6);
    }
}
