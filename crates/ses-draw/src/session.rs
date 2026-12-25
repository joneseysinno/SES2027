//! [`Session`]: mouse and keys to pulls, over [`Controls`]' camera.
//!
//! What you grab decides what a pull makes:
//!
//! | grab                          | pull makes                              |
//! |-------------------------------|-----------------------------------------|
//! | a point, or a line's end      | a line; back on the first point, a face |
//! | a line                        | a face                                  |
//! | a face                        | a solid                                 |
//! | a solid's end                 | a longer or shorter solid               |
//! | a side of a drawn solid       | a wider or narrower solid               |
//! | a side of a library shape, or a picked solid's dot | nothing: it moves  |
//! | the ground or a face, Profile | a library shape laid along the pull     |
//!
//! On a face the grid lies on that face from its nearest corner, and ties
//! run from the cursor to the face's edges with their lengths on them
//! ([`Session::tags`]). A middle, a third or a quarter of the way across
//! catches, and the ties say so. Typing a distance there is from the nearest
//! edge; two, with a comma, are from the nearest edge each way. What caught
//! the spot is kept with the piece ([`crate::keep`]) and named beside the
//! cursor; Shift puts it there without keeping why.
//!
//! An end pulled near another piece's face catches it, and runs up to it
//! from then on ([`crate::upto`]).
//!
//! A press that does not move is a click: it puts a point or a standing
//! profile down, or picks. After (or during) a pull, typing a length and
//! Enter makes it exact.

use std::collections::BTreeMap;

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};
use ses_units::Length;
use ses_view::{Button, Camera, Controls, FaceRef, Frame, LVec3, Mods, Scene, ScenePick, Seg, WorkPlane};

use crate::detail::{Edit, thinnest};
use crate::drawing::{Drawing, FaceId, On, Piece, Plane, Shape, clockwise, key};
use crate::field::{Field, Span};
use crate::keep::{self, Keep, Kept};
use crate::line::Part;
use crate::profile::Profile;
use crate::sets::Common;

mod finish;
mod hold;
mod look;
mod snap;

use finish::Offer;
pub use hold::{Blank, Choice, Phrase};
use look::{Second, Through, Tour};
use snap::Row;

/// What a press on nothing in particular does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    /// Pick and pull what is there.
    #[default]
    Pull,
    /// Put a point down (and pull it into a line).
    Point,
    /// Put a library profile down.
    Profile,
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Pull => "pull",
            Tool::Point => "point",
            Tool::Profile => "profile",
        }
    }
    pub fn from_name(s: &str) -> Option<Tool> {
        [Tool::Pull, Tool::Point, Tool::Profile]
            .into_iter()
            .find(|t| t.name() == s)
    }
}

/// What the cursor is on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    Point { piece: u32, i: usize },
    Line { piece: u32, i: usize },
    Face { piece: u32, face: FaceId },
    /// A placed piece, to move it.
    Move { piece: u32 },
    /// A place to start something: on a face or the ground, what caught it
    /// there, and how many other answers Tab has.
    Place { on: Option<On>, at: [Length; 2], kept: Kept, row: Option<Row>, others: usize },
}

/// A press, what it was on, and the drawing before it.
#[derive(Clone, Debug, PartialEq)]
struct Held {
    grab: Grab,
    tool: Tool,
    px: (f64, f64),
    /// Where in the model it was grabbed.
    at: LVec3,
    base: Drawing,
    moved: bool,
    /// The way it was last pulled, for a typed length.
    dir: [f64; 2],
    /// Shift was down: put it there, but keep no reason.
    free: bool,
}

/// Words beside a place in the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    /// In CSS pixels: the middle of the tag.
    pub at: (f64, f64),
    pub text: String,
    pub kind: TagKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagKind {
    /// To the nearer edge.
    Near,
    /// To the farther one.
    Far,
    /// Caught at a middle, a third or a quarter.
    Caught,
}

/// One tie: from the spot to an edge.
struct Tie {
    to: [f64; 2],
    len: f64,
    kind: TagKind,
    share: Option<&'static str>,
}

/// How far to pull.
#[derive(Clone, Copy, Debug)]
enum By {
    Cursor((f64, f64)),
    Exactly(Length),
}

const POINT_PX: f64 = 11.0;
const LINE_PX: f64 = 7.0;
/// Within this of square, of the middle or of the first point: on it.
const SNAP_PX: f64 = 8.0;
/// Touching another piece goes before a whole step.
const MEET_PX: f64 = 12.0;
const CLICK_PX: f64 = 4.0;

const DRAW: [f32; 4] = [1.0, 0.72, 0.25, 1.0];
const GHOST: [f32; 4] = [1.0, 0.72, 0.25, 0.55];
const MARK: [f32; 4] = [0.45, 0.85, 1.0, 1.0];
const NEAR: [f32; 4] = [0.45, 0.85, 1.0, 1.0];
const FAR: [f32; 4] = [0.45, 0.85, 1.0, 0.4];
const CAUGHT: [f32; 4] = [1.0, 0.82, 0.28, 1.0];
const WRONG: [f32; 4] = [1.0, 0.35, 0.3, 1.0];
/// Moving on this far leaves the last pull be, so typing is for the next.
const ON_PX: f64 = 40.0;

/// One step back: this drawing, or the host's own last edit of the model.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Mine(Drawing),
    Host,
}

#[derive(Clone, Debug, Default)]
pub struct Session {
    drawing: Drawing,
    /// The project's model round the drawing, when it is drawn in: seen,
    /// picked and drawn on, but changed by the host.
    model: Option<Scene>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    tool: Tool,
    /// The Profile tool's library shape.
    profile: String,
    selected: Option<u32>,
    hover: Option<Grab>,
    held: Option<Held>,
    /// The last pull, so a typed length can still change it.
    last: Option<Held>,
    typed: String,
    said: Option<String>,
    changed: bool,
    redraw: bool,
    /// Handed to the host and not yet shown back, oldest first.
    sent: Vec<Drawing>,
    /// Someone else's change that came in during a pull.
    waiting: Option<Drawing>,
    /// The last pieces pointed at or put down, the latest last: what lines
    /// up with a spot is looked for among these.
    awake: Vec<u32>,
    /// How often Tab was pressed for this spot, and where.
    turn: usize,
    turned_at: (f64, f64),
    /// The rest of what was done twice.
    offer: Option<Offer>,
    /// What the next number typed is for.
    asking: Option<Blank>,
    /// The kept view being looked through.
    through: Option<Through>,
    /// Which of a piece's joints B went to last.
    tour: Option<Tour>,
    /// The second camera's own eye, and what it was worked out for.
    second: Option<Second>,
    /// How often the scene changed.
    shown: u64,
}

fn q(l: Length) -> f64 {
    l.quanta() as f64
}
fn l(q: f64) -> Length {
    Length::from_quanta(q.round() as i64)
}
fn sub(a: [Length; 2], b: [Length; 2]) -> [f64; 2] {
    [q(a[0] - b[0]), q(a[1] - b[1])]
}
fn moved(a: [Length; 2], d: [f64; 2]) -> [Length; 2] {
    [a[0] + l(d[0]), a[1] + l(d[1])]
}
fn unit(d: [f64; 2]) -> Option<[f64; 2]> {
    let n = d[0].hypot(d[1]);
    (n > 0.5).then(|| [d[0] / n, d[1] / n])
}

/// Where the ray under `px` meets `plane`, along its axes from its zero.
fn meets(c: &Controls, plane: &Plane, px: (f64, f64)) -> Option<[f64; 2]> {
    let ray = c.camera.ray(px);
    let n = plane.normal();
    let to = plane.frame.pos.rel(c.camera.eye) - ray.origin;
    let slope = ray.dir.dot(n);
    if slope.abs() < 1e-4 {
        return None;
    }
    let t = to.dot(n) / slope;
    if t <= 0.0 {
        return None;
    }
    let d = ray.dir * t - to;
    Some([d.dot(plane.u()), d.dot(plane.v())])
}

/// How far along `n` from `at` the cursor is pulling.
fn along(c: &Controls, at: LVec3, n: DVec3, px: (f64, f64)) -> Option<f64> {
    let ray = c.camera.ray(px);
    let d = ray.dir.normalize();
    let w = at.rel(c.camera.eye) - ray.origin;
    let b = n.dot(d);
    let flat = 1.0 - b * b;
    (flat > 1e-3).then(|| (b * w.dot(d) - w.dot(n)) / flat)
}

/// Whether two sides of a closed outline cross.
fn crosses(p: &[[Length; 2]]) -> bool {
    let n = p.len();
    let side = |a: [Length; 2], b: [Length; 2], c: [Length; 2]| {
        let ([x, y], [u, v]) = (sub(b, a), sub(c, a));
        let s = x * v - y * u;
        if s.abs() < 1.0 { 0.0 } else { s.signum() }
    };
    (0..n).any(|i| {
        (i + 2..n).any(|j| {
            if (j + 1) % n == i {
                return false;
            }
            let (a, b, c, d) = (p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]);
            side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
        })
    })
}

impl Session {
    pub fn new() -> Session {
        Session {
            profile: "W10x22".into(),
            ..Default::default()
        }
    }

    pub fn drawing(&self) -> &Drawing {
        &self.drawing
    }
    pub fn tool(&self) -> Tool {
        self.tool
    }
    pub fn selected(&self) -> Option<u32> {
        self.selected
    }

    /// The host picked node `name` (a list beside the window): the piece it
    /// is, is the one in hand, so Delete takes that one out. Anything else
    /// lets go of the piece.
    pub fn select(&mut self, name: &str) {
        if self.held.is_none() {
            self.selected = self.drawing.pieces.iter().map(|p| p.id).find(|id| key(*id) == name);
        }
    }

    /// Show a drawing from the host. The camera frames it when `fit`.
    /// What this session already shows is left alone, so its own save
    /// coming back does not interrupt a pull or lose undo.
    pub fn load(&mut self, c: &mut Controls, d: Drawing, fit: bool) {
        if !fit {
            if let Some(i) = self.sent.iter().position(|s| *s == d) {
                self.sent.drain(..=i);
                return;
            }
            if self.held.is_some() {
                self.waiting = Some(d);
                return;
            }
            if d == self.drawing.tidy() {
                return;
            }
        }
        self.sent.clear();
        self.waiting = None;
        self.drawing = d;
        self.follow();
        self.forget();
        self.held = None;
        self.last = None;
        self.typed.clear();
        self.selected = self.selected.filter(|&s| self.drawing.get(s).is_some());
        self.offer = None;
        self.asking = None;
        if fit {
            self.awake.clear();
            c.set_scene(self.scene());
            c.grid.set_zero(ground());
        }
        self.show(c);
    }

    /// The drawing, once after each finished change: the host saves it.
    pub fn take_changed(&mut self) -> Option<Drawing> {
        std::mem::take(&mut self.changed).then(|| {
            if self.sent.len() == 32 {
                self.sent.remove(0);
            }
            let d = self.drawing.tidy();
            self.sent.push(d.clone());
            d
        })
    }

    /// True once after the scene in [`Controls`] was replaced.
    pub fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.redraw)
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.hover = None;
        self.typed.clear();
        self.said = None;
        self.turn = 0;
        self.offer = None;
        self.asking = None;
    }

    /// The Profile tool's shape. False when the library has none by that
    /// name (the last good one stays).
    pub fn set_profile(&mut self, name: &str) -> bool {
        match ses_shapes::find(name) {
            Some(s) => {
                self.profile = s.name;
                true
            }
            None => false,
        }
    }

    fn show(&mut self, c: &mut Controls) {
        let hooked = c.grid.plane.reference.is_some();
        c.update_scene(self.scene());
        if hooked && c.grid.plane.reference.is_none() {
            // The piece it lay on is gone.
            c.grid.set_zero(ground());
        }
        let at = |name: &str| c.scene.as_ref()?.nodes.iter().position(|n| n.key == name);
        c.picked = match self.selected {
            Some(id) => at(&key(id)),
            // A thing of the model stays picked; a piece let go does not.
            None => c.picked.filter(|&i| {
                self.model.as_ref().is_some_and(|m| i < m.nodes.len())
            }),
        };
        self.redraw = true;
        self.shown += 1;
        self.go_along(c);
    }

    /// The model with the drawing in it.
    fn scene(&self) -> Scene {
        let own = self.drawing.scene();
        match &self.model {
            Some(m) => {
                let mut s = m.clone();
                s.nodes.extend(own.nodes);
                s
            }
            None => own,
        }
    }

    /// Draw in the project's model: its things show round the drawing and
    /// can be drawn on, and what sits on one moves with it.
    pub fn set_model(&mut self, c: &mut Controls, model: Scene, fit: bool) {
        self.model = Some(model);
        self.follow();
        if fit {
            c.set_scene(self.scene());
        }
        self.show(c);
    }

    /// Work out again what depends on the model or on other pieces.
    fn follow(&mut self) {
        if let Some(m) = &self.model {
            let keys: BTreeMap<&str, usize> = m.nodes.iter().enumerate().map(|(i, n)| (n.key.as_str(), i)).collect();
            self.drawing.follow(|k| box_of(m, *keys.get(k)?));
        }
        self.drawing.fit();
    }

    /// How many edits the host can undo and redo in the model, so Ctrl+Z
    /// takes the drawing's and the model's back in the order they were made.
    pub fn set_host_steps(&mut self, undo: usize, redo: usize) {
        for (list, want) in [(&mut self.undo, undo), (&mut self.redo, redo)] {
            let have = list.iter().filter(|s| **s == Step::Host).count();
            list.extend((have..want).map(|_| Step::Host));
            for _ in want..have {
                if let Some(i) = list.iter().rposition(|s| *s == Step::Host) {
                    list.remove(i);
                }
            }
        }
    }

    /// Someone else changed the drawing: its own steps back are gone.
    fn forget(&mut self) {
        self.undo.retain(|s| *s == Step::Host);
        self.redo.retain(|s| *s == Step::Host);
    }

    /// The thing of the model a hit is on, and its box: the biggest one the
    /// hit is on the outside of (a wall, not the stud in it). None on a
    /// slope, which no box has.
    fn thing_hit(&self, hit: &ScenePick) -> Option<(String, LVec3, LVec3)> {
        let m = self.model.as_ref()?;
        let n = hit.normal;
        let k = (0..3).find(|&k| n[k].abs() > 0.999)?;
        let mut i = Some(hit.node).filter(|&i| i < m.nodes.len());
        let mut found = None;
        while let Some(j) = i {
            let node = &m.nodes[j];
            // The top holds everything, whatever was hit.
            if node.parent.is_none() && found.is_some() {
                break;
            }
            if let Some((lo, hi)) = box_of(m, j) {
                let face = if n[k] > 0.0 { hi } else { lo };
                if (face - hit.at).q()[k].abs() < q(Length::inch_fraction(1, 8)) {
                    found = Some((node.key.clone(), lo, hi));
                }
            }
            i = node.parent.map(|p| p as usize);
        }
        found
    }

    /// Have the thing under the cursor in the drawing while a tool is over
    /// it; the ones nothing sits on go again.
    fn meet(&mut self, c: &Controls, px: (f64, f64)) {
        if self.model.is_none() || self.held.is_some() {
            return;
        }
        let over = (self.tool != Tool::Pull)
            .then(|| c.pick(px).and_then(|h| self.thing_hit(&h)))
            .flatten();
        // Those that are awake stay as long as a tool is out.
        let awake: Vec<String> = match self.tool {
            Tool::Pull => Vec::new(),
            _ => self.awake.iter().filter_map(|a| self.drawing.get(*a)?.thing().map(String::from)).collect(),
        };
        let but: Vec<&str> = awake.iter().map(String::as_str).chain(over.as_ref().map(|o| o.0.as_str())).collect();
        self.drawing.keep_things(&but);
        if let Some((name, lo, hi)) = over
            && self.drawing.thing(&name).is_none()
        {
            self.drawing.add(Piece::of_thing(&name, lo, hi));
        }
    }

    /// The key of piece `id` in the scene.
    fn scene_key(&self, id: u32) -> String {
        self.drawing
            .get(id)
            .and_then(|p| p.thing())
            .map_or_else(|| key(id), String::from)
    }

    fn frame(&self, id: u32) -> Frame {
        self.drawing.frames().get(&id).copied().unwrap_or_default()
    }

    // --- what is under the cursor ------------------------------------------

    /// The point or line of an unpulled drawn piece under the cursor.
    fn wire_at(&self, c: &Controls, px: (f64, f64)) -> Option<Grab> {
        let frames = self.drawing.frames();
        let mut point: Option<(f64, Grab)> = None;
        let mut line: Option<(f64, Grab)> = None;
        for p in &self.drawing.pieces {
            let Shape::Drawn { pts, closed } = &p.shape else {
                continue;
            };
            if !p.pull.is_zero() {
                continue;
            }
            let plane = Plane { frame: frames[&p.id] };
            let on: Vec<_> = pts.iter().map(|v| c.camera.project(plane.point(*v))).collect();
            for (i, s) in on.iter().enumerate() {
                let Some(s) = s else { continue };
                let d = (s.0 - px.0).hypot(s.1 - px.1);
                if d <= POINT_PX && point.is_none_or(|(b, _)| d < b) {
                    point = Some((d, Grab::Point { piece: p.id, i }));
                }
            }
            let n = pts.len();
            let sides = if *closed { n } else { n.saturating_sub(1) };
            for i in 0..sides {
                let (Some(a), Some(b)) = (on[i], on[(i + 1) % n]) else {
                    continue;
                };
                let e = (b.0 - a.0, b.1 - a.1);
                let w = (px.0 - a.0, px.1 - a.1);
                let t = ((w.0 * e.0 + w.1 * e.1) / (e.0 * e.0 + e.1 * e.1).max(1e-9)).clamp(0.0, 1.0);
                let d = (w.0 - e.0 * t).hypot(w.1 - e.1 * t);
                if d <= LINE_PX && line.is_none_or(|(b, _)| d < b) {
                    line = Some((d, Grab::Line { piece: p.id, i }));
                }
            }
        }
        point.or(line).map(|(_, g)| g)
    }

    /// The face under the cursor, and where on it. A library shape's end is
    /// caught anywhere in its box, because its steel is a few pixels thin.
    fn face_at(&self, c: &Controls, px: (f64, f64)) -> Option<(On, LVec3)> {
        let far = |at: LVec3| (at.rel(c.camera.eye) - c.camera.ray(px).origin).length();
        let hit = self.hit_at(c, px).map(|(on, at)| (far(at), on, at));
        let frames = self.drawing.frames();
        let cap = self.drawing.pieces.iter().filter_map(|p| {
            let Some(Profile::Section(s)) = (match p.shape {
                Shape::Named(_) => p.profile(),
                _ => None,
            }) else {
                return None;
            };
            let on = On { piece: p.id, face: FaceId::End };
            let end = Frame::new(DQuat::IDENTITY, LVec3::new(Length::ZERO, Length::ZERO, p.pull));
            let plane = Plane { frame: frames[&p.id].then(end) };
            let toward = -c.camera.ray(px).dir.dot(plane.normal());
            // A pulled one from its end only; a flat one from either side.
            if !p.pull.is_zero() && toward * q(p.pull) <= 0.0 {
                return None;
            }
            let [u, v] = meets(c, &plane, px)?;
            let slack = self.per_px(c, plane.frame.pos) * 3.0;
            let at = plane.point([l(u), l(v)]);
            (u.abs() <= q(s.half[0]) + slack && v.abs() <= q(s.half[1]) + slack).then(|| (far(at), on, at))
        });
        cap.chain(hit)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, on, at)| (on, at))
    }

    fn hit_at(&self, c: &Controls, px: (f64, f64)) -> Option<(On, LVec3)> {
        let hit = c.pick(px)?;
        let node = c.scene.as_ref()?.nodes.get(hit.node)?;
        let p = match self.drawing.pieces.iter().find(|p| key(p.id) == node.key) {
            Some(p) => p,
            None => self.drawing.thing(&self.thing_hit(&hit)?.0)?,
        };
        let frame = self.frame(p.id);
        let turn = frame.rot.inverse();
        let local = turn * (hit.at - frame.pos).q();
        let face = p.face_at(local, turn * hit.normal);
        Some((On { piece: p.id, face }, hit.at))
    }

    fn grab_at(&self, c: &Controls, px: (f64, f64)) -> Option<Grab> {
        if let Some(g) = self.handle_at(c, px).or_else(|| self.wire_at(c, px)) {
            return Some(g);
        }
        let face = self.face_at(c, px).map(|(on, _)| on);
        let thing = face.is_some_and(|on| self.drawing.get(on.piece).is_some_and(|p| p.thing().is_some()));
        if let Some(on) = face.filter(|_| !thing) {
            let flat = self.drawing.get(on.piece).is_some_and(|p| p.pull.is_zero());
            // A library shape keeps its sides, so they move it.
            let named = self.drawing.get(on.piece).is_some_and(|p| matches!(p.shape, Shape::Named(_)));
            if self.tool == Tool::Pull && !flat && named && matches!(on.face, FaceId::Side(_)) {
                return Some(Grab::Move { piece: on.piece });
            }
            if self.tool == Tool::Pull || flat {
                return Some(Grab::Face { piece: on.piece, face: on.face });
            }
        }
        if self.tool == Tool::Pull {
            return None;
        }
        let plane = self.drawing.plane(face)?;
        let [u, v] = meets(c, &plane, px)?;
        let s = self.place_at(c, face, [u, v]);
        Some(Grab::Place { on: face, at: s.at.map(l), kept: s.kept, row: s.row, others: s.others })
    }

    fn per_px(&self, c: &Controls, at: LVec3) -> f64 {
        q(c.camera.per_px_at(at)).max(1.0)
    }

    // --- pulling ------------------------------------------------------------

    /// Redo the held pull from the drawing it started with. A pull that
    /// cannot be made shows that drawing again, so a release keeps nothing.
    fn pull(&mut self, c: &Controls, held: &mut Held, by: By) -> Result<(), String> {
        let made = self.try_pull(c, held, by);
        if made.is_err() {
            self.drawing = held.base.clone();
        }
        made
    }

    fn try_pull(&mut self, c: &Controls, held: &mut Held, by: By) -> Result<(), String> {
        let mut d = held.base.clone();
        match held.grab {
            Grab::Point { piece, i } => self.pull_point(c, &mut d, piece, i, held, by)?,
            Grab::Line { piece, i } => self.pull_line(c, &mut d, piece, i, held, by)?,
            Grab::Face { piece, face } => self.pull_face(c, &mut d, piece, face, held, by)?,
            Grab::Move { piece } => self.move_piece(c, &mut d, piece, held, by)?,
            Grab::Place { on, at, kept, row, .. } => match held.tool {
                Tool::Pull => return Ok(()),
                Tool::Point => {
                    let kept = if held.free { [None; 2] } else { kept };
                    let id = d.add(Piece { kept, ..point(on, at) });
                    self.selected = Some(id);
                    self.pull_point(c, &mut d, id, 0, held, by)?;
                }
                Tool::Profile => {
                    let plane = held.base.plane(on).ok_or("That face is gone")?;
                    let field = on.and_then(|on| held.base.field(on));
                    let to = self.reach(c, &plane, at, (field, [Length::ZERO; 2]), held, by).ok_or(AWAY)?;
                    if let Some(u) = unit(to) {
                        held.dir = u;
                        let id = d.add(Piece {
                            id: 0,
                            on,
                            over: None,
                            at,
                            kept: if held.free { [None; 2] } else { kept },
                            lay: Some([l(to[0]), l(to[1])]),
                            shape: Shape::Named(self.profile.clone()),
                            pull: match by {
                                By::Exactly(n) => n.abs(),
                                By::Cursor(_) => l(to[0].hypot(to[1])),
                            },
                            upto: None,
                            pins: [false, false, matches!(by, By::Exactly(_))],
                        });
                        if let Some(row) = row.filter(|_| !held.free) {
                            d.join_row(row, id);
                        }
                        self.selected = Some(id);
                        if let By::Cursor(px) = by
                            && let Some(m) = meets(c, &plane, px)
                        {
                            let raw = (m[0] - q(at[0])) * u[0] + (m[1] - q(at[1])) * u[1];
                            self.run_to(c, &mut d, id, raw, held.free);
                        }
                    }
                }
            },
        }
        let crossed = d.pieces.iter().any(|p| {
            matches!(&p.shape, Shape::Drawn { pts, closed: true } if crosses(pts))
        });
        if crossed {
            return Err("That would make the outline cross itself".into());
        }
        d.fit();
        self.drawing = d;
        Ok(())
    }

    /// From `from` on `plane` to the cursor: square to the axes when near,
    /// in whole steps; or exactly so long the way it was last pulled. On a
    /// face (`on`: it, and where the plane's zero is on it) it settles as
    /// [`Field::settle`] does.
    fn reach(&self, c: &Controls, plane: &Plane, from: [Length; 2], on: (Option<Field>, [Length; 2]), held: &Held, by: By) -> Option<[f64; 2]> {
        match by {
            By::Exactly(n) => Some([held.dir[0] * q(n), held.dir[1] * q(n)]),
            By::Cursor(px) => {
                let at = meets(c, plane, px)?;
                let near = self.per_px(c, plane.point(from)) * SNAP_PX;
                let step = q(c.snap_step()).max(1.0);
                // Within 5 degrees of an axis is meant to be along it.
                let snap = |x: f64, other: f64| {
                    if x.abs() < near.max(other.abs() * 0.0875) { 0.0 } else { (x / step).round() * step }
                };
                let d = [at[0] - q(from[0]), at[1] - q(from[1])];
                let to = [snap(d[0], d[1]), snap(d[1], d[0])];
                let Some(f) = &on.0 else { return Some(to) };
                let zero = [q(on.1[0] + from[0]), q(on.1[1] + from[1])];
                let along = [to[0] == 0.0, to[1] == 0.0];
                let spot = [0, 1].map(|k| zero[k] + if along[k] { 0.0 } else { d[k] });
                if !f.contains(spot) {
                    return Some(to);
                }
                let s = f.settle(spot, along, near, step);
                Some([s[0] - zero[0], s[1] - zero[1]])
            }
        }
    }

    fn pull_point(&self, c: &Controls, d: &mut Drawing, id: u32, i: usize, held: &mut Held, by: By) -> Result<(), String> {
        let plane = Plane {
            frame: d.frames().get(&id).copied().ok_or("That piece is gone")?,
        };
        let field = d.get(id).and_then(|p| p.on).and_then(|on| d.field(on));
        let p = d.get_mut(id).ok_or("That piece is gone")?;
        let Shape::Drawn { pts, closed } = &mut p.shape else {
            return Ok(());
        };
        let from = pts[i];
        let to = self.reach(c, &plane, from, (field, p.at), held, by).ok_or(AWAY)?;
        if let Some(u) = unit(to) {
            held.dir = u;
        }
        let mut at = moved(from, to);
        let n = pts.len();
        if *closed || (i > 0 && i + 1 < n) {
            pts[i] = at;
            return Ok(());
        }
        // An end grows a new line.
        let far = if i == 0 { pts[n - 1] } else { pts[0] };
        if let By::Cursor(px) = by
            && n >= 2
            && let Some(s) = c.camera.project(plane.point(far))
        {
            if n >= 3 && (s.0 - px.0).hypot(s.1 - px.1) <= POINT_PX {
                *closed = true;
                return Ok(());
            }
            // In line with the other end, so the last side comes out square.
            let near = self.per_px(c, plane.point(far)) * SNAP_PX;
            for k in 0..2 {
                if (q(at[k]) - q(far[k])).abs() < near && at[k] != from[k] {
                    at[k] = far[k];
                }
            }
        }
        if at == from {
            return Ok(());
        }
        if n >= 3 && at == far {
            *closed = true;
        } else if i == 0 && n > 1 {
            pts.insert(0, at);
        } else {
            pts.push(at);
        }
        Ok(())
    }

    fn pull_line(&self, c: &Controls, d: &mut Drawing, id: u32, i: usize, held: &mut Held, by: By) -> Result<(), String> {
        let frame = d.frames().get(&id).copied().ok_or("That piece is gone")?;
        let plane = Plane { frame };
        let p = d.get_mut(id).ok_or("That piece is gone")?;
        let Shape::Drawn { pts, closed } = &mut p.shape else {
            return Ok(());
        };
        let j = (i + 1) % pts.len();
        let u = unit(sub(pts[j], pts[i])).ok_or("That line has no length")?;
        let n = [-u[1], u[0]];
        let off = match by {
            By::Exactly(x) => q(x) * held.dir[0],
            By::Cursor(px) => {
                let [x, y] = meets(c, &plane, px).ok_or(AWAY)?;
                let g = frame.rot.inverse() * (held.at - frame.pos).q();
                let off = (x - g.x) * n[0] + (y - g.y) * n[1];
                let step = q(c.snap_step()).max(1.0);
                (off / step).round() * step
            }
        };
        if off != 0.0 {
            held.dir = [off.signum(), 0.0];
        }
        shift_side(pts, closed, i, [n[0] * off, n[1] * off]);
        Ok(())
    }

    fn pull_face(&self, c: &Controls, d: &mut Drawing, id: u32, face: FaceId, held: &mut Held, by: By) -> Result<(), String> {
        let step = q(c.snap_step()).max(1.0);
        let plane = d.plane(Some(On { piece: id, face })).ok_or("That face is gone")?;
        let mut raw = None;
        let p = d.get_mut(id).ok_or("That piece is gone")?;
        let (named, was, joint, upto) = (p.name(), q(p.pull), p.detail().is_some(), p.upto);
        if Session::length_pinned(d, id) && matches!(by, By::Cursor(_)) && !matches!(face, FaceId::Side(_)) {
            return Err(format!("{named} is pinned at {}. Type a length, or click it below to unpin it", c.format.format(l(was.abs()))));
        }
        let p = d.get_mut(id).ok_or("That piece is gone")?;
        // A plate is thickened by the eighth, however far away it is.
        let step = if joint { step.min(q(thinnest())) } else { step };
        let far = |px| along(c, held.at, plane.normal(), px).ok_or("Turn the view a little to pull this way");
        match face {
            FaceId::End => {
                let out = if was < 0.0 { -1.0 } else { 1.0 };
                let to = match by {
                    By::Exactly(n) => q(n) * if held.dir[0] < 0.0 { -1.0 } else { 1.0 },
                    By::Cursor(px) => {
                        let to = was + far(px)? * out;
                        raw = Some(to).filter(|to| !joint && was * to >= 0.0);
                        (to / step).round() * step
                    }
                };
                let to = if joint { to.max(q(thinnest())) } else { to };
                // Pulling a solid shut leaves it a face, never inside out.
                let to = if was != 0.0 && to * was < 0.0 { 0.0 } else { to };
                held.dir = [if to == 0.0 { out } else { to.signum() }, 0.0];
                if let Some(raw) = raw.filter(|_| upto.is_some() && self.turn % 2 == 1) {
                    // Tab: what it runs up to comes along.
                    let to = (raw / step).round() * step;
                    return self.bring(d, id, if to * was > 0.0 { to } else { was });
                }
                // Pulled off what it ran up to, unless it catches again.
                p.upto = None;
                p.pins[2] = !joint && matches!(by, By::Exactly(_));
                d.lengthen(id, l(to));
            }
            FaceId::Start => {
                let Some(lay) = p.lay else {
                    return Err(format!("This end of {named} is where it starts. Pull the other end"));
                };
                let exact = matches!(by, By::Exactly(_));
                let by = match by {
                    By::Exactly(n) => q(n) - was,
                    By::Cursor(px) => ((was + far(px)?) / step).round() * step - was,
                };
                let by = by.max(-was);
                let u = unit([q(lay[0]), q(lay[1])]).unwrap_or([1.0, 0.0]);
                let old = p.at;
                p.at = moved(p.at, [-u[0] * by, -u[1] * by]);
                p.pull = l(was + by);
                p.pins[2] = exact;
                // It is held by how far it was pulled to, the way it moved.
                let p = p.clone();
                d.lengthen(id, p.pull);
                let field = d.measured_on(&p).and_then(|on| d.field(on));
                if let (Some(f), Some(o)) = (field, d.get_mut(id)) {
                    let now = f.kept(p.at.map(q), [true; 2]);
                    for k in 0..2 {
                        if p.kept[k].is_some() && p.at[k] != old[k] {
                            o.kept[k] = now[k];
                        }
                    }
                }
            }
            FaceId::Side(i) => {
                if joint {
                    return Err(format!("{named} is sized by the faces it joins. Pull its top to make it thicker"));
                }
                let Shape::Drawn { pts, closed } = &mut p.shape else {
                    return Err(format!("{named} comes from the library, so its sides stay put. Pull an end"));
                };
                let off = match by {
                    By::Exactly(n) => q(n) * held.dir[0],
                    By::Cursor(px) => (far(px)? / step).round() * step,
                };
                if off != 0.0 {
                    held.dir = [off.signum(), 0.0];
                }
                let i = i as usize;
                let u = unit(sub(pts[(i + 1) % pts.len()], pts[i])).ok_or("That side has no length")?;
                let s = if clockwise(pts) { -off } else { off };
                shift_side(pts, closed, i, [u[1] * s, -u[0] * s]);
            }
        }
        if let Some(raw) = raw {
            self.run_to(c, d, id, raw, held.free);
        }
        Ok(())
    }

    /// Have the end of `id`, pulled as far as `raw`, catch the first piece
    /// it comes near, and keep it unless `free`.
    fn run_to(&self, c: &Controls, d: &mut Drawing, id: u32, raw: f64, free: bool) {
        let Some(frame) = d.frames().get(&id).copied() else { return };
        let end = frame.pos + LVec3::from_q(frame.rot * DVec3::Z * raw);
        let near = self.per_px(c, end) * MEET_PX;
        let stop = d.stops(id, raw.signum()).into_iter().find(|(_, long)| (q(*long) - raw).abs() < near);
        if let Some((on, long)) = stop {
            if !free {
                d.part(Common::Same, id);
            }
            d.lengthen(id, long);
            if let Some(p) = d.get_mut(id).filter(|_| !free) {
                p.upto = Some(on);
            }
            return;
        }
        // As long as an alike piece that is awake.
        if d.set_of(Common::Same, id).is_some() {
            return;
        }
        let name = d.get(id).map(Piece::name);
        let like = self.awake_in(d).into_iter().rev().find(|&a| {
            let alike = |p: &Piece| p.id != id && Some(p.name()) == name && matches!(p.shape, Shape::Named(_)) && p.solid();
            d.get(a).is_some_and(|p| alike(p) && (q(p.pull) - raw).abs() < near)
        });
        if let Some(long) = like.and_then(|a| d.get(a)).map(|p| p.pull) {
            d.lengthen(id, long);
            if let Some(a) = like.filter(|_| !free) {
                d.same_length(id, a);
            }
        }
    }

    /// Put down what a click with the tool out makes. `typed` ways are
    /// pinned.
    fn put(&mut self, tool: Tool, on: Option<On>, at: [Length; 2], kept: Kept, typed: [bool; 2]) {
        let piece = match tool {
            Tool::Pull => return,
            Tool::Point => Piece { kept, ..point(on, at) },
            Tool::Profile => Piece {
                kept,
                shape: Shape::Named(self.profile.clone()),
                ..point(on, at)
            },
        };
        let pins = [typed[0], typed[1], false];
        self.selected = Some(self.drawing.add(Piece { pins, ..piece }));
    }

    /// After something was put down, moved or pulled: it is awake, and what
    /// was done twice is offered for the rest.
    fn done(&mut self) {
        if let Some(id) = self.selected.filter(|id| self.drawing.get(*id).is_some()) {
            self.wake(id);
            self.offer = self.offer_for(id);
        }
    }

    /// Keep what a pull or a click made.
    fn keep(&mut self, base: Drawing) {
        if let Some(theirs) = self.waiting.take() {
            self.changed |= self.drawing != base;
            self.drawing = Drawing::rebase(&base, &self.drawing, &theirs);
            self.follow();
            self.forget();
            return;
        }
        if self.drawing.tidy() != base.tidy() {
            self.undo.push(Step::Mine(base));
            self.redo.clear();
            self.changed = true;
        }
    }

    // --- mouse and keys -----------------------------------------------------

    /// True when the frame must be drawn again.
    pub fn pointer_down(&mut self, c: &mut Controls, px: (f64, f64), b: Button, mods: Mods) -> bool {
        if b != Button::Left || mods.alt {
            return c.pointer_down(px, b, mods);
        }
        // A system tool is out, or one of the model's handles is there.
        if self.model.is_some() && (hosted(c) || self.tool == Tool::Pull && c.over_handle(px)) {
            return c.pointer_down(px, b, mods);
        }
        c.cursor = Some(px);
        self.said = None;
        self.typed.clear();
        self.offer = None;
        self.asking = None;
        self.meet(c, px);
        let Some(grab) = self.grab_at(c, px) else {
            self.selected = None;
            self.last = None;
            self.hover = None;
            self.show(c);
            if self.model.is_some() {
                // The model's own things are picked the window's way.
                c.pointer_down(px, b, mods);
            } else {
                self.lay_grid(c, None);
            }
            return true;
        };
        let at = match grab {
            Grab::Face { .. } => self.face_at(c, px).map(|(_, at)| at),
            Grab::Move { piece } => self.grabbed_at(c, piece, px),
            Grab::Point { piece, .. } | Grab::Line { piece, .. } => {
                let plane = Plane { frame: self.frame(piece) };
                meets(c, &plane, px).map(|[u, v]| plane.point([l(u), l(v)]))
            }
            Grab::Place { on, at, .. } => self.drawing.plane(on).map(|p| p.point(at)),
        };
        let held = Held {
            grab,
            tool: self.tool,
            px,
            at: at.unwrap_or_default(),
            base: self.drawing.clone(),
            moved: false,
            dir: [1.0, 0.0],
            free: mods.shift,
        };
        // The grid comes to the face that was picked.
        if !matches!(grab, Grab::Place { .. }) {
            self.lay_grid(c, Some(&held));
        }
        // Tab picked the spot; what is pulled from it starts fresh.
        self.turn = 0;
        self.held = Some(held);
        true
    }

    /// Where a piece was grabbed to move it: its side, or its dot.
    fn grabbed_at(&self, c: &Controls, piece: u32, px: (f64, f64)) -> Option<LVec3> {
        match self.handle_at(c, px) {
            Some(_) => self.handle().map(|(_, at)| at),
            None => self.face_at(c, px).filter(|(on, _)| on.piece == piece).map(|(_, at)| at),
        }
    }

    pub fn pointer_move(&mut self, c: &mut Controls, px: (f64, f64)) -> bool {
        // Tab was for the spot it was pressed at. In the hand it holds on.
        if self.held.is_none() && (px.0 - self.turned_at.0).hypot(px.1 - self.turned_at.1) > SNAP_PX {
            self.turn = 0;
        }
        let Some(mut held) = self.held.take() else {
            let redraw = c.pointer_move(px);
            let was = self.hover;
            if self.tool != Tool::Pull
                && self.last.as_ref().is_some_and(|h| (px.0 - h.px.0).hypot(px.1 - h.px.1) > ON_PX)
            {
                self.last = None;
            }
            self.look(c);
            return redraw || self.hover != was;
        };
        c.cursor = Some(px);
        held.moved |= (px.0 - held.px.0).hypot(px.1 - held.px.1) > CLICK_PX;
        if held.moved {
            self.said = self.pull(c, &mut held, By::Cursor(px)).err();
            self.wake_under(c, px, &mut held);
            if let Grab::Point { piece, .. } | Grab::Line { piece, .. } | Grab::Face { piece, .. } | Grab::Move { piece } = held.grab {
                self.selected = Some(piece);
            }
            self.show(c);
            self.lay_grid(c, Some(&held));
        }
        self.held = Some(held);
        true
    }

    pub fn pointer_up(&mut self, c: &mut Controls, px: (f64, f64)) -> bool {
        let Some(held) = self.held.take() else {
            return c.pointer_up(px);
        };
        if held.moved {
            let stale = self.waiting.is_some();
            self.keep(held.base.clone());
            // Where it was let go: typing is for this until the hand moves on.
            // A piece that was moved has no length to type.
            self.last = (!stale && !matches!(held.grab, Grab::Move { .. })).then_some(Held { px, ..held });
            self.done();
        } else {
            match held.grab {
                Grab::Place { on, at, kept, row, .. } => {
                    let kept = if held.free { [None; 2] } else { kept };
                    self.put(held.tool, on, at, kept, [false; 2]);
                    if let (Some(row), Some(id)) = (row.filter(|_| !held.free), self.selected) {
                        self.drawing.join_row(row, id);
                        self.drawing.fit();
                    }
                    self.keep(held.base);
                    self.done();
                }
                Grab::Point { piece, .. } | Grab::Line { piece, .. } | Grab::Face { piece, .. } | Grab::Move { piece } => {
                    self.selected = Some(piece);
                }
            }
            self.last = None;
        }
        self.turn = 0;
        self.show(c);
        self.look(c);
        true
    }

    /// Pointing at a piece while another is in the hand wakes it, and a
    /// thing of the model comes into the drawing to be caught.
    fn wake_under(&mut self, c: &Controls, px: (f64, f64), held: &mut Held) {
        let own = match held.grab {
            Grab::Face { piece, .. } | Grab::Move { piece } => piece,
            _ => return,
        };
        if let Some((name, lo, hi)) = c.pick(px).filter(|_| self.model.is_some()).and_then(|h| self.thing_hit(&h)) {
            if held.base.thing(&name).is_none() {
                held.base.add(Piece::of_thing(&name, lo, hi));
            }
            if let Some(id) = held.base.thing(&name).map(|p| p.id) {
                self.wake(id);
            }
        } else if let Some((on, _)) = self.face_at(c, px).filter(|(on, _)| on.piece != own) {
            self.wake(on.piece);
        }
    }

    /// Find again what is under the cursor.
    fn look(&mut self, c: &mut Controls) {
        if self.model.is_some() && hosted(c) {
            self.hover = None;
            return;
        }
        if let Some(px) = c.cursor {
            self.meet(c, px);
        }
        self.hover = c.cursor.and_then(|px| self.grab_at(c, px));
        match self.hover {
            Some(Grab::Place { on: Some(on), .. }) => self.wake(on.piece),
            Some(Grab::Point { piece, .. } | Grab::Line { piece, .. } | Grab::Face { piece, .. } | Grab::Move { piece }) => self.wake(piece),
            _ => {}
        }
        if self.tool != Tool::Pull {
            self.lay_grid(c, None);
        }
    }

    /// The face being drawn on and the spot on it: what is held, else what
    /// is under the cursor. None: the ground, or nothing.
    fn spot(&self, held: Option<&Held>) -> Option<(On, [f64; 2])> {
        let of_piece = |id: u32, i: usize| {
            let p = self.drawing.get(id)?;
            let Shape::Drawn { pts, .. } = &p.shape else { return None };
            let v = pts.get(i)?;
            Some((p.on?, [q(p.at[0] + v[0]), q(p.at[1] + v[1])]))
        };
        let Some(h) = held else {
            return match self.hover? {
                Grab::Place { on, at, .. } => Some((on?, at.map(q))),
                Grab::Move { .. } => None,
                Grab::Point { piece, i } => of_piece(piece, i),
                Grab::Line { piece, i } => of_piece(piece, i),
                Grab::Face { piece, .. } => {
                    let p = self.drawing.get(piece)?;
                    // A flat one lies on what it was drawn on.
                    (p.pull.is_zero()).then_some((p.on?, p.at.map(q)))
                }
            };
        };
        match h.grab {
            Grab::Move { piece } => {
                let p = self.drawing.get(piece)?;
                Some((self.drawing.measured_on(p)?, p.at.map(q)))
            }
            Grab::Place { on, at, .. } if h.tool == Tool::Profile => {
                let lay = self.drawing.pieces.last().and_then(|p| p.lay).unwrap_or_default();
                Some((on?, [q(at[0] + lay[0]), q(at[1] + lay[1])]))
            }
            Grab::Place { .. } => {
                let p = self.drawing.pieces.last()?;
                let Shape::Drawn { pts, .. } = &p.shape else { return None };
                of_piece(p.id, pts.len() - 1)
            }
            Grab::Point { piece, i } => {
                // An end that grew: the new point, not the one it left.
                let count = |d: &Drawing| match d.get(piece).map(|p| &p.shape) {
                    Some(Shape::Drawn { pts, .. }) => pts.len(),
                    _ => 0,
                };
                let grew = count(&self.drawing) > count(&h.base) && (i > 0 || count(&h.base) == 1);
                of_piece(piece, if grew { count(&self.drawing) - 1 } else { i })
            }
            Grab::Line { .. } | Grab::Face { .. } => None,
        }
    }

    /// Lay the grid on the face being drawn on, its zero at the corner
    /// nearest the spot; on the ground when there is none.
    fn lay_grid(&self, c: &mut Controls, held: Option<&Held>) {
        let solid = held.and_then(|h| match h.grab {
            Grab::Face { piece, face } if self.drawing.get(piece).is_some_and(|p| !p.pull.is_zero()) => {
                let on = On { piece, face };
                let plane = self.drawing.plane(Some(on))?;
                let d = (h.at - plane.frame.pos).q();
                Some((on, [d.dot(plane.u()), d.dot(plane.v())]))
            }
            _ => None,
        });
        let plane = match solid.or_else(|| self.spot(held)) {
            Some((on, at)) => self.grid_on(c, on, at),
            None => Some(ground()),
        };
        // Pinned (Z) it stays where it is.
        if let Some(p) = plane {
            c.grid.picked(p);
        }
    }

    fn grid_on(&self, c: &Controls, on: On, at: [f64; 2]) -> Option<WorkPlane> {
        let f = self.drawing.field(on)?;
        let name = self.scene_key(on.piece);
        let part = c.scene.as_ref()?.nodes.iter().position(|n| n.key == name)?;
        let face = match on.face {
            FaceId::Start => 0,
            FaceId::End => 1,
            FaceId::Side(i) => i + 2,
        };
        Some(WorkPlane::new(
            f.point(f.corner(at)),
            f.plane.u(),
            f.plane.v(),
            Some(FaceRef { part: part as u64, face }),
        ))
    }

    /// What holds the selected piece on its face, as ties: gold for a share,
    /// one blue one to the edge it keeps its distance from.
    fn kept_ties(&self) -> Option<(Field, [f64; 2], Vec<Tie>)> {
        let p = self.drawing.get(self.selected?)?;
        let f = self.drawing.field(self.drawing.measured_on(p)?)?;
        let at = p.at.map(q);
        let mut out = Vec::new();
        for k in 0..2 {
            let (Some(keep), Some(s)) = (p.kept[k].filter(|k| k.with().is_none()), f.run(at, k)) else { continue };
            let near_low = s.to_behind() <= s.to_ahead() + 1.0;
            let near_high = s.to_ahead() <= s.to_behind() + 1.0;
            let (kind, share, ends) = match keep {
                Keep::Share { .. } => (TagKind::Caught, s.share(), [near_low, near_high]),
                Keep::Offset { high, .. } => (TagKind::Near, None, [!high, high]),
                Keep::With { .. } => continue,
            };
            for (edge, _) in [s.behind, s.ahead].into_iter().zip(ends).filter(|(_, on)| *on) {
                let len = (edge - at[k]).abs();
                if len >= 1.0 {
                    let mut to = at;
                    to[k] = edge;
                    out.push(Tie { to, len, kind, share });
                }
            }
        }
        Some((f, at, out))
    }

    /// The ties from the spot being drawn at to the edges of its face, or
    /// else those that hold the selected piece.
    fn ties(&self) -> Option<(Field, [f64; 2], Vec<Tie>)> {
        let moving = self.held.as_ref().filter(|h| h.moved);
        if moving.is_none() && !matches!(self.hover, Some(Grab::Place { .. })) {
            return self.kept_ties();
        }
        let (on, at) = self.spot(moving)?;
        let f = self.drawing.field(on)?;
        let mut out = Vec::new();
        for k in 0..2 {
            let Some(s): Option<Span> = f.span(at, k) else { continue };
            let share = s.share();
            for (edge, len, other) in [(s.behind, s.to_behind(), s.to_ahead()), (s.ahead, s.to_ahead(), s.to_behind())] {
                // On the edge: nothing to say.
                if len < 1.0 {
                    continue;
                }
                let near = len <= other + 1.0;
                let mut to = at;
                to[k] = edge;
                out.push(Tie {
                    to,
                    len,
                    kind: match (share, near) {
                        (Some(_), true) => TagKind::Caught,
                        (_, true) => TagKind::Near,
                        (_, false) => TagKind::Far,
                    },
                    share: share.filter(|_| near),
                });
            }
        }
        Some((f, at, out))
    }

    /// The words on the ties: how far to each edge.
    pub fn tags(&self, c: &Controls) -> Vec<Tag> {
        let Some((f, at, ties)) = self.ties() else {
            return Vec::new();
        };
        ties.iter()
            .filter_map(|t| {
                let (a, b) = (c.camera.project(f.point(at))?, c.camera.project(f.point(t.to))?);
                // Too short on screen to read: the chip and the grid do.
                if (a.0 - b.0).hypot(a.1 - b.1) < 26.0 {
                    return None;
                }
                let len = c.format.format(l(t.len));
                Some(Tag {
                    at: ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0),
                    text: match t.share {
                        Some(s) => format!("{s} · {len}"),
                        None => len,
                    },
                    kind: t.kind,
                })
            })
            .collect()
    }

    fn tie_lines(&self, c: &Controls, out: &mut Vec<(Seg, f32)>) {
        let Some((f, at, ties)) = self.ties() else { return };
        let here = f.point(at);
        for t in &ties {
            let end = f.point(t.to);
            let (color, px) = match t.kind {
                TagKind::Near => (NEAR, 2.5),
                TagKind::Far => (FAR, 1.5),
                TagKind::Caught => (CAUGHT, 3.0),
            };
            out.push((Seg { a: here, b: end, color }, px));
            out.push((Seg { a: end, b: end, color }, 7.0));
        }
        // Caught both ways: a ring round the spot.
        if ties.iter().filter(|t| t.kind == TagKind::Caught).count() >= 2
            && [0, 1].iter().all(|&k| f.span(at, k).is_some_and(|s| s.share().is_some()))
        {
            let r = self.per_px(c, here) * 13.0;
            let ring: Vec<LVec3> = (0..24)
                .map(|i| (i as f64 / 24.0 * std::f64::consts::TAU).sin_cos())
                .map(|(y, x)| f.point([at[0] + x * r, at[1] + y * r]))
                .collect();
            loop_of(&ring, true, CAUGHT, 2.5, out);
        }
    }

    /// A key by its `KeyboardEvent.key`; true when it was used.
    pub fn key(&mut self, c: &mut Controls, k: &str) -> bool {
        let used = self.press(c, k);
        if used && self.held.is_none() {
            self.look(c);
        }
        used
    }

    fn press(&mut self, c: &mut Controls, k: &str) -> bool {
        if self.model.is_some() && hosted(c) {
            if !matches!(k, "p" | "P" | "s" | "S") {
                return c.key(k);
            }
            c.set_tool_named("look");
        }
        let typing = !self.typed.is_empty();
        match k {
            "Escape" => {
                if typing {
                    self.typed.clear();
                } else if self.asking.take().is_some() || self.offer.take().is_some() {
                    self.said = None;
                } else if let Some(h) = self.held.take() {
                    self.drawing = self.waiting.take().unwrap_or(h.base);
                    self.said = None;
                    self.selected = self.selected.filter(|&s| self.drawing.get(s).is_some());
                    self.show(c);
                } else if self.tool != Tool::Pull {
                    self.set_tool(Tool::Pull);
                } else {
                    self.selected = None;
                    self.show(c);
                }
                return true;
            }
            "Enter" => return self.enter(c),
            "Tab" if self.next_answer(c) => return true,
            "Backspace" if typing => {
                self.typed.pop();
                return true;
            }
            "Backspace" | "Delete" => {
                self.take_out(c);
                return true;
            }
            _ => {}
        }
        let mut chars = k.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            let pulled = self.held.as_ref().is_some_and(|h| h.moved) || self.last.is_some();
            // On a face a number places the next spot from its edges.
            // On open ground, from the last piece pointed at.
            let placing = match self.hover {
                Some(Grab::Place { on, .. }) => on.is_some() || self.measured_from().is_some(),
                _ => false,
            };
            if typing || (pulled || self.asking.is_some() || placing) && (ch.is_ascii_digit() || matches!(ch, '.' | '\'' | '"')) {
                self.typed.push(ch);
                return true;
            }
        }
        match k {
            "p" | "P" => self.set_tool(Tool::Point),
            "s" | "S" => self.set_tool(Tool::Profile),
"b" | "B" => self.best(c),
            "v" | "V" => self.keep_view(c, None),
            "g" | "G" | "z" | "Z" | "u" | "U" | "o" | "O" | "t" | "T" | "l" | "L" | "f" | "F" | "Home" => {
                return c.key(k);
            }
            "n" | "N" | "Tab" | "PageUp" | "PageDown" if self.model.is_some() => return c.key(k),
            _ => return false,
        }
        true
    }

    /// Enter: what is typed becomes the length of the pull in hand, or of
    /// the last one.
    fn enter(&mut self, c: &mut Controls) -> bool {
        if self.typed.is_empty() {
            return self.held.is_none() && self.finish(c);
        }
        if let Some(blank) = self.asking {
            match self.answer(c, blank) {
                Ok(()) => {
                    self.asking = None;
                    self.said = None;
                }
                Err(e) => self.said = Some(e),
            }
            self.typed.clear();
            self.show(c);
            return true;
        }
        if self.held.is_none()
            && self.last.is_none()
            && let Some(Grab::Place { on, at, kept, .. }) = self.hover
        {
            let spot = match on {
                Some(on) => self.typed_spot(c, on, at.map(q), kept),
                None => self.typed_ground(c, at.map(q), kept),
            };
            match spot {
                Ok((at, kept, typed)) => {
                    let base = self.drawing.clone();
                    self.put(self.tool, on, at.map(l), kept, typed);
                    self.drawing.fit();
                    self.keep(base);
                    self.done();
                    self.typed.clear();
                    self.said = None;
                    self.show(c);
                }
                Err(e) => self.said = Some(e),
            }
            return true;
        }
        let n = match ses_units::parse(&self.typed, c.grid.system) {
            Ok(n) if n > Length::ZERO => n,
            Ok(_) => {
                self.said = Some("Type a length more than zero".into());
                return true;
            }
            Err(e) => {
                self.said = Some(format!("\"{}\": {e}", self.typed));
                return true;
            }
        };
        let in_hand = self.held.is_some();
        let Some(mut held) = self.held.take().or_else(|| self.last.take()) else {
            return true;
        };
        self.said = self.pull(c, &mut held, By::Exactly(n)).err();
        self.typed.clear();
        let stale = self.waiting.is_some();
        if in_hand {
            self.keep(held.base.clone());
        } else {
            self.changed = true;
        }
        self.last = (!stale).then_some(held);
        self.done();
        self.show(c);
        true
    }

    /// Tab: the next answer for the spot under the cursor or the piece in
    /// the hand. False when there is no other.
    fn next_answer(&mut self, c: &mut Controls) -> bool {
        let Some(px) = c.cursor else { return false };
        if let Some(mut held) = self.held.take() {
            let more = held.moved && matches!(held.grab, Grab::Move { .. } | Grab::Face { face: FaceId::End, .. });
            if more {
                self.turn += 1;
                self.said = self.pull(c, &mut held, By::Cursor(px)).err();
                self.show(c);
            }
            self.held = Some(held);
            return more;
        }
        let more = matches!(self.hover, Some(Grab::Place { others, .. }) if others > 0);
        if more {
            self.turn += 1;
            self.turned_at = px;
        }
        more
    }

    /// The spot the typed distances name: one from the nearest edge, two
    /// (`6, 1'-6`) from the nearest edge across and up the face.
    /// A typed way is kept as the distance typed; the other as it was caught.
    fn typed_spot(&self, c: &Controls, on: On, at: [f64; 2], caught: Kept) -> Result<([f64; 2], Kept, [bool; 2]), String> {
        let f = self.drawing.field(on).ok_or("That face is gone")?;
        let mut lens = Vec::new();
        for t in self.typed.split(',') {
            let n = ses_units::parse(t.trim(), c.grid.system).map_err(|e| format!("\"{}\": {e}", t.trim()))?;
            if n < Length::ZERO {
                return Err("Type a distance in from the edge".into());
            }
            lens.push(q(n));
        }
        let far = |k: usize| f.span(at, k).map_or(f64::INFINITY, |s| s.to_behind().min(s.to_ahead()));
        let first = if lens.len() == 1 && far(1) < far(0) { 1 } else { 0 };
        let mut out = at;
        let mut typed = [false; 2];
        for (i, n) in lens.iter().take(2).enumerate() {
            out = f
                .from_edge(out, first + i, *n)
                .ok_or_else(|| format!("{} is past the other edge", c.format.format(l(*n))))?;
            typed[first + i] = true;
        }
        let edges = f.kept(out, typed);
        Ok((out, [0, 1].map(|k| if typed[k] { edges[k] } else { caught[k].or(edges[k]) }), typed))
    }

    /// On open ground the typed distances are from the middle of another
    /// piece: one along the line they share, two each way.
    fn typed_ground(&self, c: &Controls, at: [f64; 2], caught: Kept) -> Result<([f64; 2], Kept, [bool; 2]), String> {
        let from = self.measured_from().ok_or("Point at a piece to measure from first")?;
        let mut lens = Vec::new();
        for t in self.typed.split(',') {
            lens.push(ses_units::parse(t.trim(), c.grid.system).map_err(|e| format!("\"{}\": {e}", t.trim()))?);
        }
        let mut ghost = point(None, at.map(l));
        if self.tool == Tool::Profile {
            ghost.shape = Shape::Named(self.profile.clone());
        }
        let frames = self.drawing.frames();
        let far = |k: usize| {
            let keep = self.away_from(&self.drawing, &ghost, from, k, at[k], Length::ZERO);
            self.drawing.lined_up(&ghost, k, keep, &frames).map_or(0.0, |z| (at[k] - q(z)).abs())
        };
        let in_line = |k: usize| caught[k].is_some_and(|x| x.with() == Some(from));
        // One number is along the line, else the way it is farther off.
        let first = match (in_line(0), in_line(1)) {
            (true, false) => 1,
            (false, true) => 0,
            _ => (far(1) > far(0)) as usize,
        };
        let first = if lens.len() > 1 { 0 } else { first };
        let (mut out, mut kept, mut typed) = (at, caught, [false; 2]);
        for (i, n) in lens.into_iter().take(2).enumerate() {
            let k = first + i;
            let keep = self.away_from(&self.drawing, &ghost, from, k, at[k], n);
            out[k] = self.drawing.lined_up(&ghost, k, keep, &frames).map_or(at[k], q);
            (kept[k], typed[k]) = (Some(keep), true);
        }
        Ok((out, kept, typed))
    }

    /// Take out the selected piece and what sits on it.
    pub fn take_out(&mut self, c: &mut Controls) {
        let Some(id) = self.selected.take() else { return };
        if self.held.is_some() {
            return;
        }
        let base = self.drawing.clone();
        let gone = self.drawing.remove(id);
        self.drawing.fit();
        self.keep(base);
        self.last = None;
        self.hover = None;
        if gone > 1 {
            self.said = Some(format!("Took out {gone} pieces: what sat on it or joined it went too. Ctrl+Z brings them back"));
        }
        self.show(c);
    }

    /// Join faces or change a detail, as asked from the library: one step
    /// of undo. Answers what was done, in words.
    pub fn edit(&mut self, c: &mut Controls, e: Edit) -> Result<String, String> {
        if self.held.is_some() {
            return Err("Let go of what is being pulled first".into());
        }
        let base = self.drawing.clone();
        let mut d = base.clone();
        let done = match (&e, d.edit(e.clone())?) {
            (Edit::Join(_), 0) => "There is nowhere it fits".into(),
            (Edit::Join(_), 1) => "Joined 1 place".into(),
            (Edit::Join(_), n) => format!("Joined {n} places"),
            (Edit::Change(_), _) => "Changed the detail".into(),
            (Edit::Renew(_), n) => format!("Updated {n}"),
            (Edit::ViewEverywhere(_), 1) => "The detail has this view now, at 1 place".into(),
            (Edit::ViewEverywhere(_), n) => format!("The detail has this view now, at {n} places"),
            (Edit::NameView(..), _) => "Named the view".into(),
            (Edit::DropView(_), _) => "Took the view out".into(),
        };
        self.drawing = d;
        self.follow();
        self.keep(base);
        self.last = None;
        self.hover = None;
        self.typed.clear();
        self.said = None;
        self.show(c);
        Ok(done)
    }

    /// Take the last change back (or put it back). True when that change
    /// was the host's, in the model: the host must do it.
    pub fn undo(&mut self, c: &mut Controls, redo: bool) -> bool {
        if self.held.is_some() {
            return false;
        }
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let d = match from.pop() {
            Some(Step::Mine(d)) => d,
            Some(Step::Host) => {
                // Moved over once the host says it has done it.
                from.push(Step::Host);
                return true;
            }
            None => return false,
        };
        to.push(Step::Mine(std::mem::replace(&mut self.drawing, d)));
        self.follow();
        self.last = None;
        self.hover = None;
        self.offer = None;
        self.asking = None;
        self.typed.clear();
        self.selected = self.selected.filter(|&s| self.drawing.get(s).is_some());
        self.changed = true;
        self.show(c);
        false
    }

    // --- what is shown ------------------------------------------------------

    /// Lines over the scene, with their width in pixels.
    pub fn overlay(&self, c: &Controls) -> Vec<(Seg, f32)> {
        let frames = self.drawing.frames();
        let mut out = Vec::new();
        self.tie_lines(c, &mut out);
        self.ghosts(&mut out);
        let moving = matches!(&self.held, Some(h) if matches!(h.grab, Grab::Move { .. }));
        if self.tool != Tool::Pull || moving {
            self.awake_lines(&mut out);
        }
        if let Some((_, at)) = self.handle() {
            out.push((Seg { a: at, b: at, color: MARK }, 9.0));
        }
        match self.hover.filter(|_| self.held.is_none()) {
            Some(Grab::Place { on, at, kept, row, .. }) => {
                self.line_up_lines(c, on, at.map(q), kept, &mut out);
                self.row_line(on, row, at, &mut out);
            }
            _ => {
                if let Some(p) = self.selected.and_then(|s| self.drawing.get(s)) {
                    self.line_up_lines(c, p.on, p.at.map(q), p.kept, &mut out);
                    self.set_lines(c, p, &mut out);
                }
            }
        }
        for p in &self.drawing.pieces {
            let Shape::Drawn { pts, closed } = &p.shape else {
                continue;
            };
            if !p.pull.is_zero() {
                continue;
            }
            let plane = Plane { frame: frames[&p.id] };
            let on: Vec<LVec3> = pts.iter().map(|v| plane.point(*v)).collect();
            loop_of(&on, *closed, DRAW, 2.0, &mut out);
            out.extend(on.iter().map(|&a| (Seg { a, b: a, color: DRAW }, 8.0)));
        }
        if let Some(p) = self.selected.and_then(|s| self.drawing.get(s))
            && !p.pull.is_zero()
        {
            for face in [FaceId::Start, FaceId::End] {
                loop_of(&around(p, frames[&p.id], face), true, MARK, 1.5, &mut out);
            }
            // Where it runs up to, and the end that meets it.
            if let Some(to) = p.upto
                && let Some(o) = self.drawing.get(to.piece)
            {
                let color = if self.drawing.unmet(p.id).is_some() { WRONG } else { CAUGHT };
                loop_of(&around(o, frames[&o.id], to.face), true, color, 1.5, &mut out);
                loop_of(&around(p, frames[&p.id], FaceId::End), true, color, 4.0, &mut out);
            }
        }
        if self.held.as_ref().is_some_and(|h| h.moved) {
            return out;
        }
        match self.hover {
            Some(Grab::Point { piece, i }) => {
                if let Some(Shape::Drawn { pts, .. }) = self.drawing.get(piece).map(|p| &p.shape)
                    && let Some(v) = pts.get(i)
                {
                    let a = Plane { frame: frames[&piece] }.point(*v);
                    out.push((Seg { a, b: a, color: MARK }, 13.0));
                }
            }
            Some(Grab::Line { piece, i }) => {
                if let Some(Shape::Drawn { pts, .. }) = self.drawing.get(piece).map(|p| &p.shape)
                    && i < pts.len()
                {
                    let plane = Plane { frame: frames[&piece] };
                    let (a, b) = (plane.point(pts[i]), plane.point(pts[(i + 1) % pts.len()]));
                    out.push((Seg { a, b, color: MARK }, 4.0));
                }
            }
            Some(Grab::Face { piece, face }) => {
                if let Some(p) = self.drawing.get(piece) {
                    loop_of(&around(p, frames[&piece], face), true, MARK, 3.0, &mut out);
                }
            }
            Some(Grab::Move { piece }) => {
                if let Some(p) = self.drawing.get(piece) {
                    loop_of(&around(p, frames[&piece], FaceId::Start), true, MARK, 3.0, &mut out);
                }
            }
            Some(Grab::Place { on, at, .. }) => {
                if let Some(plane) = self.drawing.plane(on) {
                    let a = plane.point(at);
                    out.push((Seg { a, b: a, color: GHOST }, 9.0));
                    if self.tool == Tool::Profile {
                        let ghost = Piece {
                            shape: Shape::Named(self.profile.clone()),
                            ..point(on, at)
                        };
                        let f = Frame::new(plane.frame.rot, a);
                        loop_of(&around(&ghost, f, FaceId::Start), true, GHOST, 2.0, &mut out);
                    }
                }
            }
            None => {}
        }
        out
    }

    /// Beside the cursor: the size of the pull in hand, or what a pull
    /// here would do.
    pub fn chip(&self, c: &Controls) -> Option<String> {
        let mut out = match (&self.held, self.hover) {
            (Some(h), _) if h.moved => self.size_of(c, h).unwrap_or_default(),
            (_, Some(g)) => self.hint(c, g),
            _ => String::new(),
        };
        if let Some(blank) = self.asking {
            let what = if blank == Blank::Long { "length" } else { "distance" };
            out = format!("▸ {}  type a {what} (Enter)", self.typed);
        } else if !self.typed.is_empty() {
            let placing = self.held.is_none() && self.last.is_none();
            out = if placing {
                let from = match self.hover {
                    Some(Grab::Place { on: None, .. }) => {
                        let name = self.measured_from().and_then(|id| self.name_of(id));
                        format!("the middle of {}", name.unwrap_or_default())
                    }
                    _ => "the nearest edge".into(),
                };
                format!("▸ {}  from {from} (Enter)", self.typed)
            } else {
                format!("{}\n▸ {}  (Enter)", self.last.as_ref().or(self.held.as_ref()).and_then(|h| self.size_of(c, h)).unwrap_or_default(), self.typed)
            };
        }
        if let Some(s) = self.offered_words().filter(|_| self.typed.is_empty()) {
            out = if out.is_empty() { s } else { format!("{out}\n{s}") };
        }
        if let Some(s) = &self.said {
            out = if out.is_empty() { s.clone() } else { format!("{out}\n{s}") };
        }
        (!out.is_empty()).then_some(out)
    }

    /// Why a piece is where it is: `centered both ways on W10x22`.
    fn held_by(&self, c: &Controls, on: Option<On>, kept: Kept) -> Option<String> {
        let words = keep::say(kept, c.format, &|id| self.name_of(id).unwrap_or_default())?;
        Some(match on {
            Some(on) => format!("{words} on {}", self.name_of(on.piece)?),
            None => words,
        })
    }

    /// What a person calls piece `id`: a thing of the model by its name there.
    fn name_of(&self, id: u32) -> Option<String> {
        let p = self.drawing.get(id)?;
        let named = p.thing().zip(self.model.as_ref()).and_then(|(key, m)| m.nodes.iter().find(|n| n.key == key));
        Some(named.map_or_else(|| p.name(), |n| n.label.clone()))
    }

    /// What the end of `p` runs up to, and whether it still does.
    fn ends_at(&self, p: &Piece) -> Option<String> {
        let name = self.name_of(p.upto?.piece)?;
        Some(match self.drawing.unmet(p.id) {
            None => format!("up to {name}"),
            Some(why) => format!("ran up to {name}, which now {why}"),
        })
    }

    fn row_words(&self, c: &Controls, row: Row) -> String {
        let (Row::Past { a, b } | Row::Between { a, b }) = row;
        let at = |id: u32| self.drawing.get(id).map(|p| p.at).unwrap_or_default();
        let d = sub(at(b), at(a));
        let gap = d[0].hypot(d[1]) / if matches!(row, Row::Between { .. }) { 2.0 } else { 1.0 };
        format!("evenly spaced at {}", c.format.format(l(gap)))
    }

    fn hint(&self, c: &Controls, g: Grab) -> String {
        let piece = |id| self.drawing.get(id);
        match g {
            Grab::Point { piece: id, i } => match piece(id).map(|p| &p.shape) {
                Some(Shape::Drawn { pts, closed }) if !closed && (i == 0 || i + 1 == pts.len()) => "Pull this point into a line".into(),
                _ => "Pull to move this point".into(),
            },
            Grab::Line { piece: id, .. } => match piece(id).map(|p| &p.shape) {
                Some(Shape::Drawn { pts, .. }) if pts.len() == 2 => "Pull this line into a face".into(),
                _ => "Pull to move this line".into(),
            },
            Grab::Face { piece: id, face } => match (piece(id), face) {
                (Some(p), _) if p.pull.is_zero() => format!("{}: pull it into a solid", p.name()),
                (Some(p), FaceId::End) if p.detail().is_some() => format!("{}: pull it thicker", p.name()),
                (Some(p), FaceId::Side(_)) if matches!(p.shape, Shape::Named(_) | Shape::Joint { .. }) => p.name(),
                (Some(p), FaceId::Start) if p.lay.is_none() => p.name(),
                (Some(p), _) => format!("{}: pull this face", p.name()),
                _ => String::new(),
            },
            Grab::Move { piece: id } => piece(id).map(|p| format!("{}: drag to move it", p.name())).unwrap_or_default(),
            Grab::Place { on, kept, row, others, .. } => {
                let does = match self.tool {
                    Tool::Profile => format!("{}: click to stand it here, or pull to lay it", self.profile),
                    _ => "Click for a point, or pull a line".into(),
                };
                let does = if others > 0 && self.turn > 0 { format!("{does}\nTab: the next answer") } else { does };
                let even = row.map(|r| self.row_words(c, r));
                let words = even.into_iter().chain(self.held_by(c, on, kept)).collect::<Vec<_>>();
                if words.is_empty() { does } else { format!("{}\n{does}", words.join(", ")) }
            }
        }
    }

    /// The size the pull `h` has made.
    fn size_of(&self, c: &Controls, h: &Held) -> Option<String> {
        let f = |x: f64| c.format.format(l(x.abs()));
        let id = match h.grab {
            Grab::Point { piece, .. } | Grab::Line { piece, .. } | Grab::Face { piece, .. } | Grab::Move { piece } => piece,
            Grab::Place { .. } => self.selected?,
        };
        let p = self.drawing.get(id)?;
        let was = h.base.get(id);
        if let (Grab::Move { .. }, Some(w)) = (h.grab, was) {
            let by = sub(p.at, w.at);
            let mut out = vec![format!("{} moved {}", p.name(), f(by[0].hypot(by[1])))];
            if self.drawing.set_of(Common::Even, id).is_some() {
                out.push("evenly spaced".into());
            }
            out.extend(self.held_by(c, self.drawing.measured_on(p), p.kept));
            return Some(out.join("\n"));
        }
        if was.is_some_and(|w| w.upto.is_some() && w.upto == p.upto) && self.turn % 2 == 1 {
            let name = self.name_of(p.upto?.piece)?;
            return Some(format!("{} {}\n{name} comes along", p.name(), f(q(p.pull))));
        }
        if p.pull != was.map(|w| w.pull).unwrap_or_default() {
            let size = format!("{} {}", p.name(), f(q(p.pull)));
            let same = self.drawing.set_of(Common::Same, id).and_then(|s| s.members.iter().find(|m| **m != id));
            let to = self.ends_at(p).or_else(|| Some(format!("same as {}", self.name_of(*same?)?)));
            return Some(match to {
                Some(to) => format!("{size}\n{to}"),
                None => size,
            });
        }
        let Shape::Drawn { pts, closed } = &p.shape else {
            return Some(p.name());
        };
        let before = match was.map(|w| &w.shape) {
            Some(Shape::Drawn { pts, .. }) => pts.clone(),
            _ => vec![[Length::ZERO; 2]],
        };
        let len = |a: [Length; 2], b: [Length; 2]| {
            let d = sub(b, a);
            f(d[0].hypot(d[1]))
        };
        Some(match pts.len() as i64 - before.len() as i64 {
            2 => format!("Face {} × {}", len(pts[0], pts[1]), len(pts[1], pts[2])),
            1 if matches!(h.grab, Grab::Point { i: 0, .. }) && before.len() > 1 => format!("Line {}", len(pts[1], pts[0])),
            1 => format!("Line {}", len(pts[pts.len() - 2], pts[pts.len() - 1])),
            _ if *closed && !was.is_some_and(|w| matches!(&w.shape, Shape::Drawn { closed, .. } if *closed)) => "Closed: a face".into(),
            _ => {
                let by = pts.iter().zip(&before).map(|(a, b)| sub(*a, *b)).map(|d| d[0].hypot(d[1])).fold(0.0, f64::max);
                format!("Moved {}", f(by))
            }
        })
    }

    /// The line under the window.
    pub fn status(&self, c: &Controls) -> String {
        if let Some(p) = self.selected.and_then(|s| self.drawing.get(s)) {
            let held = self.held_by(c, self.drawing.measured_on(p), p.kept);
            return [Some(p.about(c.format)), held, self.ends_at(p)].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        }
        match self.tool {
            Tool::Pull if self.model.is_some() && c.picked.is_some() => c.picked_label().unwrap_or_default(),
            Tool::Pull if self.model.is_some() => "Pull a face, pick a thing, or take something from the library".into(),
            Tool::Pull if self.drawing.pieces.is_empty() => "P puts down a point, S a library profile".into(),
            Tool::Pull => "Pull a point, a line or a face".into(),
            Tool::Point => "Point: click anywhere, then pull it into a line".into(),
            Tool::Profile => format!("{}: click to stand it, pull to lay it", self.profile),
        }
    }
}

/// Whether one of the window's own tools is out (a wall, a floor).
fn hosted(c: &Controls) -> bool {
    c.maker.tool != ses_view::make::Tool::Look
}

/// The box node `i` of the model fills, with all that is in it.
fn box_of(m: &Scene, i: usize) -> Option<(LVec3, LVec3)> {
    let (lo, hi) = m.subtree_extent(i)?;
    Some((LVec3::from_q(lo), LVec3::from_q(hi)))
}

fn ground() -> WorkPlane {
    WorkPlane::new(LVec3::ZERO, DVec3::X, DVec3::Y, None)
}

const AWAY: &str = "That is off the plane being drawn on";

fn point(on: Option<On>, at: [Length; 2]) -> Piece {
    Piece {
        id: 0,
        on,
        over: None,
        at,
        kept: [None; 2],
        lay: None,
        shape: Shape::Drawn {
            pts: vec![[Length::ZERO; 2]],
            closed: false,
        },
        pull: Length::ZERO,
        upto: None,
                pins: [false; 3],
    }
}

/// Move side `i` by `d`. A single line leaves itself behind and becomes a
/// face.
fn shift_side(pts: &mut Vec<[Length; 2]>, closed: &mut bool, i: usize, d: [f64; 2]) {
    if !*closed && pts.len() == 2 {
        if d != [0.0, 0.0] {
            pts.extend([moved(pts[1], d), moved(pts[0], d)]);
            *closed = true;
        }
        return;
    }
    let j = (i + 1) % pts.len();
    pts[i] = moved(pts[i], d);
    pts[j] = moved(pts[j], d);
}

/// The corners round a face, in the model.
fn around(p: &Piece, frame: Frame, face: FaceId) -> Vec<LVec3> {
    let mut c: Vec<[f64; 2]> = p.corners().iter().map(|v| [q(v[0]), q(v[1])]).collect();
    if c.is_empty()
        && let Some(Profile::Section(s)) = p.profile()
    {
        let r = q(s.half[0]);
        c = (0..48)
            .map(|i| (i as f64 / 48.0 * std::f64::consts::TAU).sin_cos())
            .map(|(y, x)| [x * r, y * r])
            .collect();
    }
    let at = |v: [f64; 2], z: f64| frame.pos + LVec3::from_q(frame.rot * DVec3::new(v[0], v[1], z));
    let end = q(p.pull);
    match face {
        FaceId::Start => c.iter().map(|v| at(*v, 0.0)).collect(),
        FaceId::End => c.iter().map(|v| at(*v, end)).collect(),
        FaceId::Side(i) => match c.get(i as usize) {
            Some(a) => {
                let b = c[(i as usize + 1) % c.len()];
                vec![at(*a, 0.0), at(b, 0.0), at(b, end), at(*a, end)]
            }
            None => Vec::new(),
        },
    }
}

fn loop_of(on: &[LVec3], closed: bool, color: [f32; 4], px: f32, out: &mut Vec<(Seg, f32)>) {
    for (i, a) in on.iter().enumerate() {
        let j = i + 1;
        if j < on.len() || closed && on.len() > 2 {
            out.push((Seg { a: *a, b: on[j % on.len()], color }, px));
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod relate_tests;
