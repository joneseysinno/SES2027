//! [`Scene`]: what the drafting window draws, as a place tree of nodes
//! (systems > assemblies > elements > parts, aj 2026-12-08), each with a
//! frame relative to its focus and a field made of pieces.
//!
//! A scene is derived view state: the server builds it from the graph
//! (field assemblies, the building tree) for one revision and throws it
//! away on the next. Nothing in it is stored.
//!
//! Semantic zoom: a node with children shows its children only while some
//! child is big enough on screen to matter; otherwise it shows itself (a
//! floor's joists fold into the floor's slab when they would be thinner
//! than a couple of pixels). Zooming out hides inner levels.

use std::collections::BTreeSet;

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};
use ses_units::Length;

use crate::camera::Camera;
use crate::frame::Frame;
use crate::lvec::LVec3;
use crate::pick::{Field, PartRef};

/// Where a node sits in the place tree. The same four ranks as
/// [`ses_building::Rank`]. This enum stays so a scene's JSON keeps the
/// variant names it already sends (`"System"`, not `"system"`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    System,
    Assembly,
    Element,
    #[default]
    Part,
}

impl Level {
    pub fn rank(self) -> ses_building::Rank {
        match self {
            Level::System => ses_building::Rank::System,
            Level::Assembly => ses_building::Rank::Assembly,
            Level::Element => ses_building::Rank::Element,
            Level::Part => ses_building::Rank::Part,
        }
    }
}

/// What it is made of, for its colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tone {
    Concrete,
    Wood,
    Steel,
    Weld,
    Sheathing,
    Finish,
    Wall,
    Roof,
    #[default]
    Other,
    /// A generic element (ADR 0110): drafted with no system yet, drawn as
    /// a see-through box, one colour per type.
    GenericBeam,
    GenericColumn,
    GenericWall,
    GenericDiaphragm,
    GenericFooting,
}

impl Tone {
    /// A generic element's see-through box (ADR 0110).
    pub fn glass(self) -> bool {
        matches!(
            self,
            Tone::GenericBeam
                | Tone::GenericColumn
                | Tone::GenericWall
                | Tone::GenericDiaphragm
                | Tone::GenericFooting
        )
    }
}

/// A primitive in a piece's own frame. Exact sizes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Prim {
    /// A box about the piece's node.
    Box {
        half: [Length; 3],
    },
    /// A cylinder along +z from 0 to `h`.
    Cylinder {
        r: Length,
        h: Length,
    },
    Sphere {
        r: Length,
    },
    /// A profile in the xy plane (outer polygon less round holes) from
    /// z = 0 to `depth`.
    Extrusion {
        outer: Vec<[Length; 2]>,
        holes: Vec<([Length; 2], Length)>,
        depth: Length,
    },
    /// A rolled or built shape (ADR 0128): one rounded box about the
    /// piece's node less one rounded pocket, from z = 0 to `depth`. Every
    /// AISC shape is one of these, fillets included.
    Section {
        section: Section2,
        depth: Length,
    },
}

/// A cross-section as two distance fields: inside the rounded box, outside
/// the pocket. `mirror` folds x, so an I-shape's two pockets are one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section2 {
    /// Half the width (x) and half the depth (y).
    pub half: [Length; 2],
    /// Radius of the box's corners.
    #[serde(default)]
    pub round: Length,
    #[serde(default)]
    pub pocket: Option<Pocket>,
    #[serde(default)]
    pub mirror: bool,
}

/// What is taken out of a [`Section2`]: a rounded box. Where it runs past
/// the outside it is open on that side.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pocket {
    pub at: [Length; 2],
    pub half: [Length; 2],
    /// Radius of its corners: the fillet.
    #[serde(default)]
    pub round: Length,
}

/// Signed distance to a rounded box about the origin.
fn rounded_box(x: f64, y: f64, half: (f64, f64), r: f64) -> f64 {
    let (qx, qy) = (x.abs() - half.0 + r, y.abs() - half.1 + r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

impl Section2 {
    /// Signed distance in the section's plane, quanta. Inside the material
    /// it is the true distance to the surface; outside it may read short,
    /// never long.
    pub fn distance(&self, x: f64, y: f64) -> f64 {
        let mut d = rounded_box(x, y, v2(self.half), self.round.quanta() as f64);
        if let Some(p) = &self.pocket {
            let x = if self.mirror { x.abs() } else { x };
            let (cx, cy) = v2(p.at);
            d = d.max(-rounded_box(x - cx, y - cy, v2(p.half), p.round.quanta() as f64));
        }
        d
    }
}

/// One primitive placed in its node, added or cut, optionally grown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub prim: Prim,
    /// Relative to the node.
    pub at: Frame,
    #[serde(default)]
    pub cut: bool,
    /// Grow (positive) or shrink the primitive by this much.
    #[serde(default)]
    pub round: Length,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// The graph's name for it (a node id or a piece mark).
    pub key: String,
    pub label: String,
    pub level: Level,
    #[serde(default)]
    pub tone: Tone,
    /// Index of the parent node, earlier in the list.
    #[serde(default)]
    pub parent: Option<u32>,
    /// Relative to the scene's focus.
    pub frame: Frame,
    /// Its own field; empty for a pure grouping node.
    #[serde(default)]
    pub pieces: Vec<Piece>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    /// The scene's up direction (a building's vertical).
    #[serde(default = "up_z")]
    pub up: [f64; 3],
    pub nodes: Vec<Node>,
    /// Notes on what could not be shown exactly.
    #[serde(default)]
    pub notes: Vec<String>,
    /// What some nodes are in the graph (by node key): the graph node they
    /// stand for and their facts. A node not listed is view-only (a copy
    /// of a repeated element).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub about: Vec<About>,
    /// Relationships between nodes, by key, for the nodes view's wires.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<SceneLink>,
    /// Nodes that stay shut until they are this big on screen (their own
    /// thinnest side, px), though their children are big enough to show:
    /// (node index, px). A wall stays a solid wall from across the room
    /// and opens into what is inside it (a lintel, its bars) up close.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_px: Vec<(u32, f64)>,
}

/// What a scene node is in the graph.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct About {
    pub key: String,
    /// The graph node (its id as text) this scene node stands for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    /// Label and value pairs a person reads (kind, size, material).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<(String, String)>,
}

/// A relationship between two scene nodes, drawn as a wire in the nodes
/// view. `label` is the relationship's word.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SceneLink {
    pub from: String,
    pub to: String,
    pub label: String,
}

fn up_z() -> [f64; 3] {
    [0.0, 0.0, 1.0]
}

/// Whether a node is drawn while only some of the scene is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kept {
    Out,
    /// Holds something kept, and is not kept itself.
    Around,
    In,
}

/// A node smaller than this across (its thinnest side) folds into its
/// parent.
pub const FOLD_PX: f64 = 2.0;

impl Piece {
    pub fn add(prim: Prim, at: Frame) -> Self {
        Piece {
            prim,
            at,
            cut: false,
            round: Length::ZERO,
        }
    }

    /// Distance from `p` (in the node's frame, quanta).
    pub fn distance(&self, p: DVec3) -> f64 {
        let q = self.at.rot.inverse() * (p - self.at.pos.q());
        prim_distance(&self.prim, q) - self.round.quanta() as f64
    }

    /// Bounds in the node's frame, quanta.
    pub fn bounds(&self) -> (DVec3, DVec3) {
        let (lo, hi) = prim_bounds(&self.prim);
        let r = DVec3::splat(self.round.quanta().max(0) as f64);
        let (lo, hi) = (lo - r, hi + r);
        let mut min = DVec3::splat(f64::INFINITY);
        let mut max = DVec3::splat(f64::NEG_INFINITY);
        for i in 0..8 {
            let c = DVec3::new(
                if i & 1 == 0 { lo.x } else { hi.x },
                if i & 2 == 0 { lo.y } else { hi.y },
                if i & 4 == 0 { lo.z } else { hi.z },
            );
            let w = self.at.rot * c + self.at.pos.q();
            min = min.min(w);
            max = max.max(w);
        }
        (min, max)
    }
}

fn v3(a: [Length; 3]) -> DVec3 {
    DVec3::new(
        a[0].quanta() as f64,
        a[1].quanta() as f64,
        a[2].quanta() as f64,
    )
}

fn v2(a: [Length; 2]) -> (f64, f64) {
    (a[0].quanta() as f64, a[1].quanta() as f64)
}

/// Signed distance to a polygon (negative inside), quanta.
fn polygon(px: f64, py: f64, poly: &[[Length; 2]]) -> f64 {
    let n = poly.len();
    if n < 3 {
        return f64::INFINITY;
    }
    let (x0, y0) = v2(poly[0]);
    let mut d = (px - x0).powi(2) + (py - y0).powi(2);
    let mut s = 1.0;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = v2(poly[i]);
        let (xj, yj) = v2(poly[j]);
        let (ex, ey) = (xj - xi, yj - yi);
        let (wx, wy) = (px - xi, py - yi);
        let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey).max(1e-12)).clamp(0.0, 1.0);
        let (bx, by) = (wx - ex * t, wy - ey * t);
        d = d.min(bx * bx + by * by);
        let c1 = py >= yi;
        let c2 = py < yj;
        let c3 = ex * wy > ey * wx;
        if (c1 && c2 && c3) || (!c1 && !c2 && !c3) {
            s = -s;
        }
        j = i;
    }
    s * d.sqrt()
}

fn prim_distance(prim: &Prim, q: DVec3) -> f64 {
    match prim {
        Prim::Box { half } => {
            let d = q.abs() - v3(*half);
            d.max(DVec3::ZERO).length() + d.max_element().min(0.0)
        }
        Prim::Cylinder { r, h } => {
            let h = h.quanta() as f64;
            let dr = (q.x * q.x + q.y * q.y).sqrt() - r.quanta() as f64;
            let dz = (q.z - h / 2.0).abs() - h / 2.0;
            dr.max(dz).min(0.0) + (dr.max(0.0).powi(2) + dz.max(0.0).powi(2)).sqrt()
        }
        Prim::Sphere { r } => q.length() - r.quanta() as f64,
        Prim::Extrusion {
            outer,
            holes,
            depth,
        } => {
            let mut d2 = polygon(q.x, q.y, outer);
            for (c, r) in holes {
                let (cx, cy) = v2(*c);
                let dh = ((q.x - cx).powi(2) + (q.y - cy).powi(2)).sqrt() - r.quanta() as f64;
                d2 = d2.max(-dh);
            }
            let h = depth.quanta() as f64;
            let dz = (q.z - h / 2.0).abs() - h / 2.0;
            d2.max(dz).min(0.0) + (d2.max(0.0).powi(2) + dz.max(0.0).powi(2)).sqrt()
        }
        Prim::Section { section, depth } => {
            let d2 = section.distance(q.x, q.y);
            let h = depth.quanta() as f64;
            let dz = (q.z - h / 2.0).abs() - h / 2.0;
            d2.max(dz).min(0.0) + (d2.max(0.0).powi(2) + dz.max(0.0).powi(2)).sqrt()
        }
    }
}

fn prim_bounds(prim: &Prim) -> (DVec3, DVec3) {
    match prim {
        Prim::Box { half } => (-v3(*half), v3(*half)),
        Prim::Cylinder { r, h } => {
            let r = r.quanta() as f64;
            (DVec3::new(-r, -r, 0.0), DVec3::new(r, r, h.quanta() as f64))
        }
        Prim::Sphere { r } => (
            DVec3::splat(-(r.quanta() as f64)),
            DVec3::splat(r.quanta() as f64),
        ),
        Prim::Extrusion { outer, depth, .. } => {
            let mut lo = DVec3::new(f64::INFINITY, f64::INFINITY, 0.0);
            let mut hi = DVec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, depth.quanta() as f64);
            for p in outer {
                let (x, y) = v2(*p);
                lo.x = lo.x.min(x);
                lo.y = lo.y.min(y);
                hi.x = hi.x.max(x);
                hi.y = hi.y.max(y);
            }
            (lo, hi)
        }
        Prim::Section { section, depth } => {
            let (x, y) = v2(section.half);
            (DVec3::new(-x, -y, 0.0), DVec3::new(x, y, depth.quanta() as f64))
        }
    }
}

impl Node {
    /// Its own bounds in its frame (quanta), from its pieces' added parts.
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        let mut out: Option<(DVec3, DVec3)> = None;
        for p in self.pieces.iter().filter(|p| !p.cut) {
            let (lo, hi) = p.bounds();
            out = Some(match out {
                Some((a, b)) => (a.min(lo), b.max(hi)),
                None => (lo, hi),
            });
        }
        out
    }
}

/// A node's field, for picking.
pub struct NodeField<'a> {
    pub node: &'a Node,
    radius: f64,
}

impl<'a> NodeField<'a> {
    pub fn new(node: &'a Node) -> Self {
        let radius = node
            .bounds()
            .map(|(lo, hi)| lo.abs().max(hi.abs()).length())
            .unwrap_or(0.0);
        NodeField { node, radius }
    }

    /// The outward direction of the surface at `p` (node frame).
    pub fn normal(&self, p: DVec3) -> DVec3 {
        let h = 8.0;
        let d = |o: DVec3| self.distance(p + o);
        DVec3::new(
            d(DVec3::X * h) - d(-DVec3::X * h),
            d(DVec3::Y * h) - d(-DVec3::Y * h),
            d(DVec3::Z * h) - d(-DVec3::Z * h),
        )
        .normalize_or(DVec3::Z)
    }
}

impl Field for NodeField<'_> {
    fn distance(&self, p: DVec3) -> f64 {
        let mut add = f64::INFINITY;
        let mut cut = f64::INFINITY;
        for piece in &self.node.pieces {
            let d = piece.distance(p);
            if piece.cut {
                cut = cut.min(d);
            } else {
                add = add.min(d);
            }
        }
        add.max(-cut)
    }
    /// Which piece the point is nearest, and which side of it: piece * 8 +
    /// the dominant axis of the outward normal (0..6 as +x, -x, +y, ...).
    fn face_at(&self, p: DVec3) -> u16 {
        let (i, _) = self
            .node
            .pieces
            .iter()
            .enumerate()
            .map(|(i, pc)| (i, pc.distance(p).abs()))
            .fold((0, f64::INFINITY), |a, b| if b.1 < a.1 { b } else { a });
        let n = self.normal(p);
        let a = n.abs();
        let (axis, neg) = if a.x >= a.y && a.x >= a.z {
            (0, n.x < 0.0)
        } else if a.y >= a.z {
            (1, n.y < 0.0)
        } else {
            (2, n.z < 0.0)
        };
        (i as u16) * 8 + axis * 2 + u16::from(neg)
    }
    fn radius(&self) -> f64 {
        self.radius
    }
}

impl Scene {
    pub fn up(&self) -> DVec3 {
        DVec3::from_array(self.up).normalize_or(DVec3::Z)
    }

    /// Each node's children, by index.
    pub fn children(&self) -> Vec<Vec<usize>> {
        let mut out = vec![Vec::new(); self.nodes.len()];
        for (i, n) in self.nodes.iter().enumerate() {
            if let Some(p) = n.parent
                && (p as usize) < i
            {
                out[p as usize].push(i);
            }
        }
        out
    }

    /// Bounds of a node and everything under it, relative to the focus,
    /// as (min, max) quanta. Rotated nodes count by their box's corners.
    pub fn extent(&self) -> Option<(DVec3, DVec3)> {
        let mut out: Option<(DVec3, DVec3)> = None;
        for n in &self.nodes {
            let Some((lo, hi)) = n.bounds() else { continue };
            for i in 0..8 {
                let c = DVec3::new(
                    if i & 1 == 0 { lo.x } else { hi.x },
                    if i & 2 == 0 { lo.y } else { hi.y },
                    if i & 4 == 0 { lo.z } else { hi.z },
                );
                let w = n.frame.rot * c + n.frame.pos.q();
                out = Some(match out {
                    Some((a, b)) => (a.min(w), b.max(w)),
                    None => (w, w),
                });
            }
        }
        out
    }

    /// The nodes to draw for this camera (semantic zoom). A node with
    /// children opens into them while any child's thinnest side is at
    /// least [`FOLD_PX`] on screen, or when it has no field of its own.
    pub fn visible(&self, cam: &Camera) -> Vec<usize> {
        self.visible_of(cam, None)
    }

    /// Which nodes stay when only `keys` (and all inside them) are shown.
    pub fn kept(&self, keys: &BTreeSet<String>) -> Vec<Kept> {
        let mut out = vec![Kept::Out; self.nodes.len()];
        for (i, n) in self.nodes.iter().enumerate() {
            // A parent comes before its children.
            let above = n.parent.is_some_and(|p| out[p as usize] == Kept::In);
            if above || keys.contains(&n.key) {
                out[i] = Kept::In;
                let mut up = n.parent.map(|p| p as usize);
                while let Some(p) = up.filter(|&p| out[p] == Kept::Out) {
                    out[p] = Kept::Around;
                    up = self.nodes[p].parent.map(|p| p as usize);
                }
            }
        }
        out
    }

    /// [`Scene::visible`], of the nodes `kept` leaves.
    pub fn visible_of(&self, cam: &Camera, kept: Option<&[Kept]>) -> Vec<usize> {
        let kids = self.children();
        let thin_px = |i: usize| -> f64 {
            let n = &self.nodes[i];
            match n.bounds() {
                Some((lo, hi)) => {
                    let size = hi - lo;
                    let centre = n.frame.pos + LVec3::from_q(n.frame.rot * ((lo + hi) / 2.0));
                    let per = cam.per_px_at(centre).quanta().max(1) as f64;
                    size.min_element() / per
                }
                // A grouping node: as big as its biggest child.
                None => kids[i]
                    .iter()
                    .map(|&k| self.thin_px_hint(k, cam))
                    .fold(0.0, f64::max),
            }
        };
        let mut shut = vec![None; self.nodes.len()];
        for &(i, px) in &self.open_px {
            if let Some(s) = shut.get_mut(i as usize) {
                *s = Some(px);
            }
        }
        let mut out = Vec::new();
        let mut stack: Vec<usize> = (0..self.nodes.len())
            .filter(|&i| self.nodes[i].parent.is_none())
            .rev()
            .collect();
        while let Some(i) = stack.pop() {
            match kept.and_then(|k| k.get(i)) {
                Some(Kept::Out) => continue,
                // What is kept is inside it, however small it is.
                Some(Kept::Around) => {
                    stack.extend(kids[i].iter().rev());
                    continue;
                }
                _ => {}
            }
            let n = &self.nodes[i];
            let open = !kids[i].is_empty()
                && (n.pieces.is_empty() || kids[i].iter().any(|&k| thin_px(k) >= FOLD_PX))
                && shut[i].is_none_or(|px| n.pieces.is_empty() || thin_px(i) >= px);
            if open {
                stack.extend(kids[i].iter().rev());
            } else if !n.pieces.is_empty() {
                out.push(i);
            }
        }
        out
    }

    fn thin_px_hint(&self, i: usize, cam: &Camera) -> f64 {
        let n = &self.nodes[i];
        n.bounds()
            .map(|(lo, hi)| {
                let centre = n.frame.pos + LVec3::from_q(n.frame.rot * ((lo + hi) / 2.0));
                (hi - lo).min_element() / cam.per_px_at(centre).quanta().max(1) as f64
            })
            .unwrap_or(0.0)
    }

    /// How deep `p` is inside what is drawn, quanta; None when it is in the
    /// open.
    pub fn depth_inside(&self, drawn: &[usize], p: LVec3) -> Option<f64> {
        drawn
            .iter()
            .map(|&i| {
                let n = &self.nodes[i];
                -NodeField::new(n).distance(n.frame.rot.inverse() * p.rel(n.frame.pos))
            })
            .filter(|d| *d >= 0.0)
            .reduce(f64::max)
    }

    /// The nearest drawn node under the pixel, and where it was hit.
    pub fn pick(&self, cam: &Camera, px: (f64, f64), drawn: &[usize]) -> Option<ScenePick> {
        let fields: Vec<NodeField<'_>> = drawn
            .iter()
            .map(|&i| NodeField::new(&self.nodes[i]))
            .collect();
        let parts: Vec<PartRef<'_>> = drawn
            .iter()
            .zip(&fields)
            .map(|(&i, f)| PartRef {
                id: i as u64,
                frame: self.nodes[i].frame,
                field: f,
            })
            .collect();
        let hit = crate::pick::pick(cam, px, &parts)?;
        let node = hit.part as usize;
        let n = &self.nodes[node];
        let field = NodeField::new(n);
        let normal = n.frame.rot * field.normal(hit.local);
        Some(ScenePick {
            node,
            face: hit.face,
            at: cam.eye + LVec3::from_q(hit.rel),
            normal,
        })
    }

    /// A work plane on the picked face: through the hit, square to the
    /// face, with its zero at the node's corner on that face (distances
    /// then read from the part's edges), axes along the node's own axes
    /// where they lie in the face.
    pub fn face_plane(&self, pick: &ScenePick) -> crate::grid::WorkPlane {
        let n = &self.nodes[pick.node];
        let normal = pick.normal;
        let axes = [
            n.frame.rot * DVec3::X,
            n.frame.rot * DVec3::Y,
            n.frame.rot * DVec3::Z,
        ];
        // The two node axes most square to the normal.
        let mut by: Vec<DVec3> = axes.to_vec();
        by.sort_by(|a, b| a.dot(normal).abs().total_cmp(&b.dot(normal).abs()));
        let u = (by[0] - normal * by[0].dot(normal)).normalize_or(by[0]);
        let mut v = normal.cross(u).normalize_or(by[1]);
        if v.dot(by[1]) < 0.0 {
            v = -v;
        }
        // Zero: the node's bounds corner nearest the hit, on the face.
        let zero = match n.bounds() {
            Some((lo, hi)) => {
                let local_hit = n.frame.rot.inverse() * (pick.at - n.frame.pos).q();
                let corner = DVec3::new(
                    if (local_hit.x - lo.x).abs() < (local_hit.x - hi.x).abs() {
                        lo.x
                    } else {
                        hi.x
                    },
                    if (local_hit.y - lo.y).abs() < (local_hit.y - hi.y).abs() {
                        lo.y
                    } else {
                        hi.y
                    },
                    if (local_hit.z - lo.z).abs() < (local_hit.z - hi.z).abs() {
                        lo.z
                    } else {
                        hi.z
                    },
                );
                let w = n.frame.pos + LVec3::from_q(n.frame.rot * corner);
                if axes.iter().any(|a| a.dot(normal).abs() > 0.9999) {
                    // A face square to a node axis: the corner is on it,
                    // exactly.
                    w
                } else {
                    // Otherwise onto the face's plane through the hit.
                    let off = (w - pick.at).q().dot(normal);
                    w - LVec3::from_q(normal * off)
                }
            }
            None => pick.at,
        };
        crate::grid::WorkPlane::new(
            zero,
            u,
            v,
            Some(crate::snap::FaceRef {
                part: pick.node as u64,
                face: pick.face,
            }),
        )
    }
}

/// What a click on the scene found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScenePick {
    pub node: usize,
    pub face: u16,
    /// Exact point hit, relative to the focus.
    pub at: LVec3,
    /// Outward surface direction there.
    pub normal: DVec3,
}

/// A frame with no turn at `pos`.
pub fn at(pos: LVec3) -> Frame {
    Frame::new(DQuat::IDENTITY, pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Projection;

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

    /// A 12' x 10' floor slab with 2x joists at 16" across it.
    fn floor() -> Scene {
        let mut nodes = vec![
            Node {
                key: "building".into(),
                label: "Building".into(),
                level: Level::System,
                tone: Tone::Other,
                parent: None,
                frame: Frame::IDENTITY,
                pieces: vec![],
            },
            Node {
                key: "f1".into(),
                label: "Floor".into(),
                level: Level::Assembly,
                tone: Tone::Wood,
                parent: Some(0),
                frame: at(p(6.0, 5.0, 0.5)),
                pieces: boxed([72.0, 60.0, 6.0]),
            },
        ];
        for i in 0..8 {
            nodes.push(Node {
                key: format!("j{i}"),
                label: format!("Joist {i}"),
                level: Level::Part,
                tone: Tone::Wood,
                parent: Some(1),
                frame: at(p(1.0 + i as f64 * 16.0 / 12.0, 5.0, 0.5)),
                pieces: boxed([0.75, 60.0, 4.625]),
            });
        }
        Scene {
            open_px: Vec::new(),
            name: "floor".into(),
            up: up_z(),
            nodes,
            notes: vec![],
            ..Default::default()
        }
    }

    fn cam(distance_ft: f64) -> Camera {
        Camera::looking_at(
            p(6.0, 5.0 - distance_ft, distance_ft),
            p(6.0, 5.0, 0.0),
            DVec3::Z,
            Projection::Perspective {
                fov_y: 45f64.to_radians(),
            },
            (1000.0, 800.0),
        )
    }

    #[test]
    fn joists_fold_into_the_floor_when_far() {
        let s = floor();
        let near = s.visible(&cam(15.0));
        assert_eq!(near.len(), 8, "joists while near: {near:?}");
        let far = s.visible(&cam(400.0));
        assert_eq!(far, vec![1], "the floor slab when far");
    }

    #[test]
    fn only_what_is_kept_is_drawn_however_small() {
        let s = floor();
        let keys = |l: &[&str]| l.iter().map(|k| k.to_string()).collect::<BTreeSet<_>>();
        let one = s.kept(&keys(&["j3"]));
        // The floor around it would hide it from far off.
        assert_eq!(s.visible_of(&cam(15.0), Some(&one)), vec![5]);
        assert_eq!(s.visible_of(&cam(400.0), Some(&one)), vec![5]);
        // Keeping the floor keeps what is in it, folded as ever.
        let floor = s.kept(&keys(&[&s.nodes[1].key]));
        assert_eq!(s.visible_of(&cam(15.0), Some(&floor)), s.visible(&cam(15.0)));
        assert_eq!(s.visible_of(&cam(400.0), Some(&floor)), vec![1]);
        assert!(s.visible_of(&cam(15.0), Some(&s.kept(&keys(&["gone"])))).is_empty());
    }

    #[test]
    fn picking_finds_the_joist_and_hooks_the_grid_to_its_top() {
        let s = floor();
        let c = cam(15.0);
        let drawn = s.visible(&c);
        let joist = &s.nodes[5];
        let top = joist.frame.pos + p(0.0, 0.0, 4.625 / 12.0);
        let px = c.project(top).unwrap();
        let hit = s.pick(&c, px, &drawn).unwrap();
        assert_eq!(hit.node, 5);
        assert!(hit.normal.dot(DVec3::Z) > 0.99, "{:?}", hit.normal);
        let plane = s.face_plane(&hit);
        // Zero on the top face, at a corner of the joist.
        assert_eq!(plane.zero.z, top.z);
        assert!(plane.normal().dot(DVec3::Z) > 0.99);
    }

    #[test]
    fn extrusion_with_a_hole_and_a_cut() {
        let i = Length::inches;
        let plate = Node {
            key: "P1".into(),
            label: "Plate".into(),
            level: Level::Part,
            tone: Tone::Steel,
            parent: None,
            frame: Frame::IDENTITY,
            pieces: vec![
                Piece::add(
                    Prim::Extrusion {
                        outer: vec![[i(0), i(0)], [i(10), i(0)], [i(10), i(6)], [i(0), i(6)]],
                        holes: vec![([i(3), i(3)], i(1))],
                        depth: i(1),
                    },
                    Frame::IDENTITY,
                ),
                Piece {
                    prim: Prim::Box {
                        half: [i(1), i(1), i(1)],
                    },
                    at: at(LVec3::new(i(10), i(6), Length::ZERO)),
                    cut: true,
                    round: Length::ZERO,
                },
            ],
        };
        let f = NodeField::new(&plate);
        let q = |x: f64, y: f64, z: f64| DVec3::new(x, y, z) * Length::inches(1).quanta() as f64;
        assert!(f.distance(q(1.0, 1.0, 0.5)) < 0.0, "solid");
        assert!(f.distance(q(3.0, 3.0, 0.5)) > 0.0, "in the hole");
        assert!(f.distance(q(9.5, 5.5, 0.5)) > 0.0, "corner cut away");
        let (lo, hi) = plate.bounds().unwrap();
        assert_eq!(hi - lo, q(10.0, 6.0, 1.0));
    }
}
