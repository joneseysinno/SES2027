//! [`Camera`]: the origin of every frame.
//!
//! The camera has an exact eye position (relative to the focus part) and an
//! orientation. It looks along its local -Z with +Y up. All its maths is in
//! eye-relative f64 quanta; the GPU matrices are eye-relative f32 mm with
//! reversed depth (near = 1, far = 0) and, in perspective, no far plane.

use glam::{DQuat, DVec3, Mat4, Vec4};
use serde::{Deserialize, Serialize};
use ses_units::Length;

use crate::MM_PER_Q;
use crate::lvec::LVec3;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Projection {
    /// Drafting: the view's height in quanta.
    Ortho { height: f64 },
    /// Looking: vertical field of view in radians.
    Perspective { fov_y: f64 },
}

/// A ray, relative to the camera's eye, in quanta.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: DVec3,
    pub dir: DVec3,
}

impl Ray {
    pub fn at(&self, t: f64) -> DVec3 {
        self.origin + self.dir * t
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    /// Exact eye position relative to the focus.
    pub eye: LVec3,
    /// Camera-to-focus rotation.
    pub orient: DQuat,
    pub projection: Projection,
    /// Viewport size in pixels.
    pub size: (f64, f64),
    /// The up direction: from a relationship (a building's vertical, a
    /// lifting device's load line), not from a world.
    pub up: DVec3,
}

/// Closest the orbit may tilt to straight up or down, as a cosine.
const POLE: f64 = 0.999;

impl Camera {
    /// A camera at `eye` looking at `target`.
    pub fn looking_at(
        eye: LVec3,
        target: LVec3,
        up: DVec3,
        projection: Projection,
        size: (f64, f64),
    ) -> Self {
        let fwd = target.rel(eye).normalize();
        let right = fwd.cross(up).normalize();
        let cam_up = right.cross(fwd);
        let m = glam::DMat3::from_cols(right, cam_up, -fwd);
        Camera {
            eye,
            orient: DQuat::from_mat3(&m).normalize(),
            projection,
            size,
            up: up.normalize(),
        }
    }

    pub fn forward(&self) -> DVec3 {
        self.orient * DVec3::NEG_Z
    }
    pub fn right(&self) -> DVec3 {
        self.orient * DVec3::X
    }
    pub fn cam_up(&self) -> DVec3 {
        self.orient * DVec3::Y
    }
    fn aspect(&self) -> f64 {
        self.size.0 / self.size.1.max(1.0)
    }

    /// Pixel to normalised device coordinates (-1..1, +y up).
    fn ndc(&self, px: (f64, f64)) -> (f64, f64) {
        (
            px.0 / self.size.0 * 2.0 - 1.0,
            1.0 - px.1 / self.size.1 * 2.0,
        )
    }

    /// The ray through a pixel.
    pub fn ray(&self, px: (f64, f64)) -> Ray {
        let (x, y) = self.ndc(px);
        match self.projection {
            Projection::Ortho { height } => {
                let (hw, hh) = (height * self.aspect() / 2.0, height / 2.0);
                Ray {
                    origin: self.right() * (x * hw) + self.cam_up() * (y * hh),
                    dir: self.forward(),
                }
            }
            Projection::Perspective { fov_y } => {
                let t = (fov_y / 2.0).tan();
                let local = DVec3::new(x * t * self.aspect(), y * t, -1.0).normalize();
                Ray {
                    origin: DVec3::ZERO,
                    dir: self.orient * local,
                }
            }
        }
    }

    /// Where an exact point lands on screen, in pixels, or `None` when it
    /// is behind a perspective camera.
    pub fn project(&self, p: LVec3) -> Option<(f64, f64)> {
        self.project_rel(p.rel(self.eye))
    }

    /// As [`Camera::project`], for a point already relative to the eye.
    pub fn project_rel(&self, rel: DVec3) -> Option<(f64, f64)> {
        let c = self.orient.inverse() * rel;
        let (x, y) = match self.projection {
            Projection::Ortho { height } => {
                (c.x / (height * self.aspect() / 2.0), c.y / (height / 2.0))
            }
            Projection::Perspective { fov_y } => {
                if c.z >= 0.0 {
                    return None;
                }
                let t = (fov_y / 2.0).tan();
                (c.x / (-c.z * t * self.aspect()), c.y / (-c.z * t))
            }
        };
        Some(((x + 1.0) / 2.0 * self.size.0, (1.0 - y) / 2.0 * self.size.1))
    }

    /// How long one pixel is at a point (its depth matters in perspective).
    pub fn per_px_at(&self, p: LVec3) -> Length {
        let q = match self.projection {
            Projection::Ortho { height } => height / self.size.1,
            Projection::Perspective { fov_y } => {
                let depth = p.rel(self.eye).dot(self.forward()).max(1.0);
                2.0 * depth * (fov_y / 2.0).tan() / self.size.1
            }
        };
        Length::from_quanta(q.round().max(1.0) as i64)
    }

    /// Orbit about `pivot` (the exact point under the cursor): `yaw` about
    /// the up direction, `pitch` about the camera's right. The pivot keeps
    /// its place on screen. Stops short of looking straight up or down.
    pub fn orbit(&mut self, pivot: LVec3, yaw: f64, pitch: f64) {
        let mut pitch_q = DQuat::from_axis_angle(self.right(), pitch);
        let fwd = pitch_q * self.forward();
        if fwd.dot(self.up).abs() > POLE {
            pitch_q = DQuat::IDENTITY;
        }
        let r = DQuat::from_axis_angle(self.up, yaw) * pitch_q;
        let offset = self.eye.rel(pivot);
        self.eye = pivot + LVec3::from_q(r * offset);
        self.orient = (r * self.orient).normalize();
    }

    /// Zoom by `factor` (> 1 zooms in) toward the pixel `px`. `hit` is the
    /// exact point under the cursor when there is one; it stays under the
    /// cursor. Without one, perspective moves toward a point 10 m along the
    /// ray and orthographic keeps the image point fixed.
    pub fn zoom_at(&mut self, px: (f64, f64), factor: f64, hit: Option<LVec3>) {
        match self.projection {
            Projection::Ortho { height } => {
                let before = self.ray(px).origin;
                self.projection = Projection::Ortho {
                    height: height / factor,
                };
                let after = self.ray(px).origin;
                self.eye = self.eye + LVec3::from_q(before - after);
            }
            Projection::Perspective { .. } => {
                let target = match hit {
                    Some(h) => h.rel(self.eye),
                    None => self.ray(px).at(10_000.0 * 640.0),
                };
                self.eye = self.eye + LVec3::from_q(target * (1.0 - 1.0 / factor));
            }
        }
    }

    /// Pan so the point `grabbed` follows the cursor from `from` to `to`.
    pub fn pan(&mut self, grabbed: LVec3, from: (f64, f64), to: (f64, f64)) {
        let pp = match self.projection {
            Projection::Ortho { height } => height / self.size.1,
            Projection::Perspective { fov_y } => {
                let depth = grabbed.rel(self.eye).dot(self.forward()).max(1.0);
                2.0 * depth * (fov_y / 2.0).tan() / self.size.1
            }
        };
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let shift = self.right() * (-dx * pp) + self.cam_up() * (dy * pp);
        self.eye = self.eye + LVec3::from_q(shift);
    }

    /// Switch projection keeping the plane through `focus` the same size on
    /// screen (a dolly zoom, so the drawing does not jump).
    pub fn set_projection(&mut self, to: Projection, focus: LVec3) {
        let depth = focus.rel(self.eye).dot(self.forward()).max(1.0);
        match (self.projection, to) {
            (Projection::Perspective { fov_y }, Projection::Ortho { .. }) => {
                self.projection = Projection::Ortho {
                    height: 2.0 * depth * (fov_y / 2.0).tan(),
                };
            }
            (Projection::Ortho { height }, Projection::Perspective { fov_y }) => {
                let want = height / 2.0 / (fov_y / 2.0).tan();
                self.eye = self.eye + LVec3::from_q(self.forward() * (depth - want));
                self.projection = to;
            }
            _ => self.projection = to,
        }
    }

    /// View (rotation only: the eye is the origin) times projection, in f32
    /// millimetres, reversed depth. Positions given to the GPU are already
    /// eye-relative (see [`LVec3::rte_mm`]).
    pub fn view_proj(&self) -> Mat4 {
        let view = Mat4::from_quat(self.orient.inverse().as_quat());
        let aspect = self.aspect() as f32;
        let proj = match self.projection {
            Projection::Ortho { height } => {
                let hh = (height * MM_PER_Q / 2.0) as f32;
                let hw = hh * aspect;
                // Depth over ±1 km about the eye; nearer is larger (reversed).
                let r = 1.0e6f32;
                Mat4::from_cols(
                    Vec4::new(1.0 / hw, 0.0, 0.0, 0.0),
                    Vec4::new(0.0, 1.0 / hh, 0.0, 0.0),
                    Vec4::new(0.0, 0.0, 0.5 / r, 0.0),
                    Vec4::new(0.0, 0.0, 0.5, 1.0),
                )
            }
            Projection::Perspective { fov_y } => {
                // Infinite far plane, reversed depth, near plane 1 mm.
                let f = 1.0 / (fov_y as f32 / 2.0).tan();
                Mat4::from_cols(
                    Vec4::new(f / aspect, 0.0, 0.0, 0.0),
                    Vec4::new(0.0, f, 0.0, 0.0),
                    Vec4::new(0.0, 0.0, 0.0, -1.0),
                    Vec4::new(0.0, 0.0, 1.0, 0.0),
                )
            }
        };
        proj * view
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ft(x: i64, y: i64, z: i64) -> LVec3 {
        LVec3::new(Length::feet(x), Length::feet(y), Length::feet(z))
    }

    fn persp() -> Camera {
        let p = Projection::Perspective {
            fov_y: 50f64.to_radians(),
        };
        Camera::looking_at(ft(20, -30, 15), ft(0, 0, 0), DVec3::Z, p, (1200.0, 800.0))
    }

    fn ortho() -> Camera {
        let p = Projection::Ortho {
            height: Length::feet(20).quanta() as f64,
        };
        Camera::looking_at(ft(0, 0, 50), ft(0, 0, 0), DVec3::Y, p, (1200.0, 800.0))
    }

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
    }

    #[test]
    fn target_projects_to_the_centre_and_rays_round_trip() {
        for cam in [persp(), ortho()] {
            assert!(close(cam.project(ft(0, 0, 0)).unwrap(), (600.0, 400.0)));
            let px = (900.0, 150.0);
            let r = cam.ray(px);
            let p = r.at(Length::feet(40).quanta() as f64);
            assert!(close(cam.project_rel(p).unwrap(), px));
        }
    }

    #[test]
    fn orbit_keeps_the_pivot_on_screen() {
        let mut cam = persp();
        let pivot = ft(3, 2, 1);
        let before = cam.project(pivot).unwrap();
        cam.orbit(pivot, 0.4, 0.2);
        assert!(close(cam.project(pivot).unwrap(), before));
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        for mut cam in [persp(), ortho()] {
            let px = (300.0, 600.0);
            let hit = cam.eye + LVec3::from_q(cam.ray(px).at(Length::feet(30).quanta() as f64));
            cam.zoom_at(px, 1.5, Some(hit));
            assert!(close(cam.project(hit).unwrap(), px), "{:?}", cam.projection);
        }
    }

    #[test]
    fn pan_drags_the_grabbed_point() {
        for mut cam in [persp(), ortho()] {
            let grabbed = ft(0, 0, 0);
            let from = cam.project(grabbed).unwrap();
            let to = (from.0 + 120.0, from.1 - 45.0);
            cam.pan(grabbed, from, to);
            assert!(close(cam.project(grabbed).unwrap(), to));
        }
    }

    #[test]
    fn dolly_zoom_keeps_the_focus_plane_size() {
        let mut cam = persp();
        let focus = ft(0, 0, 0);
        let edge = focus + LVec3::from_q(cam.right() * Length::feet(5).quanta() as f64);
        let w = |c: &Camera| c.project(edge).unwrap().0 - c.project(focus).unwrap().0;
        let before = w(&cam);
        cam.set_projection(Projection::Ortho { height: 0.0 }, focus);
        assert!((w(&cam) - before).abs() < 0.05);
        cam.set_projection(
            Projection::Perspective {
                fov_y: 50f64.to_radians(),
            },
            focus,
        );
        assert!((w(&cam) - before).abs() < 0.05);
    }

    #[test]
    fn gpu_matrix_agrees_with_cpu_projection() {
        for cam in [persp(), ortho()] {
            let p = ft(4, -2, 3);
            let clip = cam.view_proj() * p.rte_mm(cam.eye).extend(1.0);
            let ndc = clip.truncate() / clip.w;
            let px = (
                (ndc.x as f64 + 1.0) / 2.0 * 1200.0,
                (1.0 - ndc.y as f64) / 2.0 * 800.0,
            );
            assert!(close(px, cam.project(p).unwrap()), "{:?}", cam.projection);
            assert!(ndc.z > 0.0 && ndc.z <= 1.0, "depth in range: {}", ndc.z);
            // Reversed: a nearer point gets a larger depth.
            let near = cam.eye + LVec3::from_q(cam.forward() * Length::feet(1).quanta() as f64);
            let c2 = cam.view_proj() * near.rte_mm(cam.eye).extend(1.0);
            assert!(c2.z / c2.w > ndc.z);
        }
    }
}
