//! Picking by marching the ray through the parts' own fields on the CPU,
//! in f64. Exact, immediate (no GPU read-back), and it returns what was hit
//! in the part's own frame: never a world point.

use glam::DVec3;

use crate::camera::{Camera, Projection};
use crate::frame::Frame;

/// A part's signed distance field in its own frame (quanta): negative
/// inside. The drafting suite's shapes implement this.
pub trait Field {
    fn distance(&self, p: DVec3) -> f64;
    /// Which named face is nearest `p` (on or near the surface).
    fn face_at(&self, p: DVec3) -> u16;
    /// Radius of a sphere about the part's node that holds the whole part.
    fn radius(&self) -> f64;
}

/// A box about its node: half sizes per axis. Faces 0..6 are +x, -x, +y,
/// -y, +z, -z. Primitives are presets of boundary functions; the box is the
/// simplest and is enough to test picking.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxField {
    pub half: DVec3,
}

impl Field for BoxField {
    fn distance(&self, p: DVec3) -> f64 {
        let q = p.abs() - self.half;
        q.max(DVec3::ZERO).length() + q.max_element().min(0.0)
    }
    fn face_at(&self, p: DVec3) -> u16 {
        let r = p / self.half;
        let a = r.abs();
        let (axis, val) = if a.x >= a.y && a.x >= a.z {
            (0, r.x)
        } else if a.y >= a.z {
            (1, r.y)
        } else {
            (2, r.z)
        };
        axis * 2 + u16::from(val < 0.0)
    }
    fn radius(&self) -> f64 {
        self.half.length()
    }
}

/// A part to pick from: its graph id, its frame relative to the focus,
/// and its field.
pub struct PartRef<'a> {
    pub id: u64,
    pub frame: Frame,
    pub field: &'a dyn Field,
}

/// What a pick found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub part: u64,
    pub face: u16,
    /// The hit in the part's own frame, quanta.
    pub local: DVec3,
    /// Distance along the ray, quanta.
    pub t: f64,
    /// The hit relative to the eye, quanta.
    pub rel: DVec3,
}

/// Surface reached when the field is within this many quanta (≈ 1.6 µm).
const EPS: f64 = 1.0;
const MAX_STEPS: usize = 256;

/// The nearest part under the pixel.
pub fn pick(cam: &Camera, px: (f64, f64), parts: &[PartRef<'_>]) -> Option<Hit> {
    let ray = cam.ray(px);
    let ortho = matches!(cam.projection, Projection::Ortho { .. });
    let mut best: Option<Hit> = None;
    for part in parts {
        let centre = part.frame.pos.rel(cam.eye);
        let r = part.field.radius();
        // Ray against the bounding sphere.
        let oc = ray.origin - centre;
        let b = oc.dot(ray.dir);
        let disc = b * b - (oc.length_squared() - r * r);
        if disc < 0.0 {
            continue;
        }
        let s = disc.sqrt();
        let (mut t, t_end) = (-b - s, -b + s);
        if !ortho {
            t = t.max(0.0);
        }
        if t > t_end || best.is_some_and(|h| h.t < t) {
            continue;
        }
        // March in the part's own frame.
        let inv = part.frame.rot.inverse();
        let o = inv * oc;
        let d = inv * ray.dir;
        for _ in 0..MAX_STEPS {
            let p = o + d * t;
            let dist = part.field.distance(p);
            if dist < EPS {
                if best.is_none_or(|h| t < h.t) {
                    best = Some(Hit {
                        part: part.id,
                        face: part.field.face_at(p),
                        local: p,
                        t,
                        rel: ray.at(t),
                    });
                }
                break;
            }
            t += dist;
            if t > t_end {
                break;
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lvec::LVec3;
    use glam::DQuat;
    use ses_units::Length;

    fn q(inches: f64) -> f64 {
        Length::from_in_f64(inches).quanta() as f64
    }

    #[test]
    fn picks_the_nearest_part_and_its_face() {
        let plate = BoxField {
            half: DVec3::new(q(6.0), q(6.0), q(0.5)),
        };
        let cam = Camera::looking_at(
            LVec3::new(Length::ZERO, Length::ZERO, Length::feet(5)),
            LVec3::ZERO,
            DVec3::Y,
            Projection::Perspective { fov_y: 0.8 },
            (800.0, 600.0),
        );
        // Two plates stacked; the upper one (id 2) is 2" higher.
        let upper = Frame::new(
            DQuat::IDENTITY,
            LVec3::new(Length::ZERO, Length::ZERO, Length::inches(2)),
        );
        let parts = [
            PartRef {
                id: 1,
                frame: Frame::IDENTITY,
                field: &plate,
            },
            PartRef {
                id: 2,
                frame: upper,
                field: &plate,
            },
        ];
        let hit = pick(&cam, (400.0, 300.0), &parts).unwrap();
        assert_eq!(hit.part, 2);
        assert_eq!(hit.face, 4, "the +z face");
        assert!((hit.local.z - q(0.5)).abs() <= EPS);
        assert!(pick(&cam, (5.0, 5.0), &parts).is_none());
    }
}
