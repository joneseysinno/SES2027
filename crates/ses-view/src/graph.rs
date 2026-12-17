//! Graph mode: the drafting window's graphics made into a node editor
//! (aj 2026-12-17: "use those graphics to make the node editor").
//!
//! The node editor hands the window a [`Scene`] whose nodes are a graph's
//! nodes (containers drawn as glass, leaves as small slabs) and whose
//! [`SceneLink`](crate::scene::SceneLink)s are its edges. In graph mode:
//!
//! * every edge is a **bowed curve** in 3D, not a straight line, so edges
//!   that share ends separate as the camera orbits;
//! * an edge can be **clicked**: it lights, and its two ends and its word
//!   are named beside it;
//! * a node can be **dragged** in the plane facing the camera; everything
//!   inside it moves with it, and the host hears where it went so the place
//!   can be kept;
//! * **every** node is named, not only the nearest few.
//!
//! Pure maths, like the rest of this crate.

use glam::DVec3;

use crate::camera::Camera;
use crate::lvec::LVec3;
use crate::make::Seg;
use crate::nodes::{Label, dot_color};
use crate::scene::Scene;

/// A picked edge, and the edges of a picked node.
pub const LIT: [f32; 4] = [1.0, 0.92, 0.45, 1.0];
/// Edges when something else is picked: they step back.
pub const DIM: [f32; 4] = [0.55, 0.62, 0.75, 0.22];
/// Edge colours, one per edge word (feeds, makes, cites...), calm enough
/// that the lit edge stands out.
pub const KINDS: [[f32; 4]; 6] = [
    [0.45, 0.72, 1.0, 0.55],
    [0.48, 0.86, 0.62, 0.55],
    [0.80, 0.62, 1.0, 0.55],
    [0.42, 0.86, 0.86, 0.55],
    [1.0, 0.62, 0.50, 0.55],
    [0.86, 0.78, 0.55, 0.55],
];

/// The colour for an edge word: the same word, the same colour.
pub fn kind_color(word: &str) -> [f32; 4] {
    // FNV-1a.
    let h = word.to_lowercase().bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    KINDS[h as usize % KINDS.len()]
}

/// The widest a name is drawn, px (the host cuts longer ones short).
pub const LABEL_MAX_PX: f64 = 170.0;

/// Steps along one curve.
const STEPS: usize = 16;
/// How far a click may land from an edge and still pick it, px.
pub const LINK_SLOP_PX: f64 = 6.0;

/// One edge's words, placed at the middle of its curve.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkLabel {
    pub link: usize,
    pub text: String,
    pub at: (f64, f64),
}

impl Scene {
    /// Where an edge's curve runs: a quadratic bow from `a` to `b`, lifted
    /// along the scene's up and pushed sideways a little by `k` (edges
    /// between the same two nodes fan apart).
    pub fn bow(&self, a: LVec3, b: LVec3, k: usize) -> Vec<LVec3> {
        let (pa, pb) = (a.q(), b.q());
        let d = pb - pa;
        let len = d.length();
        if len < 1.0 {
            return vec![a, b];
        }
        let up = self.up();
        let side = d.cross(up).normalize_or(DVec3::X);
        // Mostly sideways (read from above) and a little up (read when
        // orbiting); edges sharing ends fan apart.
        let fan = (k % 5) as f64 - 2.0;
        let c = (pa + pb) / 2.0 + up * (0.08 * len) + side * (0.14 * len + 0.05 * len * fan);
        (0..=STEPS)
            .map(|s| {
                let t = s as f64 / STEPS as f64;
                let p = pa * (1.0 - t) * (1.0 - t) + c * 2.0 * t * (1.0 - t) + pb * t * t;
                LVec3::from_q(p)
            })
            .collect()
    }

    /// The point an edge ends on: the middle of a node and all it holds.
    fn end(&self, key: &str) -> Option<(usize, LVec3)> {
        let i = self.nodes.iter().position(|n| n.key == key)?;
        Some((i, self.heart(i)?))
    }

    /// Each edge's curve, by link index (None: an end is not in the scene).
    pub fn curves(&self) -> Vec<Option<Vec<LVec3>>> {
        self.links
            .iter()
            .enumerate()
            .map(|(k, l)| {
                let (_, a) = self.end(&l.from)?;
                let (_, b) = self.end(&l.to)?;
                Some(self.bow(a, b, k))
            })
            .collect()
    }

    /// Graph mode's lines: every edge as a curve (lit when it or one of
    /// its ends is picked, dimmed when something else is), an arrowhead
    /// at the end it points to, and a dot at each container's heart.
    pub fn graph_lines(&self, shown: &[usize], picked: Option<usize>, link: Option<usize>, cam: &Camera) -> Vec<Seg> {
        let mut out = Vec::new();
        let anything = picked.is_some() || link.is_some();
        for (k, curve) in self.curves().into_iter().enumerate() {
            let Some(curve) = curve else { continue };
            let l = &self.links[k];
            let touches = picked.is_some_and(|p| {
                let key = &self.nodes[p].key;
                *key == l.from || *key == l.to
            });
            let color = if link == Some(k) || touches {
                LIT
            } else if anything {
                DIM
            } else {
                kind_color(&l.label)
            };
            for w in curve.windows(2) {
                out.push(Seg { a: w[0], b: w[1], color });
            }
            // An arrowhead: two short strokes back from the end, in the
            // plane facing the camera.
            if let [.., p, q] = curve.as_slice() {
                let dir = (q.q() - p.q()).normalize_or(DVec3::X);
                let size = cam.per_px_at(*q).quanta() as f64 * 9.0;
                let across = dir.cross(cam.forward()).normalize_or(DVec3::Y);
                for s in [-1.0, 1.0] {
                    let tail = q.q() - dir * size + across * (size * 0.5 * s);
                    out.push(Seg { a: *q, b: LVec3::from_q(tail), color });
                }
            }
        }
        for &i in shown {
            if self.is_container(i)
                && let Some(h) = self.heart(i)
            {
                let color = if picked == Some(i) { [1.0, 1.0, 1.0, 1.0] } else { dot_color(self.nodes[i].level) };
                out.push(Seg { a: h, b: h, color });
            }
        }
        out
    }

    /// The edge a click at `px` means: the nearest curve within
    /// [`LINK_SLOP_PX`] on screen.
    pub fn pick_link(&self, cam: &Camera, px: (f64, f64)) -> Option<usize> {
        let mut best: Option<(usize, f64)> = None;
        for (k, curve) in self.curves().into_iter().enumerate() {
            let Some(curve) = curve else { continue };
            let pts: Vec<Option<(f64, f64)>> = curve.iter().map(|p| cam.project(*p)).collect();
            for w in pts.windows(2) {
                let (Some(a), Some(b)) = (w[0], w[1]) else { continue };
                let d = seg_dist(px, a, b);
                if d <= LINK_SLOP_PX && best.is_none_or(|(_, e)| d < e) {
                    best = Some((k, d));
                }
            }
        }
        best.map(|(k, _)| k)
    }

    /// The words of an edge: "from → to (word)".
    pub fn link_text(&self, k: usize) -> Option<String> {
        let l = self.links.get(k)?;
        let name = |key: &str| {
            self.nodes.iter().find(|n| n.key == key).map(|n| n.label.clone()).unwrap_or_else(|| key.to_string())
        };
        Some(if l.label.is_empty() {
            format!("{} → {}", name(&l.from), name(&l.to))
        } else {
            format!("{} → {} ({})", name(&l.from), name(&l.to), l.label)
        })
    }

    /// The picked edge's words at the top of its curve.
    pub fn link_label(&self, cam: &Camera, k: usize) -> Option<LinkLabel> {
        let curve = self.curves().into_iter().nth(k)??;
        let mid = curve[curve.len() / 2];
        Some(LinkLabel { link: k, text: self.link_text(k)?, at: cam.project(mid)? })
    }

    /// Names for the nodes shown, placed beside them. Containers, the
    /// picked node, and the nodes at the ends of the picked edge (or of
    /// the picked node's edges) come first; after that the nearest win,
    /// and a name that would land on one already placed is left out, so
    /// what shows can be read. Zoom in and more names fit.
    /// `hover`: the node under the pointer, named too.
    pub fn graph_labels(&self, cam: &Camera, shown: &[usize], picked: Option<usize>, link: Option<usize>, hover: Option<usize>) -> Vec<Label> {
        let mut keep: Vec<usize> = picked.into_iter().chain(hover).collect();
        let key_at = |key: &str| self.nodes.iter().position(|n| n.key == key);
        for (k, l) in self.links.iter().enumerate() {
            let touches = picked.is_some_and(|p| self.nodes[p].key == l.from || self.nodes[p].key == l.to);
            if link == Some(k) || touches {
                keep.extend(key_at(&l.from));
                keep.extend(key_at(&l.to));
            }
        }
        let mut cand: Vec<(u8, f64, Label)> = shown
            .iter()
            .filter_map(|&i| {
                let h = self.heart(i)?;
                let mut at = cam.project(h)?;
                let (w, hgt) = cam.size;
                if at.0 < -200.0 || at.1 < -40.0 || at.0 > w + 40.0 || at.1 > hgt + 40.0 {
                    return None;
                }
                // A container's name sits at its top edge, not its heart.
                if self.is_container(i)
                    && let Some((lo, hi)) = self.subtree_extent(i)
                {
                    let top = (lo + hi) / 2.0 + self.up() * ((hi - lo).dot(self.up()).abs() / 2.0);
                    if let Some(t) = cam.project(LVec3::from_q(top)) {
                        at = (at.0, t.1 - 18.0);
                    }
                }
                let rank = if keep.contains(&i) {
                    0
                } else if self.is_container(i) {
                    1
                } else {
                    2
                };
                Some((rank, h.rel(cam.eye).length(), Label { node: i, text: self.nodes[i].label.clone(), at, level: self.nodes[i].level }))
            })
            .collect();
        cand.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        // Room a name takes on screen (names are cut at LABEL_MAX_PX).
        let width = |l: &Label| (7.0 * l.text.chars().count() as f64).min(LABEL_MAX_PX) + 12.0;
        let mut out: Vec<Label> = Vec::new();
        for (rank, _, l) in cand {
            let clash = out.iter().any(|o| {
                l.at.0 < o.at.0 + width(o) && o.at.0 < l.at.0 + width(&l) && (o.at.1 - l.at.1).abs() < 16.0
            });
            if !clash || rank == 0 {
                out.push(l);
            }
        }
        out
    }

    /// Move node `i` and everything inside it by `by` (quanta). Frames
    /// are relative to the scene's focus, so the children move too.
    pub fn move_node(&mut self, i: usize, by: DVec3) {
        let kids = self.children();
        let mut stack = vec![i];
        while let Some(k) = stack.pop() {
            if let Some(n) = self.nodes.get_mut(k) {
                n.frame.pos = LVec3::from_q(n.frame.pos.q() + by);
            }
            stack.extend(kids.get(k).into_iter().flatten().copied());
        }
    }
}

fn seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (ex, ey) = (b.0 - a.0, b.1 - a.1);
    let (wx, wy) = (p.0 - a.0, p.1 - a.1);
    let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey).max(1e-12)).clamp(0.0, 1.0);
    (wx - ex * t).hypot(wy - ey * t)
}

#[cfg(test)]
mod tests {
    use ses_units::{Length, System};

    use crate::controls::{Button, Controls, Mods};
    use crate::frame::Frame;
    use crate::lvec::LVec3;
    use crate::scene::{Level, Node, Piece, Prim, Scene, SceneLink, Tone, at};

    fn inch(x: f64, y: f64, z: f64) -> LVec3 {
        LVec3::new(Length::from_in_f64(x), Length::from_in_f64(y), Length::from_in_f64(z))
    }

    fn card(key: &str, parent: Option<u32>, x: f64, y: f64) -> Node {
        Node {
            key: key.into(),
            label: key.to_uppercase(),
            level: Level::Element,
            tone: Tone::Other,
            parent,
            frame: at(inch(x, y, 0.0)),
            pieces: vec![Piece::add(Prim::Box { half: [40.0, 12.0, 3.0].map(Length::from_in_f64) }, Frame::IDENTITY)],
        }
    }

    /// A pod holding two values, and a third value outside it, wired a → c.
    fn graph() -> Scene {
        let pod = Node { key: "pod".into(), label: "POD".into(), level: Level::Assembly, tone: Tone::Other, parent: None, frame: Frame::IDENTITY, pieces: vec![] };
        Scene {
            name: "g".into(),
            up: [0.0, 0.0, 1.0],
            nodes: vec![pod, card("a", Some(0), 0.0, 0.0), card("b", Some(0), 0.0, -60.0), card("c", None, 300.0, 0.0)],
            links: vec![SceneLink { from: "a".into(), to: "c".into(), label: "feeds".into() }],
            ..Default::default()
        }
    }

    fn window() -> Controls {
        let mut c = Controls::new((1200.0, 800.0), System::Imperial);
        c.set_scene(graph());
        c.set_graph(true);
        c
    }

    #[test]
    fn an_edge_is_a_bowed_curve_and_a_click_on_it_picks_it() {
        let mut c = window();
        let s = c.scene.clone().unwrap();
        let curve = s.curves()[0].clone().expect("both ends are in the scene");
        assert!(curve.len() > 10, "a curve, not a straight line");
        let mid = curve[curve.len() / 2];
        let straight = (s.heart(1).unwrap().q() + s.heart(3).unwrap().q()) / 2.0;
        assert!((mid.q() - straight).length() > 1000.0, "the middle bows away from the straight line");
        let px = c.camera.project(mid).unwrap();
        c.pointer_down(px, Button::Left, Mods::default());
        assert!(c.pointer_up(px));
        assert_eq!(c.picked_link, Some(0));
        assert_eq!(c.link_said().as_deref(), Some("A → C (feeds)"));
        // The picked edge lights; the others would dim.
        let lines = s.graph_lines(&c.graph_shown(), None, Some(0), &c.camera);
        assert!(lines.iter().any(|l| l.color == super::LIT));
    }

    #[test]
    fn dragging_a_container_moves_everything_in_it_and_tells_the_host() {
        let mut c = window();
        let before: Vec<_> = c.scene.as_ref().unwrap().nodes.iter().map(|n| n.frame.pos).collect();
        let s = c.scene.clone().unwrap();
        // Press on the empty middle of the pod's glass (between a and b).
        let grab = c.camera.project(inch(-30.0, -30.0, 0.0)).unwrap();
        assert_eq!(c.node_at(grab), Some(0), "the press lands in the pod");
        c.pointer_down(grab, Button::Left, Mods::default());
        c.pointer_move((grab.0 + 60.0, grab.1));
        c.pointer_move((grab.0 + 120.0, grab.1 + 20.0));
        c.pointer_up((grab.0 + 120.0, grab.1 + 20.0));
        let after: Vec<_> = c.scene.as_ref().unwrap().nodes.iter().map(|n| n.frame.pos).collect();
        let shift = |i: usize| after[i].q() - before[i].q();
        assert!(shift(1).length() > 1000.0, "a moved with its pod");
        assert!((shift(1) - shift(2)).length() < 1.0, "a and b moved together");
        assert!(shift(3).length() < 1.0, "c stayed");
        let moved = c.take_moved();
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].0, "pod");
        let by = glam::DVec3::from_array(moved[0].1) * 16256.0;
        assert!((by - shift(1)).length() < 2.0, "the host hears how far it moved");
        assert_eq!(c.picked, Some(0));
        assert!(shift(1).z.abs() < 1.0, "it slides across the floor, not up or down");
        let _ = s;
    }

    #[test]
    fn a_click_on_a_node_picks_it_without_moving_it() {
        let mut c = window();
        let h = c.scene.as_ref().unwrap().heart(3).unwrap();
        let px = c.camera.project(h).unwrap();
        c.pointer_down(px, Button::Left, Mods::default());
        c.pointer_up(px);
        assert_eq!(c.picked, Some(3));
        assert!(c.take_moved().is_empty());
        let labels = c.scene.as_ref().unwrap().graph_labels(&c.camera, &c.graph_shown(), c.picked, None, None);
        for k in ["POD", "A", "B", "C"] {
            assert!(labels.iter().any(|l| l.text == k), "{k} is named");
        }
    }

    #[test]
    fn a_drag_on_empty_space_orbits_and_moves_nothing() {
        let mut c = window();
        let before: Vec<_> = c.scene.as_ref().unwrap().nodes.iter().map(|n| n.frame.pos).collect();
        let eye = c.camera.eye.q();
        let px = (5.0, 5.0);
        assert_eq!(c.node_at(px), None);
        c.pointer_down(px, Button::Left, Mods::default());
        c.pointer_move((60.0, 40.0));
        c.pointer_up((60.0, 40.0));
        assert!((c.camera.eye.q() - eye).length() > 1000.0, "the camera turned");
        let after: Vec<_> = c.scene.as_ref().unwrap().nodes.iter().map(|n| n.frame.pos).collect();
        assert_eq!(before, after);
        assert!(c.take_moved().is_empty());
    }

    #[test]
    fn edge_words_get_their_own_colours() {
        assert_ne!(super::kind_color("Feeds"), super::kind_color("Makes"));
        assert_eq!(super::kind_color("feeds"), super::kind_color("Feeds"));
    }

    #[test]
    fn names_that_would_overlap_are_left_out_but_the_picked_ones_stay() {
        let mut s = graph();
        // Ten cards on one spot: one name shows, not ten piled up.
        for k in 0..10 {
            let mut n = s.nodes[3].clone();
            n.key = format!("x{k}");
            n.label = format!("value {k}");
            s.nodes.push(n);
        }
        let c = window();
        let shown: Vec<usize> = (0..s.nodes.len()).collect();
        let all = s.graph_labels(&c.camera, &shown, None, None, None);
        assert!(all.iter().filter(|l| l.text.starts_with("value")).count() <= 1);
        let lit = s.graph_labels(&c.camera, &shown, Some(9), None, None);
        assert!(lit.iter().any(|l| l.node == 9), "the picked one is always named");
    }
}
