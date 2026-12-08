//! Designs: parts, elements, assemblies and systems made from scratch in
//! the drafting window (ADR 0027, ADR 0028).
//!
//! A design is a piece of work: parts, the groups they are gathered into
//! (elements, then assemblies, then systems, one tree), and the
//! relationships that place them. It starts empty. The window's tools draw
//! a block, a rod or a profile on a face (or on the bare grid for the first
//! part) and [`Design::apply`] turns that into a part and a relationship.
//! A group is placed the way a part is: its base part (the one part in it
//! related to something outside it) takes the relationship and the rest
//! follow. Copies are new records; a repeat is one record drawn many
//! times.
//!
//! What is stored, and what never is:
//!
//! * A part's **body** is in its own frame: a block's three sizes, a rod's
//!   diameter and length, a profile's corners and depth, and round holes
//!   through it. Every size is a boundary function: a length as typed
//!   (`3'-4 1/2"`, `250mm`), or a formula over the design's named values
//!   (`plate_t * 2 + 1/8`, inches, see [`crate::expr`]).
//! * A part's **place** is one relationship to a face of another part:
//!   which face, how far along it (`at`), how far off it (`gap`), turned by
//!   quarter turns, and whether it grows out of the face or into it
//!   (`flip`). That is all. No part stores where it is.
//! * The first part with no relationship is where the design starts. With
//!   no origin anywhere, it is simply the part everything else is related
//!   to; the window's camera works out from there.
//!
//! [`Design::solve`] works out each part's pose in exact integers (quarter
//! turns only, so nothing drifts) and flags what it cannot place.

use std::collections::{BTreeMap, BTreeSet};

use glam::{DMat3, DQuat, DVec3};
use serde::{Deserialize, Serialize};
use ses_units::{Length, System, exact};
use ses_view::make::{DrawPlane, Made, Outline, plane_axes};
use ses_view::scene::{Level as SceneLevel, Node, Piece, Prim, Scene, Tone};
use ses_view::{Frame, LVec3};

use crate::expr;

#[cfg(test)]
mod tests;

/// A named length the parts' formulas can use ("plate_t").
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Value {
    pub name: String,
    pub formula: String,
}

/// How big a group is: elements hold parts, assemblies hold elements
/// (and parts), systems hold assemblies (aj 2026-12-08).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[serde(rename_all = "snake_case")]
pub enum GroupLevel {
    #[default]
    Element,
    Assembly,
    System,
}

impl GroupLevel {
    pub const ALL: [GroupLevel; 3] = [
        GroupLevel::Element,
        GroupLevel::Assembly,
        GroupLevel::System,
    ];

    pub fn name(self) -> &'static str {
        match self {
            GroupLevel::Element => "element",
            GroupLevel::Assembly => "assembly",
            GroupLevel::System => "system",
        }
    }

    pub fn from_name(s: &str) -> Option<GroupLevel> {
        GroupLevel::ALL.into_iter().find(|l| l.name() == s)
    }

    /// "E", "A", "S": the start of its ids.
    pub fn prefix(self) -> &'static str {
        match self {
            GroupLevel::Element => "E",
            GroupLevel::Assembly => "A",
            GroupLevel::System => "S",
        }
    }

    fn scene(self) -> SceneLevel {
        match self {
            GroupLevel::Element => SceneLevel::Element,
            GroupLevel::Assembly => SceneLevel::Assembly,
            GroupLevel::System => SceneLevel::System,
        }
    }
}

/// One of a part's own axes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    #[default]
    X,
    Y,
    Z,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

    pub fn name(self) -> &'static str {
        match self {
            Axis::X => "x",
            Axis::Y => "y",
            Axis::Z => "z",
        }
    }

    pub fn from_name(s: &str) -> Option<Axis> {
        Axis::ALL.into_iter().find(|a| a.name() == s)
    }
}

/// A pattern: one record, many copies (joists at 16" o.c., bolts at 3").
/// `count` includes the original; the copies step `spacing` along one of
/// the axes of the part (or the group's base part).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Repeat {
    pub count: u32,
    pub spacing: String,
    #[serde(default)]
    pub along: Axis,
}

/// Parts that act as one, at a level: an element (a beam of flanges and a
/// web, a lug with its cheek plates), an assembly (a floor, a spreader
/// bar), a system (the floor system, the lifting device).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Group {
    pub id: String,
    pub name: String,
    /// What it is: beam, post, lug, floor ... Free text.
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub level: GroupLevel,
    /// The bigger group it belongs to.
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub repeat: Option<Repeat>,
}

/// Before groups had levels every group was an element.
pub type Element = Group;

/// A side of a part's box, in its own frame: bottom and top are -z and
/// +z, left and right -x and +x, front and back -y and +y.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Face {
    Bottom,
    Top,
    Left,
    Right,
    Front,
    Back,
}

impl Face {
    pub const ALL: [Face; 6] = [
        Face::Bottom,
        Face::Top,
        Face::Left,
        Face::Right,
        Face::Front,
        Face::Back,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Face::Bottom => "bottom",
            Face::Top => "top",
            Face::Left => "left",
            Face::Right => "right",
            Face::Front => "front",
            Face::Back => "back",
        }
    }

    pub fn from_name(s: &str) -> Option<Face> {
        Face::ALL.into_iter().find(|f| f.name() == s)
    }
}

/// What a part is, in its own frame, sizes as boundary functions.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Body {
    /// From its corner along +x, +y, +z.
    Block { x: String, y: String, z: String },
    /// Along +z, its axis at (d/2, d/2).
    Rod { d: String, length: String },
    /// Corners in the xy plane, pulled `depth` along +z.
    Profile {
        outer: Vec<[String; 2]>,
        depth: String,
    },
}

/// A round hole through a block or profile, along its z.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Hole {
    pub at: [String; 2],
    pub d: String,
}

/// Who made a relationship.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Drawn in the window.
    #[default]
    Drawn,
    /// Typed in the side panel.
    Typed,
    /// Proposed by an assistant.
    Ai,
}

/// The one relationship that places a part: it sits on `face` of `on`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Place {
    /// The part it is related to.
    pub on: String,
    pub face: Face,
    /// Its own corner, along the face's two directions from the face's
    /// corner. A face's directions are the part's own axes in it (x then
    /// y, or y then z, or x then z).
    pub at: [String; 2],
    /// Off the face, along its outward direction (0 = touching).
    #[serde(default)]
    pub gap: String,
    /// Quarter turns about the face's normal.
    #[serde(default)]
    pub turn: u8,
    /// Grows into the face's side instead of out of it.
    #[serde(default)]
    pub flip: bool,
    /// Nobody (and no assistant) may change it without unlocking.
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub source: Source,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Part {
    /// "P1": unique in the design, no spaces.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub role: String,
    /// "steel", "wood", "concrete", or a grade ("A36", "SPF #2").
    #[serde(default)]
    pub material: String,
    /// The group it belongs to (usually an element).
    #[serde(default, alias = "element")]
    pub group: Option<String>,
    pub body: Body,
    #[serde(default)]
    pub holes: Vec<Hole>,
    /// None for the part the design starts from.
    #[serde(default)]
    pub place: Option<Place>,
    #[serde(default)]
    pub repeat: Option<Repeat>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Design {
    pub name: String,
    /// What a bare number means.
    #[serde(default = "imperial")]
    pub units: System,
    #[serde(default)]
    pub values: Vec<Value>,
    /// Elements, assemblies and systems.
    #[serde(default, alias = "elements")]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub parts: Vec<Part>,
}

fn imperial() -> System {
    System::Imperial
}

impl Default for Design {
    fn default() -> Self {
        Design {
            name: String::new(),
            units: System::Imperial,
            values: Vec::new(),
            groups: Vec::new(),
            parts: Vec::new(),
        }
    }
}

// --- exact integer frames ---------------------------------------------------

/// Integer vector in quanta.
pub type I3 = [i64; 3];
/// Columns: where the part's own x, y and z point. Signed unit axes only.
pub type M3 = [I3; 3];

const ID: M3 = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];

fn add(a: I3, b: I3) -> I3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: I3, b: I3) -> I3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: I3, s: i64) -> I3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: I3, b: I3) -> i64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: I3, b: I3) -> I3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn mv(m: M3, v: I3) -> I3 {
    add(add(scale(m[0], v[0]), scale(m[1], v[1])), scale(m[2], v[2]))
}
fn mm(a: M3, b: M3) -> M3 {
    [mv(a, b[0]), mv(a, b[1]), mv(a, b[2])]
}
fn transpose(m: M3) -> M3 {
    [
        [m[0][0], m[1][0], m[2][0]],
        [m[0][1], m[1][1], m[2][1]],
        [m[0][2], m[1][2], m[2][2]],
    ]
}
/// `v` turned a quarter turn `k` times about the unit axis `z`.
fn quarter(v: I3, z: I3, k: u8) -> I3 {
    let mut v = v;
    for _ in 0..(k % 4) {
        v = cross(z, v);
    }
    v
}

/// Where a part is, relative to the part the design starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pose {
    pub rot: M3,
    pub pos: I3,
}

impl Pose {
    pub const START: Pose = Pose {
        rot: ID,
        pos: [0; 3],
    };

    /// A point in the part's frame, in the design's.
    pub fn apply(&self, p: I3) -> I3 {
        add(self.pos, mv(self.rot, p))
    }

    /// A point in the design's frame, in the part's.
    pub fn local(&self, p: I3) -> I3 {
        mv(transpose(self.rot), sub(p, self.pos))
    }

    pub fn frame(&self) -> Frame {
        let c = |v: I3| DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64);
        let m = DMat3::from_cols(c(self.rot[0]), c(self.rot[1]), c(self.rot[2]));
        let l = |q: i64| Length::from_quanta(q);
        Frame::new(
            DQuat::from_mat3(&m).normalize(),
            LVec3::new(l(self.pos[0]), l(self.pos[1]), l(self.pos[2])),
        )
    }
}

/// A face of a sized part, in its own frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceFrame {
    pub corner: I3,
    pub u: I3,
    pub v: I3,
    /// Outward.
    pub n: I3,
}

// --- sizes ------------------------------------------------------------------

/// A body with its sizes worked out.
#[derive(Clone, Debug, PartialEq)]
pub enum Sized {
    Block([Length; 3]),
    Rod {
        d: Length,
        length: Length,
    },
    Profile {
        outer: Vec<[Length; 2]>,
        depth: Length,
    },
}

/// A part's worked-out body, holes and box.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub body: Sized,
    pub holes: Vec<([Length; 2], Length)>,
    pub lo: I3,
    pub hi: I3,
}

impl Shape {
    pub fn face(&self, f: Face) -> FaceFrame {
        let (lo, hi) = (self.lo, self.hi);
        let (x, y, z) = ([1, 0, 0], [0, 1, 0], [0, 0, 1]);
        let neg = |v: I3| scale(v, -1);
        match f {
            Face::Bottom => FaceFrame {
                corner: lo,
                u: x,
                v: y,
                n: neg(z),
            },
            Face::Top => FaceFrame {
                corner: [lo[0], lo[1], hi[2]],
                u: x,
                v: y,
                n: z,
            },
            Face::Left => FaceFrame {
                corner: lo,
                u: y,
                v: z,
                n: neg(x),
            },
            Face::Right => FaceFrame {
                corner: [hi[0], lo[1], lo[2]],
                u: y,
                v: z,
                n: x,
            },
            Face::Front => FaceFrame {
                corner: lo,
                u: x,
                v: z,
                n: neg(y),
            },
            Face::Back => FaceFrame {
                corner: [lo[0], hi[1], lo[2]],
                u: x,
                v: z,
                n: y,
            },
        }
    }

    /// The scene pieces: the field the window draws and picks.
    pub fn pieces(&self) -> Vec<Piece> {
        let at = |x: Length, y: Length, z: Length| ses_view::scene::at(LVec3::new(x, y, z));
        let half = |l: Length| Length::from_quanta(l.quanta() / 2);
        match &self.body {
            Sized::Block(s) if self.holes.is_empty() => vec![Piece::add(
                Prim::Box {
                    half: [half(s[0]), half(s[1]), half(s[2])],
                },
                at(half(s[0]), half(s[1]), half(s[2])),
            )],
            Sized::Block(s) => vec![Piece::add(
                Prim::Extrusion {
                    outer: vec![
                        [Length::ZERO, Length::ZERO],
                        [s[0], Length::ZERO],
                        [s[0], s[1]],
                        [Length::ZERO, s[1]],
                    ],
                    holes: self.hole_list(),
                    depth: s[2],
                },
                Frame::IDENTITY,
            )],
            Sized::Rod { d, length } => vec![Piece::add(
                Prim::Cylinder {
                    r: half(*d),
                    h: *length,
                },
                at(half(*d), half(*d), Length::ZERO),
            )],
            Sized::Profile { outer, depth } => vec![Piece::add(
                Prim::Extrusion {
                    outer: outer.clone(),
                    holes: self.hole_list(),
                    depth: *depth,
                },
                Frame::IDENTITY,
            )],
        }
    }

    fn hole_list(&self) -> Vec<([Length; 2], Length)> {
        self.holes
            .iter()
            .map(|(c, d)| (*c, Length::from_quanta(d.quanta() / 2)))
            .collect()
    }
}

/// Something [`Design::solve`] could not do exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flag {
    pub part: String,
    pub message: String,
}

/// A design worked out: every part's shape and pose, and the flags.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solved {
    pub shapes: Vec<Shape>,
    pub poses: Vec<Pose>,
    /// Per part, where its repeats are drawn, in its own frame (the
    /// original at zero is not listed).
    pub copies: Vec<Vec<I3>>,
    pub flags: Vec<Flag>,
}

/// No part is drawn more often than this (a typo in a count should not
/// stall the window).
pub const MAX_COPIES: usize = 2000;

impl Design {
    pub fn part(&self, id: &str) -> Option<usize> {
        self.parts.iter().position(|p| p.id == id)
    }

    /// The named values, worked out in inches (formulas may use earlier
    /// values).
    fn env(&self, flags: &mut Vec<Flag>) -> expr::Env {
        let mut env = expr::Env::new();
        for v in &self.values {
            match self.length_in(&v.formula, &env) {
                Ok(l) => {
                    env.insert(v.name.clone(), l.to_in_f64());
                }
                Err(e) => flags.push(Flag {
                    part: v.name.clone(),
                    message: format!("value {}: {e}", v.name),
                }),
            }
        }
        env
    }

    /// A boundary function: a length as typed, or a formula in inches.
    /// Empty is zero.
    fn length_in(&self, text: &str, env: &expr::Env) -> Result<Length, String> {
        let t = text.trim();
        if t.is_empty() {
            return Ok(Length::ZERO);
        }
        if let Ok(l) = ses_units::parse(t, self.units) {
            return Ok(l);
        }
        expr::eval(t, env).map(Length::from_in_f64)
    }

    /// One part's shape.
    pub fn shape(&self, p: &Part, env: &expr::Env) -> Result<Shape, String> {
        let len = |s: &str| self.length_in(s, env).map_err(|e| format!("\"{s}\": {e}"));
        let pos = |s: &str| -> Result<Length, String> {
            let l = len(s)?;
            if l.quanta() <= 0 {
                return Err(format!("\"{s}\" must be more than zero"));
            }
            Ok(l)
        };
        let q = |l: Length| l.quanta();
        let (body, lo, hi) = match &p.body {
            Body::Block { x, y, z } => {
                let s = [pos(x)?, pos(y)?, pos(z)?];
                (Sized::Block(s), [0; 3], s.map(q))
            }
            Body::Rod { d, length } => {
                let (d, l) = (pos(d)?, pos(length)?);
                (Sized::Rod { d, length: l }, [0; 3], [q(d), q(d), q(l)])
            }
            Body::Profile { outer, depth } => {
                if outer.len() < 3 {
                    return Err("a profile needs three corners or more".into());
                }
                let outer: Vec<[Length; 2]> = outer
                    .iter()
                    .map(|[x, y]| Ok([len(x)?, len(y)?]))
                    .collect::<Result<_, String>>()?;
                let depth = pos(depth)?;
                let lo = [
                    outer.iter().map(|c| q(c[0])).min().unwrap_or(0),
                    outer.iter().map(|c| q(c[1])).min().unwrap_or(0),
                    0,
                ];
                let hi = [
                    outer.iter().map(|c| q(c[0])).max().unwrap_or(0),
                    outer.iter().map(|c| q(c[1])).max().unwrap_or(0),
                    q(depth),
                ];
                (Sized::Profile { outer, depth }, lo, hi)
            }
        };
        let mut holes = Vec::new();
        for h in &p.holes {
            if matches!(body, Sized::Rod { .. }) {
                return Err("holes go through blocks and profiles (not rods yet)".into());
            }
            holes.push(([len(&h.at[0])?, len(&h.at[1])?], pos(&h.d)?));
        }
        Ok(Shape {
            body,
            holes,
            lo,
            hi,
        })
    }

    /// Work out every part's shape and pose.
    pub fn solve(&self) -> Solved {
        let mut flags = Vec::new();
        let env = self.env(&mut flags);
        let fallback = Shape {
            body: Sized::Block([Length::inches(1); 3]),
            holes: vec![],
            lo: [0; 3],
            hi: [Length::inches(1).quanta(); 3],
        };
        let shapes: Vec<Shape> = self
            .parts
            .iter()
            .map(|p| {
                self.shape(p, &env).unwrap_or_else(|e| {
                    flags.push(Flag {
                        part: p.id.clone(),
                        message: format!("{}: {e}; drawn as a 1\" cube", p.id),
                    });
                    fallback.clone()
                })
            })
            .collect();
        let n = self.parts.len();
        let mut poses: Vec<Option<Pose>> = vec![None; n];
        // The parts with no relationship: the first is where the design
        // starts; any others sit there too, flagged.
        let mut started = false;
        for (i, p) in self.parts.iter().enumerate() {
            if p.place.is_none() {
                if started {
                    flags.push(Flag {
                        part: p.id.clone(),
                        message: format!(
                            "{} is not related to any part yet; it is drawn where the design starts",
                            p.id
                        ),
                    });
                }
                started = true;
                poses[i] = Some(Pose::START);
            }
        }
        loop {
            let mut moved = false;
            for i in 0..n {
                if poses[i].is_some() {
                    continue;
                }
                let Some(pl) = &self.parts[i].place else {
                    continue;
                };
                let Some(t) = self.part(&pl.on) else { continue };
                let Some(tp) = poses[t] else { continue };
                match self.pose_on(pl, &tp, &shapes[t], &shapes[i], &env) {
                    Ok(p) => poses[i] = Some(p),
                    Err(e) => {
                        flags.push(Flag {
                            part: self.parts[i].id.clone(),
                            message: format!("{}: {e}", self.parts[i].id),
                        });
                        poses[i] = Some(tp);
                    }
                }
                moved = true;
            }
            if !moved {
                break;
            }
        }
        let poses = poses
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                p.unwrap_or_else(|| {
                    let part = &self.parts[i];
                    let on = part.place.as_ref().map(|p| p.on.as_str()).unwrap_or("");
                    flags.push(Flag {
                        part: part.id.clone(),
                        message: if self.part(on).is_none() {
                            format!("{} sits on {on}, which is not in this design", part.id)
                        } else {
                            format!(
                                "{} cannot be placed: its relationships go round in a circle",
                                part.id
                            )
                        },
                    });
                    Pose::START
                })
            })
            .collect();
        let mut solved = Solved {
            shapes,
            poses,
            copies: Vec::new(),
            flags,
        };
        let mut flags = std::mem::take(&mut solved.flags);
        solved.copies = self.copies(&solved, &env, &mut flags);
        solved.flags = flags;
        solved
    }

    /// One repeat's steps, in the design's frame along `dir`, or in the
    /// part's own frame when `dir` is None.
    fn steps(
        &self,
        r: &Repeat,
        rot: Option<M3>,
        env: &expr::Env,
        who: &str,
        flags: &mut Vec<Flag>,
    ) -> Vec<I3> {
        if r.count <= 1 {
            return vec![[0; 3]];
        }
        let sp = match self.length_in(&r.spacing, env) {
            Ok(l) => l.quanta(),
            Err(e) => {
                flags.push(Flag {
                    part: who.to_string(),
                    message: format!("{who}: repeat spacing \"{}\": {e}", r.spacing),
                });
                return vec![[0; 3]];
            }
        };
        let axis = match r.along {
            Axis::X => [1, 0, 0],
            Axis::Y => [0, 1, 0],
            Axis::Z => [0, 0, 1],
        };
        let dir = rot.map(|m| mv(m, axis)).unwrap_or(axis);
        let n = (r.count as usize).min(MAX_COPIES);
        (0..n as i64).map(|k| scale(dir, sp * k)).collect()
    }

    /// Where each part's repeats are drawn: its own repeat, times the
    /// repeats of every group it is in (a joist repeated in a floor that
    /// is repeated per storey is a grid).
    fn copies(&self, solved: &Solved, env: &expr::Env, flags: &mut Vec<Flag>) -> Vec<Vec<I3>> {
        // Each group's steps in the design's frame, along its base part's
        // axes.
        let mut group_steps: BTreeMap<&str, Vec<I3>> = BTreeMap::new();
        for g in &self.groups {
            let Some(r) = &g.repeat else { continue };
            let rot = self.base_part(&g.id).ok().map(|b| solved.poses[b].rot);
            group_steps.insert(&g.id, self.steps(r, rot, env, &g.id, flags));
        }
        self.parts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let pose = solved.poses[i];
                // In the design's frame first.
                let mut all: Vec<I3> = vec![[0; 3]];
                for g in self.ancestors(&p.id) {
                    if let Some(st) = group_steps.get(g.as_str()) {
                        all = all
                            .iter()
                            .flat_map(|a| st.iter().map(move |b| add(*a, *b)))
                            .collect();
                    }
                }
                let back = transpose(pose.rot);
                let mut local: Vec<I3> = all.into_iter().map(|v| mv(back, v)).collect();
                if let Some(r) = &p.repeat {
                    let own = self.steps(r, None, env, &p.id, flags);
                    local = local
                        .iter()
                        .flat_map(|a| own.iter().map(move |b| add(*a, *b)))
                        .collect();
                }
                if local.len() > MAX_COPIES {
                    flags.push(Flag {
                        part: p.id.clone(),
                        message: format!(
                            "{} repeats {} times; only the first {MAX_COPIES} are drawn",
                            p.id,
                            local.len()
                        ),
                    });
                    local.truncate(MAX_COPIES);
                }
                local.retain(|v| *v != [0; 3]);
                local
            })
            .collect()
    }

    /// The pose of a part placed by `pl` on a part at `target`.
    fn pose_on(
        &self,
        pl: &Place,
        target: &Pose,
        on: &Shape,
        own: &Shape,
        env: &expr::Env,
    ) -> Result<Pose, String> {
        let len = |s: &str| {
            self.length_in(s, env)
                .map(|l| l.quanta())
                .map_err(|e| format!("\"{s}\": {e}"))
        };
        let f = on.face(pl.face);
        let z = if pl.flip { scale(f.n, -1) } else { f.n };
        let x = quarter(f.u, z, pl.turn);
        let y = cross(z, x);
        let rel = [x, y, z];
        let spot = add(
            add(f.corner, scale(f.u, len(&pl.at[0])?)),
            add(scale(f.v, len(&pl.at[1])?), scale(f.n, len(&pl.gap)?)),
        );
        let pos_rel = sub(spot, mv(rel, own.lo));
        Ok(Pose {
            rot: mm(target.rot, rel),
            pos: target.apply(pos_rel),
        })
    }

    /// The window's scene: systems, assemblies and elements (biggest
    /// first, so a parent always comes before its children), then the
    /// parts, each posed relative to the part the design starts from.
    /// Repeats are extra pieces in the part's own node.
    pub fn scene(&self, solved: &Solved) -> Scene {
        let mut nodes = Vec::new();
        let mut group_at = BTreeMap::new();
        let mut order: Vec<&Group> = self.groups.iter().collect();
        order.sort_by_key(|g| std::cmp::Reverse(g.level));
        for g in order {
            let parent = g.parent.as_ref().and_then(|p| group_at.get(p).copied());
            group_at.insert(g.id.clone(), nodes.len() as u32);
            nodes.push(Node {
                key: g.id.clone(),
                label: if g.name.is_empty() {
                    g.id.clone()
                } else {
                    g.name.clone()
                },
                level: g.level.scene(),
                tone: Tone::Other,
                parent,
                frame: Frame::IDENTITY,
                pieces: vec![],
            });
        }
        for (i, p) in self.parts.iter().enumerate() {
            let one = solved.shapes[i].pieces();
            let mut pieces = one.clone();
            for c in solved.copies.get(i).map(Vec::as_slice).unwrap_or(&[]) {
                let l = Length::from_quanta;
                let shift = LVec3::new(l(c[0]), l(c[1]), l(c[2]));
                pieces.extend(one.iter().map(|pc| {
                    let mut pc = pc.clone();
                    pc.at.pos = pc.at.pos + shift;
                    pc
                }));
            }
            nodes.push(Node {
                key: p.id.clone(),
                label: if p.name.is_empty() {
                    p.id.clone()
                } else {
                    format!("{} {}", p.id, p.name)
                },
                level: SceneLevel::Part,
                tone: tone_of(&p.material),
                parent: p.group.as_ref().and_then(|g| group_at.get(g).copied()),
                frame: solved.poses[i].frame(),
                pieces,
            });
        }
        Scene {
            name: self.name.clone(),
            up: [0.0, 0.0, 1.0],
            nodes,
            notes: solved.flags.iter().map(|f| f.message.clone()).collect(),
        }
    }

    /// The next free id with this prefix ("P" gives P1, P2 ...).
    pub fn next_id(&self, prefix: &str) -> String {
        let used: BTreeSet<&str> = self
            .parts
            .iter()
            .map(|p| p.id.as_str())
            .chain(self.groups.iter().map(|g| g.id.as_str()))
            .collect();
        (1..)
            .map(|k| format!("{prefix}{k}"))
            .find(|s| !used.contains(s.as_str()))
            .unwrap_or_default()
    }

    pub fn group_at(&self, id: &str) -> Option<usize> {
        self.groups.iter().position(|g| g.id == id)
    }

    /// The group a part or a group is directly in.
    pub fn up(&self, key: &str) -> Option<String> {
        match self.part(key) {
            Some(i) => self.parts[i].group.clone(),
            None => self
                .group_at(key)
                .and_then(|g| self.groups[g].parent.clone()),
        }
    }

    /// Every group a part or group is in, nearest first.
    pub fn ancestors(&self, key: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut at = self.up(key);
        while let Some(k) = at {
            if out.contains(&k) || self.group_at(&k).is_none() {
                break;
            }
            at = self.up(&k);
            out.push(k);
        }
        out
    }

    /// Is `key` (a part or group) inside group `g`, at any depth?
    pub fn within(&self, key: &str, g: &str) -> bool {
        self.ancestors(key).iter().any(|a| a == g)
    }

    /// The parts inside a group, at any depth, in design order.
    pub fn parts_in(&self, g: &str) -> Vec<usize> {
        (0..self.parts.len())
            .filter(|&i| self.within(&self.parts[i].id, g))
            .collect()
    }

    /// A group's base part: the one part in it that is related to
    /// something outside it (or starts the design). Placing or copying the
    /// group moves it, and the rest follow.
    pub fn base_part(&self, g: &str) -> Result<usize, String> {
        let inside = self.parts_in(g);
        if inside.is_empty() {
            return Err(format!("{g} has no parts yet"));
        }
        let outside: Vec<usize> = inside
            .iter()
            .copied()
            .filter(|&i| match &self.parts[i].place {
                None => true,
                Some(pl) => !self.within(&pl.on, g),
            })
            .collect();
        match outside.as_slice() {
            [one] => Ok(*one),
            [] => Err(format!("{g}'s parts only sit on each other (a circle)")),
            many => Err(format!(
                "{g} has {} parts related to parts outside it ({}); relate all but one to parts inside it so it moves as one",
                many.len(),
                many.iter()
                    .map(|&i| self.parts[i].id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// Does `part`'s chain of relationships reach `other`?
    pub fn depends_on(&self, part: &str, other: &str) -> bool {
        let mut at = part.to_string();
        let mut seen = BTreeSet::new();
        while seen.insert(at.clone()) {
            if at == other {
                return true;
            }
            match self.part(&at).and_then(|i| self.parts[i].place.as_ref()) {
                Some(pl) => at = pl.on.clone(),
                None => return false,
            }
        }
        false
    }

    /// Gather parts and groups into a new group at `level`. A group can
    /// only go into a bigger one (elements into assemblies, assemblies
    /// into systems); a part can go into any. If all of them were in the
    /// same bigger group, the new one goes in there.
    pub fn group(
        &mut self,
        members: &[String],
        level: GroupLevel,
        name: &str,
        kind: &str,
    ) -> Result<String, String> {
        if members.is_empty() {
            return Err("Check the parts (or groups) to gather first".into());
        }
        for m in members {
            if self.part(m).is_some() {
                continue;
            }
            let g = self
                .group_at(m)
                .ok_or_else(|| format!("{m} is not in this design"))?;
            if self.groups[g].level >= level {
                return Err(format!(
                    "{m} is an {}; it can only go into something bigger than an {}",
                    self.groups[g].level.name(),
                    level.name()
                ));
            }
        }
        let olds: BTreeSet<Option<String>> = members.iter().map(|m| self.up(m)).collect();
        let parent = match olds.into_iter().collect::<Vec<_>>().as_slice() {
            [Some(o)] => self
                .group_at(o)
                .filter(|&g| self.groups[g].level > level)
                .map(|_| o.clone()),
            _ => None,
        };
        let id = self.next_id(level.prefix());
        self.groups.push(Group {
            id: id.clone(),
            name: name.trim().to_string(),
            kind: kind.trim().to_string(),
            level,
            parent,
            repeat: None,
        });
        for p in &mut self.parts {
            if members.contains(&p.id) {
                p.group = Some(id.clone());
            }
        }
        for g in &mut self.groups {
            if members.contains(&g.id) {
                g.parent = Some(id.clone());
            }
        }
        Ok(id)
    }

    /// Put a group into a bigger one (or none).
    pub fn set_parent(&mut self, g: &str, parent: Option<&str>) -> Result<(), String> {
        let i = self
            .group_at(g)
            .ok_or_else(|| format!("{g} is not a group"))?;
        if let Some(p) = parent {
            let j = self
                .group_at(p)
                .ok_or_else(|| format!("{p} is not a group"))?;
            if self.groups[j].level <= self.groups[i].level {
                return Err(format!(
                    "An {} goes into something bigger than itself",
                    self.groups[i].level.name()
                ));
            }
        }
        self.groups[i].parent = parent.map(str::to_string);
        Ok(())
    }

    /// Take a group away; what was in it moves up into its parent.
    pub fn ungroup(&mut self, g: &str) {
        let Some(i) = self.group_at(g) else { return };
        let gone = self.groups.remove(i);
        for p in &mut self.parts {
            if p.group.as_deref() == Some(g) {
                p.group = gone.parent.clone();
            }
        }
        for x in &mut self.groups {
            if x.parent.as_deref() == Some(g) {
                x.parent = gone.parent.clone();
            }
        }
    }

    /// Copy a part or a group (with everything in it): new records, new
    /// ids, the same relationships inside, and the copy's base part
    /// related to the same part as the original's, shifted along by the
    /// original's own size so they sit side by side. Answers the copy's id.
    pub fn copy(&mut self, key: &str) -> Result<String, String> {
        let solved = self.solve();
        let env = self.env(&mut Vec::new());
        let (parts, groups, base, top_parent): (Vec<usize>, Vec<usize>, usize, Option<String>) =
            match self.part(key) {
                Some(i) => (vec![i], vec![], i, self.parts[i].group.clone()),
                None => {
                    let g = self
                        .group_at(key)
                        .ok_or_else(|| format!("{key} is not in this design"))?;
                    let groups: Vec<usize> = (0..self.groups.len())
                        .filter(|&j| j == g || self.within(&self.groups[j].id, key))
                        .collect();
                    (
                        self.parts_in(key),
                        groups,
                        self.base_part(key)?,
                        self.groups[g].parent.clone(),
                    )
                }
            };
        // New ids, in order.
        let mut ids: BTreeMap<String, String> = BTreeMap::new();
        let mut taken = self.clone();
        for &j in &groups {
            let g = &self.groups[j];
            let n = taken.next_id(g.level.prefix());
            taken.groups.push(Group {
                id: n.clone(),
                ..Group::default()
            });
            ids.insert(g.id.clone(), n);
        }
        for &i in &parts {
            let n = taken.next_id("P");
            taken.groups.push(Group {
                id: n.clone(),
                ..Group::default()
            });
            ids.insert(self.parts[i].id.clone(), n);
        }
        let map = |k: &String| ids.get(k).cloned().unwrap_or_else(|| k.clone());
        // Which way "along" is, and how far: the original's size that way.
        let (dir, base_place) = match &self.parts[base].place {
            Some(pl) => {
                let t = self
                    .part(&pl.on)
                    .ok_or_else(|| format!("{} sits on a missing part", self.parts[base].id))?;
                let f = solved.shapes[t].face(pl.face);
                (mv(solved.poses[t].rot, f.u), pl.clone())
            }
            None => (
                mv(solved.poses[base].rot, [1, 0, 0]),
                Place {
                    on: self.parts[base].id.clone(),
                    face: Face::Bottom,
                    at: [String::new(), String::new()],
                    gap: String::new(),
                    turn: 0,
                    flip: true,
                    locked: false,
                    source: Source::Typed,
                },
            ),
        };
        let mut lo = i64::MAX;
        let mut hi = i64::MIN;
        for &i in &parts {
            let (s, pose) = (&solved.shapes[i], &solved.poses[i]);
            for c in 0..8 {
                let pt = [
                    if c & 1 == 0 { s.lo[0] } else { s.hi[0] },
                    if c & 2 == 0 { s.lo[1] } else { s.hi[1] },
                    if c & 4 == 0 { s.lo[2] } else { s.hi[2] },
                ];
                let d = dot(pose.apply(pt), dir);
                lo = lo.min(d);
                hi = hi.max(d);
            }
        }
        let width = hi - lo;
        let at0 = self
            .length_in(&base_place.at[0], &env)
            .map(|l| l.quanta())
            .unwrap_or(0);
        let mut new_base = base_place.clone();
        new_base.at[0] = exact(Length::from_quanta(at0 + width));
        new_base.source = Source::Typed;
        new_base.locked = false;
        let top = map(&key.to_string());
        for &j in &groups {
            let mut g = self.groups[j].clone();
            g.parent = if g.id == key {
                top_parent.clone()
            } else {
                g.parent.as_ref().map(map)
            };
            g.id = map(&g.id);
            if !g.name.is_empty() {
                g.name = format!("{} copy", g.name);
            }
            self.groups.push(g);
        }
        for &i in &parts {
            let mut p = self.parts[i].clone();
            p.place = if i == base {
                Some(new_base.clone())
            } else {
                p.place.map(|mut pl| {
                    pl.on = map(&pl.on);
                    pl
                })
            };
            p.group = if groups.is_empty() {
                p.group
            } else {
                p.group.as_ref().map(map)
            };
            p.id = map(&p.id);
            self.parts.push(p);
        }
        Ok(top)
    }

    /// Take a part out of the design. Parts that sat on it take over its
    /// relationship (so they stay in the design, though they may move).
    pub fn remove_part(&mut self, id: &str) {
        let Some(i) = self.part(id) else { return };
        let gone = self.parts.remove(i);
        for p in &mut self.parts {
            if p.place.as_ref().is_some_and(|pl| pl.on == id) {
                p.place = gone.place.clone();
            }
        }
    }

    /// Turn a window proposal into parts and relationships. Answers what
    /// changed, in words, for the status line.
    pub fn apply(&mut self, made: &Made) -> Result<String, String> {
        let solved = self.solve();
        match made {
            Made::Solid {
                on,
                plane,
                outline,
                depth,
            } => self.add_solid(&solved, on.as_deref(), plane, outline, *depth),
            Made::Hole { on, plane, c, d } => self.add_hole(&solved, on, plane, *c, *d),
            Made::SitOn {
                part,
                on,
                plane,
                at,
            } => self.sit_on(&solved, part, on, plane, *at),
            Made::Copy { of } => self
                .copy(of)
                .map(|c| format!("{c} is a copy of {of}, beside it")),
        }
    }

    /// The part a key names, and its pose and shape.
    fn target<'a>(
        &self,
        solved: &'a Solved,
        key: &str,
    ) -> Result<(usize, &'a Pose, &'a Shape), String> {
        let i = self.part(key).ok_or_else(|| {
            if self.group_at(key).is_some() {
                "Zoom in until you can click one of its parts".to_string()
            } else {
                format!("{key} is not a part of this design")
            }
        })?;
        Ok((i, &solved.poses[i], &solved.shapes[i]))
    }

    fn add_solid(
        &mut self,
        solved: &Solved,
        on: Option<&str>,
        plane: &DrawPlane,
        outline: &Outline,
        depth: Length,
    ) -> Result<String, String> {
        // Which part the drawing is related to, and the plane in its frame.
        let target = match on {
            Some(k) => Some(self.target(solved, k)?),
            None => self
                .parts
                .iter()
                .position(|p| p.place.is_none())
                .map(|i| (i, &solved.poses[i], &solved.shapes[i])),
        };
        let pose = target.map(|t| *t.1).unwrap_or(Pose::START);
        let (o, u, v) = local_plane(&pose, plane)?;
        let n = cross(u, v);
        let q = |l: Length| l.quanta();
        // The outline's lowest corner becomes the part's corner.
        let (m, body, kind) = match outline {
            Outline::Rect { a, b } => {
                let m = [q(a[0]).min(q(b[0])), q(a[1]).min(q(b[1]))];
                let (w, l) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
                if w.is_zero() || l.is_zero() {
                    return Err("A block needs a width and a length".into());
                }
                let body = Body::Block {
                    x: exact(w),
                    y: exact(l),
                    z: exact(depth.abs()),
                };
                (m, body, "Block")
            }
            Outline::Circle { c, d } => {
                if d.quanta() <= 0 {
                    return Err("A rod needs a diameter".into());
                }
                let r = d.quanta() / 2;
                let body = Body::Rod {
                    d: exact(*d),
                    length: exact(depth.abs()),
                };
                ([q(c[0]) - r, q(c[1]) - r], body, "Rod")
            }
            Outline::Poly { pts } => {
                if pts.len() < 3 {
                    return Err("A profile needs three corners or more".into());
                }
                let m = [
                    pts.iter().map(|p| q(p[0])).min().unwrap_or(0),
                    pts.iter().map(|p| q(p[1])).min().unwrap_or(0),
                ];
                let ql = Length::from_quanta;
                let body = Body::Profile {
                    outer: pts
                        .iter()
                        .map(|p| [exact(ql(q(p[0]) - m[0])), exact(ql(q(p[1]) - m[1]))])
                        .collect(),
                    depth: exact(depth.abs()),
                };
                (m, body, "Plate")
            }
        };
        if depth.is_zero() {
            return Err("Give it a depth".into());
        }
        let mut corner = add(o, add(scale(u, m[0]), scale(v, m[1])));
        if depth.quanta() < 0 {
            // Pulled into the face: the part's bottom is that far in.
            corner = add(corner, scale(n, depth.quanta()));
        }
        let id = self.next_id("P");
        let place = match target {
            None => None,
            Some((t, _, shape)) => Some(place_on(
                &self.parts[t].id,
                shape,
                corner,
                u,
                n,
                Source::Drawn,
            )?),
        };
        let material = self
            .parts
            .last()
            .map(|p| p.material.clone())
            .unwrap_or_default();
        let count = self
            .parts
            .iter()
            .filter(|p| p.name.starts_with(kind))
            .count();
        let said = match &place {
            Some(pl) => format!("{id} sits on the {} of {}", pl.face.name(), pl.on),
            None => format!("{id} starts the design"),
        };
        self.parts.push(Part {
            id,
            name: format!("{kind} {}", count + 1),
            role: String::new(),
            material,
            group: None,
            body,
            holes: vec![],
            place,
            repeat: None,
        });
        Ok(said)
    }

    fn add_hole(
        &mut self,
        solved: &Solved,
        on: &str,
        plane: &DrawPlane,
        c: [Length; 2],
        d: Length,
    ) -> Result<String, String> {
        let (i, pose, _) = self.target(solved, on)?;
        let (o, u, v) = local_plane(pose, plane)?;
        if cross(u, v)[2] == 0 {
            return Err("Holes go through a part's top or bottom (for now)".into());
        }
        let at = add(o, add(scale(u, c[0].quanta()), scale(v, c[1].quanta())));
        let p = &mut self.parts[i];
        if matches!(p.body, Body::Rod { .. }) {
            return Err("Holes go through blocks and profiles (not rods yet)".into());
        }
        let l = Length::from_quanta;
        p.holes.push(Hole {
            at: [exact(l(at[0])), exact(l(at[1]))],
            d: exact(d),
        });
        Ok(format!("A hole through {on}"))
    }

    fn sit_on(
        &mut self,
        solved: &Solved,
        part: &str,
        on: &str,
        plane: &DrawPlane,
        at: [Length; 2],
    ) -> Result<String, String> {
        // A group moves by its base part.
        let a = match self.part(part) {
            Some(a) => a,
            None if self.group_at(part).is_some() => {
                if self.within(on, part) {
                    return Err(format!("{on} is part of {part}; pick a face outside it"));
                }
                self.base_part(part)?
            }
            None => return Err(format!("{part} is not in this design")),
        };
        let mover = self.parts[a].id.clone();
        let (t, pose, shape) = self.target(solved, on)?;
        if a == t {
            return Err("A part cannot sit on itself".into());
        }
        if self.depends_on(on, &mover) {
            return Err(format!(
                "{on} is placed from {mover}, so {part} cannot sit on it (that would go round in a circle)"
            ));
        }
        if self.parts[a].place.as_ref().is_some_and(|p| p.locked) {
            return Err(format!("{mover}'s place is locked"));
        }
        let (o, u, v) = local_plane(pose, plane)?;
        let corner = add(o, add(scale(u, at[0].quanta()), scale(v, at[1].quanta())));
        let n = cross(u, v);
        let mut pl = place_on(&self.parts[t].id, shape, corner, u, n, Source::Drawn)?;
        // It keeps its own way round; only where it sits changes.
        pl.turn = 0;
        let said = format!("{part} sits on the {} of {on}", pl.face.name());
        self.parts[a].place = Some(pl);
        Ok(said)
    }
}

/// The face of `shape` a plane through `corner` with normal `n` lies on
/// (or nearest, of the two square to `n`), and the place on it.
fn place_on(
    on: &str,
    shape: &Shape,
    corner: I3,
    u: I3,
    n: I3,
    source: Source,
) -> Result<Place, String> {
    let (face, f) = Face::ALL
        .into_iter()
        .map(|k| (k, shape.face(k)))
        .filter(|(_, f)| dot(f.n, n).abs() == 1)
        .min_by_key(|(_, f)| dot(f.n, sub(corner, f.corner)).abs())
        .ok_or("That face is not square to the part")?;
    let flip = dot(f.n, n) < 0;
    let z = n;
    let turn = (0..4u8)
        .find(|&k| quarter(f.u, z, k) == u)
        .ok_or("That face is not square to the part")?;
    let d = sub(corner, f.corner);
    let l = Length::from_quanta;
    Ok(Place {
        on: on.to_string(),
        face,
        at: [exact(l(dot(f.u, d))), exact(l(dot(f.v, d)))],
        gap: exact(l(dot(f.n, d))),
        turn,
        flip,
        locked: false,
        source,
    })
}

/// A drawn plane in a part's frame: its zero exactly, its axes as unit
/// axes (a plane not square to the part is refused for now).
fn local_plane(pose: &Pose, plane: &DrawPlane) -> Result<(I3, I3, I3), String> {
    let z = plane.zero;
    let o = pose.local([z.x.quanta(), z.y.quanta(), z.z.quanta()]);
    let (u, v, _) = plane_axes(plane);
    let back = transpose(pose.rot);
    let axis = |w: DVec3| -> Result<I3, String> {
        let r = w.round();
        if (w - r).length() > 1e-6 || r.length() != 1.0 {
            return Err(
                "Draw on a face that is square to the part (sloped faces come later)".into(),
            );
        }
        Ok(mv(back, [r.x as i64, r.y as i64, r.z as i64]))
    };
    Ok((o, axis(u)?, axis(v)?))
}

fn tone_of(material: &str) -> Tone {
    let m = material.to_ascii_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| m.contains(x));
    if has(&["steel", "a36", "a572", "a992", "a500", "a514", "plate"]) {
        Tone::Steel
    } else if has(&[
        "wood", "spf", "df-l", "doug", "lvl", "glulam", "lumber", "ply", "osb",
    ]) {
        Tone::Wood
    } else if has(&["concrete", "grout", "cmu"]) {
        Tone::Concrete
    } else {
        Tone::Other
    }
}
