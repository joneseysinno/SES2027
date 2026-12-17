//! The grid: flat on a work plane, hooked to a zero, three fading levels.
//!
//! A screen is 2D, so a pixel only means a distance on a known plane; the
//! grid lives on one. Its zero is a picked face or node (with no origin, a
//! grid needs one). The zero either follows each pick or stays pinned;
//! a key toggles between the two (aj, 2026-12-08).
//!
//! Precision: the shader never sees the zero. The CPU finds the grid line
//! intersection nearest the eye on the coarse level (the "anchor"), exactly,
//! and hands the shader the anchor relative to the eye in f32 mm. Every
//! line is a whole number of steps from the anchor, so the grid is as sharp
//! two miles from its zero as at two inches.

use glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};
use ses_units::{Length, System, ladder::level_alpha};

use crate::MM_PER_Q;
use crate::camera::Camera;
use crate::lvec::LVec3;
use crate::snap::FaceRef;

/// A plane with two in-plane directions and a zero point.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkPlane {
    /// The grid's zero, relative to the focus.
    pub zero: LVec3,
    /// In-plane directions, unit length and square to each other.
    pub u: DVec3,
    pub v: DVec3,
    /// The face the plane and zero come from, when it was picked.
    pub reference: Option<FaceRef>,
}

impl WorkPlane {
    pub fn new(zero: LVec3, u: DVec3, v: DVec3, reference: Option<FaceRef>) -> Self {
        let u = u.normalize();
        let v = (v - u * v.dot(u)).normalize();
        WorkPlane {
            zero,
            u,
            v,
            reference,
        }
    }

    pub fn normal(&self) -> DVec3 {
        self.u.cross(self.v)
    }

    /// The default when nothing is picked: facing the camera, through the
    /// pivot. In an orthographic view this is a flat screen grid.
    pub fn facing(cam: &Camera, pivot: LVec3) -> Self {
        WorkPlane::new(pivot, cam.right(), cam.cam_up(), None)
    }

    /// Plane coordinates of a point given relative to the eye.
    fn uv_of_rel(&self, rel: DVec3, eye: LVec3) -> (f64, f64) {
        let d = rel - self.zero.rel(eye);
        (d.dot(self.u), d.dot(self.v))
    }
}

/// Follow each pick, or stay where it was set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZeroMode {
    #[default]
    FollowPick,
    Pinned,
}

impl ZeroMode {
    pub fn toggled(self) -> Self {
        match self {
            ZeroMode::FollowPick => ZeroMode::Pinned,
            ZeroMode::Pinned => ZeroMode::FollowPick,
        }
    }
}

/// Where the cursor meets the work plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanePoint {
    /// Distance from the zero along u and v.
    pub u: Length,
    pub v: Length,
    /// The point, relative to the eye, in quanta.
    pub rel: DVec3,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    pub on: bool,
    pub plane: WorkPlane,
    pub mode: ZeroMode,
    pub system: System,
}

/// Lines closer than this many pixels are not drawn.
pub const MIN_PX: f64 = 8.0;

impl Grid {
    pub fn new(plane: WorkPlane, system: System) -> Self {
        Grid {
            on: true,
            plane,
            mode: ZeroMode::FollowPick,
            system,
        }
    }

    /// The G key.
    pub fn toggle(&mut self) {
        self.on = !self.on;
    }

    /// The zero-mode key.
    pub fn toggle_mode(&mut self) {
        self.mode = self.mode.toggled();
    }

    /// A face or node was picked: the grid hooks onto it unless pinned.
    pub fn picked(&mut self, plane: WorkPlane) {
        if self.mode == ZeroMode::FollowPick {
            self.plane = plane;
        }
    }

    /// Set the zero on purpose, whatever the mode.
    pub fn set_zero(&mut self, plane: WorkPlane) {
        self.plane = plane;
    }

    /// Move the work plane along its own normal by `by` (PageUp/PageDown).
    /// It is free afterwards: no longer hooked to a face, and it stays put
    /// when something is picked, so things drawn on it are placed by their
    /// distance off what they are relative to, not by where it is (ADR 0099).
    pub fn raise(&mut self, by: Length) {
        let n = self.plane.normal();
        self.plane.zero = self.plane.zero + LVec3::from_q(n * by.quanta() as f64);
        self.plane.reference = None;
        self.mode = ZeroMode::Pinned;
    }

    /// The cursor on the plane, or `None` when the ray runs parallel to it
    /// or meets it behind the camera.
    pub fn hit(&self, cam: &Camera, px: (f64, f64)) -> Option<PlanePoint> {
        let ray = cam.ray(px);
        let n = self.plane.normal();
        let denom = ray.dir.dot(n);
        if denom.abs() < 1e-9 {
            return None;
        }
        let t = (self.plane.zero.rel(cam.eye) - ray.origin).dot(n) / denom;
        if t < 0.0 && matches!(cam.projection, crate::Projection::Perspective { .. }) {
            return None;
        }
        let rel = ray.at(t);
        let (u, v) = self.plane.uv_of_rel(rel, cam.eye);
        Some(PlanePoint {
            u: Length::from_quanta(u.round() as i64),
            v: Length::from_quanta(v.round() as i64),
            rel,
        })
    }

    /// The three steps (fine, middle, coarse) for the zoom at `pivot`.
    pub fn levels(&self, cam: &Camera, pivot: LVec3) -> [Length; 3] {
        self.system.grid_levels(cam.per_px_at(pivot), MIN_PX)
    }

    /// Everything the grid shader needs, all small f32 numbers.
    pub fn uniforms(&self, cam: &Camera, pivot: LVec3) -> GridUniforms {
        let levels = self.levels(cam, pivot);
        let coarse = levels[2];
        // The eye's foot on the plane, in plane coordinates from the zero.
        let (eu, ev) = self.plane.uv_of_rel(DVec3::ZERO, cam.eye);
        let au = Length::from_quanta(eu.round() as i64).floor_to(coarse);
        let av = Length::from_quanta(ev.round() as i64).floor_to(coarse);
        let anchor_rel = self.plane.zero.rel(cam.eye)
            + self.plane.u * au.quanta() as f64
            + self.plane.v * av.quanta() as f64;
        // Where the zero lines sit from the anchor, if near enough to draw.
        let zu = -(au.quanta() as f64) * MM_PER_Q;
        let zv = -(av.quanta() as f64) * MM_PER_Q;
        let zero_near = zu.abs() < 1.0e6 && zv.abs() < 1.0e6;
        let per_px = cam.per_px_at(pivot);
        GridUniforms {
            on: self.on,
            anchor_mm: (anchor_rel * MM_PER_Q).as_vec3(),
            u: self.plane.u.as_vec3(),
            v: self.plane.v.as_vec3(),
            steps_mm: levels.map(|s| (s.quanta() as f64 * MM_PER_Q) as f32),
            alpha_at_pivot: levels.map(|s| level_alpha(s, per_px) as f32),
            zero_mm: zero_near.then_some([zu as f32, zv as f32]),
        }
    }
}

/// The grid shader's inputs. Everything is relative to the eye or to the
/// anchor, so it is small.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridUniforms {
    pub on: bool,
    /// A coarse-line crossing near the eye, relative to the eye, mm.
    pub anchor_mm: Vec3,
    pub u: Vec3,
    pub v: Vec3,
    /// Fine, middle, coarse steps in mm. Each divides the next.
    pub steps_mm: [f32; 3],
    /// Each level's strength at the pivot (the shader works it out per
    /// pixel; this is for tests and the CPU-drawn labels).
    pub alpha_at_pivot: [f32; 3],
    /// The zero lines' place from the anchor (u, v) in mm, when near.
    pub zero_mm: Option<[f32; 2]>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Projection;

    fn plan_camera(eye: LVec3, height_ft: i64) -> Camera {
        let target = eye - LVec3::new(Length::ZERO, Length::ZERO, Length::feet(10));
        let p = Projection::Ortho {
            height: Length::feet(height_ft).quanta() as f64,
        };
        Camera::looking_at(eye, target, DVec3::Y, p, (1000.0, 800.0))
    }

    fn floor_plane(zero: LVec3) -> WorkPlane {
        WorkPlane::new(zero, DVec3::X, DVec3::Y, None)
    }

    #[test]
    fn cursor_reads_distance_from_the_zero() {
        let cam = plan_camera(
            LVec3::new(Length::feet(7), Length::feet(2), Length::feet(10)),
            8,
        );
        let grid = Grid::new(floor_plane(LVec3::ZERO), System::Imperial);
        let centre = grid.hit(&cam, (500.0, 400.0)).unwrap();
        assert_eq!((centre.u, centre.v), (Length::feet(7), Length::feet(2)));
        // 100 px right at 8 ft / 800 px = 1 ft.
        let right = grid.hit(&cam, (600.0, 400.0)).unwrap();
        assert_eq!(right.u, Length::feet(8));
    }

    #[test]
    fn shader_numbers_stay_small_far_from_the_zero() {
        let far = Length::feet(2_000_000);
        let eye = LVec3::new(far + Length::inches(5), far, Length::feet(10));
        let cam = plan_camera(eye, 8);
        let grid = Grid::new(floor_plane(LVec3::ZERO), System::Imperial);
        let u = grid.uniforms(
            &cam,
            eye - LVec3::new(Length::ZERO, Length::ZERO, Length::feet(10)),
        );
        // Anchor within one coarse step (plus the eye height) of the eye.
        let coarse = u.steps_mm[2];
        assert!(u.anchor_mm.x.abs() <= coarse && u.anchor_mm.y.abs() <= coarse);
        assert!(u.zero_mm.is_none(), "the zero is miles away");
        // Each step divides the next, in the shader's units too.
        assert_eq!((u.steps_mm[1] / u.steps_mm[0]).fract(), 0.0);
    }

    #[test]
    fn zero_follows_picks_unless_pinned() {
        let mut grid = Grid::new(floor_plane(LVec3::ZERO), System::Metric);
        let a = floor_plane(LVec3::new(Length::mm(100), Length::ZERO, Length::ZERO));
        grid.picked(a);
        assert_eq!(grid.plane.zero, a.zero);
        grid.toggle_mode();
        grid.picked(floor_plane(LVec3::ZERO));
        assert_eq!(grid.plane.zero, a.zero, "pinned keeps its zero");
        grid.toggle();
        assert!(!grid.on);
    }
}
