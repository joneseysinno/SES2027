//! The 3D graph editor's window maths (stage 4, ADR 0114): camera, picking,
//! and travel. No GPU here: `ses_wgpu::graph3d` draws what this decides,
//! and the browser crate wires the DOM to it.
//!
//! You stand on a node (click it). The node and its neighbours light up,
//! everything else dims, and the camera flies so the node sits in the
//! middle. From there you step along a link (a number key, or a click on
//! the panel's list) and the camera flies again. Backspace goes back along
//! the trail. U lights everything the node depends on, D everything that
//! depends on it. Shift-click a second node and P lights the shortest way
//! between them; N then steps along it.

use std::collections::BTreeSet;

use glam::DVec3;
use ses_graph3d::{GraphModel, Hints, Layout, Step, Trail, Travel, lay_out, search};
use ses_units::Length;

use crate::camera::{Camera, Projection};
use crate::controls::{Button, Mods};
use crate::lvec::LVec3;
use crate::MM_PER_Q;

/// What is lit besides the node you stand on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Light {
    /// Its neighbours.
    #[default]
    Near,
    /// Everything it depends on (U).
    Up,
    /// Everything that depends on it (D).
    Down,
    /// The shortest way to the second pick (P).
    Path,
}

/// A camera move under way.
#[derive(Clone, Copy, Debug)]
struct Flight {
    from: (DVec3, DVec3),
    to: (DVec3, DVec3),
    t: f64,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    Orbit { last: (f64, f64) },
    Pan { last: (f64, f64) },
    Node { node: u32, last: (f64, f64), moved: bool },
    Maybe { at: (f64, f64), button: Button, mods: Mods, node: Option<u32> },
}

/// What one label says and where (CSS px).
#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    pub node: u32,
    pub at: (f64, f64),
    pub text: String,
    /// The node you stand on, or on the lit set.
    pub lit: bool,
    pub here: bool,
}

pub fn mm_to_l(v: [f64; 3]) -> LVec3 {
    LVec3::from_q(DVec3::from(v) / MM_PER_Q)
}

fn l_to_mm(v: LVec3) -> DVec3 {
    v.q() * MM_PER_Q
}

pub struct Editor {
    pub model: GraphModel,
    pub layout: Layout,
    pub hints: Hints,
    travel: Travel,
    pub camera: Camera,
    /// Orbit and fly target, mm.
    target: DVec3,
    pub here: Option<u32>,
    /// A second pick (Shift-click), for P.
    pub second: Option<u32>,
    pub trail: Trail,
    pub light: Light,
    /// The shortest way, when `light` is `Path`: nodes and links.
    pub path: Option<(Vec<u32>, Vec<u32>)>,
    lit_nodes: BTreeSet<u32>,
    lit_links: BTreeSet<u32>,
    flight: Option<Flight>,
    drag: Option<Drag>,
    pub hover: Option<u32>,
    /// Something changed that the host should hear about (focus, trail,
    /// light). Cleared by `take_said`.
    said: bool,
}

/// Seconds a flight takes.
const FLY: f64 = 0.55;
/// A press that moves less than this (CSS px) is a click.
const CLICK_PX: f64 = 4.0;

impl Editor {
    pub fn new(size: (f64, f64)) -> Editor {
        let camera = Camera::looking_at(
            mm_to_l([0.0, -9000.0, 12000.0]),
            LVec3::ZERO,
            DVec3::Z,
            Projection::Perspective { fov_y: 0.75 },
            size,
        );
        Editor {
            model: GraphModel::default(),
            layout: Layout::default(),
            hints: Hints::default(),
            travel: Travel::default(),
            camera,
            target: DVec3::ZERO,
            here: None,
            second: None,
            trail: Trail::default(),
            light: Light::Near,
            path: None,
            lit_nodes: BTreeSet::new(),
            lit_links: BTreeSet::new(),
            flight: None,
            drag: None,
            hover: None,
            said: false,
        }
    }

    /// A new model (or the same one, refreshed after an edit). Where you
    /// stand, your trail and your pins are kept by key; the camera stays
    /// unless `fit`.
    pub fn set_model(&mut self, model: GraphModel, fit: bool) {
        let key_of = |m: &GraphModel, i: Option<u32>| i.map(|i| m.nodes[i as usize].key.clone());
        let here = key_of(&self.model, self.here);
        let second = key_of(&self.model, self.second);
        let trail: Vec<String> = self
            .trail
            .stops
            .iter()
            .map(|&i| self.model.nodes[i as usize].key.clone())
            .collect();
        let at = self.trail.at;
        self.model = model;
        self.travel = Travel::new(&self.model);
        self.layout = lay_out(&self.model, &self.hints);
        self.here = here.and_then(|k| self.model.index(&k));
        self.second = second.and_then(|k| self.model.index(&k));
        let mut t = Trail::default();
        for (n, k) in trail.iter().enumerate() {
            if let Some(i) = self.model.index(k) {
                t.stops.push(i);
                if n <= at {
                    t.at = t.stops.len() - 1;
                }
            }
        }
        self.trail = t;
        self.relight();
        if fit {
            self.fit();
            if let Some(f) = self.flight.take() {
                self.put_camera(f.to.0, f.to.1);
            }
        }
        self.said = true;
    }

    pub fn resize(&mut self, size: (f64, f64)) {
        self.camera.size = size;
    }

    // ---- what to draw -------------------------------------------------

    /// Shown, and not dimmed.
    pub fn is_lit(&self, i: u32) -> bool {
        self.here.is_none() || self.lit_nodes.contains(&i)
    }

    pub fn link_lit(&self, l: u32) -> bool {
        self.lit_links.contains(&l)
    }

    /// Nothing is picked: everything draws at full strength.
    pub fn calm(&self) -> bool {
        self.here.is_none()
    }

    /// Steps from where you stand (the panel's list; keys 1-9).
    pub fn steps(&self) -> Vec<Step> {
        self.here
            .map(|h| self.travel.steps(h).to_vec())
            .unwrap_or_default()
    }

    /// Names to print: the node you stand on and what is lit, then
    /// whatever else fits, nearest the camera first, never overlapping.
    pub fn tags(&self, max: usize) -> Vec<Tag> {
        let mut cand: Vec<(u8, f64, u32)> = Vec::new();
        let eye = l_to_mm(self.camera.eye);
        for (i, p) in self.layout.nodes.iter().enumerate() {
            let i = i as u32;
            if !p.shown {
                continue;
            }
            let rank = if Some(i) == self.here {
                0
            } else if Some(i) == self.second || (self.here.is_some() && self.lit_nodes.contains(&i)) {
                1
            } else if p.plate {
                2
            } else {
                3
            };
            let d = (DVec3::from(p.at) - eye).length();
            cand.push((rank, d, i));
        }
        cand.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut taken: Vec<(f64, f64, f64, f64)> = Vec::new();
        let mut out = Vec::new();
        for (rank, _, i) in cand {
            if out.len() >= max {
                break;
            }
            let p = &self.layout.nodes[i as usize];
            let top = [p.at[0] - p.half[0], p.at[1] + p.half[1], p.at[2] + p.half[2]];
            let anchor = if p.plate { top } else { [p.at[0], p.at[1], p.at[2] + p.half[2]] };
            let Some(px) = self.camera.project(mm_to_l(anchor)) else { continue };
            if px.0 < -50.0 || px.1 < -20.0 || px.0 > self.camera.size.0 || px.1 > self.camera.size.1 {
                continue;
            }
            let title = &self.model.nodes[i as usize].title;
            let w = 7.0 * title.chars().count().min(28) as f64 + 10.0;
            let b = (px.0, px.1 - 18.0, px.0 + w, px.1);
            if rank > 0 && taken.iter().any(|t| b.0 < t.2 && t.0 < b.2 && b.1 < t.3 && t.1 < b.3) {
                continue;
            }
            taken.push(b);
            out.push(Tag {
                node: i,
                at: px,
                text: title.clone(),
                lit: rank <= 1,
                here: rank == 0,
            });
        }
        out
    }

    // ---- travel -------------------------------------------------------

    /// Stand on `i`: light it, fly to it, add it to the trail.
    pub fn go(&mut self, i: u32) {
        if i as usize >= self.model.nodes.len() {
            return;
        }
        self.here = Some(i);
        self.trail.go(i);
        if self.light == Light::Path {
            self.light = Light::Near;
            self.path = None;
        }
        self.relight();
        self.fly_to(i);
        self.said = true;
    }

    /// Step along the `n`th link from here (0-based, as listed).
    pub fn step(&mut self, n: usize) -> bool {
        match self.steps().get(n) {
            Some(s) => {
                let to = s.to;
                self.go(to);
                true
            }
            None => false,
        }
    }

    pub fn back(&mut self) -> bool {
        self.move_on_trail(true)
    }

    pub fn forward(&mut self) -> bool {
        self.move_on_trail(false)
    }

    fn move_on_trail(&mut self, back: bool) -> bool {
        let to = if back { self.trail.back() } else { self.trail.forward() };
        let Some(i) = to else { return false };
        self.here = Some(i);
        self.relight();
        self.fly_to(i);
        self.said = true;
        true
    }

    pub fn set_light(&mut self, light: Light) {
        self.light = if self.light == light { Light::Near } else { light };
        if self.light == Light::Path {
            self.path = match (self.here, self.second) {
                (Some(a), Some(b)) => self.travel.path(a, b),
                _ => None,
            };
            if self.path.is_none() {
                self.light = Light::Near;
            }
        } else {
            self.path = None;
        }
        self.relight();
        if self.light != Light::Near {
            self.fly_lit();
        }
        self.said = true;
    }

    /// Fly so everything lit is in view.
    fn fly_lit(&mut self) {
        let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
        for &n in &self.lit_nodes {
            let p = &self.layout.nodes[n as usize];
            if p.shown && !p.plate {
                lo = lo.min(DVec3::from(p.at) - DVec3::from(p.half));
                hi = hi.max(DVec3::from(p.at) + DVec3::from(p.half));
            }
        }
        if lo.x <= hi.x {
            self.fly((lo + hi) / 2.0, ((hi - lo).length() / 2.0 * 1.15).max(2500.0));
        }
    }

    /// On a lit path: go to the next node along it.
    pub fn next_on_path(&mut self) -> bool {
        let (Some((nodes, _)), Some(h)) = (&self.path, self.here) else {
            return false;
        };
        let Some(k) = nodes.iter().position(|&n| n == h) else { return false };
        let Some(&next) = nodes.get(k + 1) else { return false };
        self.here = Some(next);
        self.trail.go(next);
        self.relight();
        self.fly_to(next);
        self.said = true;
        true
    }

    pub fn find(&self, q: &str) -> Vec<u32> {
        search(&self.model, q)
    }

    /// Let go of everything: no node stood on, all at full strength.
    pub fn clear(&mut self) {
        self.here = None;
        self.second = None;
        self.light = Light::Near;
        self.path = None;
        self.relight();
        self.said = true;
    }

    fn relight(&mut self) {
        self.lit_nodes.clear();
        self.lit_links.clear();
        let Some(h) = self.here else { return };
        self.lit_nodes.insert(h);
        match self.light {
            Light::Near => {
                for s in self.travel.steps(h) {
                    self.lit_nodes.insert(s.to);
                    self.lit_links.insert(s.link);
                }
            }
            Light::Up | Light::Down => {
                let set = if self.light == Light::Up {
                    self.travel.upstream(h)
                } else {
                    self.travel.downstream(h)
                };
                self.lit_nodes.extend(set);
                self.lit_links = self.travel.links_within(&self.lit_nodes);
            }
            Light::Path => {
                if let Some((n, l)) = &self.path {
                    self.lit_nodes.extend(n.iter().copied());
                    self.lit_links.extend(l.iter().copied());
                }
            }
        }
        if let Some(s) = self.second {
            self.lit_nodes.insert(s);
        }
        // What the lit nodes sit in stays readable too.
        let holders: Vec<u32> = self
            .lit_nodes
            .iter()
            .flat_map(|&n| self.model.chain(n).into_iter().skip(1))
            .collect();
        self.lit_nodes.extend(holders);
    }

    /// The host's panel needs redrawing.
    pub fn take_said(&mut self) -> bool {
        std::mem::take(&mut self.said)
    }

    // ---- camera -------------------------------------------------------

    fn put_camera(&mut self, eye: DVec3, target: DVec3) {
        self.target = target;
        self.camera = Camera::looking_at(
            mm_to_l(eye.to_array()),
            mm_to_l(target.to_array()),
            DVec3::Z,
            self.camera.projection,
            self.camera.size,
        );
    }

    /// Fly so `i` sits in the middle, the camera keeping its direction and
    /// coming close enough to read it and its neighbours.
    fn fly_to(&mut self, i: u32) {
        let at = self.layout.end_at(&self.model, Some(i)).unwrap_or(i);
        let p = &self.layout.nodes[at as usize];
        let c = DVec3::from(p.at);
        // How far: enough to hold the node and its lit neighbours.
        let mut r = DVec3::from(p.half).length() * 3.0;
        for &n in &self.lit_nodes {
            let q = &self.layout.nodes[n as usize];
            if q.shown && !q.plate {
                r = r.max((DVec3::from(q.at) - c).length() * 1.1);
            }
        }
        r = r.clamp(2500.0, 30000.0);
        self.fly(c, r);
    }

    fn fly(&mut self, target: DVec3, radius: f64) {
        let eye = l_to_mm(self.camera.eye);
        let mut dir = (eye - self.target).normalize_or_zero();
        if dir.z < 0.7 {
            // Keep looking well down so nesting (height) and the plates
            // read, and links do not stack up behind each other.
            let flat = DVec3::new(dir.x, dir.y, 0.0).normalize_or(DVec3::NEG_Y);
            dir = (flat * 0.6 + DVec3::Z * 0.8).normalize();
        }
        let fov = match self.camera.projection {
            Projection::Perspective { fov_y } => fov_y,
            Projection::Ortho { .. } => 0.75,
        };
        // The window is wider than tall: a wide graph may come closer.
        let aspect = (self.camera.size.0 / self.camera.size.1.max(1.0)).clamp(1.0, 1.6);
        let dist = radius / ((fov / 2.0).tan() * aspect);
        self.flight = Some(Flight {
            from: (eye, self.target),
            to: (target + dir * dist, target),
            t: 0.0,
        });
    }

    /// See everything.
    pub fn fit(&mut self) {
        let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
        for p in self.layout.nodes.iter().filter(|p| p.shown) {
            lo = lo.min(DVec3::from(p.at) - DVec3::from(p.half));
            hi = hi.max(DVec3::from(p.at) + DVec3::from(p.half));
        }
        if lo.x > hi.x {
            return;
        }
        let c = (lo + hi) / 2.0;
        let r = ((hi - lo).length() / 2.0).max(2000.0) * 0.8;
        if self.target == DVec3::ZERO && l_to_mm(self.camera.eye).y > -1.0 {
            self.target = c;
        }
        let eye = l_to_mm(self.camera.eye);
        if (eye - self.target).length() < 1.0 {
            self.put_camera(c + DVec3::new(-0.15, -0.75, 0.55).normalize() * r, c);
        }
        self.fly(c, r * 0.9);
    }

    /// Advance a flight by `dt` seconds. True while something moves (ask
    /// for another frame).
    pub fn tick(&mut self, dt: f64) -> bool {
        let Some(mut f) = self.flight else { return false };
        f.t = (f.t + dt / FLY).min(1.0);
        let s = f.t * f.t * (3.0 - 2.0 * f.t);
        let eye = f.from.0.lerp(f.to.0, s);
        let tgt = f.from.1.lerp(f.to.1, s);
        self.put_camera(eye, tgt);
        self.flight = if f.t >= 1.0 { None } else { Some(f) };
        true
    }

    pub fn flying(&self) -> bool {
        self.flight.is_some()
    }

    // ---- picking and the pointer --------------------------------------

    /// The shown node under `px`: nearest box the ray enters. Cards win
    /// over the plates they sit on.
    pub fn node_at(&self, px: (f64, f64)) -> Option<u32> {
        let ray = self.camera.ray(px);
        let eye = l_to_mm(self.camera.eye);
        let o = eye + ray.origin * MM_PER_Q;
        let d = ray.dir;
        let mut best: Option<(bool, f64, u32)> = None;
        for (i, p) in self.layout.nodes.iter().enumerate() {
            if !p.shown {
                continue;
            }
            let c = DVec3::from(p.at);
            let h = DVec3::from(p.half);
            let (lo, hi) = (c - h, c + h);
            let inv = d.recip();
            let t1 = (lo - o) * inv;
            let t2 = (hi - o) * inv;
            let tmin = t1.min(t2).max_element();
            let tmax = t1.max(t2).min_element();
            if tmax < tmin.max(0.0) {
                continue;
            }
            let key = (p.plate, tmin, i as u32);
            if best.is_none_or(|b| (key.0, key.1) < (b.0, b.1)) {
                best = Some(key);
            }
        }
        best.map(|b| b.2)
    }

    pub fn pointer_down(&mut self, px: (f64, f64), button: Button, mods: Mods) -> bool {
        self.flight = None;
        let node = if button == Button::Left { self.node_at(px) } else { None };
        self.drag = Some(Drag::Maybe { at: px, button, mods, node });
        false
    }

    pub fn pointer_move(&mut self, px: (f64, f64)) -> bool {
        let Some(d) = self.drag else {
            let h = self.node_at(px);
            let changed = h != self.hover;
            self.hover = h;
            return changed;
        };
        match d {
            Drag::Maybe { at, button, mods, node } => {
                if (px.0 - at.0).hypot(px.1 - at.1) < CLICK_PX {
                    return false;
                }
                self.drag = Some(match (button, node) {
                    (Button::Left, Some(n)) if !mods.alt => Drag::Node { node: n, last: at, moved: false },
                    (Button::Right, _) => Drag::Pan { last: at },
                    (Button::Left, _) if mods.shift => Drag::Pan { last: at },
                    _ => Drag::Orbit { last: at },
                });
                self.pointer_move(px)
            }
            Drag::Orbit { last } => {
                let (dx, dy) = (px.0 - last.0, px.1 - last.1);
                let pivot = mm_to_l(self.target.to_array());
                self.camera.orbit(pivot, -dx * 0.008, -dy * 0.008);
                self.drag = Some(Drag::Orbit { last: px });
                true
            }
            Drag::Pan { last } => {
                let before = l_to_mm(self.camera.eye);
                self.camera.pan(mm_to_l(self.target.to_array()), last, px);
                self.target += l_to_mm(self.camera.eye) - before;
                self.drag = Some(Drag::Pan { last: px });
                true
            }
            Drag::Node { node, last, .. } => {
                // Move on the horizontal plane through the node.
                let p = self.layout.nodes[node as usize].at;
                let hit = |px| self.on_level(px, p[2]);
                if let (Some(a), Some(b)) = (hit(last), hit(px)) {
                    let to = [p[0] + b.x - a.x, p[1] + b.y - a.y, p[2]];
                    let key = self.model.nodes[node as usize].key.clone();
                    self.hints.pins.insert(key, to);
                    self.layout = lay_out(&self.model, &self.hints);
                }
                self.drag = Some(Drag::Node { node, last: px, moved: true });
                true
            }
        }
    }

    /// Where the ray under `px` meets the level plane z (mm).
    fn on_level(&self, px: (f64, f64), z: f64) -> Option<DVec3> {
        let ray = self.camera.ray(px);
        let o = l_to_mm(self.camera.eye) + ray.origin * MM_PER_Q;
        if ray.dir.z.abs() < 1e-6 {
            return None;
        }
        let t = (z - o.z) / ray.dir.z;
        (t > 0.0).then(|| o + ray.dir * t)
    }

    /// True when the frame should be redrawn.
    pub fn pointer_up(&mut self, _px: (f64, f64)) -> bool {
        match self.drag.take() {
            Some(Drag::Maybe { button: Button::Left, mods, node, .. }) => {
                match node {
                    Some(n) if mods.shift && self.here.is_some() => {
                        self.second = if self.second == Some(n) { None } else { Some(n) };
                        self.relight();
                        self.said = true;
                    }
                    Some(n) => self.go(n),
                    None => self.clear(),
                }
                true
            }
            Some(Drag::Node { moved: true, .. }) => {
                self.said = true;
                true
            }
            _ => false,
        }
    }

    pub fn wheel(&mut self, px: (f64, f64), delta: f64) -> bool {
        self.flight = None;
        let factor = (-delta * 0.0015).exp();
        let toward = self.node_at(px).map(|i| mm_to_l(self.layout.nodes[i as usize].at));
        self.camera.zoom_at(px, factor, toward.or(Some(mm_to_l(self.target.to_array()))));
        true
    }

    /// Keys: Backspace back, Shift+Backspace forward, U up, D down, P path,
    /// N next on the path, 1-9 step, F fit, Escape let go.
    pub fn key(&mut self, key: &str) -> bool {
        match key {
            "Backspace" | "ArrowLeft" => self.back(),
            "ArrowRight" => self.forward(),
            "u" | "U" => {
                self.set_light(Light::Up);
                true
            }
            "d" | "D" => {
                self.set_light(Light::Down);
                true
            }
            "p" | "P" => {
                self.set_light(Light::Path);
                true
            }
            "n" | "N" => self.next_on_path(),
            "f" | "F" => {
                self.fit();
                true
            }
            "Escape" => {
                self.clear();
                true
            }
            k if k.len() == 1 && k.as_bytes()[0].is_ascii_digit() && k != "0" => {
                self.step((k.as_bytes()[0] - b'1') as usize)
            }
            _ => false,
        }
    }

    /// Pins as the host saves them (view data).
    pub fn pins(&self) -> &std::collections::BTreeMap<String, [f64; 3]> {
        &self.hints.pins
    }

    pub fn set_pins(&mut self, pins: std::collections::BTreeMap<String, [f64; 3]>) {
        self.hints.pins = pins;
        self.layout = lay_out(&self.model, &self.hints);
    }

    /// Per-pixel size at the target, for widths that read the same.
    pub fn per_px(&self) -> Length {
        self.camera.per_px_at(mm_to_l(self.target.to_array()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_graph3d::{End, Link, Node};

    fn node(key: &str, parent: Option<u32>) -> Node {
        Node {
            key: key.into(),
            title: key.into(),
            subtitle: String::new(),
            suite: String::new(),
            parent,
            badge: None,
            ports: vec![],
            facts: vec![],
            axes: vec![],
            open: None,
            closed: false,
        }
    }

    fn link(ends: &[u32]) -> Link {
        Link {
            key: String::new(),
            kind: "feeds".into(),
            word: "feeds".into(),
            ends: ends
                .iter()
                .map(|&n| End { role: String::new(), node: Some(n), key: String::new(), port: None })
                .collect(),
            directed: true,
        }
    }

    fn model() -> GraphModel {
        GraphModel {
            nodes: vec![
                node("pod", None),
                node("w", Some(0)),
                node("M", Some(0)),
                node("fb", Some(0)),
                node("ok", Some(0)),
                node("far", None),
            ],
            links: vec![link(&[1, 2]), link(&[2, 3]), link(&[3, 4])],
            ..Default::default()
        }
    }

    fn ed() -> Editor {
        let mut e = Editor::new((1200.0, 800.0));
        e.set_model(model(), true);
        e
    }

    fn land(e: &mut Editor) {
        while e.tick(0.1) {}
    }

    fn click(e: &mut Editor, i: u32, shift: bool) {
        let p = e.layout.nodes[i as usize];
        let px = e.camera.project(mm_to_l([p.at[0], p.at[1], p.at[2] + p.half[2]])).unwrap();
        assert_eq!(e.node_at(px), Some(i), "pick {i} at {px:?}");
        e.pointer_down(px, Button::Left, Mods { shift, ..Default::default() });
        e.pointer_up(px);
    }

    #[test]
    fn clicking_a_card_stands_on_it_and_flies_there() {
        let mut e = ed();
        click(&mut e, 3, false);
        assert_eq!(e.here, Some(3));
        assert!(e.flying());
        land(&mut e);
        // It is in the middle of the window now.
        let p = e.layout.nodes[3].at;
        let (x, y) = e.camera.project(mm_to_l(p)).unwrap();
        assert!((x - 600.0).abs() < 2.0 && (y - 400.0).abs() < 2.0, "{x},{y}");
        // Lit: itself, both neighbours, and the pod holding them.
        assert!(e.is_lit(2) && e.is_lit(4) && e.is_lit(0));
        assert!(!e.is_lit(1) && !e.is_lit(5));
        assert!(e.link_lit(1) && e.link_lit(2) && !e.link_lit(0));
        assert!(e.take_said());
    }

    #[test]
    fn steps_trail_and_back() {
        let mut e = ed();
        e.go(2);
        let steps = e.steps();
        assert_eq!(steps[0].to, 3, "leaving first");
        assert!(e.key("1"));
        assert_eq!(e.here, Some(3));
        assert!(e.key("1"));
        assert_eq!(e.here, Some(4));
        assert!(e.key("Backspace"));
        assert_eq!(e.here, Some(3));
        assert!(e.key("ArrowRight"));
        assert_eq!(e.here, Some(4));
        assert!(!e.key("9"));
    }

    #[test]
    fn up_down_and_path() {
        let mut e = ed();
        e.go(4);
        e.key("u");
        assert_eq!(e.light, Light::Up);
        assert!(e.is_lit(1) && e.is_lit(2) && e.is_lit(3));
        assert!(e.link_lit(0));
        e.key("u");
        assert_eq!(e.light, Light::Near, "U again turns it off");
        e.go(1);
        click(&mut e, 4, true);
        assert_eq!(e.second, Some(4));
        e.key("p");
        assert_eq!(e.light, Light::Path);
        assert_eq!(e.path.as_ref().unwrap().0, vec![1, 2, 3, 4]);
        e.key("n");
        e.key("n");
        assert_eq!(e.here, Some(3));
        // No way to "far": P does nothing.
        e.second = e.model.index("far");
        e.light = Light::Near;
        e.key("p");
        assert_eq!(e.light, Light::Near);
    }

    #[test]
    fn dragging_a_card_pins_it_and_the_model_keeps_it() {
        let mut e = ed();
        land(&mut e);
        let p = e.layout.nodes[2];
        let px = e.camera.project(mm_to_l([p.at[0], p.at[1], p.at[2] + p.half[2]])).unwrap();
        e.pointer_down(px, Button::Left, Mods::default());
        e.pointer_move((px.0 + 40.0, px.1));
        e.pointer_move((px.0 + 80.0, px.1));
        e.pointer_up((px.0 + 80.0, px.1));
        let q = e.layout.nodes[2];
        assert!(q.at[0] > p.at[0] + 100.0, "{} -> {}", p.at[0], q.at[0]);
        assert_eq!(q.at[2], p.at[2], "stays on its level");
        assert!(e.pins().contains_key("M"));
        // A refreshed model keeps the pin, where you stand and the trail.
        e.go(3);
        e.set_model(model(), false);
        assert_eq!(e.layout.nodes[2].at, q.at);
        assert_eq!(e.here, Some(3));
        assert_eq!(e.trail.here(), Some(3));
    }

    #[test]
    fn empty_click_lets_go_and_labels_never_overlap() {
        let mut e = ed();
        e.go(2);
        land(&mut e);
        let tags = e.tags(50);
        assert!(tags.iter().any(|t| t.here && t.node == 2));
        for (i, a) in tags.iter().enumerate() {
            for b in &tags[i + 1..] {
                if a.here || b.here {
                    continue;
                }
                let wa = 7.0 * a.text.chars().count().min(28) as f64 + 10.0;
                let wb = 7.0 * b.text.chars().count().min(28) as f64 + 10.0;
                let overlap = a.at.0 < b.at.0 + wb && b.at.0 < a.at.0 + wa && (a.at.1 - b.at.1).abs() < 18.0;
                assert!(!overlap, "{a:?} {b:?}");
            }
        }
        e.pointer_down((2.0, 2.0), Button::Left, Mods::default());
        e.pointer_up((2.0, 2.0));
        assert_eq!(e.here, None);
        assert!(e.calm() && e.is_lit(5));
    }
}
