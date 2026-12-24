//! The best angle on a few parts (ADR 0145): of many places the eye could
//! be, the one that shows the most of their faces, evenly, with nothing in
//! front.
//!
//! This is viewpoint entropy (Vázquez and others, 2001): cast rays from
//! each place, count how much of the picture each face takes, and add up
//! `-p ln p`. Many faces of like size score high, one big face low, and
//! what stands in front takes its share of the picture for nothing.

use std::collections::BTreeMap;

use glam::DVec3;

use crate::camera::{Camera, Projection};
use crate::controls::FOV_Y;
use crate::lvec::LVec3;
use crate::scene::Scene;

/// What to look at.
#[derive(Clone, Debug, PartialEq)]
pub struct Subject {
    /// Its parts, each one or more nodes of the scene. Each should be seen.
    pub parts: Vec<Vec<usize>>,
    pub at: LVec3,
    /// How far round `at` matters, quanta.
    pub reach: f64,
}

/// Places tried, all round.
const PLACES: usize = 72;
/// Rays each way across the picture.
const RAYS: usize = 11;

/// The best camera on `s`, `size` pixels big, as near as shows all of it.
/// A place near `from` wins over one alike farther round. None when no
/// place shows any of it.
pub fn best_angle(scene: &Scene, drawn: &[usize], s: &Subject, from: DVec3, size: (f64, f64)) -> Option<Camera> {
    let up = scene.up();
    // Room for the reach in the narrower way of the window.
    let narrow = (size.0 / size.1.max(1.0)).min(1.0);
    let off = s.reach / (FOV_Y / 2.0).tan() / narrow * 1.15;
    // Only what is near can show or stand in front.
    let near: Vec<usize> = drawn
        .iter()
        .copied()
        .filter(|&i| {
            let n = &scene.nodes[i];
            n.bounds().is_some_and(|(lo, hi)| {
                // The nearest place in its box.
                let p = n.frame.rot.inverse() * s.at.rel(n.frame.pos);
                (p - p.clamp(lo, hi)).length() <= off
            })
        })
        .collect();
    let from = from.normalize_or(DVec3::new(0.5, -0.7, 0.5));
    let mut best: Option<(f64, Camera)> = None;
    for k in 0..PLACES {
        let dir = place(k, up);
        // Straight up or down is a plan, and has no up.
        if dir.dot(up).abs() > 0.97 {
            continue;
        }
        let lens = Projection::Perspective { fov_y: FOV_Y };
        let cam = Camera::looking_at(s.at + LVec3::from_q(dir * off), s.at, up, lens, size);
        let shows = shown(scene, &near, s, &cam);
        if shows <= 0.0 {
            continue;
        }
        // Less turning is better, and from above is how things are drawn.
        let score = shows * (1.0 + 0.10 * dir.dot(from) + 0.04 * dir.dot(up));
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, cam));
        }
    }
    best.map(|b| b.1)
}


/// Place `k` of [`PLACES`], evenly round a ball (a Fibonacci spiral).
fn place(k: usize, up: DVec3) -> DVec3 {
    let z = 1.0 - 2.0 * (k as f64 + 0.5) / PLACES as f64;
    let turn = k as f64 * std::f64::consts::PI * (3.0 - 5f64.sqrt());
    let r = (1.0 - z * z).sqrt();
    let x = up.any_orthonormal_vector();
    x * (r * turn.cos()) + up.cross(x) * (r * turn.sin()) + up * z
}

/// How much of the subject this camera shows: the entropy of its faces'
/// shares of the picture, less for each part not seen at all.
fn shown(scene: &Scene, near: &[usize], s: &Subject, cam: &Camera) -> f64 {
    let mut faces: BTreeMap<(usize, u16), f64> = BTreeMap::new();
    let tall = 2.0 * s.reach / (2.0 * cam.eye.rel(s.at).length() * (FOV_Y / 2.0).tan()) * cam.size.1;
    let step = tall / RAYS as f64;
    let first = |mid: f64| mid - tall / 2.0 + step / 2.0;
    let (x0, y0) = (first(cam.size.0 / 2.0), first(cam.size.1 / 2.0));
    for i in 0..RAYS * RAYS {
        let px = (x0 + (i % RAYS) as f64 * step, y0 + (i / RAYS) as f64 * step);
        let Some(h) = scene.pick(cam, px, near) else { continue };
        if s.parts.iter().any(|p| p.contains(&h.node)) && h.at.rel(s.at).length() <= s.reach {
            *faces.entry((h.node, h.face)).or_default() += 1.0;
        }
    }
    let all = (RAYS * RAYS) as f64;
    let entropy: f64 = faces.values().map(|n| n / all).map(|p| -p * p.ln()).sum();
    let seen = s.parts.iter().filter(|p| faces.keys().any(|(n, _)| p.contains(n))).count();
    entropy * (seen as f64 / s.parts.len().max(1) as f64).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Frame;
    use crate::scene::{Level, Node, Piece, Prim, Tone, at};
    use ses_units::Length;

    fn inches(x: f64, y: f64, z: f64) -> LVec3 {
        LVec3::new(Length::from_in_f64(x), Length::from_in_f64(y), Length::from_in_f64(z))
    }

    fn block(key: &str, mid: [f64; 3], half: [f64; 3]) -> Node {
        Node {
            key: key.into(),
            label: key.into(),
            level: Level::Part,
            tone: Tone::Steel,
            parent: None,
            frame: at(inches(mid[0], mid[1], mid[2])),
            pieces: vec![Piece::add(Prim::Box { half: half.map(Length::from_in_f64) }, Frame::IDENTITY)],
        }
    }

    /// A column under a wide slab.
    fn joint(more: Vec<Node>) -> (Scene, Subject) {
        let mut nodes = vec![block("column", [0.0, 0.0, 54.0], [5.0, 5.0, 54.0]), block("slab", [0.0, 0.0, 112.0], [60.0, 60.0, 4.0])];
        nodes.extend(more);
        let s = Subject { parts: vec![vec![0], vec![1]], at: inches(0.0, 0.0, 108.0), reach: 24.0 * 16256.0 };
        (Scene { up: [0.0, 0.0, 1.0], nodes, ..Default::default() }, s)
    }

    #[test]
    fn under_a_slab_it_looks_up() {
        let (scene, s) = joint(vec![]);
        let cam = best_angle(&scene, &[0, 1], &s, DVec3::new(1.0, -1.0, 1.0), (900.0, 700.0)).unwrap();
        assert!(cam.eye.z < s.at.z, "from above the slab hides the column: {:?}", cam.eye);
        let mid = cam.project(s.at).unwrap();
        assert!((mid.0 - 450.0).hypot(mid.1 - 350.0) < 0.5);
    }

    #[test]
    fn it_goes_round_what_is_in_the_way() {
        let from = DVec3::new(0.2, -1.0, -0.3);
        let (scene, s) = joint(vec![]);
        let open = best_angle(&scene, &[0, 1], &s, from, (900.0, 700.0)).unwrap();
        assert!(open.eye.y < Length::ZERO, "nothing in the way: it stays on this side");
        let (scene, s) = joint(vec![block("wall", [0.0, -30.0, 60.0], [200.0, 2.0, 60.0])]);
        let round = best_angle(&scene, &[0, 1, 2], &s, from, (900.0, 700.0)).unwrap();
        assert!(round.eye.y > Length::from_in_f64(-28.0), "the wall hides it: {:?}", round.eye);
    }

    #[test]
    fn nothing_there_has_no_angle() {
        let (scene, s) = joint(vec![]);
        assert!(best_angle(&scene, &[], &s, DVec3::X, (900.0, 700.0)).is_none());
    }
}
