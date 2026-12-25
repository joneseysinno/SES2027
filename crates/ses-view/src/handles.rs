//! Handles (ADR 0095): points the host says can be dragged, each on a
//! node (by key) with a name the host understands. The window draws the
//! picked node's handles; a left press on one drags it over the
//! horizontal plane through it (snapping to other handles, then to the
//! grid's step, and along its line when it has one); the release is a
//! [`Made::Handle`] for the host, which moves the thing and sends the
//! scene back. The window itself moves nothing.

use glam::DVec3;
use serde::{Deserialize, Serialize};
use ses_units::Length;

use crate::controls::{CLICK_SLOP_PX, Controls};
use crate::lvec::LVec3;
use crate::make::{Made, Seg};

/// A handle as the host sends it: inches in the scene's frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Handle {
    /// The node it belongs to (a scene key).
    pub key: String,
    pub name: String,
    pub at_in: [f64; 3],
    /// The line it moves along, if it only moves along one.
    #[serde(default)]
    pub along: Option<[f64; 3]>,
}

impl Handle {
    pub fn at(&self) -> LVec3 {
        let q = ses_units::length::Q_PER_IN as f64;
        LVec3::from_q(DVec3::from_array(self.at_in) * q)
    }
}

/// A handle being dragged: which, and where it is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grab {
    pub handle: usize,
    pub to: LVec3,
    /// Where the press was, until the cursor has gone far enough from it to
    /// be a drag.
    pub pressed: Option<(f64, f64)>,
}

/// How near (CSS px) a press must be to take a handle.
pub const GRAB_PX: f64 = 9.0;
/// Half a handle's size on screen (px).
const HALF_PX: f64 = 5.0;

const HANDLE: [f32; 4] = [0.36, 0.86, 1.0, 1.0];
const TARGET: [f32; 4] = [0.36, 0.86, 1.0, 0.45];
const RUBBER: [f32; 4] = [1.0, 0.72, 0.25, 0.9];

impl Controls {
    /// The host's handles; a drag in progress is dropped.
    pub fn set_handles(&mut self, handles: Vec<Handle>) {
        self.handles = handles;
        self.grab = None;
    }

    /// Keys of the picked node and every node it sits in.
    fn picked_chain(&self) -> Vec<&str> {
        let (Some(s), Some(mut i)) = (&self.scene, self.picked) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        loop {
            let Some(n) = s.nodes.get(i) else { break };
            out.push(n.key.as_str());
            match n.parent {
                Some(p) => i = p as usize,
                None => break,
            }
        }
        out
    }

    /// The handles shown now: those of the picked thing.
    pub fn shown_handles(&self) -> Vec<usize> {
        let chain = self.picked_chain();
        self.handles
            .iter()
            .enumerate()
            .filter(|(_, h)| chain.contains(&h.key.as_str()))
            .map(|(i, _)| i)
            .collect()
    }

    /// The shown handle under a pixel, nearest first.
    pub fn handle_at(&self, px: (f64, f64)) -> Option<usize> {
        self.shown_handles()
            .into_iter()
            .filter_map(|i| {
                let s = self.camera.project(self.handles[i].at())?;
                let d = (s.0 - px.0).hypot(s.1 - px.1);
                (d <= GRAB_PX).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// Start dragging handle `i`.
    pub(crate) fn grab_handle(&mut self, i: usize, px: (f64, f64)) {
        self.grab = Some(Grab {
            handle: i,
            to: self.handles[i].at(),
            pressed: Some(px),
        });
    }

    /// Where handle `i` would go for the cursor at `px`.
    pub fn handle_target(&self, i: usize, px: (f64, f64)) -> Option<LVec3> {
        let h = &self.handles[i];
        let at = h.at();
        let up = self.camera.up.normalize();
        // Another thing's handle under the cursor: right onto it.
        for (j, o) in self.handles.iter().enumerate() {
            if j == i || o.key == h.key {
                continue;
            }
            if let Some(s) = self.camera.project(o.at())
                && (s.0 - px.0).hypot(s.1 - px.1) <= crate::snap::RADIUS_PX
            {
                // Kept on this handle's own height.
                let d = o.at().rel(at);
                return Some(at + LVec3::from_q(d - up * d.dot(up)));
            }
        }
        let ray = self.camera.ray(px);
        let denom = ray.dir.dot(up);
        if denom.abs() < 1e-9 {
            return None;
        }
        let p0 = at.rel(self.camera.eye);
        let t = (p0 - ray.origin).dot(up) / denom;
        let mut d = ray.at(t) - p0;
        if let Some(a) = h.along {
            let a = DVec3::from_array(a).normalize_or_zero();
            d = a * d.dot(a);
        }
        let step = self.snap_step().quanta().max(1) as f64;
        let len = d.length();
        if len > 0.0 {
            // Whole steps from where it was, in the direction dragged.
            let along = h.along.is_some();
            d = if along {
                d / len * (len / step).round() * step
            } else {
                d.map(|c| (c / step).round() * step)
            };
        }
        Some(at + LVec3::from_q(d))
    }

    /// Follow the cursor while a handle is held. True when held.
    pub(crate) fn drag_handle(&mut self, px: (f64, f64)) -> bool {
        let Some(g) = self.grab else { return false };
        if g.pressed.is_some_and(|at| (px.0 - at.0).hypot(px.1 - at.1) <= CLICK_SLOP_PX) {
            return true;
        }
        if let Some(to) = self.handle_target(g.handle, px) {
            self.grab = Some(Grab { to, pressed: None, ..g });
        }
        true
    }

    /// Let go: the host gets a [`Made::Handle`] when it moved. False when it
    /// was only clicked: the click is for what is under it (ADR 0200).
    pub(crate) fn drop_handle(&mut self) -> bool {
        let Some(g) = self.grab.take() else {
            return false;
        };
        if g.pressed.is_some() {
            return false;
        }
        let h = &self.handles[g.handle];
        if g.to != h.at() {
            let q = ses_units::length::Q_PER_IN as f64;
            self.maker.out.push(Made::Handle {
                key: h.key.clone(),
                name: h.name.clone(),
                to_in: g.to.q().to_array().map(|v| v / q),
            });
            self.maker.message = None;
        }
        true
    }

    /// Ask the host to undo (or redo) its last edit; a held handle is
    /// dropped where it was.
    pub fn ask_undo(&mut self, redo: bool) {
        self.grab = None;
        self.maker.out.push(Made::Undo { redo });
    }

    /// What a held handle has moved, for the readout.
    pub fn handle_said(&self) -> Option<String> {
        let g = self.grab?;
        let h = &self.handles[g.handle];
        let d = g.to.rel(h.at()).length();
        Some(format!(
            "{} {}",
            h.name,
            self.format.format(Length::from_quanta(d.round() as i64))
        ))
    }

    /// The handles to draw: small squares facing the camera on the picked
    /// thing, other things' handles faint while one is held (they snap),
    /// and the rubber band from where it was.
    pub fn handle_overlay(&self) -> Vec<Seg> {
        let mut out = Vec::new();
        let mut square = |at: LVec3, color: [f32; 4]| {
            let r = self.camera.per_px_at(at).quanta() as f64 * HALF_PX;
            let (u, v) = (self.camera.right() * r, self.camera.cam_up() * r);
            let c = [u + v, -u + v, -u - v, u - v].map(|d| at + LVec3::from_q(d));
            for k in 0..4 {
                out.push(Seg {
                    a: c[k],
                    b: c[(k + 1) % 4],
                    color,
                });
            }
        };
        let shown = self.shown_handles();
        for &i in &shown {
            if self.grab.is_none_or(|g| g.handle != i) {
                square(self.handles[i].at(), HANDLE);
            }
        }
        if let Some(g) = self.grab {
            let key = &self.handles[g.handle].key;
            for h in self.handles.iter().filter(|h| &h.key != key) {
                square(h.at(), TARGET);
            }
            square(g.to, HANDLE);
            out.push(Seg {
                a: self.handles[g.handle].at(),
                b: g.to,
                color: RUBBER,
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::{Button, Mods};
    use ses_units::System;

    fn controls_with_a_run() -> Controls {
        use crate::scene::{Level, Node, Piece, Prim, Scene, Tone, at};
        let mut c = Controls::new((800.0, 600.0), System::Imperial);
        let run = Node {
            key: "w1".into(),
            label: "Run".into(),
            level: Level::System,
            tone: Tone::Concrete,
            parent: None,
            frame: at(LVec3::new(
                Length::feet(6),
                Length::from_in_f64(3.0),
                Length::feet(4),
            )),
            pieces: vec![Piece::add(
                Prim::Box {
                    half: [Length::feet(6), Length::from_in_f64(3.0), Length::feet(4)],
                },
                crate::Frame::IDENTITY,
            )],
        };
        c.set_scene(Scene {
            name: "s".into(),
            up: [0.0, 0.0, 1.0],
            nodes: vec![run],
            ..Default::default()
        });
        c.set_handles(vec![
            Handle {
                key: "w1".into(),
                name: "start".into(),
                at_in: [0.0, 3.0, 0.0],
                along: Some([1.0, 0.0, 0.0]),
            },
            Handle {
                key: "w1".into(),
                name: "end".into(),
                at_in: [144.0, 3.0, 0.0],
                along: Some([1.0, 0.0, 0.0]),
            },
            Handle {
                key: "w2".into(),
                name: "start".into(),
                at_in: [200.0, 3.0, 0.0],
                along: Some([0.0, 1.0, 0.0]),
            },
        ]);
        c
    }

    #[test]
    fn only_the_picked_things_handles_show_and_take_a_press() {
        let mut c = controls_with_a_run();
        assert!(c.shown_handles().is_empty());
        c.picked = Some(0);
        assert_eq!(c.shown_handles(), vec![0, 1]);
        let end = c.camera.project(c.handles[1].at()).unwrap();
        assert_eq!(c.handle_at(end), Some(1));
        assert_eq!(c.handle_at((end.0 + 40.0, end.1)), None);
    }

    #[test]
    fn a_held_end_moves_along_its_line_and_lands_on_another_handle() {
        let mut c = controls_with_a_run();
        c.picked = Some(0);
        let end = c.camera.project(c.handles[1].at()).unwrap();
        c.pointer_down(end, Button::Left, Mods::default());
        assert!(c.grab.is_some(), "the press took the handle");
        // Onto w2's start: snapped there exactly.
        let target = c.camera.project(c.handles[2].at()).unwrap();
        c.pointer_move(target);
        assert_eq!(c.grab.unwrap().to, c.handles[2].at());
        c.pointer_up(target);
        let made = c.take_made();
        assert_eq!(made.len(), 1);
        match &made[0] {
            Made::Handle { key, name, to_in } => {
                assert_eq!((key.as_str(), name.as_str()), ("w1", "end"));
                assert!((to_in[0] - 200.0).abs() < 1e-6 && (to_in[1] - 3.0).abs() < 1e-6);
            }
            m => panic!("{m:?}"),
        }
        // Somewhere else: along x only, whole steps.
        c.pointer_down(end, Button::Left, Mods::default());
        c.pointer_move((end.0 + 30.0, end.1 + 30.0));
        let to = c.grab.unwrap().to;
        assert_eq!(to.y, c.handles[1].at().y, "stays on its line");
        assert_eq!(to.z, c.handles[1].at().z);
        assert!(c.handle_said().unwrap().starts_with("end "));
        c.pointer_up((end.0 + 30.0, end.1 + 30.0));
        assert!(!c.handle_overlay().is_empty());
    }

    #[test]
    fn a_click_on_a_handle_is_a_click_on_what_is_under_it() {
        let mut c = controls_with_a_run();
        c.picked = Some(0);
        let end = c.camera.project(c.handles[1].at()).unwrap();
        let at = (end.0 + 1.0, end.1 + 1.0);
        let under = c.pick(at).map(|h| h.node);
        c.pointer_down(end, Button::Left, Mods::default());
        c.pointer_move(at);
        c.pointer_up(at);
        assert!(c.take_made().is_empty(), "nothing moved");
        assert_eq!(c.picked, under);
    }
}
