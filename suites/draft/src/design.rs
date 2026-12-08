//! Designs: parts and elements made from scratch in the drafting window
//! (ADR 0027).
//!
//! A design is the smallest piece of work: parts, the elements they are
//! grouped into, and the relationships that place them. It starts empty.
//! The window's tools draw a block, a rod or a profile on a face (or on the
//! bare grid for the first part) and [`Design::apply`] turns that into a
//! part and a relationship. Assemblies and systems build on top of this
//! later, the same way one level up.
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

/// A group of parts that act as one: a beam of flanges and a web, a
/// built-up post, a lug with its cheek plates.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Element {
    pub id: String,
    pub name: String,
    /// What it is: beam, post, lug, plate girder ... Free text.
    #[serde(default)]
    pub kind: String,
}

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
    /// The element it belongs to.
    #[serde(default)]
    pub element: Option<String>,
    pub body: Body,
    #[serde(default)]
    pub holes: Vec<Hole>,
    /// None for the part the design starts from.
    #[serde(default)]
    pub place: Option<Place>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Design {
    pub name: String,
    /// What a bare number means.
    #[serde(default = "imperial")]
    pub units: System,
    #[serde(default)]
    pub values: Vec<Value>,
    #[serde(default)]
    pub elements: Vec<Element>,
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
            elements: Vec::new(),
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
    pub flags: Vec<Flag>,
}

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
        Solved {
            shapes,
            poses,
            flags,
        }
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

    /// The window's scene: elements, then their parts, each part posed
    /// relative to the part the design starts from.
    pub fn scene(&self, solved: &Solved) -> Scene {
        let mut nodes = Vec::new();
        let mut element_at = BTreeMap::new();
        for e in &self.elements {
            element_at.insert(e.id.clone(), nodes.len() as u32);
            nodes.push(Node {
                key: e.id.clone(),
                label: if e.name.is_empty() {
                    e.id.clone()
                } else {
                    e.name.clone()
                },
                level: SceneLevel::Element,
                tone: Tone::Other,
                parent: None,
                frame: Frame::IDENTITY,
                pieces: vec![],
            });
        }
        for (i, p) in self.parts.iter().enumerate() {
            nodes.push(Node {
                key: p.id.clone(),
                label: if p.name.is_empty() {
                    p.id.clone()
                } else {
                    format!("{} {}", p.id, p.name)
                },
                level: SceneLevel::Part,
                tone: tone_of(&p.material),
                parent: p.element.as_ref().and_then(|e| element_at.get(e).copied()),
                frame: solved.poses[i].frame(),
                pieces: solved.shapes[i].pieces(),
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
            .chain(self.elements.iter().map(|e| e.id.as_str()))
            .collect();
        (1..)
            .map(|k| format!("{prefix}{k}"))
            .find(|s| !used.contains(s.as_str()))
            .unwrap_or_default()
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

    /// Put an element over the given parts (a new one, or `existing`).
    pub fn group(&mut self, parts: &[String], name: &str, kind: &str) -> String {
        let id = self.next_id("E");
        self.elements.push(Element {
            id: id.clone(),
            name: name.trim().to_string(),
            kind: kind.trim().to_string(),
        });
        for p in &mut self.parts {
            if parts.contains(&p.id) {
                p.element = Some(id.clone());
            }
        }
        id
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
        }
    }

    /// The part a key names, and its pose and shape.
    fn target<'a>(
        &self,
        solved: &'a Solved,
        key: &str,
    ) -> Result<(usize, &'a Pose, &'a Shape), String> {
        let i = self.part(key).ok_or_else(|| {
            if self.elements.iter().any(|e| e.id == key) {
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
            element: None,
            body,
            holes: vec![],
            place,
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
        let a = self
            .part(part)
            .ok_or_else(|| format!("{part} is not a part"))?;
        let (t, pose, shape) = self.target(solved, on)?;
        if a == t {
            return Err("A part cannot sit on itself".into());
        }
        if self.depends_on(on, part) {
            return Err(format!(
                "{on} is placed from {part}, so {part} cannot sit on it (that would go round in a circle)"
            ));
        }
        if self.parts[a].place.as_ref().is_some_and(|p| p.locked) {
            return Err(format!("{part}'s place is locked"));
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
