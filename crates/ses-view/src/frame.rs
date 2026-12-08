//! [`Frame`]: where a part's primary node sits, relative to the focus part.
//!
//! Frames come from the solver walking relationships out from the focus.
//! They are view state: never stored, and re-expressed (not re-solved) when
//! the focus changes.

use glam::{DQuat, Mat3, Vec3};
use serde::{Deserialize, Serialize};

use crate::lvec::LVec3;

/// A rotation and an exact translation relative to the focus.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub rot: DQuat,
    pub pos: LVec3,
}

impl Default for Frame {
    fn default() -> Self {
        Frame::IDENTITY
    }
}

impl Frame {
    pub const IDENTITY: Frame = Frame {
        rot: DQuat::IDENTITY,
        pos: LVec3::ZERO,
    };

    pub fn new(rot: DQuat, pos: LVec3) -> Self {
        Frame { rot, pos }
    }

    /// `child` (relative to `self`) expressed relative to `self`'s parent:
    /// a nested node inside a part, a part inside an assembly.
    pub fn then(self, child: Frame) -> Frame {
        Frame {
            rot: (self.rot * child.rot).normalize(),
            pos: self.pos + LVec3::from_q(self.rot * child.pos.q()),
        }
    }

    /// The inverse frame.
    pub fn inverse(self) -> Frame {
        let inv = self.rot.inverse();
        Frame {
            rot: inv,
            pos: LVec3::from_q(inv * (-self.pos).q()),
        }
    }

    /// This frame re-expressed relative to `new_focus` (itself relative to
    /// the old focus). Refocusing is this one step for every part.
    pub fn refocus(self, new_focus: Frame) -> Frame {
        new_focus.inverse().then(self)
    }

    /// What the GPU gets: rotation as a matrix and the position relative to
    /// the eye in millimetres.
    pub fn to_gpu(self, eye: LVec3) -> (Mat3, Vec3) {
        (
            glam::DMat3::from_quat(self.rot).as_mat3(),
            self.pos.rte_mm(eye),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_units::Length;
    use std::f64::consts::FRAC_PI_2;

    fn ft(x: i64, y: i64, z: i64) -> LVec3 {
        LVec3::new(Length::feet(x), Length::feet(y), Length::feet(z))
    }

    #[test]
    fn nesting_and_refocus_are_exact_for_square_turns() {
        let beam = Frame::new(DQuat::from_rotation_z(FRAC_PI_2), ft(10, 0, 0));
        let stiffener = Frame::new(DQuat::IDENTITY, ft(2, 0, 0));
        // 2 ft along the beam, which is turned 90°: 2 ft in +y.
        assert_eq!(beam.then(stiffener).pos, ft(10, 2, 0));
        // Refocus on the beam: the stiffener is back to 2 ft in x.
        let s = beam.then(stiffener).refocus(beam);
        assert_eq!(s.pos, ft(2, 0, 0));
        assert!(s.rot.angle_between(DQuat::IDENTITY) < 1e-12);
    }
}
