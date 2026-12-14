//! The nodes view: the scene's place tree drawn as **nodes with
//! translucent boundaries** (aj 2026-12-14).
//!
//! The drafting window normally draws the leaves of the place tree
//! (semantic zoom picks how deep). In the nodes view every node *above*
//! what is drawn also shows, as glass: a wall is a pane you see its studs
//! through, a joist bay is a soft box around its joists, the building is a
//! faint shell around everything. Each boundary gets a dot at its heart,
//! a name beside the dot, and a wire to every node it has a relationship
//! with (the scene's [`SceneLink`]s), so the structure reads as the graph
//! it is, standing where the building stands.
//!
//! A boundary is the node's own field when it has one (the wall's slab,
//! the roof's prism), grown a little so it sits just outside what it
//! holds. A node with no field of its own (an element grouping its
//! copies, the building) gets a rounded box around everything under it.
//!
//! Pure maths, like the rest of this crate: which boundaries, where the
//! dots and wires go, and which node a click inside a boundary means. The
//! GPU side draws them (`ses-wgpu` hull pass).

use glam::DVec3;

use crate::camera::Camera;
use crate::lvec::LVec3;
use crate::make::Seg;
use crate::scene::{Level, Scene};

/// How much a boundary grows past what it holds, by level (inches). A
/// system's shell sits furthest out so nested glass never touches.
pub fn margin_in(level: Level) -> f64 {
    match level {
        Level::System => 18.0,
        Level::Assembly => 1.5,
        Level::Element => 0.75,
        Level::Part => 0.25,
    }
}

/// A link wire's colour, and a containment thread's.
pub const WIRE: [f32; 4] = [1.0, 0.56, 0.46, 0.95];
pub const THREAD: [f32; 4] = [0.75, 0.82, 0.95, 0.45];
/// A dot's colour by level.
pub fn dot_color(level: Level) -> [f32; 4] {
    match level {
        Level::System => [0.80, 0.86, 1.00, 1.0],
        Level::Assembly => [0.40, 0.82, 1.00, 1.0],
        Level::Element => [0.98, 0.78, 0.36, 1.0],
        Level::Part => [0.85, 0.85, 0.85, 1.0],
    }
}

/// One label the window prints beside a dot, in CSS pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub node: usize,
    pub text: String,
    pub at: (f64, f64),
    pub level: Level,
}

/// A step up the place tree, for the right-click card: the node and what
/// the graph calls it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ChainLink {
    pub key: String,
    pub label: String,
    pub level: Level,
    /// The graph node it stands for, when it is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<(String, String)>,
}

impl Scene {
    /// A system or an assembly: in the nodes view it is drawn as glass
    /// even when nothing inside it is drawn.
    pub fn is_container(&self, i: usize) -> bool {
        matches!(
            self.nodes.get(i).map(|n| n.level),
            Some(Level::System | Level::Assembly)
        )
    }

    /// Bounds of node `i` and everything under it, relative to the focus
    /// (quanta). `None` when nothing under it has a field.
    pub fn subtree_extent(&self, i: usize) -> Option<(DVec3, DVec3)> {
        let kids = self.children();
        let mut out: Option<(DVec3, DVec3)> = None;
        let mut stack = vec![i];
        while let Some(k) = stack.pop() {
            let n = &self.nodes[k];
            if let Some((lo, hi)) = n.bounds() {
                for c in 0..8 {
                    let p = DVec3::new(
                        if c & 1 == 0 { lo.x } else { hi.x },
                        if c & 2 == 0 { lo.y } else { hi.y },
                        if c & 4 == 0 { lo.z } else { hi.z },
                    );
                    let w = n.frame.rot * p + n.frame.pos.q();
                    out = Some(match out {
                        Some((a, b)) => (a.min(w), b.max(w)),
                        None => (w, w),
                    });
                }
            }
            stack.extend(kids[k].iter().copied());
        }
        out
    }

    /// The middle of a node's boundary (where its dot goes).
    pub fn heart(&self, i: usize) -> Option<LVec3> {
        let (lo, hi) = self.subtree_extent(i)?;
        Some(LVec3::from_q((lo + hi) / 2.0))
    }

    /// The nodes whose boundaries show: every ancestor of a drawn node,
    /// outermost first (so glass is laid down from the outside in).
    pub fn boundaries(&self, drawn: &[usize]) -> Vec<usize> {
        let mut seen = vec![false; self.nodes.len()];
        for &d in drawn {
            let mut at = self.nodes.get(d).and_then(|n| n.parent);
            while let Some(p) = at.map(|p| p as usize) {
                if p >= self.nodes.len() || seen[p] {
                    break;
                }
                seen[p] = true;
                at = self.nodes[p].parent;
            }
        }
        let depth = |mut i: usize| {
            let mut d = 0;
            while let Some(p) = self.nodes[i].parent {
                i = p as usize;
                d += 1;
                if d > self.nodes.len() {
                    break;
                }
            }
            d
        };
        let mut out: Vec<usize> = (0..self.nodes.len())
            .filter(|&i| seen[i] && self.subtree_extent(i).is_some())
            .collect();
        out.sort_by_key(|&i| (depth(i), i));
        out
    }

    /// `i`, then each node it sits in, up to the root.
    pub fn chain(&self, i: usize) -> Vec<ChainLink> {
        let mut out = Vec::new();
        let mut at = Some(i);
        while let Some(k) = at {
            let Some(n) = self.nodes.get(k) else { break };
            let about = self.about.iter().find(|a| a.key == n.key);
            out.push(ChainLink {
                key: n.key.clone(),
                label: n.label.clone(),
                level: n.level,
                node: about.and_then(|a| a.node.clone()),
                facts: about.map(|a| a.facts.clone()).unwrap_or_default(),
            });
            at = n.parent.map(|p| p as usize);
            if out.len() > self.nodes.len() {
                break;
            }
        }
        out
    }

    /// The node with this key, or the one standing for graph node `node`.
    pub fn find(&self, key_or_node: &str) -> Option<usize> {
        if let Some(i) = self.nodes.iter().position(|n| n.key == key_or_node) {
            return Some(i);
        }
        let key = &self
            .about
            .iter()
            .find(|a| a.node.as_deref() == Some(key_or_node))?
            .key;
        self.nodes.iter().position(|n| &n.key == key)
    }

    /// The innermost boundary the ray through `px` passes through (its
    /// box), among `boundaries`. Inner boundaries win over the ones they sit
    /// in, so a right click on a wall's glass means the wall, not the
    /// building.
    pub fn pick_boundary(
        &self,
        cam: &Camera,
        px: (f64, f64),
        boundaries: &[usize],
    ) -> Option<usize> {
        let ray = cam.ray(px);
        let eye = cam.eye.q();
        let mut best: Option<(usize, f64)> = None;
        for &i in boundaries {
            let Some((lo, hi)) = self.subtree_extent(i) else {
                continue;
            };
            let grow = margin_in(self.nodes[i].level) * Q_PER_IN;
            let (lo, hi) = (lo - grow - eye, hi + grow - eye);
            if hit_box(ray.origin, ray.dir, lo, hi).is_none() {
                continue;
            }
            let size = (hi - lo).length();
            if best.is_none_or(|(_, s)| size < s) {
                best = Some((i, size));
            }
        }
        best.map(|(i, _)| i)
    }

    /// The nodes view's lines: a thread from each boundary's dot to its
    /// container's dot, a wire for each link between two shown nodes, and
    /// the dots themselves (a line with both ends at one point draws as a
    /// square dot).
    pub fn node_lines(&self, shown: &[usize], picked: Option<usize>) -> Vec<Seg> {
        let mut out = Vec::new();
        let heart: Vec<Option<LVec3>> = (0..self.nodes.len())
            .map(|i| {
                if shown.contains(&i) {
                    self.heart(i)
                } else {
                    None
                }
            })
            .collect();
        for &i in shown {
            let (Some(h), Some(p)) = (heart[i], self.nodes[i].parent) else {
                continue;
            };
            if let Some(ph) = heart.get(p as usize).copied().flatten() {
                out.push(Seg {
                    a: h,
                    b: ph,
                    color: THREAD,
                });
            }
        }
        let index = |k: &str| self.nodes.iter().position(|n| n.key == k);
        for l in &self.links {
            let (Some(a), Some(b)) = (index(&l.from), index(&l.to)) else {
                continue;
            };
            // A link to something drawn as a leaf still wires to it.
            let ends = |i: usize| heart[i].or_else(|| self.heart(i));
            if !(shown.contains(&a) || shown.contains(&b)) {
                continue;
            }
            if let (Some(ha), Some(hb)) = (ends(a), ends(b)) {
                let lit = picked.is_some_and(|p| p == a || p == b);
                out.push(Seg {
                    a: ha,
                    b: hb,
                    color: if lit { [1.0, 0.95, 0.6, 1.0] } else { WIRE },
                });
            }
        }
        for &i in shown {
            if let Some(h) = heart[i] {
                let mut color = dot_color(self.nodes[i].level);
                if picked == Some(i) {
                    color = [1.0, 1.0, 1.0, 1.0];
                }
                out.push(Seg { a: h, b: h, color });
            }
        }
        out
    }

    /// Names for the dots on screen, nearest first, at most `max`. A
    /// label that would land on one already placed is dropped.
    pub fn node_labels(&self, cam: &Camera, shown: &[usize], max: usize) -> Vec<Label> {
        let mut cand: Vec<(f64, Label)> = shown
            .iter()
            .filter_map(|&i| {
                let h = self.heart(i)?;
                let at = cam.project(h)?;
                let (w, hgt) = cam.size;
                if at.0 < -40.0 || at.1 < -20.0 || at.0 > w + 40.0 || at.1 > hgt + 20.0 {
                    return None;
                }
                let d = h.rel(cam.eye).length();
                Some((
                    d,
                    Label {
                        node: i,
                        text: self.nodes[i].label.clone(),
                        at,
                        level: self.nodes[i].level,
                    },
                ))
            })
            .collect();
        cand.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<Label> = Vec::new();
        for (_, l) in cand {
            if out.len() >= max {
                break;
            }
            let clash = out
                .iter()
                .any(|o| (o.at.0 - l.at.0).abs() < 70.0 && (o.at.1 - l.at.1).abs() < 14.0);
            if !clash {
                out.push(l);
            }
        }
        out
    }
}

const Q_PER_IN: f64 = 16256.0;

/// Where a ray enters a box (eye-relative), if it does.
fn hit_box(o: DVec3, d: DVec3, lo: DVec3, hi: DVec3) -> Option<f64> {
    let inv = DVec3::new(
        1.0 / if d.x.abs() < 1e-12 { 1e-12 } else { d.x },
        1.0 / if d.y.abs() < 1e-12 { 1e-12 } else { d.y },
        1.0 / if d.z.abs() < 1e-12 { 1e-12 } else { d.z },
    );
    let a = (lo - o) * inv;
    let b = (hi - o) * inv;
    let tmin = a.min(b).max_element();
    let tmax = a.max(b).min_element();
    (tmax >= tmin.max(0.0)).then_some(tmin.max(0.0))
}

#[cfg(test)]
mod tests {
    use glam::DVec3;
    use ses_units::{Length, System};

    use crate::camera::{Camera, Projection};
    use crate::controls::{Button, Controls, Mods};
    use crate::frame::Frame;
    use crate::lvec::LVec3;
    use crate::scene::{About, Level, Node, Piece, Prim, Scene, SceneLink, Tone, at};

    fn ft(x: f64) -> Length {
        Length::from_ft_f64(x)
    }
    fn p(x: f64, y: f64, z: f64) -> LVec3 {
        LVec3::new(ft(x), ft(y), ft(z))
    }
    fn boxed(half: [f64; 3]) -> Vec<Piece> {
        vec![Piece::add(
            Prim::Box {
                half: half.map(Length::from_in_f64),
            },
            Frame::IDENTITY,
        )]
    }

    /// A building with a floor (joists in a joist bay) and a wall that
    /// bears on it.
    fn building() -> Scene {
        let node = |key: &str, level, parent: Option<u32>, frame, pieces| Node {
            key: key.into(),
            label: key.to_uppercase(),
            level,
            tone: Tone::Wood,
            parent,
            frame,
            pieces,
        };
        let mut nodes = vec![
            node("building", Level::System, None, Frame::IDENTITY, vec![]),
            node(
                "floor",
                Level::Assembly,
                Some(0),
                at(p(6.0, 5.0, 0.5)),
                boxed([72.0, 60.0, 6.0]),
            ),
            node("bay", Level::Element, Some(1), Frame::IDENTITY, vec![]),
            node(
                "wall",
                Level::Assembly,
                Some(0),
                at(p(6.0, 0.25, 5.0)),
                boxed([72.0, 3.0, 48.0]),
            ),
        ];
        for i in 0..8 {
            nodes.push(node(
                &format!("bay#{i}"),
                Level::Part,
                Some(2),
                at(p(1.0 + i as f64 * 16.0 / 12.0, 5.0, 0.5)),
                boxed([0.75, 60.0, 4.625]),
            ));
        }
        Scene {
            open_px: Vec::new(),
            name: "b".into(),
            up: [0.0, 0.0, 1.0],
            nodes,
            about: vec![
                About {
                    key: "floor".into(),
                    node: Some("n24:7".into()),
                    facts: vec![("kind".into(), "floor".into())],
                },
                About {
                    key: "bay".into(),
                    node: Some("n33:2".into()),
                    facts: vec![],
                },
            ],
            links: vec![SceneLink {
                from: "wall".into(),
                to: "floor".into(),
                label: "bears on".into(),
            }],
            ..Default::default()
        }
    }

    fn near() -> Camera {
        Camera::looking_at(
            p(6.0, -6.0, 8.0),
            p(6.0, 5.0, 0.0),
            DVec3::Z,
            Projection::Perspective {
                fov_y: 45f64.to_radians(),
            },
            (1000.0, 800.0),
        )
    }

    #[test]
    fn boundaries_are_what_holds_the_drawn_parts_outermost_first() {
        let s = building();
        let drawn = s.visible(&near());
        assert!(drawn.contains(&4), "joists drawn: {drawn:?}");
        // The building, the floor and the joist bay hold drawn parts; the
        // wall is drawn itself (it has no children), so it is no boundary.
        assert_eq!(s.boundaries(&drawn), vec![0, 1, 2]);
        // A grouping node's boundary is around what it holds.
        let (lo, hi) = s.subtree_extent(2).unwrap();
        assert!(lo.x < hi.x && (hi - lo).y > ft(9.9).quanta() as f64);
    }

    #[test]
    fn a_chain_climbs_to_the_root_with_graph_ids_and_facts() {
        let s = building();
        let chain = s.chain(5);
        let keys: Vec<&str> = chain.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys, ["bay#1", "bay", "floor", "building"]);
        assert_eq!(chain[0].node, None, "a copy is view-only");
        assert_eq!(chain[1].node.as_deref(), Some("n33:2"));
        assert_eq!(
            chain[2].facts,
            vec![("kind".to_string(), "floor".to_string())]
        );
        // Found again by its graph node.
        assert_eq!(s.find("n24:7"), Some(1));
        assert_eq!(s.find("wall"), Some(3));
    }

    #[test]
    fn lines_thread_children_to_parents_and_wire_relationships() {
        let s = building();
        let shown = vec![0, 1, 2];
        let lines = s.node_lines(&shown, None);
        let dots = lines.iter().filter(|l| l.a == l.b).count();
        let threads = lines.iter().filter(|l| l.color == super::THREAD).count();
        let wires = lines.iter().filter(|l| l.color == super::WIRE).count();
        assert_eq!((dots, threads, wires), (3, 2, 1));
    }

    #[test]
    fn a_right_click_names_the_node_and_does_not_pan() {
        let s = building();
        let mut c = Controls::new((1000.0, 800.0), System::Imperial);
        c.set_scene(s);
        c.nodes_view = true;
        let cam = c.camera.clone();
        // On a joist.
        let joist = cam
            .project(p(1.0 + 3.0 * 16.0 / 12.0, 5.0, 0.5 + 4.625 / 12.0))
            .unwrap();
        c.pointer_down(joist, Button::Right, Mods::default());
        c.pointer_move((joist.0 + 1.0, joist.1 + 1.0));
        c.pointer_up((joist.0 + 1.0, joist.1 + 1.0));
        assert_eq!(c.camera.eye, cam.eye, "a click is not a pan");
        let (node, at) = c.take_context().expect("a right click");
        let i = node.expect("something under it");
        // Whatever is in front there (the wall, from this side) is picked
        // as the node the card is about.
        assert_eq!(c.picked, Some(i));
        assert_eq!(at, (joist.0 + 1.0, joist.1 + 1.0));
        assert!(c.take_context().is_none(), "once");
        // A right drag still pans and opens no card.
        c.pointer_down(joist, Button::Right, Mods::default());
        c.pointer_move((joist.0 + 60.0, joist.1));
        c.pointer_up((joist.0 + 60.0, joist.1));
        assert!(c.take_context().is_none());
        assert_ne!(c.camera.eye, cam.eye);
    }

    #[test]
    fn n_toggles_the_nodes_view_and_focus_flies_to_a_graph_node() {
        let mut c = Controls::new((1000.0, 800.0), System::Imperial);
        c.set_scene(building());
        assert!(!c.nodes_view);
        assert!(c.key("n"));
        assert!(c.nodes_view && c.status().contains("nodes"));
        assert!(!c.boundaries().is_empty());
        let before = c.camera.eye;
        assert!(c.focus("n24:7"));
        assert_eq!(c.picked, Some(1));
        assert_ne!(c.camera.eye, before);
        assert!(!c.focus("nothing"));
    }

    #[test]
    fn a_click_inside_glass_means_the_innermost_boundary() {
        let s = building();
        let cam = near();
        // Aim at the floor's middle from above, through no joist (between
        // two joists), with the camera's ray: the bay box is innermost.
        let px = cam.project(p(1.0 + 16.0 / 24.0, 5.0, 0.5)).unwrap();
        let b = s.pick_boundary(&cam, px, &[0, 1, 2]);
        assert_eq!(b, Some(2));
        // Far outside the floor, only the building's shell remains.
        let px = cam.project(p(6.0, 5.0, 30.0)).unwrap_or((500.0, 5.0));
        assert!(matches!(s.pick_boundary(&cam, px, &[1, 2]), None));
    }
}
