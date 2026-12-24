//! The second camera (ADR 0145): a circle at the cursor whose pixels follow
//! another camera, while the main picture stays where it is.
//!
//! The window marches rays, so a camera is only a rule from a pixel to a
//! ray. Inside the circle the rule may use a longer lens, leave a part out,
//! or start from another eye.

use glam::DVec3;

use crate::camera::{Camera, Projection};
use crate::controls::Controls;
use crate::lvec::LVec3;
use crate::scene::ScenePick;

/// What the circle shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glass {
    /// The same eye through a longer lens.
    Closer,
    /// The same, without the part under the cursor.
    Through,
    /// From another eye: the best angle on a joint, or square on to the
    /// face under the cursor.
    Angle,
}

impl Glass {
    /// What L goes to next.
    pub fn next(now: Option<Glass>) -> Option<Glass> {
        match now {
            None => Some(Glass::Closer),
            Some(Glass::Closer) => Some(Glass::Through),
            Some(Glass::Through) => Some(Glass::Angle),
            Some(Glass::Angle) => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Glass::Closer => "closer",
            Glass::Through => "see through",
            Glass::Angle => "best angle",
        }
    }
}

/// The circle this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct GlassView {
    pub camera: Camera,
    /// Its middle and radius, CSS pixels.
    pub at: (f64, f64),
    pub radius: f64,
    /// Where its grid is judged.
    pub pivot: LVec3,
    /// The nodes to draw in it.
    pub drawn: Vec<usize>,
}

/// Its radius, or less in a small window.
const RADIUS_PX: f64 = 120.0;

impl Controls {
    /// The second camera, while it is out and the cursor is over the window.
    pub fn glass_view(&self) -> Option<GlassView> {
        let glass = self.glass?;
        let at = self.cursor?;
        let radius = RADIUS_PX.min(self.camera.size.0.min(self.camera.size.1) * 0.3);
        let hit = self.pick(at);
        let mut drawn = self.drawn_solid();
        let ahead = || {
            let ray = self.camera.ray(at);
            self.camera.eye + LVec3::from_q(ray.at(self.depth_under(at)))
        };
        let (camera, pivot) = match (glass, &hit) {
            (Glass::Angle, _) if self.second.is_some() => {
                let (cam, aim) = self.second?;
                (Camera { size: (2.0 * radius, 2.0 * radius), ..cam }, aim)
            }
            (Glass::Angle, Some(h)) => {
                let cam = self.square_on(h, radius);
                self.leave_out_before(&cam, h.at, &mut drawn);
                (cam, h.at)
            }
            (Glass::Through, _) => {
                if let Some(h) = &hit {
                    drawn.retain(|&i| i != h.node);
                }
                (self.camera.crop(at, radius, 2.0), hit.map_or_else(ahead, |h| h.at))
            }
            _ => (self.camera.crop(at, radius, 4.0), hit.map_or_else(ahead, |h| h.at)),
        };
        Some(GlassView { camera, at, radius, pivot, drawn })
    }

    /// Straight at the face that was hit, twice as big as in the window.
    fn square_on(&self, h: &ScenePick, radius: f64) -> Camera {
        let fov_y = 30f64.to_radians();
        let tall = radius * self.camera.per_px_at(h.at).quanta() as f64;
        let off = tall / 2.0 / (fov_y / 2.0).tan();
        // Looking along the up direction, what is up in the window stays up.
        let up = if h.normal.dot(self.camera.up).abs() > 0.95 {
            let u = self.camera.cam_up();
            (u - h.normal * u.dot(h.normal)).normalize_or(h.normal.any_orthonormal_vector())
        } else {
            self.camera.up
        };
        let size = (2.0 * radius, 2.0 * radius);
        Camera::looking_at(h.at + LVec3::from_q(h.normal * off), h.at, up, Projection::Perspective { fov_y }, size)
    }

    /// Leave out what stands between `cam` and `at`.
    fn leave_out_before(&self, cam: &Camera, at: LVec3, drawn: &mut Vec<usize>) {
        let Some(s) = &self.scene else { return };
        let middle = (cam.size.0 / 2.0, cam.size.1 / 2.0);
        let far = at.rel(cam.eye).length();
        // A few things at most stand in the way.
        for _ in 0..8 {
            match s.pick(cam, middle, drawn) {
                Some(h) if h.at.rel(cam.eye).length() < far - 640.0 => drawn.retain(|&i| i != h.node),
                _ => break,
            }
        }
    }
}

impl Camera {
    /// The square of the picture about `px`, `radius` pixels each way,
    /// through a lens `zoom` times longer: the same eye, its lens slid over.
    pub fn crop(&self, px: (f64, f64), radius: f64, zoom: f64) -> Camera {
        let share = 2.0 * radius / self.size.1 / zoom;
        let mut out = Camera { size: (2.0 * radius, 2.0 * radius), ..*self };
        match self.projection {
            Projection::Ortho { height } => {
                out.eye = out.eye + LVec3::from_q(self.ray(px).origin);
                out.projection = Projection::Ortho { height: height * share };
            }
            Projection::Perspective { fov_y } => {
                let dir: DVec3 = self.orient.inverse() * self.ray(px).dir;
                out.shift = (dir.x / -dir.z, dir.y / -dir.z);
                out.projection = Projection::Perspective { fov_y: 2.0 * ((fov_y / 2.0).tan() * share).atan() };
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Frame;
    use crate::scene::{Level, Node, Piece, Prim, Scene, Tone, at};
    use ses_units::{Length, System};

    fn plate(key: &str, y: f64) -> Node {
        Node {
            key: key.into(),
            label: key.into(),
            level: Level::Part,
            tone: Tone::Steel,
            parent: None,
            frame: at(LVec3::new(Length::ZERO, Length::from_in_f64(y), Length::from_in_f64(48.0))),
            pieces: vec![Piece::add(Prim::Box { half: [24.0, 0.5, 24.0].map(Length::from_in_f64) }, Frame::IDENTITY)],
        }
    }

    /// Two plates, one behind the other, seen from the front.
    fn controls() -> Controls {
        let mut c = Controls::new((1000.0, 800.0), System::Imperial);
        c.set_scene(Scene { up: [0.0, 0.0, 1.0], nodes: vec![plate("front", 0.0), plate("back", 40.0)], ..Default::default() });
        let z = Length::from_in_f64(48.0);
        let eye = LVec3::new(Length::ZERO, Length::from_in_f64(-120.0), z);
        c.camera = Camera::looking_at(eye, LVec3::new(Length::ZERO, Length::ZERO, z), DVec3::Z, c.camera.projection, (1000.0, 800.0));
        c.cursor = Some((520.0, 390.0));
        c
    }

    #[test]
    fn a_crop_looks_where_the_cursor_does_and_keeps_its_scale() {
        let mut c = controls();
        for ortho in [false, true] {
            if ortho {
                c.key("o");
            }
            let at = (640.0, 300.0);
            let crop = c.camera.crop(at, 100.0, 4.0);
            let along = |cam: &Camera, px| {
                let r = cam.ray(px);
                cam.eye + LVec3::from_q(r.origin + r.dir * 1.0e7)
            };
            // The middle, and 40 px out in the circle is 10 px in the window.
            for (inside, outside) in [((100.0, 100.0), at), ((140.0, 100.0), (650.0, 300.0)), ((100.0, 60.0), (640.0, 290.0))] {
                let off = along(&crop, inside).rel(along(&c.camera, outside)).length();
                assert!(off < 100.0, "{ortho} {inside:?}: {off}");
            }
        }
    }

    #[test]
    fn seeing_through_leaves_out_only_what_is_under_the_cursor() {
        let mut c = controls();
        assert!(c.glass_view().is_none());
        c.key("l");
        assert_eq!(c.glass_view().unwrap().drawn, vec![0, 1]);
        c.key("l");
        assert_eq!(c.glass_view().unwrap().drawn, vec![1], "the front plate is left out");
        c.cursor = None;
        assert!(c.glass_view().is_none());
    }

    #[test]
    fn from_another_eye_it_looks_square_at_the_face() {
        let mut c = controls();
        c.camera.orbit(LVec3::new(Length::ZERO, Length::ZERO, Length::from_in_f64(48.0)), 0.6, 0.0);
        c.glass = Some(Glass::Angle);
        let v = c.glass_view().unwrap();
        assert!(v.camera.forward().dot(DVec3::Y) > 0.9999, "{:?}", v.camera.forward());
        // A second eye the host chose goes first.
        let own = Camera { size: (10.0, 10.0), ..c.camera };
        c.second = Some((own, LVec3::ZERO));
        assert_eq!(c.glass_view().unwrap().camera.eye, own.eye);
        c.key("l");
        assert!(c.glass.is_none(), "L puts it away again");
    }
}
