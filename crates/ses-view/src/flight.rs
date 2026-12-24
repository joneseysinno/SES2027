//! Going to another view: the camera travels there, so the eye keeps its
//! bearings. A hand on the mouse ends it where it is.

use glam::DVec3;

use crate::camera::{Camera, Projection};
use crate::controls::Controls;
use crate::lvec::LVec3;

/// On the way from one camera to another, round one point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    from: Camera,
    to: Camera,
    about: LVec3,
    /// 0 at the start, 1 there.
    t: f64,
}

/// How long it takes, seconds.
const TAKES: f64 = 0.55;

impl Flight {
    fn at(&self, t: f64) -> Camera {
        // Slow at both ends.
        let s = t * t * (3.0 - 2.0 * t);
        let mix = |a: f64, b: f64| a + (b - a) * s;
        let (a, b) = (&self.from, &self.to);
        // Where the point is as each camera sees it, so it stays in the
        // picture all the way round.
        let own = |c: &Camera| c.orient.inverse() * self.about.rel(c.eye);
        let (pa, pb) = (own(a), own(b));
        let far = mix(pa.length().max(1.0).ln(), pb.length().max(1.0).ln()).exp();
        let way = pa.normalize_or(DVec3::NEG_Z).lerp(pb.normalize_or(DVec3::NEG_Z), s).normalize_or(DVec3::NEG_Z);
        let orient = a.orient.slerp(b.orient, s);
        let tan = |c: &Camera| match c.projection {
            Projection::Perspective { fov_y } => (fov_y / 2.0).tan().ln(),
            Projection::Ortho { .. } => 0.0,
        };
        Camera {
            eye: self.about - LVec3::from_q(orient * way * far),
            orient,
            projection: Projection::Perspective { fov_y: 2.0 * mix(tan(a), tan(b)).exp().atan() },
            shift: (mix(a.shift.0, b.shift.0), mix(a.shift.1, b.shift.1)),
            ..*b
        }
    }
}

impl Controls {
    /// Go to `to`, which looks at `about`. At once when either view is
    /// orthographic, or for people who ask for less motion.
    pub fn fly(&mut self, to: Camera, about: LVec3) {
        let to = Camera { size: self.camera.size, ..to };
        let flat = |c: &Camera| matches!(c.projection, Projection::Ortho { .. });
        if self.still || flat(&to) || flat(&self.camera) {
            self.flight = None;
            self.camera = to;
        } else {
            self.flight = Some(Flight { from: self.camera, to, about, t: 0.0 });
        }
    }

    pub fn flying(&self) -> bool {
        self.flight.is_some()
    }

    /// Where the camera is going, or is.
    pub fn headed(&self) -> Camera {
        self.flight.map_or(self.camera, |f| Camera { size: self.camera.size, ..f.to })
    }

    /// `dt` seconds on. True while there is more to go.
    pub fn fly_on(&mut self, dt: f64) -> bool {
        let Some(mut f) = self.flight.take() else { return false };
        f.t += dt / TAKES;
        let size = self.camera.size;
        if f.t < 1.0 {
            self.camera = Camera { size, ..f.at(f.t) };
            self.flight = Some(f);
        } else {
            self.camera = Camera { size, ..f.to };
        }
        self.flight.is_some()
    }

    /// Stop on the way.
    pub fn land(&mut self) {
        self.flight = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_units::{Length, System};

    fn ft(x: i64, y: i64, z: i64) -> LVec3 {
        LVec3::new(Length::feet(x), Length::feet(y), Length::feet(z))
    }

    #[test]
    fn it_keeps_what_it_goes_round_in_view_and_gets_there() {
        let mut c = Controls::new((1000.0, 800.0), System::Imperial);
        c.wheel((300.0, 500.0), -2000.0);
        let about = LVec3::ZERO;
        let to = Camera::looking_at(ft(-6, 9, 5), about, DVec3::Z, Projection::Perspective { fov_y: 0.4 }, (1.0, 1.0));
        c.camera = Camera::looking_at(ft(14, -16, 12), about, DVec3::Z, c.camera.projection, c.camera.size);
        c.fly(to, about);
        assert!(c.flying());
        while c.fly_on(0.03) {
            let (x, y) = c.camera.project(about).expect("in front");
            assert!((x - 500.0).hypot(y - 400.0) < 5.0, "{x} {y}");
        }
        assert_eq!(c.camera, Camera { size: (1000.0, 800.0), ..to });
    }

    #[test]
    fn a_hand_on_the_mouse_stops_it() {
        let mut c = Controls::new((1000.0, 800.0), System::Imperial);
        c.fly(Camera { eye: ft(1, 1, 9), ..c.camera }, LVec3::ZERO);
        c.fly_on(0.1);
        c.wheel((500.0, 400.0), 1.0);
        assert!(!c.flying());
    }
}
