//! A 3D mouse (3Dconnexion SpaceMouse) drives the camera.
//!
//! The device reports six axes. [`SixDof`] holds them already turned into
//! the window's terms and scaled to -1..1, in 3Dconnexion's own convention
//! for the screen: x right, y up, z toward the viewer, and rotations about
//! those axes (right-handed). Mapping a device's raw report into this is
//! the host's job (`ses-desktop` reads the USB device).
//!
//! It works in "object mode", as 3Dconnexion's drivers do by default: the
//! model follows the cap. Push the cap right and the model moves right;
//! pull it toward you and the model comes closer; twist it and the model
//! turns about the point in the middle of the window. Speeds scale with
//! the distance to what you are looking at, so the same push crosses a
//! bolt or a building in the same time.

use serde::{Deserialize, Serialize};

use crate::controls::Controls;

/// One reading of a 3D mouse, each axis -1..1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SixDof {
    /// Translation: right, up, toward the viewer.
    pub t: [f64; 3],
    /// Rotation about right (tilt toward you), up (twist), toward the
    /// viewer (roll).
    pub r: [f64; 3],
}

/// Below this an axis reads as zero (a cap at rest is never exactly 0).
pub const DEAD: f64 = 0.04;
/// Pixels per second the model moves at full push.
const PAN_PX_PER_S: f64 = 900.0;
/// Zoom: e-folds per second at full pull.
const ZOOM_PER_S: f64 = 1.6;
/// Radians per second at full twist (aj 2026-12-08: 1.8 was "really
/// slow"; caps rarely reach full twist, so turning also uses a gentler
/// curve than sliding).
const TURN_PER_S: f64 = 4.5;

/// Dead zone, then a square curve so small pushes are fine and full
/// pushes are fast.
fn shape(x: f64) -> f64 {
    curve(x, 2.0)
}

/// Turning: a softer curve, so a half twist already turns briskly.
fn shape_turn(x: f64) -> f64 {
    curve(x, 1.4)
}

fn curve(x: f64, power: f64) -> f64 {
    let a = x.abs().min(1.0);
    if a < DEAD {
        return 0.0;
    }
    let s = (a - DEAD) / (1.0 - DEAD);
    s.powf(power) * x.signum()
}

impl SixDof {
    pub fn is_still(&self) -> bool {
        self.t.iter().chain(&self.r).all(|v| v.abs() < DEAD)
    }
}

impl Controls {
    /// Move the camera for `dt` seconds of `m`, sliding at `speed` and
    /// turning at `turn` (1 = normal for both). True when the camera
    /// moved.
    pub fn six_dof(&mut self, m: SixDof, dt: f64, speed: f64, turn: f64) -> bool {
        if m.is_still() || dt <= 0.0 {
            return false;
        }
        self.flight = None;
        let dt = dt.min(0.1);
        let turn_dt = dt * turn.clamp(0.05, 10.0);
        let dt = dt * speed.clamp(0.05, 10.0);
        let (w, h) = self.camera.size;
        let centre = (w / 2.0, h / 2.0);
        let pivot = match self.pick(centre) {
            Some(hit) => hit.at,
            None => self.pivot(),
        };
        let [tx, ty, tz] = m.t.map(shape);
        let [rx, ry, _rz] = m.r.map(shape_turn);
        // Turn first, about the point in the middle of the window.
        if rx != 0.0 || ry != 0.0 {
            self.camera.orbit(
                pivot,
                -ry * TURN_PER_S * turn_dt,
                -rx * TURN_PER_S * turn_dt,
            );
        }
        // Then slide: the model follows the cap, as a dragged point would.
        if tx != 0.0 || ty != 0.0 {
            let d = (tx * PAN_PX_PER_S * dt, -ty * PAN_PX_PER_S * dt);
            self.camera
                .pan(pivot, centre, (centre.0 + d.0, centre.1 + d.1));
        }
        // Pull toward you: the model comes closer.
        if tz != 0.0 {
            let factor = (tz * ZOOM_PER_S * dt).exp();
            self.zoom(centre, factor);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lvec::LVec3;
    use ses_units::System;

    fn controls() -> Controls {
        Controls::new((1000.0, 800.0), System::Imperial)
    }

    #[test]
    fn a_cap_at_rest_does_nothing() {
        let mut c = controls();
        let eye = c.camera.eye;
        let m = SixDof {
            t: [0.02, -0.03, 0.01],
            r: [0.0, 0.03, 0.0],
        };
        assert!(!c.six_dof(m, 0.016, 1.0, 1.0));
        assert_eq!(c.camera.eye, eye);
    }

    #[test]
    fn push_right_moves_the_model_right() {
        let mut c = controls();
        let (x0, _) = c.camera.project(LVec3::ZERO).unwrap();
        let m = SixDof {
            t: [1.0, 0.0, 0.0],
            r: [0.0; 3],
        };
        assert!(c.six_dof(m, 0.1, 1.0, 1.0));
        let (x1, _) = c.camera.project(LVec3::ZERO).unwrap();
        assert!(x1 > x0 + 30.0, "{x0} -> {x1}");
    }

    #[test]
    fn pull_brings_the_model_closer() {
        let mut c = controls();
        let d0 = c.camera.eye.q().length();
        let m = SixDof {
            t: [0.0, 0.0, 1.0],
            r: [0.0; 3],
        };
        c.six_dof(m, 0.1, 1.0, 1.0);
        assert!(c.camera.eye.q().length() < d0);
    }

    #[test]
    fn a_half_twist_turns_briskly() {
        // aj: rotation was really slow. Half a twist for a second turns
        // well over 90 degrees.
        let mut c = controls();
        let fwd = c.camera.forward();
        let m = SixDof {
            t: [0.0; 3],
            r: [0.0, 0.5, 0.0],
        };
        for _ in 0..60 {
            c.six_dof(m, 1.0 / 60.0, 1.0, 1.0);
        }
        let turned = c.camera.forward().angle_between(fwd);
        assert!(turned > 1.2, "{turned}");
    }

    #[test]
    fn twist_turns_about_the_middle_of_the_window() {
        let mut c = controls();
        let m = SixDof {
            t: [0.0; 3],
            r: [0.0, 1.0, 0.0],
        };
        let fwd = c.camera.forward();
        c.six_dof(m, 0.1, 1.0, 1.0);
        assert!(c.camera.forward().dot(fwd) < 0.9999);
        // The point in the middle stays in the middle.
        let (x, y) = c.camera.project(LVec3::ZERO).unwrap();
        assert!(
            (x - 500.0).abs() < 1.0 && (y - 400.0).abs() < 1.0,
            "{x},{y}"
        );
    }
}
