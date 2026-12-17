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

pub mod view;

use view::{Look, View};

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
    /// The link tool: a rubber band from `from`.
    Link { from: u32 },
}

/// What the editor asks its host to do: the graph changes only through
/// the suite that owns a link (ADR 0116), never here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Draw a link from one node to another (keys); the host asks which
    /// links the suites offer between them.
    Link { from: String, to: String },
    /// Take model link `link` away.
    Unlink { link: u32 },
    Undo,
    Redo,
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
    /// A bundle's count, not a node's name (`node` is then the bundle's
    /// first end).
    pub bundle: bool,
}

/// Link colours, one per link word (feeds, makes, cites...), calm enough
/// that a lit link stands out.
const KINDS: [[f32; 4]; 6] = [
    [0.45, 0.72, 1.0, 0.55],
    [0.48, 0.86, 0.62, 0.55],
    [0.80, 0.62, 1.0, 0.55],
    [0.42, 0.86, 0.86, 0.55],
    [1.0, 0.62, 0.50, 0.55],
    [0.86, 0.78, 0.55, 0.55],
];

/// The colour for a link word: the same word, the same colour.
pub fn kind_color(word: &str) -> [f32; 4] {
    // FNV-1a.
    let h = word.to_lowercase().bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    KINDS[h as usize % KINDS.len()]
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
    /// The link tool is on (L): a drag from one node to another, or a
    /// click on each, asks for a link between them.
    pub link_tool: bool,
    /// Link tool: the first click's node, waiting for the second.
    pub link_from: Option<u32>,
    /// Link tool: where the rubber band ends now, mm.
    rubber: Option<DVec3>,
    asks: Vec<Ask>,
    /// This frame's view: what is folded, shown and bundled (`refresh`).
    pub view: View,
    /// Shown nodes that are lit, or hold something lit.
    lit_shown: BTreeSet<u32>,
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
            link_tool: false,
            link_from: None,
            rubber: None,
            asks: Vec::new(),
            view: View::default(),
            lit_shown: BTreeSet::new(),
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
        self.refresh();
        self.said = true;
    }

    /// Work out what is folded, shown and bundled from where the camera is
    /// now. Call once a frame before drawing; picking uses the last one.
    pub fn refresh(&mut self) {
        let cam = &self.camera;
        let px_across = |at: [f64; 3], half: [f64; 3]| {
            let per = cam.per_px_at(mm_to_l(at)).quanta() as f64 * MM_PER_Q;
            2.0 * half[0].max(half[1]) / per.max(1e-9)
        };
        let keep: Vec<u32> = self.here.iter().chain(self.second.iter()).copied().collect();
        let was = std::mem::take(&mut self.view.far);
        self.view = view::view(&self.model, &self.layout, self.hints.spacing.level, px_across, &keep, &was);
        self.lit_shown = self
            .lit_nodes
            .iter()
            .filter_map(|&n| self.view.stands.get(n as usize).copied().flatten())
            .collect();
    }

    pub fn resize(&mut self, size: (f64, f64)) {
        self.camera.size = size;
    }

    // ---- what to draw -------------------------------------------------

    /// Shown, and not dimmed.
    pub fn is_lit(&self, i: u32) -> bool {
        self.here.is_none() || self.lit_nodes.contains(&i) || self.lit_shown.contains(&i)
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
    /// A folded container says how much is inside; a bundle says how many
    /// links it carries.
    pub fn tags(&self, max: usize) -> Vec<Tag> {
        let mut cand: Vec<(u8, f64, usize)> = Vec::new();
        let eye = l_to_mm(self.camera.eye);
        for (k, s) in self.view.shown.iter().enumerate() {
            let i = s.node;
            let rank = if Some(i) == self.here {
                0
            } else if Some(i) == self.second || (self.here.is_some() && self.is_lit(i)) {
                1
            } else if s.look != Look::Card {
                2
            } else {
                3
            };
            let d = (DVec3::from(s.at) - eye).length();
            cand.push((rank, d, k));
        }
        cand.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut taken: Vec<(f64, f64, f64, f64)> = Vec::new();
        let mut out = Vec::new();
        let place = |at: (f64, f64), text: String, force: bool, taken: &mut Vec<(f64, f64, f64, f64)>| -> bool {
            if at.0 < -50.0 || at.1 < -20.0 || at.0 > self.camera.size.0 || at.1 > self.camera.size.1 {
                return false;
            }
            let w = 7.0 * text.chars().count().min(28) as f64 + 10.0;
            let b = (at.0, at.1 - 18.0, at.0 + w, at.1);
            if !force && taken.iter().any(|t| b.0 < t.2 && t.0 < b.2 && b.1 < t.3 && t.1 < b.3) {
                return false;
            }
            taken.push(b);
            true
        };
        for (rank, _, k) in cand {
            if out.len() >= max {
                break;
            }
            let s = &self.view.shown[k];
            let anchor = match s.look {
                Look::Plate => [s.at[0] - s.half[0], s.at[1] + s.half[1], s.at[2] + s.half[2]],
                _ => [s.at[0], s.at[1], s.at[2] + s.half[2]],
            };
            let Some(px) = self.camera.project(mm_to_l(anchor)) else { continue };
            let title = &self.model.nodes[s.node as usize].title;
            let text = match s.look {
                Look::Folded { inside } => format!("{title} · {inside} inside"),
                _ => title.clone(),
            };
            if !place(px, text.clone(), rank == 0, &mut taken) {
                continue;
            }
            out.push(Tag { node: s.node, at: px, text, lit: rank <= 1, here: rank == 0, bundle: false });
        }
        // Bundle counts at the middle of each bundle's curve.
        for w in &self.view.wires {
            if w.links.len() < 2 || out.len() >= max {
                continue;
            }
            let (Some(a), Some(b)) = (self.view.get(w.a), self.view.get(w.b)) else { continue };
            let pa = [a.at[0] + a.half[0], a.at[1], a.at[2]];
            let pb = [b.at[0] - b.half[0], b.at[1], b.at[2]];
            let ga = w.gates[0].unwrap_or(pa);
            let gb = w.gates[1].unwrap_or(pb);
            let mid: Vec<f64> = (0..3).map(|k| 0.125 * pa[k] + 0.375 * ga[k] + 0.375 * gb[k] + 0.125 * pb[k]).collect();
            let Some(px) = self.camera.project(mm_to_l([mid[0], mid[1], mid[2]])) else { continue };
            let lit = w.links.iter().any(|&l| self.lit_links.contains(&l));
            let text = format!("×{}", w.links.len());
            if place(px, text.clone(), false, &mut taken) {
                out.push(Tag { node: w.a, at: px, text, lit, here: false, bundle: true });
            }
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
        let r = ((hi - lo).length() / 2.0).max(2000.0);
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
        let inv = d.recip();
        let mut best: Option<(bool, f64, u32)> = None;
        for s in &self.view.shown {
            let c = DVec3::from(s.at);
            let h = DVec3::from(s.half);
            let (lo, hi) = (c - h, c + h);
            let t1 = (lo - o) * inv;
            let t2 = (hi - o) * inv;
            let tmin = t1.min(t2).max_element();
            let tmax = t1.max(t2).min_element();
            if tmax < tmin.max(0.0) {
                continue;
            }
            let key = (s.look == Look::Plate, tmin, s.node);
            if best.is_none_or(|b| (key.0, key.1) < (b.0, b.1)) {
                best = Some(key);
            }
        }
        best.map(|b| b.2)
    }

    pub fn pointer_down(&mut self, px: (f64, f64), button: Button, mods: Mods) -> bool {
        self.flight = None;
        let node = if button == Button::Left { self.node_at(px) } else { None };
        if self.link_tool && button == Button::Left && !mods.alt {
            if let Some(n) = node {
                self.drag = Some(Drag::Link { from: self.link_from.unwrap_or(n) });
                self.rubber = None;
                return true;
            }
        }
        self.drag = Some(Drag::Maybe { at: px, button, mods, node });
        false
    }

    /// Link tool: the rubber band, from its node to the cursor (mm).
    pub fn rubber(&self) -> Option<(u32, DVec3)> {
        let from = match self.drag {
            Some(Drag::Link { from }) => from,
            _ => self.link_from?,
        };
        Some((from, self.rubber?))
    }

    /// What the editor wants done since last asked.
    pub fn take_asks(&mut self) -> Vec<Ask> {
        std::mem::take(&mut self.asks)
    }

    /// Ask for model link `link` to be taken away.
    pub fn unlink(&mut self, link: u32) {
        if (link as usize) < self.model.links.len() {
            self.asks.push(Ask::Unlink { link });
        }
    }

    fn ask_link(&mut self, a: u32, b: u32) {
        let key = |i: u32| self.model.nodes[i as usize].key.clone();
        self.asks.push(Ask::Link { from: key(a), to: key(b) });
    }

    pub fn pointer_move(&mut self, px: (f64, f64)) -> bool {
        let Some(d) = self.drag else {
            let h = self.node_at(px);
            let changed = h != self.hover;
            self.hover = h;
            if let (true, Some(f)) = (self.link_tool, self.link_from) {
                self.rubber = self.rubber_at(f, px, h);
                return true;
            }
            return changed;
        };
        match d {
            Drag::Link { from } => {
                let h = self.node_at(px);
                self.hover = h;
                self.rubber = self.rubber_at(from, px, h);
                true
            }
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
                    self.refresh();
                }
                self.drag = Some(Drag::Node { node, last: px, moved: true });
                true
            }
        }
    }

    /// Where the rubber band ends: on the node under the cursor, else on
    /// the level of the node it starts from.
    fn rubber_at(&self, from: u32, px: (f64, f64), over: Option<u32>) -> Option<DVec3> {
        if let Some(s) = over.filter(|&o| o != from).and_then(|o| self.view.get(o)) {
            return Some(DVec3::from(s.at));
        }
        let z = self.view.get(from).map_or(self.layout.nodes[from as usize].at[2], |s| s.at[2]);
        self.on_level(px, z)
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
    pub fn pointer_up(&mut self, px: (f64, f64)) -> bool {
        match self.drag.take() {
            Some(Drag::Link { from }) => {
                match self.node_at(px) {
                    Some(to) if to != from => {
                        self.ask_link(from, to);
                        self.link_from = None;
                        self.rubber = None;
                    }
                    // A click on a node: wait for the second one.
                    Some(_) => self.link_from = Some(from),
                    None => {
                        self.link_from = None;
                        self.rubber = None;
                    }
                }
                self.said = true;
                true
            }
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
            "o" | "O" => self.toggle_fold(),
            "l" | "L" => {
                self.link_tool = !self.link_tool;
                self.link_from = None;
                self.rubber = None;
                self.said = true;
                true
            }
            "Delete" => {
                // Take away the lit link when exactly one is lit and you
                // stand on one of its ends.
                if let (Some(_), [one]) = (self.here, self.lit_links.iter().copied().collect::<Vec<_>>().as_slice()) {
                    let one = *one;
                    self.unlink(one);
                    true
                } else {
                    false
                }
            }
            "undo" => {
                self.asks.push(Ask::Undo);
                true
            }
            "redo" => {
                self.asks.push(Ask::Redo);
                true
            }
            "f" | "F" => {
                self.fit();
                true
            }
            "Escape" => {
                if self.link_tool {
                    self.link_tool = false;
                    self.link_from = None;
                    self.rubber = None;
                    self.said = true;
                } else {
                    self.clear();
                }
                true
            }
            k if k.len() == 1 && k.as_bytes()[0].is_ascii_digit() && k != "0" => {
                self.step((k.as_bytes()[0] - b'1') as usize)
            }
            _ => false,
        }
    }

    /// Fold or open by hand the container you stand on (or the one
    /// holding it). A hand fold packs the layout tight around it; zoom
    /// folding never moves anything.
    pub fn toggle_fold(&mut self) -> bool {
        let Some(h) = self.here else { return false };
        let kids = self.model.children();
        let c = if kids[h as usize].is_empty() {
            match self.model.nodes[h as usize].parent {
                Some(p) => p,
                None => return false,
            }
        } else {
            h
        };
        let key = self.model.nodes[c as usize].key.clone();
        if !self.hints.folded.remove(&key) {
            self.hints.folded.insert(key);
            // Stand on the container, not inside what just closed.
            self.here = Some(c);
        }
        self.layout = lay_out(&self.model, &self.hints);
        self.relight();
        self.refresh();
        self.fly_to(c);
        self.said = true;
        true
    }

    /// Pins as the host saves them (view data).
    pub fn pins(&self) -> &std::collections::BTreeMap<String, [f64; 3]> {
        &self.hints.pins
    }

    pub fn set_pins(&mut self, pins: std::collections::BTreeMap<String, [f64; 3]>) {
        self.hints.pins = pins;
        self.layout = lay_out(&self.model, &self.hints);
        self.refresh();
    }

    /// Where the camera stands and looks, mm (saved with a view).
    pub fn eye_target(&self) -> ([f64; 3], [f64; 3]) {
        (l_to_mm(self.camera.eye).to_array(), self.target.to_array())
    }

    /// Containers folded by hand, by graph key (saved with a view).
    pub fn folded(&self) -> Vec<String> {
        self.hints.folded.iter().cloned().collect()
    }

    /// Put back a saved look: drags, hand folds, and the camera, which
    /// flies there. Keys the model no longer has are kept but do nothing.
    pub fn set_look(
        &mut self,
        pins: std::collections::BTreeMap<String, [f64; 3]>,
        folded: Vec<String>,
        eye: [f64; 3],
        target: [f64; 3],
    ) {
        self.hints.pins = pins;
        self.hints.folded = folded.into_iter().collect();
        self.layout = lay_out(&self.model, &self.hints);
        self.relight();
        self.refresh();
        self.flight = Some(Flight {
            from: (l_to_mm(self.camera.eye), self.target),
            to: (DVec3::from(eye), DVec3::from(target)),
            t: 0.0,
        });
        self.said = true;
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
        e.refresh();
    }

    fn click(e: &mut Editor, i: u32, shift: bool) {
        e.refresh();
        let p = *e.view.get(i).expect("shown");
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
    fn o_folds_the_pod_by_hand_and_zooming_out_folds_it_by_distance() {
        let mut e = ed();
        e.go(2);
        land(&mut e);
        assert!(e.key("o"));
        assert_eq!(e.here, Some(0), "stands on the pod it folded");
        land(&mut e);
        assert!(matches!(e.view.get(0).unwrap().look, Look::Folded { inside: 4 }));
        assert!(e.view.get(2).is_none());
        assert!(e.key("o"));
        land(&mut e);
        assert_eq!(e.view.get(0).unwrap().look, Look::Plate);
        // Let go and fly far away: the pod folds by itself.
        e.clear();
        for _ in 0..30 {
            e.wheel((600.0, 400.0), 400.0);
        }
        e.refresh();
        assert!(e.view.far.contains(&0), "far pod folds");
        assert!(matches!(e.view.get(0).unwrap().look, Look::Folded { .. }));
    }

    #[test]
    fn the_link_tool_asks_for_a_link_by_drag_or_two_clicks() {
        let mut e = ed();
        land(&mut e);
        assert!(e.key("l"));
        assert!(e.link_tool);
        let at = |e: &Editor, i: u32| {
            let p = *e.view.get(i).unwrap();
            e.camera.project(mm_to_l([p.at[0], p.at[1], p.at[2] + p.half[2]])).unwrap()
        };
        // Drag from w to ok.
        let (a, b) = (at(&e, 1), at(&e, 4));
        e.pointer_down(a, Button::Left, Mods::default());
        e.pointer_move(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
        assert!(e.rubber().is_some(), "a rubber band follows the cursor");
        e.pointer_move(b);
        e.pointer_up(b);
        assert_eq!(e.take_asks(), vec![Ask::Link { from: "w".into(), to: "ok".into() }]);
        assert_eq!(e.here, None, "linking does not travel");
        // Two clicks: fb then M.
        let (a, b) = (at(&e, 3), at(&e, 2));
        e.pointer_down(a, Button::Left, Mods::default());
        e.pointer_up(a);
        assert_eq!(e.link_from, Some(3));
        e.pointer_down(b, Button::Left, Mods::default());
        e.pointer_up(b);
        assert_eq!(e.take_asks(), vec![Ask::Link { from: "fb".into(), to: "M".into() }]);
        // Escape leaves the tool; clicks travel again.
        e.key("Escape");
        assert!(!e.link_tool);
        e.pointer_down(a, Button::Left, Mods::default());
        e.pointer_up(a);
        assert_eq!(e.here, Some(3));
        // Standing on fb, M -> fb and fb -> ok are lit: Delete waits.
        assert!(!e.key("Delete"));
        e.unlink(1);
        e.key("undo");
        assert_eq!(e.take_asks(), vec![Ask::Unlink { link: 1 }, Ask::Undo]);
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

    #[test]
    fn a_saved_look_comes_back_pins_folds_and_camera() {
        let mut a = ed();
        land(&mut a);
        a.go(1);
        land(&mut a);
        assert!(a.key("o"));
        land(&mut a);
        let mut pins = std::collections::BTreeMap::new();
        pins.insert("far".to_string(), [5000.0, 0.0, 0.0]);
        a.set_pins(pins.clone());
        let (eye, target) = a.eye_target();
        let folded = a.folded();
        assert_eq!(folded, vec!["pod".to_string()]);

        let mut b = ed();
        land(&mut b);
        b.set_look(pins.clone(), folded.clone(), eye, target);
        land(&mut b);
        assert_eq!(b.pins(), &pins);
        assert_eq!(b.folded(), folded);
        let (e2, t2) = b.eye_target();
        for k in 0..3 {
            assert!((e2[k] - eye[k]).abs() < 1.0, "eye {e2:?} vs {eye:?}");
            assert!((t2[k] - target[k]).abs() < 1.0);
        }
        assert_eq!(b.layout.nodes[5].at, a.layout.nodes[5].at);
    }
}
