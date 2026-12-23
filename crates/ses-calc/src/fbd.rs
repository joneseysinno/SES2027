//! Free body diagrams, drawn from data (aj, 2026-12-16; ADR 0087).
//!
//! A [`FreeBody`] is a small graph: **nodes** are points of the body,
//! **members** are edges between two nodes, and **actions** are edges from a
//! load (or a reaction) onto a node or a stretch of a member. A method builds
//! one from its inputs and its outcome (which live on the graph) and never
//! draws arrows itself: [`FreeBody::sketch`] lays out every free body the same
//! way on every sheet, so a reviewer learns one picture.
//!
//! What the drawing promises:
//!
//! * **Forces to scale.** Every arrow's length is proportional to its force,
//!   on one scale per picture (line loads on their own scale), and the scale
//!   is printed under the picture.
//! * **Tags, not numbers, on the lines.** Each action carries a short tag
//!   (P1, w1, R1, M1); the numbers sit in a key table under the picture, so
//!   busy bodies never stack words (the lesson of PR 58).
//! * **Equilibrium checked.** A body marked `balanced` prints ΣFx, ΣFy and
//!   ΣM; [`FreeBody::residual`] lets tests prove every free body a sheet
//!   draws closes, so a picture can never disagree with the statics.
//! * **Internal forces from the same data.** [`FreeBody::with_diagrams`]
//!   adds axial, shear and moment diagrams along a straight member, cut by
//!   cut from the actions on it, drawn beside the member whatever its
//!   direction (beam below, column or wall to the side).
//!
//! Nothing here knows a domain: a header, a post, a retaining wall, a
//! diaphragm and a footing are all nodes, members and actions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::sketch::{Anchor, Fill, Item, LoadKind, Probe, Series, Sketch, Stroke, View};

/// A point of the body, in model units (ft), y up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub at: [f64; 2],
}

/// A straight piece of the body between two nodes, drawn `depth` thick
/// (zero: a heavy line).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub id: String,
    pub a: String,
    pub b: String,
    #[serde(default)]
    pub depth: f64,
    #[serde(default = "structure")]
    pub fill: Fill,
}

fn structure() -> Fill {
    Fill::Structure
}

/// Where an action acts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum On {
    Node { node: String },
    /// A stretch of a member, `from`..`to` measured from its `a` node.
    Member { member: String, from: f64, to: f64 },
}

/// What an action is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Load {
    /// A force, global components.
    Force { f: [f64; 2] },
    /// A couple, counter-clockwise positive.
    Moment { m: f64 },
    /// A line load along a member stretch: `w0` at `from` to `w1` at `to`,
    /// force per length, acting along the unit vector `dir` (global).
    Line { w0: f64, w1: f64, dir: [f64; 2] },
}

/// Applied load or what holds the body up. Reactions draw from the
/// support side and are tagged R.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    Applied,
    Reaction,
    /// The force a cut exposes (the rest of the structure on this piece).
    Cut,
}

/// A load or reaction acting on the body: an edge from the load to where
/// it acts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Action {
    /// Short tag drawn on the picture (P1, w2, R1). Empty: numbered.
    #[serde(default)]
    pub tag: String,
    /// What it is ("Roof, 1.0D + 0.7S", "Active earth").
    pub what: String,
    pub on: On,
    pub load: Load,
    #[serde(default)]
    pub role: Role,
}

/// Units the numbers are printed in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Units {
    pub force: String,
    pub length: String,
}

impl Default for Units {
    fn default() -> Self {
        Units { force: "lb".into(), length: "ft".into() }
    }
}

impl Units {
    pub fn kip_ft() -> Self {
        Units { force: "kip".into(), length: "ft".into() }
    }
    fn moment(&self) -> String {
        format!("{}·{}", self.length, self.force)
    }
    fn line(&self) -> String {
        match (self.force.as_str(), self.length.as_str()) {
            ("lb", "ft") => "plf".into(),
            ("kip", "ft") => "klf".into(),
            (f, l) => format!("{f}/{l}"),
        }
    }
}

/// Which internal-force diagrams to draw along a member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Diagram {
    Axial,
    Shear,
    Moment,
}

/// A free body: nodes, members, and the actions on them.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FreeBody {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub units: Units,
    pub nodes: Vec<Node>,
    pub members: Vec<Member>,
    pub actions: Vec<Action>,
    /// The actions hold the body in equilibrium: print and test ΣF, ΣM.
    #[serde(default)]
    pub balanced: bool,
    /// Diagrams to draw along one member: (member id, which).
    #[serde(default)]
    pub diagrams: Option<(String, Vec<Diagram>)>,
    /// Extra lines under the picture.
    #[serde(default)]
    pub notes: Vec<String>,
}

/// One station of a member's internal forces: distance from `a`, axial
/// (tension +), shear, moment (sagging +, seen with `a` on the left).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Station {
    pub s: f64,
    pub n: f64,
    pub v: f64,
    pub m: f64,
}

impl FreeBody {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        FreeBody { id: id.into(), title: title.into(), ..Default::default() }
    }

    pub fn units(mut self, u: Units) -> Self {
        self.units = u;
        self
    }

    /// Adds a node; returns its id.
    pub fn node(&mut self, id: impl Into<String>, at: [f64; 2]) -> String {
        let id = id.into();
        self.nodes.push(Node { id: id.clone(), at });
        id
    }

    /// Adds a member between two nodes, `depth` thick.
    pub fn member(&mut self, id: impl Into<String>, a: &str, b: &str, depth: f64, fill: Fill) -> String {
        let id = id.into();
        self.members.push(Member { id: id.clone(), a: a.into(), b: b.into(), depth, fill });
        id
    }

    /// A force at a node. Zero forces are left out.
    pub fn force(&mut self, node: &str, f: [f64; 2], what: impl Into<String>, role: Role) -> bool {
        if f[0].hypot(f[1]) < 1e-9 || !f[0].is_finite() || !f[1].is_finite() {
            return false;
        }
        self.actions.push(Action { tag: String::new(), what: what.into(), on: On::Node { node: node.into() }, load: Load::Force { f }, role });
        true
    }

    /// A couple at a node, counter-clockwise positive. Zero is left out.
    pub fn moment(&mut self, node: &str, m: f64, what: impl Into<String>, role: Role) -> bool {
        if m.abs() < 1e-9 || !m.is_finite() {
            return false;
        }
        self.actions.push(Action { tag: String::new(), what: what.into(), on: On::Node { node: node.into() }, load: Load::Moment { m }, role });
        true
    }

    /// A line load on a stretch of a member, along `dir`. Zero is left out.
    #[allow(clippy::too_many_arguments)]
    pub fn line(&mut self, member: &str, from: f64, to: f64, w0: f64, w1: f64, dir: [f64; 2], what: impl Into<String>, role: Role) -> bool {
        if (w0.abs() < 1e-9 && w1.abs() < 1e-9) || to - from <= 1e-9 || !w0.is_finite() || !w1.is_finite() {
            return false;
        }
        let d = dir[0].hypot(dir[1]).max(1e-12);
        self.actions.push(Action {
            tag: String::new(),
            what: what.into(),
            on: On::Member { member: member.into(), from, to },
            load: Load::Line { w0, w1, dir: [dir[0] / d, dir[1] / d] },
            role,
        });
        true
    }

    /// Names the action added last on the picture ("Pu", "M2", "Pa").
    /// Call it only when the `force`, `moment` or `line` before it returned
    /// true (zero actions are left out).
    pub fn tag(&mut self, tag: &str) {
        if let Some(a) = self.actions.last_mut() {
            a.tag = tag.into();
        }
    }

    pub fn balanced(mut self) -> Self {
        self.balanced = true;
        self
    }

    /// Adds the reactions that hold the applied actions: one at `b` along
    /// `dir`, and at `a` the rest (along `dir` and across it), as a pin at
    /// `a` and a roller at `b` would. Marks the body balanced.
    pub fn hold(&mut self, a: &str, b: &str, dir: [f64; 2]) {
        let (Some(pa), Some(pb)) = (self.at(a), self.at(b)) else { return };
        let d = dir[0].hypot(dir[1]).max(1e-12);
        let d = [dir[0] / d, dir[1] / d];
        let mut f = [0.0, 0.0];
        let mut m = 0.0;
        for (fr, p, c) in self.resultants() {
            f[0] += fr[0];
            f[1] += fr[1];
            m += (p[0] - pa[0]) * fr[1] - (p[1] - pa[1]) * fr[0] + c;
        }
        let r = [pb[0] - pa[0], pb[1] - pa[1]];
        let arm = r[0] * d[1] - r[1] * d[0];
        let rb = if arm.abs() > 1e-12 { -m / arm } else { 0.0 };
        let rest = [-f[0] - rb * d[0], -f[1] - rb * d[1]];
        let along = rest[0] * d[0] + rest[1] * d[1];
        let across = [rest[0] - along * d[0], rest[1] - along * d[1]];
        self.force(a, [d[0] * along, d[1] * along], format!("Reaction at {a}"), Role::Reaction);
        self.force(a, across, format!("Reaction at {a}"), Role::Reaction);
        self.force(b, [d[0] * rb, d[1] * rb], format!("Reaction at {b}"), Role::Reaction);
        self.balanced = true;
    }

    /// Adds a fixed support at `a` (two forces and a couple) holding every
    /// applied action. Marks the body balanced.
    pub fn fix(&mut self, a: &str) {
        self.hold_fixed(a, Role::Reaction);
    }

    /// The forces a cut at `a` exposes: what the rest of the structure does
    /// to this piece (shear, axial, moment), found by statics.
    pub fn cut(&mut self, a: &str) {
        self.hold_fixed(a, Role::Cut);
    }

    fn hold_fixed(&mut self, a: &str, role: Role) {
        let Some(pa) = self.at(a) else { return };
        let (mut f, mut m) = ([0.0, 0.0], 0.0);
        for (fr, p, c) in self.resultants() {
            f[0] += fr[0];
            f[1] += fr[1];
            m += (p[0] - pa[0]) * fr[1] - (p[1] - pa[1]) * fr[0] + c;
        }
        let (fw, mw) = if role == Role::Cut { ("Force at the cut", "Moment at the cut") } else { ("Reaction", "Fixed-end moment") };
        self.force(a, [-f[0], 0.0], format!("{fw} {a} (horizontal)"), role);
        self.force(a, [0.0, -f[1]], format!("{fw} {a} (vertical)"), role);
        self.moment(a, -m, format!("{mw} {a}"), role);
        self.balanced = true;
    }

    /// Draw axial, shear and moment along `member`.
    pub fn with_diagrams(mut self, member: &str, which: &[Diagram]) -> Self {
        self.diagrams = Some((member.into(), which.to_vec()));
        self
    }

    pub fn note(&mut self, text: impl Into<String>) {
        self.notes.push(text.into());
    }

    fn at(&self, node: &str) -> Option<[f64; 2]> {
        self.nodes.iter().find(|n| n.id == node).map(|n| n.at)
    }

    fn ends(&self, member: &str) -> Option<([f64; 2], [f64; 2])> {
        let m = self.members.iter().find(|m| m.id == member)?;
        Some((self.at(&m.a)?, self.at(&m.b)?))
    }

    /// Tags as printed: the action's own, or P/M/w/R numbered in order.
    pub fn tags(&self) -> Vec<String> {
        let mut count = [0usize; 5];
        self.actions
            .iter()
            .map(|a| {
                if !a.tag.is_empty() {
                    return a.tag.clone();
                }
                let k = match (a.role, a.load) {
                    (Role::Reaction, _) => 0,
                    (Role::Cut, _) => 4,
                    (_, Load::Moment { .. }) => 1,
                    (_, Load::Line { .. }) => 2,
                    _ => 3,
                };
                count[k] += 1;
                format!("{}{}", ["R", "M", "w", "P", "C"][k], count[k])
            })
            .collect()
    }

    /// Resultant force and the point it acts through, of each action (line
    /// loads integrated exactly), with its couple. `(F, point, couple)`.
    fn resultants(&self) -> Vec<([f64; 2], [f64; 2], f64)> {
        let mut out = Vec::new();
        for a in &self.actions {
            match (&a.on, a.load) {
                (On::Node { node }, Load::Force { f }) => {
                    if let Some(p) = self.at(node) {
                        out.push((f, p, 0.0));
                    }
                }
                (On::Node { node }, Load::Moment { m }) => {
                    if let Some(p) = self.at(node) {
                        out.push(([0.0, 0.0], p, m));
                    }
                }
                (On::Member { member, from, to }, Load::Line { w0, w1, dir }) => {
                    let Some((pa, pb)) = self.ends(member) else { continue };
                    let (u, _) = axes(pa, pb);
                    let len = to - from;
                    // Uniform part at the middle, triangle at 2/3.
                    let parts = [(w0 * len, from + len / 2.0), ((w1 - w0) * len / 2.0, from + 2.0 * len / 3.0)];
                    for (r, s) in parts {
                        if r.abs() > 0.0 {
                            out.push(([dir[0] * r, dir[1] * r], [pa[0] + u[0] * s, pa[1] + u[1] * s], 0.0));
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// ΣFx, ΣFy and ΣM about the first node, with the largest force (for a
    /// relative tolerance).
    pub fn residual(&self) -> ([f64; 3], f64) {
        let o = self.nodes.first().map(|n| n.at).unwrap_or([0.0, 0.0]);
        let mut sum = [0.0; 3];
        let mut big: f64 = 0.0;
        let mut reach: f64 = 1.0;
        for (f, p, c) in self.resultants() {
            sum[0] += f[0];
            sum[1] += f[1];
            sum[2] += (p[0] - o[0]) * f[1] - (p[1] - o[1]) * f[0] + c;
            big = big.max(f[0].hypot(f[1]));
            reach = reach.max((p[0] - o[0]).hypot(p[1] - o[1]));
            big = big.max(c.abs() / reach.max(1.0));
        }
        (sum, big * reach.max(1.0))
    }

    /// Whether ΣF and ΣM vanish to `rel` of the largest action.
    pub fn closes(&self, rel: f64) -> bool {
        let (s, scale) = self.residual();
        let tol = rel * scale.max(1e-9);
        s[0].abs() <= tol && s[1].abs() <= tol && s[2].abs() <= tol
    }

    /// Axial, shear and moment along `member`, cut at `count` even stations
    /// and on both sides of every point action, from the actions on the
    /// part between `a` and the cut.
    pub fn stations(&self, member: &str, count: usize) -> Vec<Station> {
        let Some((pa, pb)) = self.ends(member) else { return Vec::new() };
        let (u, t) = axes(pa, pb);
        let len = (pb[0] - pa[0]).hypot(pb[1] - pa[1]);
        let depth = self.members.iter().find(|m| m.id == member).map(|m| m.depth).unwrap_or(0.0);
        let tol = (depth / 2.0).max(1e-6 * len.max(1.0)) + 1e-9;
        // Point actions along this member: (s, F local [axial, transverse], couple).
        let mut points: Vec<(f64, [f64; 2], f64)> = Vec::new();
        let mut lines: Vec<(f64, f64, f64, f64, [f64; 2])> = Vec::new();
        for a in &self.actions {
            match (&a.on, a.load) {
                (On::Node { node }, load) => {
                    let Some(p) = self.at(node) else { continue };
                    let d = [p[0] - pa[0], p[1] - pa[1]];
                    let s = d[0] * u[0] + d[1] * u[1];
                    let off = d[0] * t[0] + d[1] * t[1];
                    if s < -1e-9 || s > len + 1e-9 || off.abs() > tol {
                        continue;
                    }
                    match load {
                        Load::Force { f } => points.push((s, [f[0] * u[0] + f[1] * u[1], f[0] * t[0] + f[1] * t[1]], 0.0)),
                        Load::Moment { m } => points.push((s, [0.0, 0.0], m)),
                        _ => {}
                    }
                }
                (On::Member { member: m, from, to }, Load::Line { w0, w1, dir }) if m == member => {
                    lines.push((*from, *to, w0, w1, [dir[0] * u[0] + dir[1] * u[1], dir[0] * t[0] + dir[1] * t[1]]));
                }
                _ => {}
            }
        }
        let mut ss: Vec<f64> = (0..=count.max(1)).map(|k| len * k as f64 / count.max(1) as f64).collect();
        let eps = 1e-6 * len.max(1.0);
        for (s, _, _) in &points {
            ss.push((s - eps).max(0.0));
            ss.push((s + eps).min(len));
        }
        for (from, to, ..) in &lines {
            ss.push(from.clamp(0.0, len));
            ss.push(to.clamp(0.0, len));
        }
        ss.sort_by(f64::total_cmp);
        ss.dedup_by(|a, b| (*a - *b).abs() < eps / 4.0);
        ss.into_iter()
            .map(|s| {
                let (mut n, mut v, mut m) = (0.0, 0.0, 0.0);
                for (sp, f, c) in &points {
                    if *sp < s {
                        n -= f[0];
                        v += f[1];
                        m += f[1] * (s - sp) - c;
                    }
                }
                for (from, to, w0, w1, d) in &lines {
                    if s <= *from {
                        continue;
                    }
                    let c = s.min(*to);
                    let lc = c - from;
                    let wc = if to > from { w0 + (w1 - w0) * lc / (to - from) } else { *w0 };
                    for (r, at) in [(w0 * lc, from + lc / 2.0), ((wc - w0) * lc / 2.0, from + 2.0 * lc / 3.0)] {
                        n -= r * d[0];
                        v += r * d[1];
                        m += r * d[1] * (s - at);
                    }
                }
                Station { s, n, v, m }
            })
            .collect()
    }

    /// The picture, with its values, scale and equilibrium lines.
    pub fn view(&self) -> View {
        View { id: self.id.clone(), title: self.title.clone(), sketch: self.sketch() }
    }

    pub fn sketch(&self) -> Sketch {
        // Text is sized to the whole picture (diagrams and all), so lay it
        // out once to find that size, then again with text that fits it.
        let first = self.sketch_with(None);
        let ts = first.bounds().map(|b| 0.032 * (b[2] - b[0]).max(b[3] - b[1])).unwrap_or(0.1);
        self.sketch_with(Some(ts))
    }

    fn sketch_with(&self, text: Option<f64>) -> Sketch {
        let mut items = Vec::new();
        let mut warnings = Vec::new();
        let (lo, hi) = self.extent();
        let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1.0);
        let ts = text.unwrap_or(0.03 * size);
        // Members.
        for m in &self.members {
            let Some((a, b)) = self.ends(&m.id) else { continue };
            if m.depth > 0.0 {
                let (_, t) = axes(a, b);
                let h = m.depth / 2.0;
                let p = |q: [f64; 2], k: f64| [q[0] + t[0] * h * k, q[1] + t[1] * h * k];
                items.push(Item::Region { id: format!("member-{}", m.id), points: vec![p(a, 1.0), p(b, 1.0), p(b, -1.0), p(a, -1.0)], fill: m.fill });
            } else {
                items.push(Item::Line { a, b, stroke: Stroke::Rebar });
            }
        }
        let mut loads = BTreeMap::new();
        let mut tips = BTreeMap::new();
        let fmax = self
            .actions
            .iter()
            .filter_map(|a| match a.load {
                Load::Force { f } => Some(f[0].hypot(f[1])),
                _ => None,
            })
            .fold(0.0, f64::max);
        let wmax = self
            .actions
            .iter()
            .filter_map(|a| match a.load {
                Load::Line { w0, w1, .. } => Some(w0.abs().max(w1.abs())),
                _ => None,
            })
            .fold(0.0, f64::max);
        let longest = 0.30 * size;
        let shortest = 0.06 * size;
        let tallest = 0.14 * size;
        let u = &self.units;
        for (k, a) in self.actions.iter().enumerate() {
            // The value goes on the drawing, with what it is.
            let said = |value: &str| if a.what.trim().is_empty() { value.to_string() } else { format!("{} = {value}", a.what.trim()) };
            let value = match (&a.on, a.load) {
                (On::Node { node }, Load::Force { f }) => {
                    let Some(p) = self.at(node) else { continue };
                    let mag = f[0].hypot(f[1]);
                    let len = shortest + (longest - shortest) * mag / fmax.max(1e-12);
                    let d = [f[0] / mag * len, f[1] / mag * len];
                    let gap = self.depth_at(node) / 2.0;
                    // Forces before this one at the same node pointing the
                    // same way: stand beside them, not on them.
                    let twins = self.actions[..k]
                        .iter()
                        .filter(|o| match (&o.on, o.load) {
                            (On::Node { node: n2 }, Load::Force { f: g }) => n2 == node && (g[0] * f[0] + g[1] * f[1]) / (g[0].hypot(g[1]) * mag).max(1e-12) > 0.99,
                            _ => false,
                        })
                        .count() as f64;
                    let across = [-f[1] / mag, f[0] / mag];
                    let shift = twins * 1.6 * ts;
                    let mut tip = [p[0] - f[0] / mag * gap + across[0] * shift, p[1] - f[1] / mag * gap + across[1] * shift];
                    // An arrow pushing on the node from inside the body would
                    // cross it: draw it pulling away from the node instead.
                    let inside = |q: [f64; 2]| {
                        let m = 1e-6 * size;
                        q[0] > lo[0] - m && q[0] < hi[0] + m && q[1] > lo[1] - m && q[1] < hi[1] + m
                    };
                    let tail0 = [tip[0] - d[0], tip[1] - d[1]];
                    let mid0 = [tip[0] - 0.5 * d[0], tip[1] - 0.5 * d[1]];
                    if hi[0] - lo[0] > 1e-9 && hi[1] - lo[1] > 1e-9 && inside(tail0) && inside(mid0) {
                        tip = [p[0] + f[0] / mag * gap + d[0] + across[0] * shift, p[1] + f[1] / mag * gap + d[1] + across[1] * shift];
                    }
                    items.push(Item::Arrow { id: format!("act-{k}"), at: tip, dir: d, text: said(&format!("{} {}", num(mag), u.force)), input: None });
                    force_text(f, u)
                }
                (On::Node { node }, Load::Moment { m }) => {
                    let Some(p) = self.at(node) else { continue };
                    let r = (0.35 * self.depth_at(node)).max(0.05 * size).min(0.10 * size);
                    let ccw = m > 0.0;
                    let (a0, a1) = (-0.75 * std::f64::consts::PI, 0.75 * std::f64::consts::PI);
                    let n = 16;
                    let pt = |ang: f64| [p[0] + r * ang.cos(), p[1] + r * ang.sin()];
                    for j in 0..n {
                        let (x, y) = (a0 + (a1 - a0) * j as f64 / n as f64, a0 + (a1 - a0) * (j + 1) as f64 / n as f64);
                        items.push(Item::Line { a: pt(x), b: pt(y), stroke: Stroke::Outline });
                    }
                    let end = if ccw { a1 } else { a0 };
                    let tan = if ccw { [-end.sin(), end.cos()] } else { [end.sin(), -end.cos()] };
                    let text = said(&format!("{} {}", num(m.abs()), u.moment()));
                    items.push(Item::Arrow { id: format!("act-{k}"), at: pt(end), dir: [tan[0] * 0.3 * r, tan[1] * 0.3 * r], text, input: None });
                    format!("{} {} ({})", num(m.abs()), u.moment(), if ccw { "counter-clockwise" } else { "clockwise" })
                }
                (On::Member { member, from, to }, Load::Line { w0, w1, dir }) => {
                    let Some((pa, pb)) = self.ends(member) else { continue };
                    let (ua, _) = axes(pa, pb);
                    let h0 = tallest * w0.abs() / wmax.max(1e-12);
                    let h1 = tallest * w1.abs() / wmax.max(1e-12);
                    let depth = self.members.iter().find(|m| &m.id == member).map(|m| m.depth).unwrap_or(0.0);
                    // The block sits on the side the load comes from.
                    let back = [-dir[0], -dir[1]];
                    let gap = depth / 2.0 + self.stack_below(k, tallest / wmax.max(1e-12), 0.02 * size);
                    let at = |s: f64, h: f64| {
                        let b = [pa[0] + ua[0] * s, pa[1] + ua[1] * s];
                        [b[0] + back[0] * (gap + h), b[1] + back[1] * (gap + h)]
                    };
                    let poly = vec![at(*from, 0.0), at(*to, 0.0), at(*to, h1), at(*from, h0)];
                    items.push(Item::Region { id: format!("act-{k}"), points: poly, fill: Fill::Diagram });
                    let arrows = (((to - from) / (0.08 * size)).round() as usize).clamp(2, 9);
                    for j in 0..=arrows {
                        let s = from + (to - from) * j as f64 / arrows as f64;
                        let h = h0 + (h1 - h0) * j as f64 / arrows as f64;
                        if h > 1e-9 {
                            let tip = at(s, 0.0);
                            items.push(Item::Arrow { id: format!("act-{k}-{j}"), at: tip, dir: [dir[0] * h, dir[1] * h], text: String::new(), input: None });
                        }
                    }
                    let amount = if (w0 - w1).abs() < 1e-9 { format!("{} {}", num(w0), u.line()) } else { format!("{} to {} {}", num(w0), num(w1), u.line()) };
                    // Just outside the block's own edge at mid-stretch, so a
                    // block stacked on this one keeps its tag apart.
                    // Beside an upright member there is no room at mid-height:
                    // the words would lie over the member and the diagrams.
                    // They stand over the end of the block, one per line.
                    let (words, anchor) = if ua[1].abs() > 0.999 && dir[0].abs() > 0.999 {
                        let above = self.actions[..k].iter().filter(|a| matches!((&a.on, a.load), (On::Member { member: m, .. }, Load::Line { .. }) if m == member)).count() as f64;
                        let top = pa[1].max(pb[1]) + (1.0 + 1.4 * above) * ts;
                        let anchor = if back[0] > 0.0 { Anchor::Start } else { Anchor::End };
                        ([pa[0] + back[0] * gap, top], anchor)
                    } else {
                        (at((from + to) / 2.0, (h0 + h1) / 2.0 + 0.6 * ts), Anchor::Middle)
                    };
                    items.push(Item::Note { id: format!("tag-{k}"), at: words, text: said(&amount), size: ts, anchor });
                    let span = format!("{} to {} {}", num(*from), num(*to), u.length);
                    format!("{amount} over {span}")
                }
                _ => continue,
            };
            let role = match a.role {
                Role::Applied => "load",
                Role::Reaction => "reaction",
                Role::Cut => "cut",
            };
            let ids: Vec<String> = items.iter().filter_map(|i| i.id()).filter(|id| *id == format!("act-{k}") || *id == format!("tag-{k}") || id.starts_with(&format!("act-{k}-"))).map(str::to_string).collect();
            for id in ids {
                tips.insert(id.clone(), format!("{} ({role}): {value}", a.what));
                match a.role {
                    Role::Applied => loads.insert(id, LoadKind::Combined),
                    Role::Reaction | Role::Cut => loads.insert(id, LoadKind::Reaction),
                };
            }
        }
        if self.balanced {
            let (s, _) = self.residual();
            warnings.push(format!("Equilibrium: ΣFx = {}, ΣFy = {} {}; ΣM about the first node = {} {}.", num(s[0]), num(s[1]), u.force, num(s[2]), u.moment()));
        }
        if fmax > 0.0 {
            warnings.push(format!("Arrows to scale: the longest is {} {}.", num(fmax), u.force));
        }
        if wmax > 0.0 && fmax > 0.0 {
            warnings.push(format!("Line loads on their own scale: the tallest is {} {}.", num(wmax), u.line()));
        }
        // Internal forces beside the member.
        let mut probe = None;
        if let Some((member, which)) = &self.diagrams
            && let Some((pa, pb)) = self.ends(member)
        {
            let st = self.stations(member, 120);
            let (ua, t) = axes(pa, pb);
            // Draw on the clockwise side (below a beam, right of a column).
            let side = [-t[0], -t[1]];
            let depth = self.members.iter().find(|m| &m.id == member).map(|m| m.depth).unwrap_or(0.0);
            let reach = self.reach_on(side);
            let band = 0.16 * size;
            let mut off = reach + 0.10 * size + depth / 2.0;
            for d in which {
                let (name, unit, get): (&str, String, fn(&Station) -> f64) = match d {
                    Diagram::Axial => ("N", u.force.clone(), |s| s.n),
                    Diagram::Shear => ("V", u.force.clone(), |s| s.v),
                    Diagram::Moment => ("M", u.moment(), |s| s.m),
                };
                let peak = st.iter().map(|x| get(x).abs()).fold(0.0, f64::max);
                let base = |s: f64| [pa[0] + ua[0] * s + side[0] * (off + band), pa[1] + ua[1] * s + side[1] * (off + band)];
                let (b0, b1) = (base(0.0), base(st.last().map(|x| x.s).unwrap_or(0.0)));
                items.push(Item::Line { a: b0, b: b1, stroke: Stroke::Outline });
                if peak > 1e-9 {
                    let k = band / peak;
                    let mut poly = vec![b0];
                    for x in &st {
                        let b = base(x.s);
                        // Positive drawn toward the member (above the base line of a beam).
                        poly.push([b[0] - side[0] * get(x) * k, b[1] - side[1] * get(x) * k]);
                    }
                    poly.push(b1);
                    items.push(Item::Region { id: format!("diagram-{name}"), points: poly, fill: Fill::Diagram });
                    let (imax, xmax) = st.iter().enumerate().map(|(j, x)| (j, get(x))).max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap_or((0, 0.0));
                    let at = st[imax].s;
                    let b = base(at);
                    let top = [b[0] - side[0] * xmax * k, b[1] - side[1] * xmax * k];
                    items.push(Item::Line { a: b, b: top, stroke: Stroke::Hidden });
                    let text = format!("{name} max = {} {unit}", num(xmax));
                    items.push(Item::Note { id: format!("diagram-{name}-max"), at: top, text, size: ts, anchor: Anchor::Middle });
                    tips.insert(format!("diagram-{name}-max"), format!("{} {unit} at {} {} from the first end", num(xmax), num(at), u.length));
                }
                let start = [b0[0] - ua[0] * 0.5 * ts, b0[1] - ua[1] * 0.5 * ts];
                items.push(Item::Note { id: format!("diagram-{name}-t"), at: start, text: name.into(), size: ts, anchor: Anchor::End });
                // Beside an upright member the diagrams stand side by side, so
                // each needs room for the value written over it.
                off += 2.0 * band + if ua[1].abs() > ua[0].abs() { 0.18 } else { 0.06 } * size;
            }
            // Read the same numbers off anywhere along a level or upright member.
            if ua[0] > 0.999 || ua[1] > 0.999 {
                let up = ua[1] > 0.999;
                let series = which
                    .iter()
                    .map(|d| {
                        let (name, unit, values) = match d {
                            Diagram::Axial => ("N", u.force.clone(), st.iter().map(|x| x.n).collect()),
                            Diagram::Shear => ("V", u.force.clone(), st.iter().map(|x| x.v).collect()),
                            Diagram::Moment => ("M", u.moment(), st.iter().map(|x| x.m).collect()),
                        };
                        Series { name: name.into(), unit, values }
                    })
                    .collect();
                probe = Some(Probe { up, at: st.iter().map(|x| x.s + if up { pa[1] } else { pa[0] }).collect(), name: "x".into(), unit: u.length.clone(), series });
            }
            warnings.push("Diagrams: axial tension +, shear and moment as seen with the member's first end on the left (sagging +).".into());
        }
        warnings.extend(self.notes.iter().cloned());
        Sketch { items, warnings, loads, tips, probe, ..Default::default() }
    }

    /// How far the blocks of earlier line loads on the same member and side,
    /// overlapping `k`, already reach: `k` stacks on top of them.
    fn stack_below(&self, k: usize, per_w: f64, gap: f64) -> f64 {
        let Action { on: On::Member { member, from, to }, load: Load::Line { dir, .. }, .. } = &self.actions[k] else { return 0.0 };
        self.actions[..k]
            .iter()
            .filter_map(|a| match (&a.on, a.load) {
                (On::Member { member: m, from: f2, to: t2 }, Load::Line { dir: d2, w0, w1 }) if m == member && d2[0] * dir[0] + d2[1] * dir[1] > 0.9 && f2 < to && t2 > from => {
                    Some(w0.abs().max(w1.abs()) * per_w + gap)
                }
                _ => None,
            })
            .sum()
    }

    /// The depth of the deepest member at a node: one that ends there, or one
    /// the node sits along (a load partway down a beam).
    fn depth_at(&self, node: &str) -> f64 {
        let Some(p) = self.at(node) else { return 0.0 };
        let along = |m: &Member| {
            let Some((a, b)) = self.ends(&m.id) else { return false };
            let (d, v) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
            let l = d[0].hypot(d[1]);
            let s = (v[0] * d[0] + v[1] * d[1]) / l;
            l > 0.0 && (v[0] * d[1] - v[1] * d[0]).abs() / l < 1e-6 * l && s >= 0.0 && s <= l
        };
        self.members.iter().filter(|m| m.a == node || m.b == node || along(m)).map(|m| m.depth).fold(0.0, f64::max)
    }

    fn extent(&self) -> ([f64; 2], [f64; 2]) {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for n in &self.nodes {
            for k in 0..2 {
                lo[k] = lo[k].min(n.at[k]);
                hi[k] = hi[k].max(n.at[k]);
            }
        }
        if !lo[0].is_finite() {
            return ([0.0; 2], [1.0; 2]);
        }
        (lo, hi)
    }

    /// How far the drawn loads reach past the nodes toward `side`.
    fn reach_on(&self, side: [f64; 2]) -> f64 {
        let (lo, hi) = self.extent();
        let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1.0);
        // Arrows pointing away from `side` start on it, up to the longest.
        let any = self.actions.iter().any(|a| match a.load {
            Load::Force { f } => f[0] * side[0] + f[1] * side[1] < -1e-9,
            Load::Line { dir, .. } => dir[0] * side[0] + dir[1] * side[1] < -1e-9,
            Load::Moment { .. } => false,
        });
        let nodes = self.nodes.iter().map(|n| n.at[0] * side[0] + n.at[1] * side[1]).fold(f64::NEG_INFINITY, f64::max);
        let first = self.nodes.first().map(|n| n.at[0] * side[0] + n.at[1] * side[1]).unwrap_or(0.0);
        (nodes - first).max(0.0) + if any { 0.30 * size } else { 0.0 }
    }
}

/// Unit vector a→b and its left normal.
fn axes(a: [f64; 2], b: [f64; 2]) -> ([f64; 2], [f64; 2]) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx.hypot(dy).max(1e-12);
    ([dx / l, dy / l], [-dy / l, dx / l])
}

fn force_text(f: [f64; 2], u: &Units) -> String {
    let mag = f[0].hypot(f[1]);
    let dir = if f[0].abs() < 1e-9 * mag {
        if f[1] < 0.0 { "down" } else { "up" }.to_string()
    } else if f[1].abs() < 1e-9 * mag {
        if f[0] < 0.0 { "left" } else { "right" }.to_string()
    } else {
        format!("Fx {}, Fy {}", num(f[0]), num(f[1]))
    };
    format!("{} {} {dir}", num(mag), u.force)
}

/// A number as an engineer writes it: thousands with commas, small values
/// with up to three significant decimals.
pub fn num(x: f64) -> String {
    if !x.is_finite() {
        return "—".into();
    }
    let a = x.abs();
    if !(1e-9..100.0).contains(&a) {
        let r = x.round() as i64;
        let s = r.abs().to_string();
        let mut out = String::new();
        for (k, ch) in s.chars().enumerate() {
            if k > 0 && (s.len() - k).is_multiple_of(3) {
                out.push(',');
            }
            out.push(ch);
        }
        return if r < 0 { format!("-{out}") } else { out };
    }
    let d = if a >= 10.0 { 1 } else if a >= 1.0 { 2 } else { 3 };
    let s = format!("{x:.d$}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s }
}

/// A simply supported straight member, the shape most sheets start from:
/// `span` long, point loads `(x, P down, what)` and line loads `(from, to,
/// w0, w1 down, what)`, held by two reactions found by statics. Horizontal
/// when `vertical` is false (a beam, a footing strip); otherwise a member
/// standing from (0, 0) to (0, span) with loads acting to the right (a stud
/// in wind, a wall in earth pressure).
pub fn simple_span(
    id: &str,
    title: &str,
    span: f64,
    depth: f64,
    points: &[(f64, f64, String)],
    lines: &[(f64, f64, f64, f64, String)],
    vertical: bool,
) -> FreeBody {
    let mut b = FreeBody::new(id, title);
    let (a_at, b_at, dir) = if vertical { ([0.0, 0.0], [0.0, span], [1.0, 0.0]) } else { ([0.0, 0.0], [span, 0.0], [0.0, -1.0]) };
    b.node("A", a_at);
    b.node("B", b_at);
    b.member("m", "A", "B", depth, Fill::Structure);
    for (k, (x, p, what)) in points.iter().enumerate() {
        let x = x.clamp(0.0, span);
        let id = format!("p{k}");
        b.node(id.clone(), if vertical { [0.0, x] } else { [x, 0.0] });
        b.force(&id, [dir[0] * p, dir[1] * p], what.clone(), Role::Applied);
    }
    for (from, to, w0, w1, what) in lines {
        let (f, t) = (from.clamp(0.0, span), to.clamp(0.0, span));
        if t <= f {
            continue;
        }
        b.line("m", f, t, *w0, *w1, dir, what.clone(), Role::Applied);
    }
    b.hold("A", "B", [-dir[0], -dir[1]]);
    b
}

/// A member standing from its base B (0, 0) to its top T (0, `height`):
/// a column, a stud, a wall strip. `down` are forces pressing on the top,
/// `couple` a couple at the top (counter-clockwise +; a load bearing on the
/// +x side of the cap at e makes −P·e), `side` line loads acting toward +x
/// `(from, to, w0, w1, what)` measured up from the base. Pinned at both ends
/// when `held_top`, otherwise fixed at the base and free at the top.
#[allow(clippy::too_many_arguments)]
pub fn standing(
    id: &str,
    title: &str,
    height: f64,
    depth: f64,
    down: &[(f64, String)],
    couple: f64,
    side: &[(f64, f64, f64, f64, String)],
    held_top: bool,
) -> FreeBody {
    let mut b = FreeBody::new(id, title);
    b.node("B", [0.0, 0.0]);
    b.node("T", [0.0, height]);
    b.member("m", "B", "T", depth, Fill::Structure);
    for (p, what) in down {
        b.force("T", [0.0, -p], what.clone(), Role::Applied);
    }
    b.moment("T", couple, "Couple from the eccentric load", Role::Applied);
    for (from, to, w0, w1, what) in side {
        b.line("m", from.clamp(0.0, height), to.clamp(0.0, height), *w0, *w1, [1.0, 0.0], what.clone(), Role::Applied);
    }
    if held_top {
        b.hold("B", "T", [1.0, 0.0]);
    } else {
        b.fix("B");
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_simple_span_closes_and_its_moment_is_wl2_over_8() {
        let b = simple_span("t", "t", 10.0, 0.8, &[], &[(0.0, 10.0, 100.0, 100.0, "w".into())], false).with_diagrams("m", &[Diagram::Shear, Diagram::Moment]);
        assert!(b.closes(1e-9), "{:?}", b.residual());
        let st = b.stations("m", 100);
        let mmax = st.iter().map(|s| s.m).fold(f64::MIN, f64::max);
        assert!((mmax - 1250.0).abs() < 1e-6, "{mmax}");
        let v0 = st.iter().find(|s| s.s > 0.0).unwrap().v;
        assert!((v0 - 500.0).abs() < 2.0, "{v0}");
        let sk = b.sketch();
        assert!(sk.bounds().is_some());
        // Values are on the drawing, and can be read off along it.
        assert!(sk.items.iter().any(|i| matches!(i, Item::Note { text, .. } if text == "w = 100 plf")), "{:?}", sk.items);
        let (x, read) = sk.probe.unwrap().read(5.0).unwrap();
        assert!((x - 5.0).abs() < 1e-9 && (read[1].1 - 1250.0).abs() < 1.0, "{read:?}");
    }

    #[test]
    fn point_loads_jump_the_shear_and_peak_the_moment() {
        let b = simple_span("t", "t", 12.0, 1.0, &[(4.0, 1200.0, "P".into())], &[], false);
        assert!(b.closes(1e-9));
        // The load's arrow stops on the beam's top face, not at its middle.
        assert!(b.sketch().items.iter().any(|i| matches!(i, Item::Arrow { at, dir, .. } if *at == [4.0, 0.5] && dir[1] < 0.0)));
        let st = b.stations("m", 12);
        let mmax = st.iter().map(|s| s.m).fold(f64::MIN, f64::max);
        // P a b / L = 1200 × 4 × 8 / 12
        assert!((mmax - 3200.0).abs() < 1e-3, "{mmax}");
        let before = st.iter().filter(|s| s.s < 4.0).next_back().unwrap().v;
        let after = st.iter().find(|s| s.s > 4.0).unwrap().v;
        assert!((before - 800.0).abs() < 1e-6 && (after + 400.0).abs() < 1e-6, "{before} {after}");
    }

    #[test]
    fn a_triangle_on_a_standing_member_closes() {
        // Earth pressure on a propped wall: 0 at top to w at the base.
        let b = simple_span("t", "t", 9.0, 0.5, &[], &[(0.0, 9.0, 540.0, 0.0, "earth".into())], true);
        assert!(b.closes(1e-9), "{:?}", b.residual());
        // Ra = w L / 3 at the base for a triangle peaking there.
        let ra = b.actions.iter().find(|a| a.what == "Reaction at A").unwrap();
        if let Load::Force { f } = ra.load {
            assert!((f[0] + 540.0 * 9.0 / 3.0).abs() < 1e-6, "{f:?}");
        }
    }

    #[test]
    fn an_open_body_reports_what_is_left() {
        let mut b = FreeBody::new("t", "t");
        b.node("A", [0.0, 0.0]);
        b.force("A", [0.0, -10.0], "P", Role::Applied);
        assert!(!b.closes(1e-6));
        b.force("A", [0.0, 10.0], "R", Role::Reaction);
        b.moment("A", 5.0, "M", Role::Applied);
        assert!(!b.closes(1e-6));
        b.moment("A", -5.0, "Mr", Role::Reaction);
        assert!(b.closes(1e-9));
        assert_eq!(b.tags(), vec!["P1", "R1", "M1", "R2"]);
    }

    #[test]
    fn a_post_with_a_cap_couple_and_wind_closes() {
        let b = standing("t", "t", 9.0, 0.3, &[(5000.0, "P".into())], -5000.0 * 1.5 / 12.0, &[(0.0, 9.0, 40.0, 40.0, "wind".into())], true)
            .with_diagrams("m", &[Diagram::Axial, Diagram::Moment]);
        assert!(b.closes(1e-9), "{:?}", b.residual());
        let st = b.stations("m", 90);
        // Axial is compression all the way up.
        assert!(st.iter().filter(|x| x.s > 0.0 && x.s < 8.99).all(|x| (x.n + 5000.0).abs() < 1e-6));
        // At the top the moment is the cap couple, P·e.
        let top = st.iter().rev().find(|x| x.s < 9.0 - 1e-3).unwrap();
        assert!((top.m.abs() - 625.0).abs() < 30.0, "{:?}", top);
        let fixed = standing("t", "t", 9.0, 0.3, &[], 0.0, &[(0.0, 9.0, 40.0, 40.0, "wind".into())], false);
        assert!(fixed.closes(1e-9));
        let sk = b.sketch();
        assert!(sk.bounds().is_some());
    }

    #[test]
    fn end_couples_in_single_curvature_keep_one_sign() {
        let mut b = FreeBody::new("t", "t");
        b.node("B", [0.0, 0.0]);
        b.node("T", [0.0, 10.0]);
        b.member("m", "B", "T", 1.0, Fill::Concrete);
        b.force("T", [0.0, -100.0], "P", Role::Applied);
        b.moment("T", -9.6, "M2", Role::Applied);
        b.moment("B", 4.8, "M1", Role::Applied);
        b.hold("B", "T", [1.0, 0.0]);
        assert!(b.closes(1e-9));
        let st = b.stations("m", 10);
        let first = st.iter().find(|x| x.s > 0.0).unwrap();
        let last = st.iter().rev().find(|x| x.s < 10.0).unwrap();
        assert!((first.m + 4.8).abs() < 0.01 && (last.m + 9.6).abs() < 0.01, "{first:?} {last:?}");
    }

    #[test]
    fn numbers_read_like_an_engineer_wrote_them() {
        assert_eq!(num(12345.4), "12,345");
        assert_eq!(num(-1234.0), "-1,234");
        assert_eq!(num(12.34), "12.3");
        assert_eq!(num(1.5), "1.5");
        assert_eq!(num(0.1234), "0.123");
        assert_eq!(num(0.0), "0");
    }
}
