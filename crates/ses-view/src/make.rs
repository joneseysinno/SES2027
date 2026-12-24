//! Making parts in the window (ADR 0027): tools that turn clicks and typed
//! lengths into proposals for new parts and new relationships.
//!
//! A tool never makes a coordinate. It draws on a plane (a picked face, or
//! the grid when nothing is there yet) and, when it is done, hands the
//! host a [`Made`]: "a block 2'-0" by 3'-6" on this face of P1, 4" up from
//! its corner, 1 1/2" thick". The host (the drafting suite) turns that into
//! a part and a relationship and sends it through the save path; the new
//! scene comes back and is drawn.
//!
//! | key   | tool                                                          |
//! |-------|---------------------------------------------------------------|
//! | B     | block: two corners, then the height                           |
//! | R     | rod: the centre, the diameter, then the length                |
//! | S     | sketch: click the corners of a profile, close it, then depth  |
//! | H     | hole: the centre on a part's face, then the diameter          |
//! | P     | place: click a part, then the face and point it sits on       |
//! | W     | member: a shape (W12x26, 2x10) from one point to another; V stands it up as a column |
//! | A     | relate: click a part's face, then another part's face (M: flush, up to, centred) |
//! | (path) | a prototype's path on a level: click corners, square runs; click the last again or Enter |
//! | (opening) | a door or window along a wall: click, or type how far from the nearer end |
//! | (outline) | a prototype's outline on a level: click corners, close it |
//! | Tab   | from the picked part to its element, assembly, system         |
//! | C     | copy what is picked                                           |
//! | Esc   | clear what is typed, then the step, then back to looking      |
//!
//! While a tool is out, typing a length (`4'-6`, `300mm`, `2', 3'6`) and
//! Enter sets the next size exactly, as in SketchUp's measurements box.
//! Clicks snap to the finest grid step that is clearly visible, so a click
//! never claims more precision than the zoom can show.

use glam::DVec3;
use serde::{Deserialize, Serialize};
use ses_units::{Format, Length, ladder::level_alpha};

use crate::camera::Camera;
use crate::controls::Controls;
use crate::grid::WorkPlane;
use crate::lvec::LVec3;

/// What a left click does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    /// Pick parts and hook the grid to faces (steps 3 and 4).
    #[default]
    Look,
    Block,
    Rod,
    Sketch,
    Hole,
    /// Relate a part to another: it sits on the face you click.
    Place,
    /// Relate a face of a part to a face of another: flush, up to, centred
    /// (ADR 0029).
    Relate,
    /// A shape by name from one point to another, or standing (ADR 0032).
    Member,
    /// A prototype drawn by a path (ADR 0088): square runs on a face; the
    /// host turns each run into a thing.
    Path,
    /// A prototype drawn by an outline (ADR 0088): a closed outline on a
    /// face, no depth (the prototype gives it).
    Outline,
    /// A door or window placed along a wall ([`crate::opening`]).
    Opening,
}

/// What the Relate tool proposes (M cycles).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelMode {
    #[default]
    Flush,
    UpTo,
    Centred,
}

impl RelMode {
    pub fn name(self) -> &'static str {
        match self {
            RelMode::Flush => "flush",
            RelMode::UpTo => "up_to",
            RelMode::Centred => "centred",
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            RelMode::Flush => "flush with",
            RelMode::UpTo => "runs up to",
            RelMode::Centred => "centred on",
        }
    }

    fn next(self) -> RelMode {
        match self {
            RelMode::Flush => RelMode::UpTo,
            RelMode::UpTo => RelMode::Centred,
            RelMode::Centred => RelMode::Flush,
        }
    }
}

impl Tool {
    pub const ALL: [Tool; 11] = [
        Tool::Look,
        Tool::Block,
        Tool::Rod,
        Tool::Sketch,
        Tool::Hole,
        Tool::Place,
        Tool::Relate,
        Tool::Member,
        Tool::Path,
        Tool::Outline,
        Tool::Opening,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Look => "look",
            Tool::Block => "block",
            Tool::Rod => "rod",
            Tool::Sketch => "sketch",
            Tool::Hole => "hole",
            Tool::Place => "place",
            Tool::Relate => "relate",
            Tool::Member => "member",
            Tool::Path => "path",
            Tool::Outline => "outline",
            Tool::Opening => "opening",
        }
    }

    pub fn from_name(s: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|t| t.name() == s)
    }

    fn hotkey(key: &str) -> Option<Tool> {
        Some(match key {
            "b" | "B" => Tool::Block,
            "r" | "R" => Tool::Rod,
            "s" | "S" => Tool::Sketch,
            "h" | "H" => Tool::Hole,
            "p" | "P" => Tool::Place,
            "a" | "A" => Tool::Relate,
            "w" | "W" => Tool::Member,
            _ => return None,
        })
    }

    fn title(self) -> &'static str {
        match self {
            Tool::Look => "Look",
            Tool::Block => "Block",
            Tool::Rod => "Rod",
            Tool::Sketch => "Sketch",
            Tool::Hole => "Hole",
            Tool::Place => "Place",
            Tool::Relate => "Relate",
            Tool::Member => "Member",
            Tool::Path => "Path",
            Tool::Outline => "Outline",
            Tool::Opening => "Opening",
        }
    }
}

/// The plane a tool drew on, relative to the scene's focus. `u` and `v`
/// are the drawing's x and y; the normal is `u × v`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrawPlane {
    pub zero: LVec3,
    pub u: [f64; 3],
    pub v: [f64; 3],
}

impl DrawPlane {
    pub(crate) fn of(p: &WorkPlane) -> Self {
        DrawPlane {
            zero: p.zero,
            u: p.u.to_array(),
            v: p.v.to_array(),
        }
    }
}

/// A closed outline on the plane, in plane lengths from its zero.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum Outline {
    /// Two opposite corners.
    Rect { a: [Length; 2], b: [Length; 2] },
    /// Centre and diameter.
    Circle { c: [Length; 2], d: Length },
    /// Corners in order (at least three).
    Poly { pts: Vec<[Length; 2]> },
}

impl Outline {
    /// The outline as corners (a circle as 32 of them, for drawing only).
    pub fn corners(&self) -> Vec<[f64; 2]> {
        let f = |p: [Length; 2]| [p[0].quanta() as f64, p[1].quanta() as f64];
        match self {
            Outline::Rect { a, b } => {
                let (a, b) = (f(*a), f(*b));
                vec![a, [b[0], a[1]], b, [a[0], b[1]]]
            }
            Outline::Circle { c, d } => {
                let c = f(*c);
                let r = d.quanta() as f64 / 2.0;
                (0..32)
                    .map(|i| {
                        let t = i as f64 / 32.0 * std::f64::consts::TAU;
                        [c[0] + r * t.cos(), c[1] + r * t.sin()]
                    })
                    .collect()
            }
            Outline::Poly { pts } => pts.iter().map(|p| f(*p)).collect(),
        }
    }
}

/// What a tool proposes when it is done. The host turns it into parts and
/// relationships; node names are the scene's keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "made", rename_all = "snake_case")]
pub enum Made {
    /// A new part: `outline` on `plane`, pulled `depth` along the plane's
    /// normal (negative: into the face). `on` is the node whose face the
    /// plane is, or none when it was drawn on the bare grid.
    Solid {
        on: Option<String>,
        plane: DrawPlane,
        outline: Outline,
        depth: Length,
    },
    /// A round hole through `on`, centred at `c` on `plane`.
    Hole {
        on: String,
        plane: DrawPlane,
        c: [Length; 2],
        d: Length,
    },
    /// `part` sits on the face of `on` that `plane` lies on, its corner at
    /// `at` from the plane's zero.
    SitOn {
        part: String,
        on: String,
        plane: DrawPlane,
        at: [Length; 2],
    },
    /// Copy what is picked (a part, or a group and everything in it), the
    /// copy beside it (C).
    Copy { of: String },
    /// A face of `part` (on `own`) and a face of `to` (on `their`): flush,
    /// up to or centred, `offset` off the other face (ADR 0029).
    Relate {
        part: String,
        own: DrawPlane,
        to: String,
        their: DrawPlane,
        mode: RelMode,
        offset: Length,
    },
    /// A member of `shape` on the plane from `a` to `b` (a beam, lying on
    /// the face), or standing at `a` `height` off the face (a column) when
    /// `height` is not zero (ADR 0032).
    Member {
        on: Option<String>,
        plane: DrawPlane,
        a: [Length; 2],
        b: [Length; 2],
        height: Length,
        shape: String,
    },
    /// Corners of a path on the face `on` (square runs, at least two
    /// corners): a prototype drawn by a path (ADR 0088).
    Path {
        on: Option<String>,
        plane: DrawPlane,
        pts: Vec<[Length; 2]>,
    },
    /// Corners of a closed outline on the face `on`: a prototype drawn by
    /// an outline (ADR 0088).
    Outline {
        on: Option<String>,
        plane: DrawPlane,
        pts: Vec<[Length; 2]>,
    },
    /// Handle `name` of node `key` dragged to `to_in` (inches in the
    /// scene's frame) (ADR 0095).
    Handle {
        key: String,
        name: String,
        to_in: [f64; 3],
    },
    /// Ctrl+Z (or Ctrl+Y / Ctrl+Shift+Z: `redo`) over the window: the
    /// host takes back its last edit (ADR 0094).
    Undo { redo: bool },
}

/// A line the window draws over the scene (sketches, rubber bands).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub a: LVec3,
    pub b: LVec3,
    pub color: [f32; 4],
}

const DRAW: [f32; 4] = [1.0, 0.72, 0.25, 1.0];
const GHOST: [f32; 4] = [1.0, 0.72, 0.25, 0.55];
const MARK: [f32; 4] = [0.45, 0.85, 1.0, 1.0];

/// Where a tool is drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Base {
    plane: WorkPlane,
    /// The scene node whose face it is.
    on: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Step {
    #[default]
    Idle,
    /// Corners or centre so far.
    Outline { base: Base, pts: Vec<[Length; 2]> },
    /// The outline is closed; the cursor sets the depth.
    Height {
        base: Base,
        outline: Outline,
        depth: Length,
    },
    /// Place: the part (or, after Tab, the group) to move.
    Chosen { part: usize },
    /// Relate: the part (or group) and the face clicked on it.
    Relating { part: usize, own: WorkPlane },
}

/// The tool, its step, the measurements box, and what is ready to send.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Maker {
    pub tool: Tool,
    step: Step,
    /// The measurements box.
    pub typed: String,
    /// Shown in the chip until the next action.
    pub message: Option<String>,
    /// The snapped cursor on the step's plane.
    hover: Option<[Length; 2]>,
    /// The Member tool's shape (`W12x26`, `2x10`), and whether it stands.
    pub shape: String,
    pub standing: bool,
    /// What the Relate tool proposes, and the offset typed for it.
    pub rel: RelMode,
    rel_offset: Length,
    /// The part Tab started climbing from, to come back to after the
    /// biggest group.
    leaf: Option<usize>,
    /// Where the path tool was last clicked: a second click there finishes
    /// the path (its corner was squared up, so it may not be under the
    /// cursor).
    last_click: Option<(f64, f64)>,
    /// The path tool finishes by itself after this many points (ADR 0110):
    /// 2 for a beam's line, 1 for a column's point; none for a path.
    pub path_max: Option<usize>,
    /// What the opening tool places, and where the cursor has it.
    pub opening: crate::opening::Opening,
    pub(crate) aim: Option<crate::opening::Aim>,
    pub(crate) out: Vec<Made>,
}

impl Maker {
    /// True while the tool is half-way through something.
    pub fn busy(&self) -> bool {
        self.step != Step::Idle
    }

    /// Forget the step (the scene changed under it).
    pub fn reset(&mut self) {
        self.step = Step::Idle;
        self.hover = None;
        self.aim = None;
        self.last_click = None;
    }
}

/// `p` moved square to the last corner: along whichever plane axis it is
/// further along (a path's runs are square for now).
fn square_to(pts: &[[Length; 2]], p: [Length; 2]) -> [Length; 2] {
    match pts.last() {
        Some(l) if (p[0] - l[0]).abs() >= (p[1] - l[1]).abs() => [p[0], l[1]],
        Some(l) => [l[0], p[1]],
        None => p,
    }
}

fn l2(p: [Length; 2]) -> [f64; 2] {
    [p[0].quanta() as f64, p[1].quanta() as f64]
}

fn on_plane(plane: &WorkPlane, p: [f64; 2], h: f64) -> LVec3 {
    plane.zero + LVec3::from_q(plane.u * p[0] + plane.v * p[1] + plane.normal() * h)
}

/// The exact plane coordinates under a pixel, unrounded.
fn uv_at(plane: &WorkPlane, cam: &Camera, px: (f64, f64)) -> Option<[f64; 2]> {
    let ray = cam.ray(px);
    let n = plane.normal();
    let denom = ray.dir.dot(n);
    if denom.abs() < 1e-9 {
        return None;
    }
    let t = (plane.zero.rel(cam.eye) - ray.origin).dot(n) / denom;
    if t < 0.0 && matches!(cam.projection, crate::Projection::Perspective { .. }) {
        return None;
    }
    let d = ray.at(t) - plane.zero.rel(cam.eye);
    Some([d.dot(plane.u), d.dot(plane.v)])
}

fn round_to(x: f64, step: Length) -> Length {
    Length::from_quanta(x.round() as i64).round_to(step)
}

/// Read "a" or "a, b" in the grid's units.
fn lengths(text: &str, system: ses_units::System) -> Result<Vec<Length>, String> {
    text.split(',')
        .map(|t| ses_units::parse(t, system).map_err(|e| format!("\"{}\": {e}", t.trim())))
        .collect()
}

impl Controls {
    /// The step clicks snap to: the finest grid level that is clearly
    /// visible where the tool is drawing.
    pub fn snap_step(&self) -> Length {
        let pivot = self.pivot();
        let levels = self.grid.levels(&self.camera, pivot);
        let per_px = self.camera.per_px_at(pivot);
        if level_alpha(levels[0], per_px) >= 0.5 {
            levels[0]
        } else {
            levels[1]
        }
    }

    pub fn set_tool(&mut self, tool: Tool) {
        if tool == Tool::Member && self.maker.shape.trim().is_empty() {
            self.maker.shape = "W12x26".into();
        }
        self.maker.tool = tool;
        self.maker.path_max = None;
        self.maker.reset();
        self.maker.typed.clear();
        self.maker.message = None;
    }

    /// A tool by name, with the Draft toolbar's two path modes (ADR
    /// 0106): `line` (a path of two points, a beam) and `point` (one
    /// point, a column). False for a name no tool has.
    pub fn set_tool_named(&mut self, name: &str) -> bool {
        let (tool, max) = match name {
            "line" => (Tool::Path, Some(2)),
            "point" => (Tool::Path, Some(1)),
            other => match Tool::from_name(other) {
                Some(t) => (t, None),
                None => return false,
            },
        };
        self.set_tool(tool);
        self.maker.path_max = max;
        true
    }

    /// Proposals ready for the host, oldest first.
    pub fn take_made(&mut self) -> Vec<Made> {
        std::mem::take(&mut self.maker.out)
    }

    /// The plane and node under a pixel: a part's face when one is there,
    /// else the grid (and the face it is hooked to, if any).
    fn base_at(&mut self, px: (f64, f64)) -> Option<Base> {
        if let Some(hit) = self.pick(px) {
            let plane = self.scene.as_ref()?.face_plane(&hit);
            self.grid.picked(plane);
            self.picked = Some(hit.node);
            return Some(Base {
                plane,
                on: Some(hit.node),
            });
        }
        self.grid.hit(&self.camera, px)?;
        let plane = self.grid.plane;
        Some(Base {
            plane,
            on: plane.reference.map(|r| r.part as usize),
        })
    }

    /// The snapped point under a pixel on `base`: an earlier corner when
    /// the cursor is near one, else the nearest grid step.
    fn snapped(&self, base: &Base, px: (f64, f64), pts: &[[Length; 2]]) -> Option<[Length; 2]> {
        for p in pts {
            let w = on_plane(&base.plane, l2(*p), 0.0);
            if let Some(s) = self.camera.project(w)
                && (s.0 - px.0).hypot(s.1 - px.1) <= crate::snap::RADIUS_PX
            {
                return Some(*p);
            }
        }
        if let Some(p) = self.snap_to_things(base, px) {
            return Some(p);
        }
        let uv = uv_at(&base.plane, &self.camera, px)?;
        let step = self.snap_step();
        Some([round_to(uv[0], step), round_to(uv[1], step)])
    }

    /// A point of something drawn near the cursor that lies on the plane
    /// (ADR 0110): a corner, the middle of an edge or of a face of a
    /// drawn thing's box, within 1/2" of the plane. A wall's top corner
    /// or middle, a column's top: where a beam lands.
    fn snap_to_things(&self, base: &Base, px: (f64, f64)) -> Option<[Length; 2]> {
        let scene = self.scene.as_ref()?;
        let plane = &base.plane;
        let n = plane.normal();
        let near = Length::from_in_f64(0.5).quanta() as f64;
        let mut best: Option<(f64, [Length; 2])> = None;
        for node in &scene.nodes {
            if node.pieces.is_empty() {
                continue;
            }
            let Some((lo, hi)) = node.bounds() else { continue };
            for i in 0..27 {
                let pick = |k: usize, a: f64, b: f64| match (i / 3usize.pow(k as u32)) % 3 {
                    0 => a,
                    1 => (a + b) / 2.0,
                    _ => b,
                };
                let local = DVec3::new(pick(0, lo.x, hi.x), pick(1, lo.y, hi.y), pick(2, lo.z, hi.z));
                let w = node.frame.pos + LVec3::from_q(node.frame.rot * local);
                let rel = w.rel(plane.zero);
                if rel.dot(n).abs() > near {
                    continue;
                }
                let Some(s) = self.camera.project(w) else { continue };
                let d = (s.0 - px.0).hypot(s.1 - px.1);
                if d <= crate::snap::RADIUS_PX && best.is_none_or(|(b, _)| d < b) {
                    let uv = [rel.dot(plane.u), rel.dot(plane.v)].map(|q| Length::from_quanta(q.round() as i64));
                    best = Some((d, uv));
                }
            }
        }
        best.map(|(_, p)| p)
    }

    /// Depth along the plane's normal under the cursor: the point on the
    /// line through the outline's middle, square to the plane, nearest the
    /// cursor's ray.
    fn depth_at(&self, base: &Base, outline: &Outline, px: (f64, f64)) -> Option<Length> {
        let cs = outline.corners();
        let mid = cs
            .iter()
            .fold([0.0, 0.0], |a, c| [a[0] + c[0], a[1] + c[1]]);
        let mid = [mid[0] / cs.len() as f64, mid[1] / cs.len() as f64];
        let p0 = on_plane(&base.plane, mid, 0.0).rel(self.camera.eye);
        let n = base.plane.normal();
        let ray = self.camera.ray(px);
        // Closest points of the lines p0 + s n and o + t d.
        let w = p0 - ray.origin;
        let (a, b, c) = (n.dot(n), n.dot(ray.dir), ray.dir.dot(ray.dir));
        let (d, e) = (n.dot(w), ray.dir.dot(w));
        let den = a * c - b * b;
        if den.abs() < 1e-9 {
            return None;
        }
        let s = (b * e - c * d) / den;
        Some(round_to(s, self.snap_step()))
    }

    /// A left click with a tool out. True when the frame must redraw.
    pub(crate) fn tool_click(&mut self, px: (f64, f64)) -> bool {
        self.maker.message = None;
        if self.maker.tool == Tool::Opening {
            self.maker.aim = self.aim(px);
            self.place_opening(None);
            return true;
        }
        let step = std::mem::take(&mut self.maker.step);
        let tool = self.maker.tool;
        self.maker.step = match (tool, step) {
            (Tool::Look, s) => s,
            (Tool::Member, Step::Idle) if self.maker.standing => match self.base_at(px) {
                Some(base) => match self.snapped(&base, px, &[]) {
                    Some(c) => Step::Height {
                        base,
                        outline: Outline::Circle { c, d: Length::ZERO },
                        depth: Length::ZERO,
                    },
                    None => Step::Idle,
                },
                None => Step::Idle,
            },
            (Tool::Member, Step::Outline { base, pts }) => match self.snapped(&base, px, &[]) {
                Some(b) => self.member(base, pts[0], b),
                None => Step::Outline { base, pts },
            },
            (
                Tool::Block
                | Tool::Rod
                | Tool::Sketch
                | Tool::Hole
                | Tool::Member
                | Tool::Path
                | Tool::Outline,
                Step::Idle,
            ) => {
                self.maker.last_click = Some(px);
                match self.base_at(px) {
                    Some(base) if tool == Tool::Hole && base.on.is_none() => {
                        self.maker.message = Some("Click a face of a part for the hole".into());
                        Step::Idle
                    }
                    Some(base) => match self.snapped(&base, px, &[]) {
                        Some(p) if tool == Tool::Path && self.maker.path_max == Some(1) => self.path_done(base, vec![p]),
                        Some(p) => {
                            self.maker.hover = Some(p);
                            Step::Outline { base, pts: vec![p] }
                        }
                        None => Step::Idle,
                    },
                    None => Step::Idle,
                }
            }
            (Tool::Block, Step::Outline { base, pts }) => match self.snapped(&base, px, &[]) {
                Some(b) => self.block(base, pts[0], b),
                None => Step::Outline { base, pts },
            },
            (Tool::Rod | Tool::Hole, Step::Outline { base, pts }) => {
                match self.snapped(&base, px, &[]) {
                    Some(b) => {
                        let (c, b) = (l2(pts[0]), l2(b));
                        let r = (b[0] - c[0]).hypot(b[1] - c[1]);
                        let d = round_to(2.0 * r, self.snap_step());
                        self.round(base, pts[0], d)
                    }
                    None => Step::Outline { base, pts },
                }
            }
            (Tool::Path, Step::Outline { base, mut pts }) => {
                // A click on (or near) the last corner, or again where the
                // last click was, finishes the path.
                let near = |s: (f64, f64)| (s.0 - px.0).hypot(s.1 - px.1) <= crate::snap::RADIUS_PX;
                let near_last = self.maker.last_click.is_some_and(near)
                    || pts.last().is_some_and(|l| {
                        self.camera
                            .project(on_plane(&base.plane, l2(*l), 0.0))
                            .is_some_and(near)
                    });
                self.maker.last_click = Some(px);
                match self.snapped(&base, px, &pts).map(|p| square_to(&pts, p)) {
                    Some(p) if pts.len() >= 2 && (near_last || pts.last() == Some(&p)) => {
                        self.path_done(base, pts)
                    }
                    Some(p) if pts.last() != Some(&p) => {
                        pts.push(p);
                        if self.maker.path_max.is_some_and(|m| pts.len() >= m) {
                            self.path_done(base, pts)
                        } else {
                            Step::Outline { base, pts }
                        }
                    }
                    _ => Step::Outline { base, pts },
                }
            }
            (Tool::Sketch | Tool::Outline, Step::Outline { base, mut pts }) => {
                match self.snapped(&base, px, &pts) {
                    Some(p) if pts.len() >= 3 && p == pts[0] => self.close(base, pts),
                    Some(p) if pts.last() != Some(&p) => {
                        pts.push(p);
                        Step::Outline { base, pts }
                    }
                    _ => Step::Outline { base, pts },
                }
            }
            (
                _,
                Step::Height {
                    base,
                    outline,
                    depth,
                },
            ) => {
                let depth = self.depth_at(&base, &outline, px).unwrap_or(depth);
                self.finish(base, outline, depth)
            }
            (Tool::Place, Step::Idle) => match self.pick(px) {
                Some(hit) => {
                    self.picked = Some(hit.node);
                    Step::Chosen { part: hit.node }
                }
                None => {
                    self.maker.message = Some("Click the part to place".into());
                    Step::Idle
                }
            },
            (Tool::Relate, Step::Idle) => match self.pick(px) {
                Some(hit) => {
                    self.picked = Some(hit.node);
                    match self.scene.as_ref() {
                        Some(sc) => Step::Relating {
                            part: hit.node,
                            own: sc.face_plane(&hit),
                        },
                        None => Step::Idle,
                    }
                }
                None => {
                    self.maker.message = Some("Click a face of the part to relate".into());
                    Step::Idle
                }
            },
            (Tool::Relate, Step::Relating { part, own }) => match self.pick(px) {
                Some(hit) if !self.inside(hit.node, part) => {
                    let their = self.scene.as_ref().map(|sc| sc.face_plane(&hit));
                    match (self.key_of(part), self.key_of(hit.node), their) {
                        (Some(p), Some(to), Some(their)) => {
                            self.maker.out.push(Made::Relate {
                                part: p,
                                own: DrawPlane::of(&own),
                                to,
                                their: DrawPlane::of(&their),
                                mode: self.maker.rel,
                                offset: self.maker.rel_offset,
                            });
                            self.maker.rel_offset = Length::ZERO;
                            Step::Idle
                        }
                        _ => Step::Relating { part, own },
                    }
                }
                Some(_) => {
                    self.maker.message = Some("Click a face of another part".into());
                    Step::Relating { part, own }
                }
                None => Step::Relating { part, own },
            },
            (Tool::Place, Step::Chosen { part }) => match self.pick(px) {
                Some(hit) if hit.node != part => self.sit_on(part, px, hit),
                Some(_) => {
                    self.maker.message = Some("Click another part's face for it to sit on".into());
                    Step::Chosen { part }
                }
                None => Step::Chosen { part },
            },
            (_, s) => s,
        };
        true
    }

    fn block(&mut self, base: Base, a: [Length; 2], b: [Length; 2]) -> Step {
        if a[0] == b[0] || a[1] == b[1] {
            self.maker.message = Some("Give the block a width and a length".into());
            return Step::Outline { base, pts: vec![a] };
        }
        Step::Height {
            base,
            outline: Outline::Rect { a, b },
            depth: Length::ZERO,
        }
    }

    fn round(&mut self, base: Base, c: [Length; 2], d: Length) -> Step {
        if d.quanta() <= 0 {
            self.maker.message = Some("Give it a diameter".into());
            return Step::Outline { base, pts: vec![c] };
        }
        if self.maker.tool == Tool::Hole {
            let on = base.on.and_then(|i| self.key_of(i));
            match on {
                Some(on) => self.maker.out.push(Made::Hole {
                    on,
                    plane: DrawPlane::of(&base.plane),
                    c,
                    d,
                }),
                None => self.maker.message = Some("A hole needs a part".into()),
            }
            return Step::Idle;
        }
        Step::Height {
            base,
            outline: Outline::Circle { c, d },
            depth: Length::ZERO,
        }
    }

    fn close(&mut self, base: Base, pts: Vec<[Length; 2]>) -> Step {
        if self.maker.tool == Tool::Outline {
            if pts.len() < 3 {
                self.maker.message = Some("An outline needs three corners".into());
                return Step::Outline { base, pts };
            }
            let on = base.on.and_then(|i| self.key_of(i));
            self.maker.out.push(Made::Outline {
                on,
                plane: DrawPlane::of(&base.plane),
                pts,
            });
            self.maker.hover = None;
            return Step::Idle;
        }
        if pts.len() < 3 {
            self.maker.message = Some("A profile needs three corners or more".into());
            return Step::Outline { base, pts };
        }
        Step::Height {
            base,
            outline: Outline::Poly { pts },
            depth: Length::ZERO,
        }
    }

    /// A path is done: hand its corners over.
    fn path_done(&mut self, base: Base, pts: Vec<[Length; 2]>) -> Step {
        if pts.len() < self.maker.path_max.unwrap_or(2).min(2) {
            self.maker.message = Some("Click where the path goes next".into());
            return Step::Outline { base, pts };
        }
        let on = base.on.and_then(|i| self.key_of(i));
        self.maker.out.push(Made::Path {
            on,
            plane: DrawPlane::of(&base.plane),
            pts,
        });
        self.maker.hover = None;
        Step::Idle
    }

    /// A lying member from `a` to `b`, kept along the plane's nearer axis.
    fn member(&mut self, base: Base, a: [Length; 2], b: [Length; 2]) -> Step {
        let (du, dv) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
        let b = if du >= dv { [b[0], a[1]] } else { [a[0], b[1]] };
        if b == a {
            self.maker.message = Some("Give it a length".into());
            return Step::Outline { base, pts: vec![a] };
        }
        let on = base.on.and_then(|i| self.key_of(i));
        self.maker.out.push(Made::Member {
            on,
            plane: DrawPlane::of(&base.plane),
            a,
            b,
            height: Length::ZERO,
            shape: self.maker.shape.clone(),
        });
        self.maker.hover = None;
        Step::Idle
    }

    fn finish(&mut self, base: Base, outline: Outline, depth: Length) -> Step {
        if depth.is_zero() {
            self.maker.message = Some("Pull it off the face, or type a depth".into());
            return Step::Height {
                base,
                outline,
                depth,
            };
        }
        let on = base.on.and_then(|i| self.key_of(i));
        if self.maker.tool == Tool::Member {
            let Outline::Circle { c, .. } = outline else {
                return Step::Idle;
            };
            self.maker.out.push(Made::Member {
                on,
                plane: DrawPlane::of(&base.plane),
                a: c,
                b: c,
                height: depth,
                shape: self.maker.shape.clone(),
            });
            self.maker.hover = None;
            return Step::Idle;
        }
        self.maker.out.push(Made::Solid {
            on,
            plane: DrawPlane::of(&base.plane),
            outline,
            depth,
        });
        self.maker.hover = None;
        Step::Idle
    }

    fn sit_on(&mut self, part: usize, px: (f64, f64), hit: crate::ScenePick) -> Step {
        let Some(scene) = self.scene.as_ref() else {
            return Step::Idle;
        };
        let plane = scene.face_plane(&hit);
        let base = Base {
            plane,
            on: Some(hit.node),
        };
        let at = self.snapped(&base, px, &[]);
        match (self.key_of(part), self.key_of(hit.node), at) {
            (Some(p), Some(on), Some(at)) => self.maker.out.push(Made::SitOn {
                part: p,
                on,
                plane: DrawPlane::of(&plane),
                at,
            }),
            _ => self.maker.message = Some("That face cannot take it".into()),
        }
        Step::Idle
    }

    /// Is node `i` the node `top`, or inside it?
    fn inside(&self, i: usize, top: usize) -> bool {
        let Some(sc) = self.scene.as_ref() else {
            return false;
        };
        let mut at = Some(i);
        for _ in 0..=sc.nodes.len() {
            match at {
                Some(k) if k == top => return true,
                Some(k) => at = sc.nodes.get(k).and_then(|n| n.parent).map(|p| p as usize),
                None => return false,
            }
        }
        false
    }

    /// Tab: from the picked part to its element, assembly, system, and
    /// back to the part. The Place tool then moves what is picked. True
    /// when something was picked (so Tab is ours).
    pub(crate) fn climb(&mut self) -> bool {
        let Some(i) = self.picked else { return false };
        let Some(scene) = self.scene.as_ref() else {
            return false;
        };
        let Some(n) = scene.nodes.get(i) else {
            return false;
        };
        if !n.pieces.is_empty() {
            self.maker.leaf = Some(i);
        }
        let next = match n.parent {
            Some(p) => p as usize,
            None => self.maker.leaf.unwrap_or(i),
        };
        self.picked = Some(next);
        if let Step::Chosen { part } | Step::Relating { part, .. } = &mut self.maker.step {
            *part = next;
        }
        true
    }

    fn key_of(&self, node: usize) -> Option<String> {
        Some(self.scene.as_ref()?.nodes.get(node)?.key.clone())
    }

    /// The cursor moved with a tool out.
    pub(crate) fn tool_move(&mut self, px: (f64, f64)) {
        if self.maker.tool == Tool::Opening {
            self.maker.aim = self.aim(px);
            self.maker.message = None;
            return;
        }
        match &self.maker.step {
            Step::Outline { base, pts } => {
                let (base, pts) = (*base, pts.clone());
                let at = self.snapped(&base, px, &pts);
                self.maker.hover = if self.maker.tool == Tool::Path {
                    at.map(|p| square_to(&pts, p))
                } else {
                    at
                };
            }
            Step::Height { base, outline, .. } => {
                let (base, outline) = (*base, outline.clone());
                if let Some(d) = self.depth_at(&base, &outline, px)
                    && let Step::Height { depth, .. } = &mut self.maker.step
                {
                    *depth = d;
                }
            }
            _ => self.maker.hover = None,
        }
    }

    /// A key with a tool out (or a tool's hotkey). True when used.
    pub(crate) fn tool_key(&mut self, key: &str) -> bool {
        let typing = !self.maker.typed.is_empty();
        if key == "Tab" && !typing {
            return self.climb();
        }
        if matches!(key, "v" | "V") && !typing && self.maker.tool == Tool::Member {
            self.maker.standing = !self.maker.standing;
            self.maker.reset();
            return true;
        }
        if matches!(key, "m" | "M") && !typing && self.maker.tool == Tool::Relate {
            self.maker.rel = self.maker.rel.next();
            return true;
        }
        if matches!(key, "c" | "C")
            && !typing
            && !self.maker.busy()
            && let Some(of) = self.picked.and_then(|i| self.key_of(i))
        {
            self.maker.out.push(Made::Copy { of });
            return true;
        }
        match key {
            "Escape" => {
                if typing {
                    self.maker.typed.clear();
                } else if self.maker.busy() {
                    self.maker.reset();
                } else if self.maker.tool != Tool::Look {
                    self.set_tool(Tool::Look);
                } else {
                    return false;
                }
                self.maker.message = None;
                return true;
            }
            "Backspace" if typing => {
                self.maker.typed.pop();
                return true;
            }
            "Enter" if self.maker.tool != Tool::Look => {
                self.enter();
                return true;
            }
            _ => {}
        }
        if self.maker.tool == Tool::Look && !typing {
            if let Some(t) = Tool::hotkey(key) {
                self.set_tool(t);
                return true;
            }
            return false;
        }
        let mut chars = key.chars();
        let one = match (chars.next(), chars.next()) {
            (Some(c), None) => Some(c),
            _ => None,
        };
        match one {
            // Typing starts with something a length starts with; once
            // started, anything printable goes in (ft, mm, fractions).
            Some(c)
                if typing
                    || c.is_ascii_digit()
                    || matches!(c, '.' | '-' | '\'' | '"' | '\u{2032}' | '\u{2033}') =>
            {
                self.maker.typed.push(c);
                true
            }
            _ => match Tool::hotkey(key) {
                Some(t) => {
                    self.set_tool(t);
                    true
                }
                None => false,
            },
        }
    }

    /// Enter: apply the measurements box to the step (or close a sketch).
    fn enter(&mut self) {
        let text = std::mem::take(&mut self.maker.typed);
        self.maker.message = None;
        let step = std::mem::take(&mut self.maker.step);
        if text.trim().is_empty() {
            self.maker.step = match step {
                Step::Outline { base, pts }
                    if matches!(self.maker.tool, Tool::Sketch | Tool::Outline) =>
                {
                    self.close(base, pts)
                }
                Step::Outline { base, pts } if self.maker.tool == Tool::Path => {
                    self.path_done(base, pts)
                }
                s => s,
            };
            return;
        }
        if self.maker.tool == Tool::Opening {
            match lengths(&text, self.grid.system).map(|v| v.first().copied()) {
                Ok(d) => self.place_opening(d),
                Err(e) => {
                    self.maker.typed = text;
                    self.maker.message = Some(e);
                }
            }
            return;
        }
        let vals = match lengths(&text, self.grid.system) {
            Ok(v) => v,
            Err(e) => {
                self.maker.message = Some(e);
                self.maker.typed = text;
                self.maker.step = step;
                return;
            }
        };
        let hover = self.maker.hover;
        // The way the cursor points from `from`, per axis (+1 or -1).
        let sign = |from: [Length; 2], i: usize| -> i64 {
            match hover {
                Some(h) if h[i] < from[i] => -1,
                _ => 1,
            }
        };
        self.maker.step = match (self.maker.tool, step) {
            (Tool::Block, Step::Outline { base, pts }) => {
                let a = pts[0];
                let w = vals[0].abs();
                let l = vals.get(1).copied().unwrap_or(w).abs();
                let b = [
                    a[0] + Length::from_quanta(w.quanta() * sign(a, 0)),
                    a[1] + Length::from_quanta(l.quanta() * sign(a, 1)),
                ];
                self.block(base, a, b)
            }
            (Tool::Rod | Tool::Hole, Step::Outline { base, pts }) => {
                self.round(base, pts[0], vals[0].abs())
            }
            (Tool::Sketch | Tool::Path | Tool::Outline, Step::Outline { base, mut pts }) => {
                // Along the grid axis nearest the cursor's direction, so the
                // corner stays exact.
                let last = *pts.last().unwrap_or(&[Length::ZERO; 2]);
                let len = vals[0].abs();
                let (du, dv) = match hover {
                    Some(h) => (
                        (h[0] - last[0]).quanta() as f64,
                        (h[1] - last[1]).quanta() as f64,
                    ),
                    None => (1.0, 0.0),
                };
                let p = if du.abs() >= dv.abs() {
                    [last[0] + if du < 0.0 { -len } else { len }, last[1]]
                } else {
                    [last[0], last[1] + if dv < 0.0 { -len } else { len }]
                };
                if pts.len() >= 3 && p == pts[0] && self.maker.tool != Tool::Path {
                    self.close(base, pts)
                } else {
                    pts.push(p);
                    self.maker.hover = Some(p);
                    Step::Outline { base, pts }
                }
            }
            (_, Step::Height { base, outline, .. }) => self.finish(base, outline, vals[0]),
            (Tool::Member, Step::Outline { base, pts }) => {
                let a = pts[0];
                let len = vals[0].abs();
                let (du, dv) = match hover {
                    Some(h) => ((h[0] - a[0]).quanta(), (h[1] - a[1]).quanta()),
                    None => (1, 0),
                };
                let b = if du.abs() >= dv.abs() {
                    [a[0] + if du < 0 { -len } else { len }, a[1]]
                } else {
                    [a[0], a[1] + if dv < 0 { -len } else { len }]
                };
                self.member(base, a, b)
            }
            (Tool::Relate, s) => {
                self.maker.rel_offset = vals[0];
                self.maker.message = Some(format!(
                    "offset {}",
                    Format::default_for(self.grid.system).format(vals[0])
                ));
                s
            }
            (_, s) => {
                self.maker.message = Some("Click first, then type a size".into());
                s
            }
        };
    }

    /// Lines to draw over the scene for the tool's step.
    pub fn overlay(&self) -> Vec<Seg> {
        let mut out = if self.maker.tool == Tool::Opening { self.opening_lines() } else { Vec::new() };
        let mut poly = |plane: &WorkPlane, pts: &[[f64; 2]], h: f64, closed: bool, color| {
            let n = pts.len();
            let end = if closed { n } else { n.saturating_sub(1) };
            for i in 0..end {
                out.push(Seg {
                    a: on_plane(plane, pts[i], h),
                    b: on_plane(plane, pts[(i + 1) % n], h),
                    color,
                });
            }
        };
        match &self.maker.step {
            Step::Outline { base, pts } => {
                let hover = self.maker.hover.map(l2);
                let mut ps: Vec<[f64; 2]> = pts.iter().map(|p| l2(*p)).collect();
                match (self.maker.tool, hover) {
                    (Tool::Block, Some(h)) => {
                        let a = ps[0];
                        poly(
                            &base.plane,
                            &[a, [h[0], a[1]], h, [a[0], h[1]]],
                            0.0,
                            true,
                            DRAW,
                        );
                    }
                    (Tool::Rod | Tool::Hole, Some(h)) => {
                        let c = ps[0];
                        let r = (h[0] - c[0]).hypot(h[1] - c[1]);
                        let o = Outline::Circle {
                            c: pts[0],
                            d: Length::from_quanta((2.0 * r) as i64),
                        };
                        poly(&base.plane, &o.corners(), 0.0, true, DRAW);
                        poly(&base.plane, &[c, h], 0.0, false, GHOST);
                    }
                    (_, h) => {
                        poly(&base.plane, &ps, 0.0, false, DRAW);
                        if let (Some(h), Some(last)) = (h, ps.last().copied()) {
                            poly(&base.plane, &[last, h], 0.0, false, GHOST);
                        }
                        ps.clear();
                    }
                }
            }
            Step::Height {
                base,
                outline,
                depth,
            } => {
                let cs = outline.corners();
                let h = depth.quanta() as f64;
                poly(&base.plane, &cs, 0.0, true, DRAW);
                poly(&base.plane, &cs, h, true, DRAW);
                let every = if cs.len() > 8 { cs.len() / 4 } else { 1 };
                for c in cs.iter().step_by(every) {
                    out.push(Seg {
                        a: on_plane(&base.plane, *c, 0.0),
                        b: on_plane(&base.plane, *c, h),
                        color: GHOST,
                    });
                }
            }
            _ => {}
        }
        // A small cross at the snapped cursor.
        if let (Some(h), Step::Outline { base, .. }) = (self.maker.hover, &self.maker.step) {
            let at = on_plane(&base.plane, l2(h), 0.0);
            let s = self.camera.per_px_at(at).quanta() as f64 * 6.0;
            for d in [base.plane.u, base.plane.v] {
                out.push(Seg {
                    a: at - LVec3::from_q(d * s),
                    b: at + LVec3::from_q(d * s),
                    color: MARK,
                });
            }
        }
        out
    }

    /// The chip while a tool is out: what it is doing, the live sizes,
    /// and the measurements box.
    pub fn tool_chip(&self) -> Option<String> {
        let m = &self.maker;
        if m.tool == Tool::Look && m.typed.is_empty() {
            return None;
        }
        let f = Format::default_for(self.grid.system);
        let size = |a: [Length; 2], b: [Length; 2]| {
            format!(
                "{} × {}",
                f.format((b[0] - a[0]).abs()),
                f.format((b[1] - a[1]).abs())
            )
        };
        let line = match (&m.step, m.tool) {
            (Step::Idle, Tool::Block | Tool::Rod | Tool::Sketch) => {
                "click a face, or the grid".to_string()
            }
            (Step::Idle, Tool::Hole) => "click the hole's centre on a face".into(),
            (_, Tool::Opening) => self.opening_chip(),
            (Step::Idle, Tool::Path) => "click a level where the path starts".into(),
            (Step::Idle, Tool::Outline) => "click a level at the outline's first corner".into(),
            (Step::Outline { pts, .. }, Tool::Path) => match (pts.last(), m.hover) {
                (Some(l), Some(h)) => format!(
                    "{} corners · {} · type a length · click the last corner again or Enter to finish",
                    pts.len(),
                    f.format((h[0] - l[0]).abs().max((h[1] - l[1]).abs()))
                ),
                _ => "click the next corner · Enter finishes".into(),
            },
            (Step::Idle, Tool::Place) => "click the part to place".into(),
            (Step::Idle, Tool::Member) if m.standing => {
                format!("{} column · click where it stands · V: lying", m.shape)
            }
            (Step::Idle, Tool::Member) => {
                format!("{} · click where it starts · V: standing column", m.shape)
            }
            (Step::Outline { pts, .. }, Tool::Member) => match m.hover {
                Some(h) => {
                    let (du, dv) = ((h[0] - pts[0][0]).abs(), (h[1] - pts[0][1]).abs());
                    format!(
                        "{} · {} · click the end or type its length",
                        m.shape,
                        f.format(du.max(dv))
                    )
                }
                None => format!("{} · click the end or type its length", m.shape),
            },
            (Step::Idle, Tool::Relate) => format!(
                "{} · click a face of the part to relate · M changes",
                m.rel.words()
            ),
            (Step::Relating { part, .. }, _) => {
                let what = self
                    .scene
                    .as_ref()
                    .and_then(|s| s.nodes.get(*part))
                    .map(|n| n.label.clone())
                    .unwrap_or_default();
                let off = if m.rel_offset.is_zero() {
                    String::new()
                } else {
                    format!(" + {}", f.format(m.rel_offset))
                };
                format!(
                    "{what}: this face {}{off} the face you click next · M changes · type an offset · Tab: its group",
                    m.rel.words()
                )
            }
            (Step::Chosen { part }, _) => {
                let what = self
                    .scene
                    .as_ref()
                    .and_then(|s| s.nodes.get(*part))
                    .map(|n| match n.level {
                        crate::scene::Level::Part => n.label.clone(),
                        l => format!("{} ({})", n.label, format!("{l:?}").to_lowercase()),
                    })
                    .unwrap_or_default();
                format!("{what}: click where it sits · Tab: the group it is in")
            }
            (Step::Outline { pts, .. }, Tool::Block) => match m.hover {
                Some(h) => format!("{} · type width, length", size(pts[0], h)),
                None => "type width, length".into(),
            },
            (Step::Outline { pts, .. }, Tool::Rod | Tool::Hole) => match m.hover {
                Some(h) => {
                    let (c, h) = (l2(pts[0]), l2(h));
                    let d = 2.0 * (h[0] - c[0]).hypot(h[1] - c[1]);
                    format!(
                        "⌀ {} · type the diameter",
                        f.format(round_to(d, self.snap_step()))
                    )
                }
                None => "type the diameter".into(),
            },
            (Step::Outline { pts, .. }, _) => match (pts.last(), m.hover) {
                (Some(l), Some(h)) => format!(
                    "{} corners · {} · type a length, Enter closes",
                    pts.len(),
                    f.format(
                        Length::from_quanta(
                            (l2(h)[0] - l2(*l)[0]).hypot(l2(h)[1] - l2(*l)[1]) as i64
                        )
                        .round_to(self.snap_step())
                    )
                ),
                _ => format!("{} corners", pts.len()),
            },
            (Step::Height { depth, .. }, _) => {
                format!("depth {} · click or type it", f.format(*depth))
            }
            (Step::Idle, Tool::Look) => String::new(),
        };
        let mut out = format!("{} · {line}", m.tool.title());
        if let Some(msg) = &m.message {
            out.push_str(&format!("\n{msg}"));
        }
        if !m.typed.is_empty() {
            out.push_str(&format!("\n› {}▏", m.typed));
        }
        Some(out)
    }
}

/// Plane axes as the host reads them.
pub fn plane_axes(p: &DrawPlane) -> (DVec3, DVec3, DVec3) {
    let u = DVec3::from_array(p.u);
    let v = DVec3::from_array(p.v);
    (u, v, u.cross(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::{Button, Mods};
    use crate::scene::{Level, Node, Piece, Prim, Scene, Tone, at};
    use ses_units::System;

    fn controls() -> Controls {
        Controls::new((1000.0, 800.0), System::Imperial)
    }

    fn click(c: &mut Controls, px: (f64, f64)) {
        c.pointer_down(px, Button::Left, Mods::default());
        c.pointer_up(px);
    }

    fn typed(c: &mut Controls, text: &str) {
        for ch in text.chars() {
            assert!(c.key(&ch.to_string()), "{ch}");
        }
        c.key("Enter");
    }

    /// The pixel of a point on the default plane (z = 0).
    fn px(c: &Controls, x: Length, y: Length) -> (f64, f64) {
        c.camera.project(LVec3::new(x, y, Length::ZERO)).unwrap()
    }

    #[test]
    fn a_block_from_typed_sizes_is_exact() {
        let mut c = controls();
        assert!(c.key("b"));
        assert_eq!(c.maker.tool, Tool::Block);
        {
            let at = px(&c, Length::ZERO, Length::ZERO);
            click(&mut c, at);
        }
        // Point the cursor up and right, then type the sizes.
        c.pointer_move(px(&c, Length::feet(1), Length::feet(1)));
        typed(&mut c, "2', 3'-6");
        assert!(c.tool_chip().unwrap().contains("depth"));
        typed(&mut c, "1 1/2");
        let made = c.take_made();
        assert_eq!(made.len(), 1);
        let Made::Solid {
            on, outline, depth, ..
        } = &made[0]
        else {
            panic!("{made:?}")
        };
        assert_eq!(*on, None);
        assert_eq!(*depth, Length::inch_fraction(3, 2));
        let Outline::Rect { a, b } = outline else {
            panic!()
        };
        assert_eq!(b[0] - a[0], Length::feet(2));
        assert_eq!(b[1] - a[1], Length::ft_in(3, 6, 0, 1));
        // The tool stays out for the next one.
        assert_eq!(c.maker.tool, Tool::Block);
        assert!(!c.maker.busy());
    }

    #[test]
    fn typing_points_the_way_of_the_cursor() {
        let mut c = controls();
        c.key("b");
        {
            let at = px(&c, Length::ZERO, Length::ZERO);
            click(&mut c, at);
        }
        c.pointer_move(px(&c, -Length::feet(1), -Length::feet(1)));
        typed(&mut c, "2'");
        let Step::Height { outline, .. } = &c.maker.step else {
            panic!()
        };
        let Outline::Rect { a, b } = outline else {
            panic!()
        };
        assert_eq!(b[0] - a[0], -Length::feet(2));
        assert_eq!(b[1] - a[1], -Length::feet(2));
    }

    #[test]
    fn a_sketch_closes_on_its_first_corner_and_takes_a_depth() {
        let mut c = controls();
        c.key("s");
        {
            let at = px(&c, Length::ZERO, Length::ZERO);
            click(&mut c, at);
        }
        c.pointer_move(px(&c, Length::feet(3), Length::inches(1)));
        typed(&mut c, "4'");
        c.pointer_move(px(&c, Length::feet(4), Length::feet(2)));
        typed(&mut c, "6");
        c.pointer_move(px(&c, Length::feet(2), Length::feet(1)));
        typed(&mut c, "3'");
        // Back to the start closes it.
        {
            let at = px(&c, Length::ZERO, Length::ZERO);
            click(&mut c, at);
        }
        assert!(c.maker.busy());
        typed(&mut c, "3/8");
        let made = c.take_made();
        let Made::Solid { outline, depth, .. } = &made[0] else {
            panic!()
        };
        assert_eq!(*depth, Length::inch_fraction(3, 8));
        let Outline::Poly { pts } = outline else {
            panic!("{outline:?}")
        };
        assert_eq!(pts.len(), 4);
        assert_eq!(pts[1], [Length::feet(4), Length::ZERO]);
        assert_eq!(pts[2], [Length::feet(4), Length::inches(6)]);
        assert_eq!(pts[3], [Length::feet(1), Length::inches(6)]);
    }

    #[test]
    fn a_path_runs_square_and_finishes_on_its_last_corner() {
        let mut c = controls();
        c.set_tool(Tool::Path);
        {
            let at = px(&c, Length::ZERO, Length::ZERO);
            click(&mut c, at);
        }
        // A click a little off square lands square to the last corner.
        {
            let at = px(&c, Length::feet(24), Length::inches(5));
            click(&mut c, at);
        }
        c.pointer_move(px(&c, Length::feet(24), Length::feet(3)));
        typed(&mut c, "16'");
        // Clicking the last corner again finishes it.
        {
            let at = px(&c, Length::feet(24), Length::feet(16));
            click(&mut c, at);
        }
        let made = c.take_made();
        let Made::Path { pts, .. } = &made[0] else {
            panic!("{made:?}")
        };
        assert_eq!(
            pts,
            &vec![
                [Length::ZERO, Length::ZERO],
                [Length::feet(24), Length::ZERO],
                [Length::feet(24), Length::feet(16)],
            ]
        );
        assert!(!c.maker.busy());
    }

    #[test]
    fn the_draft_line_and_point_modes_finish_by_themselves() {
        let mut c = controls();
        assert!(c.set_tool_named("line"));
        for at in [(Length::ZERO, Length::ZERO), (Length::feet(16), Length::ZERO)] {
            let p = px(&c, at.0, at.1);
            click(&mut c, p);
        }
        let made = c.take_made();
        let Made::Path { pts, .. } = &made[0] else { panic!("{made:?}") };
        assert_eq!(pts, &vec![[Length::ZERO, Length::ZERO], [Length::feet(16), Length::ZERO]], "a beam's line: two clicks");
        assert!(!c.maker.busy());
        assert!(c.set_tool_named("point"));
        let p = px(&c, Length::feet(8), Length::feet(2));
        click(&mut c, p);
        let made = c.take_made();
        let Made::Path { pts, .. } = &made[0] else { panic!("{made:?}") };
        assert_eq!(pts, &vec![[Length::feet(8), Length::feet(2)]], "a column: one click");
        assert!(c.set_tool_named("path") && c.maker.path_max.is_none());
        assert!(!c.set_tool_named("nothing"));
    }

    #[test]
    fn a_second_click_on_the_last_corner_finishes_a_path_far_off() {
        // In perspective, far from the eye, a pixel is a long way: the
        // corner a click made (squared up) is not under the cursor, and a
        // second click there must still finish the path.
        let mut c = controls();
        c.set_tool(Tool::Path);
        for at in [(400.0, 450.0), (650.0, 452.0), (655.0, 330.0), (655.0, 330.0)] {
            c.pointer_move(at);
            click(&mut c, at);
        }
        let made = c.take_made();
        let Made::Path { pts, .. } = &made[0] else {
            panic!("{made:?}")
        };
        assert_eq!(pts.len(), 3);
        assert!(!c.maker.busy());
    }

    #[test]
    fn an_outline_closes_without_a_depth() {
        let mut c = controls();
        c.set_tool(Tool::Outline);
        for (x, y) in [(0, 0), (24, 0), (24, 16), (0, 16), (0, 0)] {
            let at = px(&c, Length::feet(x), Length::feet(y));
            click(&mut c, at);
        }
        let made = c.take_made();
        let Made::Outline { pts, .. } = &made[0] else {
            panic!("{made:?}")
        };
        assert_eq!(pts.len(), 4);
        assert_eq!(pts[2], [Length::feet(24), Length::feet(16)]);
    }

    #[test]
    fn escape_backs_out_one_thing_at_a_time() {
        let mut c = controls();
        c.key("r");
        {
            let at = px(&c, Length::ZERO, Length::ZERO);
            click(&mut c, at);
        }
        c.key("2");
        assert_eq!(c.maker.typed, "2");
        c.key("Escape");
        assert!(c.maker.typed.is_empty() && c.maker.busy());
        c.key("Escape");
        assert!(!c.maker.busy());
        assert_eq!(c.maker.tool, Tool::Rod);
        c.key("Escape");
        assert_eq!(c.maker.tool, Tool::Look);
        // Hotkeys of the view still work when nothing is typed.
        assert!(c.key("g"));
        assert!(!c.grid.on);
    }

    #[test]
    fn a_bad_length_stays_in_the_box_with_a_note() {
        let mut c = controls();
        c.key("b");
        {
            let at = px(&c, Length::ZERO, Length::ZERO);
            click(&mut c, at);
        }
        typed(&mut c, "2'x");
        assert_eq!(c.maker.typed, "2'x");
        assert!(c.tool_chip().unwrap().contains("2'x"));
    }

    fn block(key: &str, x: i64) -> Node {
        Node {
            key: key.into(),
            label: key.into(),
            level: Level::Part,
            tone: Tone::Steel,
            parent: None,
            frame: at(LVec3::new(Length::feet(x), Length::ZERO, Length::ZERO)),
            pieces: vec![Piece::add(
                Prim::Box {
                    half: [Length::feet(1), Length::feet(1), Length::feet(1)],
                },
                at(LVec3::new(
                    Length::feet(1),
                    Length::feet(1),
                    Length::feet(1),
                )),
            )],
        }
    }

    #[test]
    fn drawing_on_a_face_names_the_part_and_place_relates_two() {
        let mut c = controls();
        c.set_scene(Scene {
            open_px: Vec::new(),
            name: "s".into(),
            up: [0.0, 0.0, 1.0],
            nodes: vec![block("P1", 0), block("P2", 5)],
            notes: vec![],
            ..Default::default()
        });
        // A rod on top of P1.
        c.key("r");
        let top = LVec3::new(Length::feet(1), Length::feet(1), Length::feet(2));
        {
            let at = c.camera.project(top).unwrap();
            click(&mut c, at);
        }
        typed(&mut c, "2");
        typed(&mut c, "1'");
        let made = c.take_made();
        let Made::Solid {
            on, plane, outline, ..
        } = &made[0]
        else {
            panic!()
        };
        assert_eq!(on.as_deref(), Some("P1"));
        assert_eq!(plane.zero.z, Length::feet(2));
        let Outline::Circle { d, .. } = outline else {
            panic!()
        };
        assert_eq!(*d, Length::inches(2));

        // P2 sits on P1's top.
        c.key("Escape");
        c.key("p");
        let p2 = LVec3::new(Length::feet(6), Length::feet(1), Length::feet(2));
        {
            let at = c.camera.project(p2).unwrap();
            click(&mut c, at);
        }
        {
            let at = c.camera.project(top).unwrap();
            click(&mut c, at);
        }
        let made = c.take_made();
        let Made::SitOn { part, on, .. } = &made[0] else {
            panic!("{made:?}")
        };
        assert_eq!((part.as_str(), on.as_str()), ("P2", "P1"));
    }

    #[test]
    fn tab_climbs_from_a_part_to_its_groups_and_place_moves_the_group() {
        let mut c = controls();
        let group = |key: &str, level: Level, parent: Option<u32>| Node {
            key: key.into(),
            label: key.into(),
            level,
            tone: Tone::Other,
            parent,
            frame: crate::Frame::IDENTITY,
            pieces: vec![],
        };
        let mut p2 = block("P2", 5);
        p2.parent = Some(1);
        c.set_scene(Scene {
            open_px: Vec::new(),
            name: "s".into(),
            up: [0.0, 0.0, 1.0],
            nodes: vec![
                group("A1", Level::Assembly, None),
                group("E1", Level::Element, Some(0)),
                block("P1", 0),
                p2,
            ],
            notes: vec![],
            ..Default::default()
        });
        // Nothing picked: Tab is not ours.
        assert!(!c.key("Tab"));
        c.key("p");
        let p2_top = LVec3::new(Length::feet(6), Length::feet(1), Length::feet(2));
        {
            let at = c.camera.project(p2_top).unwrap();
            click(&mut c, at);
        }
        assert_eq!(c.picked, Some(3));
        assert!(c.key("Tab"));
        assert_eq!(c.picked, Some(1));
        assert!(c.tool_chip().unwrap().contains("E1 (element)"));
        c.key("Tab");
        assert_eq!(c.picked, Some(0));
        c.key("Tab");
        assert_eq!(c.picked, Some(3), "back to the part");
        c.key("Tab");
        // C copies what is picked.
        c.key("Escape");
        assert!(c.key("c"));
        assert_eq!(c.take_made(), vec![Made::Copy { of: "E1".into() }]);
        {
            let at = c.camera.project(p2_top).unwrap();
            click(&mut c, at);
        }
        c.key("Tab");
        // The element moves: onto P1's top.
        let p1_top = LVec3::new(Length::feet(1), Length::feet(1), Length::feet(2));
        {
            let at = c.camera.project(p1_top).unwrap();
            click(&mut c, at);
        }
        let made = c.take_made();
        let Made::SitOn { part, on, .. } = &made[0] else {
            panic!("{made:?}")
        };
        assert_eq!((part.as_str(), on.as_str()), ("E1", "P1"));
    }

    #[test]
    fn the_relate_tool_proposes_a_face_to_a_face() {
        let mut c = controls();
        c.set_scene(Scene {
            open_px: Vec::new(),
            name: "s".into(),
            up: [0.0, 0.0, 1.0],
            nodes: vec![block("P1", 0), block("P2", 5)],
            notes: vec![],
            ..Default::default()
        });
        assert!(c.key("a"));
        assert_eq!(c.maker.tool, Tool::Relate);
        assert!(c.key("m"));
        assert_eq!(c.maker.rel, RelMode::UpTo);
        let p2 = LVec3::new(Length::feet(6), Length::feet(1), Length::feet(2));
        let p1 = LVec3::new(Length::feet(1), Length::feet(1), Length::feet(2));
        {
            let at = c.camera.project(p2).unwrap();
            click(&mut c, at);
        }
        assert!(c.tool_chip().unwrap().contains("runs up to"));
        typed(&mut c, "3");
        {
            let at = c.camera.project(p1).unwrap();
            click(&mut c, at);
        }
        let made = c.take_made();
        let Made::Relate {
            part,
            to,
            mode,
            offset,
            own,
            ..
        } = &made[0]
        else {
            panic!("{made:?}")
        };
        assert_eq!((part.as_str(), to.as_str()), ("P2", "P1"));
        assert_eq!(*mode, RelMode::UpTo);
        assert_eq!(*offset, Length::inches(3));
        assert_eq!(own.zero.z, Length::feet(2));
    }

    #[test]
    fn the_member_tool_lies_or_stands() {
        let mut c = controls();
        assert!(c.key("w"));
        assert_eq!(c.maker.tool, Tool::Member);
        assert_eq!(c.maker.shape, "W12x26");
        c.maker.shape = "2x10".into();
        let a = px(&c, Length::feet(1), Length::feet(1));
        click(&mut c, a);
        // Typed: 6' the way the cursor points (+x here, slightly off).
        c.tool_move(px(&c, Length::feet(4), Length::inches(13)));
        typed(&mut c, "6'");
        let made = c.take_made();
        let Made::Member {
            a,
            b,
            height,
            shape,
            ..
        } = &made[0]
        else {
            panic!("{made:?}")
        };
        assert_eq!(shape, "2x10");
        assert_eq!(*a, [Length::feet(1), Length::feet(1)]);
        assert_eq!(*b, [Length::feet(7), Length::feet(1)]);
        assert!(height.is_zero());
        // V: a standing column, its height typed.
        assert!(c.key("v"));
        assert!(c.tool_chip().unwrap().contains("column"));
        let p = px(&c, Length::feet(2), Length::feet(2));
        click(&mut c, p);
        typed(&mut c, "9'");
        let made = c.take_made();
        let Made::Member { a, b, height, .. } = &made[0] else {
            panic!("{made:?}")
        };
        assert_eq!((a, b, *height), (b, a, Length::feet(9)));
        assert_eq!(*a, [Length::feet(2), Length::feet(2)]);
    }

    #[test]
    fn the_overlay_draws_the_rubber_band() {
        let mut c = controls();
        c.key("b");
        {
            let at = px(&c, Length::ZERO, Length::ZERO);
            click(&mut c, at);
        }
        c.pointer_move(px(&c, Length::feet(2), Length::feet(2)));
        // Four sides and the snap cross.
        assert_eq!(c.overlay().len(), 6);
    }
}
