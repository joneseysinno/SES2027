//! [`Drawing`]: pieces, and which face of which piece each one sits on.
//!
//! Nothing here holds a position in space. A piece says which face it was
//! started on and how far along that face; the first ones are on the
//! ground. [`Drawing::frames`] walks those relations, so a longer column
//! lifts whatever sits on it.

use std::collections::BTreeMap;

use glam::{DMat3, DQuat, DVec3};
use serde::{Deserialize, Serialize};
use ses_bigraph::{Bigraph, Link, Node as GraphNode};
use ses_units::{Format, Length, System};
use ses_view::{Frame, LVec3, Level, Node, Piece as ScenePiece, Scene, Tone};

use crate::detail::{Detail, Made, unfitted, wrong};
use crate::field::Field;
use crate::keep::Kept;
use crate::profile::{Measure, Profile};
use crate::sets::{Common, Set};
use crate::view::{Holds, View};

/// A face of a piece. A face keeps its name when sizes change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaceId {
    /// Where the pull started.
    Start,
    /// Where it was pulled to.
    End,
    /// Along side `n` of the outline (a library shape's corners go round
    /// counter-clockwise from the bottom left).
    Side(u16),
}

/// The face a piece sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct On {
    pub piece: u32,
    pub face: FaceId,
}

/// What is pulled.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// A profile from the library, by name.
    Named(String),
    /// Points someone drew, from the first (0, 0). One is a point, two or
    /// more a line, and closed ones a face.
    Drawn {
        pts: Vec<[Length; 2]>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        closed: bool,
    },
    /// Something of the project's model that pieces sit on: a wall, a
    /// floor. It is drawn by the model, not here. `key` names it; the box is
    /// as it was last seen, and follows it when it changes
    /// ([`Drawing::follow`]). The pull is its height.
    Thing {
        key: String,
        size: [Length; 2],
        /// Its bottom, above the ground.
        #[serde(default, skip_serializing_if = "none")]
        up: Length,
    },
    /// A detail used here (ADR 0134): it sits on one of the faces it joins,
    /// [`Piece::over`] is the other. The pull is its plate's thickness.
    /// `made` is worked out from the faces ([`Drawing::fit`]), never stored.
    Joint {
        detail: u32,
        #[serde(skip, default = "unfitted")]
        made: Result<Made, &'static str>,
    },
}

/// One node of the drawing, and one stored record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub id: u32,
    /// None: on the ground.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<On>,
    /// The other face a joint joins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<On>,
    /// Along that face from its zero: the middle of an end, or where a
    /// side's middle meets the start.
    pub at: [Length; 2],
    /// What holds it there, each way along the face (ADR 0137). `at` is
    /// worked out from it again when the face changes; a way with none is
    /// just that far.
    #[serde(default, skip_serializing_if = "unkept")]
    pub kept: Kept,
    /// Laid along the face in this direction instead of standing on it (a
    /// beam).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lay: Option<[Length; 2]>,
    pub shape: Shape,
    /// How far the face is pulled; zero until it is a solid.
    #[serde(default, skip_serializing_if = "none")]
    pub pull: Length,
    /// The face its end runs up to (ADR 0140). The pull is worked out from
    /// it again when either piece moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upto: Option<On>,
    /// What was typed, or pinned since, and does not move under the hand:
    /// its place each way along the face, and its length.
    #[serde(default, skip_serializing_if = "unpinned")]
    pub pins: [bool; 3],
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drawing {
    #[serde(default)]
    pub pieces: Vec<Piece>,
    /// The details its joints are made to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<Detail>,
    /// Rows and pieces of one length.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sets: Vec<Set>,
    /// Kept views.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<View>,
}

/// A face's own axes: `z` out of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub frame: Frame,
}

impl Plane {
    pub const GROUND: Plane = Plane {
        frame: Frame::IDENTITY,
    };
    fn new(zero: LVec3, x: DVec3, y: DVec3) -> Plane {
        Plane {
            frame: Frame::new(turned(x, y), zero),
        }
    }
    pub fn u(&self) -> DVec3 {
        self.frame.rot * DVec3::X
    }
    pub fn v(&self) -> DVec3 {
        self.frame.rot * DVec3::Y
    }
    pub fn normal(&self) -> DVec3 {
        self.frame.rot * DVec3::Z
    }
    pub fn point(&self, p: [Length; 2]) -> LVec3 {
        self.frame.pos + LVec3::from_q(self.u() * q(p[0]) + self.v() * q(p[1]))
    }
}

fn unkept(k: &Kept) -> bool {
    *k == [None; 2]
}

fn unpinned(p: &[bool; 3]) -> bool {
    *p == [false; 3]
}

fn none(l: &Length) -> bool {
    l.is_zero()
}

fn q(l: Length) -> f64 {
    l.quanta() as f64
}

pub(crate) fn turned(x: DVec3, y: DVec3) -> DQuat {
    DQuat::from_mat3(&DMat3::from_cols(x, y, x.cross(y))).normalize()
}

/// How thick an unpulled face is drawn, so it can be seen and grabbed.
fn sheet() -> Length {
    Length::inch_fraction(1, 32)
}

impl Piece {
    /// Thing `key` of the model, as the box it fills.
    pub fn of_thing(key: &str, lo: LVec3, hi: LVec3) -> Piece {
        Piece {
            id: 0,
            on: None,
            over: None,
            at: [lo.x, lo.y],
            kept: [None; 2],
            lay: None,
            shape: Shape::Thing {
                key: key.to_string(),
                size: [hi.x - lo.x, hi.y - lo.y],
                up: lo.z,
            },
            pull: hi.z - lo.z,
            upto: None,
            pins: [false; 3],
        }
    }

    /// Its cross-section, once it is a face.
    pub fn profile(&self) -> Option<Profile> {
        match &self.shape {
            Shape::Named(n) => Profile::named(n),
            Shape::Drawn { pts, closed } => {
                (*closed && pts.len() >= 3).then(|| Profile::Polygon(pts.clone()))
            }
            Shape::Thing { .. } => Some(Profile::Polygon(self.corners())),
            Shape::Joint { made, .. } => made.as_ref().ok().map(|m| Profile::Polygon(m.plate.clone())),
        }
    }

    pub fn solid(&self) -> bool {
        !self.pull.is_zero() && self.profile().is_some()
    }

    /// The outline's corners in the piece's own axes, counter-clockwise for
    /// a library shape. A round one has none.
    pub fn corners(&self) -> Vec<[Length; 2]> {
        match &self.shape {
            Shape::Drawn { pts, .. } => pts.clone(),
            Shape::Joint { made, .. } => made.as_ref().map(|m| m.plate.clone()).unwrap_or_default(),
            Shape::Thing { size: [x, y], .. } => {
                let o = Length::ZERO;
                vec![[o, o], [*x, o], [*x, *y], [o, *y]]
            }
            Shape::Named(n) => ses_shapes::find(n)
                .and_then(|s| {
                    let (w, d) = s.outline.size();
                    let (outer, _) = s.outline.corners()?;
                    Some(
                        outer
                            .iter()
                            .map(|c| {
                                [
                                    Length::from_in_f64(c[0] - w / 2.0),
                                    Length::from_in_f64(c[1] - d / 2.0),
                                ]
                            })
                            .collect(),
                    )
                })
                .unwrap_or_default(),
        }
    }

    /// What it stands for in the model, when it is not drawn here.
    pub fn thing(&self) -> Option<&str> {
        match &self.shape {
            Shape::Thing { key, .. } => Some(key),
            _ => None,
        }
    }

    /// The detail it is a use of.
    pub fn detail(&self) -> Option<u32> {
        match &self.shape {
            Shape::Joint { detail, .. } => Some(*detail),
            _ => None,
        }
    }

    /// What to call it: `W10x22`, or what a drawn one has become.
    pub fn name(&self) -> String {
        match &self.shape {
            Shape::Named(n) => ses_shapes::find(n).map(|s| s.name).unwrap_or_else(|| n.clone()),
            Shape::Drawn { pts, closed } => match (pts.len(), closed, self.pull.is_zero()) {
                (0 | 1, _, _) => "Point",
                (_, false, _) => "Line",
                (_, true, true) => "Face",
                (_, true, false) => "Solid",
            }
            .into(),
            Shape::Thing { .. } => "Part of the model".into(),
            Shape::Joint { .. } => "Cap plate".into(),
        }
    }

    /// A face's plane in the piece's own axes.
    pub(crate) fn face(&self, id: FaceId) -> Option<Plane> {
        let out = if self.pull < Length::ZERO { -1.0 } else { 1.0 };
        // A cap facing z times `s`, seen from outside.
        let cap = |z: Length, s: f64| {
            Plane::new(LVec3::new(Length::ZERO, Length::ZERO, z), DVec3::X, DVec3::Y * s)
        };
        match id {
            FaceId::End => Some(cap(self.pull, out)),
            FaceId::Start => Some(cap(Length::ZERO, -out)),
            FaceId::Side(i) => {
                let c = self.corners();
                let a = *c.get(i as usize)?;
                let b = c[(i as usize + 1) % c.len()];
                let along = DVec3::new(q(b[0] - a[0]), q(b[1] - a[1]), 0.0);
                if along.length() < 1.0 || c.len() < 3 {
                    return None;
                }
                let e = along.normalize() * if clockwise(&c) { -1.0 } else { 1.0 };
                let mid = DVec3::new(q(a[0] + b[0]), q(a[1] + b[1]), 0.0) / 2.0;
                Some(Plane::new(LVec3::from_q(mid), e, DVec3::Z))
            }
        }
    }

    /// The face at `p` (own axes, quanta) whose surface points along `n`.
    pub fn face_at(&self, p: DVec3, n: DVec3) -> FaceId {
        if n.z.abs() > 0.7 || self.pull.is_zero() {
            let (end, start) = ((p.z - q(self.pull)).abs(), p.z.abs());
            return if self.pull.is_zero() || end < start { FaceId::End } else { FaceId::Start };
        }
        let c = self.corners();
        let near = |i: usize| {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            let (a, b) = (DVec3::new(q(a[0]), q(a[1]), 0.0), DVec3::new(q(b[0]), q(b[1]), 0.0));
            let (w, e) = (DVec3::new(p.x, p.y, 0.0) - a, b - a);
            let t = (w.dot(e) / e.length_squared().max(1.0)).clamp(0.0, 1.0);
            // At a corner, the side that faces the same way wins.
            let flat = e.normalize_or_zero().dot(n).abs();
            (w - e * t).length() + flat * 64.0
        };
        (0..c.len())
            .min_by(|&i, &j| near(i).total_cmp(&near(j)))
            .map_or(FaceId::End, |i| FaceId::Side(i as u16))
    }

    /// Where the piece's own axes are on the face it sits on.
    pub(crate) fn frame_on(&self, base: Plane) -> Frame {
        let mut at = base.point(self.at);
        if let Shape::Thing { up, .. } = &self.shape {
            at = at + LVec3::from_q(base.normal() * q(*up));
        }
        let Some([du, dv]) = self.lay else {
            return Frame::new(base.frame.rot, at);
        };
        let n = base.normal();
        let dir = (base.u() * q(du) + base.v() * q(dv)).normalize_or(base.u());
        // Depth up off the face, the pull along it, resting on the face.
        let half = match self.profile() {
            Some(Profile::Section(s)) => q(s.half[1]),
            _ => 0.0,
        };
        Frame::new(turned(n.cross(dir), n), at + LVec3::from_q(n * half))
    }

    pub fn measure(&self) -> Measure {
        self.profile().map(|p| p.measure()).unwrap_or_default()
    }

    /// In cubic inches: the profile's area times the pull.
    pub fn volume(&self) -> f64 {
        self.measure().area * self.pull.abs().to_in_f64()
    }

    /// One line a person reads: name, size, what was measured.
    pub fn about(&self, format: Format) -> String {
        let mut out = vec![self.name()];
        if !self.pull.is_zero() {
            out.push(format.format(self.pull.abs()));
        }
        let m = self.measure();
        if let Shape::Joint { made, .. } = &self.shape {
            if let Ok(m) = made {
                out.push(format!("{} bolts, {}", m.bolts.len(), format.format(m.bolt)));
            }
            out.extend(wrong(made, self.pull));
        } else if m.area > 0.0 {
            let imperial = format.system() == System::Imperial;
            out.push(if imperial {
                format!("area {:.4} in²", Sig(m.area))
            } else {
                format!("area {:.4} cm²", Sig(m.area * 6.4516))
            });
            if let Shape::Named(n) = &self.shape {
                if let Some(w) = ses_shapes::find(n).and_then(|s| s.props.weight)
                    && !self.pull.is_zero()
                {
                    let lb = w * self.pull.abs().to_ft_f64();
                    out.push(if imperial {
                        format!("{lb:.0} lb")
                    } else {
                        format!("{:.0} kg", lb * 0.453_592_37)
                    });
                }
            } else if !self.pull.is_zero() {
                let v = self.volume();
                out.push(if imperial {
                    format!("volume {:.4} ft³", Sig(v / 1728.0))
                } else {
                    format!("volume {:.4} m³", Sig(v * 1.638_706_4e-5))
                });
            }
        }
        out.join(" · ")
    }
}

/// A number to so many significant digits, without an exponent.
struct Sig(f64);

impl std::fmt::Display for Sig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let digits = f.precision().unwrap_or(4) as i32;
        let size = self.0.abs().max(1e-12).log10().floor() as i32;
        write!(f, "{:.*}", (digits - 1 - size).clamp(0, 9) as usize, self.0)
    }
}

/// Whether corners go round clockwise.
pub(crate) fn clockwise(c: &[[Length; 2]]) -> bool {
    let twice: f64 = (0..c.len())
        .map(|i| {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            q(a[0]) * q(b[1]) - q(b[0]) * q(a[1])
        })
        .sum();
    twice < 0.0
}

/// The scene key of piece `id`.
pub fn key(id: u32) -> String {
    format!("piece-{id}")
}

impl Drawing {
    pub fn get(&self, id: u32) -> Option<&Piece> {
        self.pieces.iter().find(|p| p.id == id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Piece> {
        self.pieces.iter_mut().find(|p| p.id == id)
    }

    /// Add a piece; it gets the next id.
    pub fn add(&mut self, mut p: Piece) -> u32 {
        p.id = self.pieces.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        let id = p.id;
        self.pieces.push(p);
        id
    }

    /// `mine` made from `base`, on top of `theirs` made from it meanwhile:
    /// each piece is as whoever changed it left it (mine when both did).
    pub fn rebase(base: &Drawing, mine: &Drawing, theirs: &Drawing) -> Drawing {
        // What is worked out is nobody's change.
        let (base, mine, mut out) = (&base.bare(), &mine.bare(), theirs.bare());
        let details = out.rebase_details(base, mine);
        let mut renamed = BTreeMap::new();
        for b in &base.pieces {
            if mine.get(b.id).is_none() {
                out.remove(b.id);
            }
        }
        for p in &mine.pieces {
            let was = base.get(p.id);
            if was.is_some_and(|w| w.same(p)) {
                continue;
            }
            match (was, out.get_mut(p.id)) {
                // Both added one: theirs has the id already.
                (None, Some(_)) => {
                    renamed.insert(p.id, out.add(p.clone()));
                }
                (_, Some(o)) => *o = p.clone(),
                (_, None) => out.pieces.push(p.clone()),
            }
        }
        // What mine put on a piece that got a new id goes with it.
        for p in mine.pieces.iter().filter(|p| !base.get(p.id).is_some_and(|w| w.same(p))) {
            let id = renamed.get(&p.id).copied().unwrap_or(p.id);
            let to = |on: Option<On>| Some(On { piece: *renamed.get(&on?.piece)?, ..on? });
            let (on, over, upto) = (to(p.on), to(p.over), to(p.upto));
            if let Some(o) = out.get_mut(id) {
                o.on = on.or(o.on);
                o.over = over.or(o.over);
                o.upto = upto.or(o.upto);
                o.kept = o.kept.map(|k| k.map(|k| k.renamed(&renamed)));
                if let Shape::Joint { detail, .. } = &mut o.shape {
                    *detail = details.get(detail).copied().unwrap_or(*detail);
                }
            }
        }
        out.pieces.sort_by_key(|p| p.id);
        // What was put on a piece someone took out goes with it.
        while let Some(id) = out
            .pieces
            .iter()
            .find(|p| [p.on, p.over].iter().flatten().any(|o| out.get(o.piece).is_none()))
            .map(|p| p.id)
        {
            out.remove(id);
        }
        out.rebase_sets(base, mine, &renamed);
        // What ran up to one or was in line with it stays as it was.
        out.let_ends_go();
        // A joint whose detail someone took out: as it was.
        for p in out.pieces.clone() {
            if let Some(id) = p.detail().filter(|&id| out.detail(id).is_none())
                && let Some(d) = mine.detail(id).or(base.detail(id))
            {
                out.details.push(d.clone());
            }
        }
        out.rebase_views(base, mine, &renamed, &details);
        out
    }

    /// The details of `mine` put into this one. Answers the new ids of
    /// those whose id was taken.
    fn rebase_details(&mut self, base: &Drawing, mine: &Drawing) -> BTreeMap<u32, u32> {
        let mut renamed = BTreeMap::new();
        for b in base.details.iter().filter(|b| mine.detail(b.id).is_none()) {
            self.details.retain(|d| d.id != b.id);
        }
        for d in mine.details.iter().filter(|d| base.detail(d.id) != Some(d)) {
            match self.details.iter_mut().find(|o| o.id == d.id) {
                Some(o) if o == d => {}
                Some(_) if base.detail(d.id).is_none() => {
                    let id = self.details.iter().map(|d| d.id).max().unwrap_or(0) + 1;
                    renamed.insert(d.id, id);
                    self.details.push(Detail { id, ..d.clone() });
                }
                Some(o) => *o = d.clone(),
                None => self.details.push(d.clone()),
            }
        }
        renamed
    }

    /// Without what is worked out from the rest.
    fn bare(&self) -> Drawing {
        let mut out = self.clone();
        for p in &mut out.pieces {
            if let Shape::Joint { made, .. } = &mut p.shape {
                *made = unfitted();
            }
            // The ground has nothing to keep to.
            if p.on.is_none() {
                p.kept = p.kept.map(|k| k.filter(|k| k.with().is_some()));
            }
        }
        out
    }

    /// Put everything of `other` in too, each piece on what it sat on.
    pub fn append(&mut self, other: &Drawing) {
        let next = self.pieces.iter().map(|p| p.id).max().unwrap_or(0);
        let ids: BTreeMap<u32, u32> = other.pieces.iter().zip(next + 1..).map(|(p, id)| (p.id, id)).collect();
        let last = self.details.iter().map(|d| d.id).max().unwrap_or(0);
        let kept = self.views.iter().map(|v| v.id).max().unwrap_or(0);
        let details = other.details.iter().map(|d| (d.id, d.id + last)).collect();
        self.views.extend(other.views.iter().map(|v| View { id: v.id + kept, ..v.renamed(&ids, &details) }));
        self.details.extend(other.details.iter().map(|d| Detail {
            id: d.id + last,
            was: d.was.map(|w| w + last),
            ..d.clone()
        }));
        let to = |on: Option<On>| on.and_then(|on| Some(On { piece: *ids.get(&on.piece)?, ..on }));
        for p in &other.pieces {
            let mut p = Piece { id: ids[&p.id], on: to(p.on), over: to(p.over), upto: to(p.upto), ..p.clone() };
            p.kept = p.kept.map(|k| k.map(|k| k.renamed(&ids)));
            if let Shape::Joint { detail, .. } = &mut p.shape {
                *detail += last;
            }
            self.pieces.push(p);
        }
        self.sets.extend(other.sets.iter().map(|s| Set {
            kind: s.kind,
            members: s.members.iter().filter_map(|m| ids.get(m).copied()).collect(),
        }));
    }

    /// As it is stored: without the things of the model that nothing sits
    /// on, old details nothing uses, and what is worked out.
    pub fn tidy(&self) -> Drawing {
        let mut out = self.bare();
        // In the order the store answers them, so a save's echo is the same.
        out.sets.sort();
        out.views.sort_by_key(|v| v.id);
        out.keep_things(&[]);
        out.keep_details();
        out
    }

    /// Forget things of the model that nothing has its place or length from,
    /// except those in `but`.
    pub fn keep_things(&mut self, but: &[&str]) {
        let seen = self.views.iter().filter_map(|v| match v.to {
            Holds::Face(on) => Some(on.piece),
            _ => None,
        });
        let used: Vec<u32> = self.pieces.iter().flat_map(|p| self.leans(p)).chain(seen).collect();
        self.pieces
            .retain(|p| p.thing().is_none_or(|k| used.contains(&p.id) || but.contains(&k)));
    }

    /// The piece standing for thing `key` of the model.
    pub fn thing(&self, key: &str) -> Option<&Piece> {
        self.pieces.iter().find(|p| p.thing() == Some(key))
    }

    /// Bring each thing of the model to where it is now: `now` answers its
    /// box. One that is gone stays as last seen, so nothing falls.
    pub fn follow(&mut self, now: impl Fn(&str) -> Option<(LVec3, LVec3)>) {
        for p in &mut self.pieces {
            if let Some((lo, hi)) = p.thing().and_then(&now) {
                *p = Piece { id: p.id, ..Piece::of_thing(p.thing().unwrap_or_default(), lo, hi) };
            }
        }
    }

    /// Everything that sits on `id`, directly or through others.
    pub fn above(&self, id: u32) -> Vec<u32> {
        let mut out = vec![id];
        let mut i = 0;
        while i < out.len() {
            for p in &self.pieces {
                if p.on.is_some_and(|o| o.piece == out[i]) && !out.contains(&p.id) {
                    out.push(p.id);
                }
            }
            i += 1;
        }
        out.remove(0);
        out
    }

    /// Take out a piece, what sits on it, and the joints it was part of.
    /// Without its joint, a beam sits on the column again. Answers how many
    /// went.
    pub fn remove(&mut self, id: u32) -> usize {
        let was = (!self.views.is_empty()).then(|| self.clone());
        let before = self.pieces.len();
        self.let_down(id);
        let mut gone = self.above(id);
        gone.push(id);
        self.pieces.retain(|p| !gone.contains(&p.id));
        while let Some(j) = self
            .pieces
            .iter()
            .find(|p| p.over.is_some_and(|o| self.get(o.piece).is_none()))
            .map(|p| p.id)
        {
            self.let_down(j);
            self.pieces.retain(|p| p.id != j);
        }
        self.mend_sets();
        self.let_ends_go();
        self.mend_views(was.as_ref().as_slice());
        before - self.pieces.len()
    }

    /// Put what sits on the plate of joint `id` on what the joint sits on.
    fn let_down(&mut self, id: u32) {
        let Some(j) = self.get(id).filter(|p| p.detail().is_some()) else { return };
        let on = j.on;
        for p in &mut self.pieces {
            if p.on == Some(On { piece: id, face: FaceId::End }) {
                p.on = on;
            }
        }
    }

    /// Every piece's place, worked out from what it sits on. A piece whose
    /// base or face is gone (or sits on itself) falls to the ground.
    pub fn frames(&self) -> BTreeMap<u32, Frame> {
        let mut out = BTreeMap::new();
        for p in &self.pieces {
            self.place(p, &mut out, 0);
        }
        out
    }

    pub(crate) fn place(&self, p: &Piece, out: &mut BTreeMap<u32, Frame>, deep: usize) -> Frame {
        if let Some(f) = out.get(&p.id) {
            return *f;
        }
        let base = p
            .on
            .filter(|_| deep <= self.pieces.len())
            .and_then(|on| {
                let b = self.get(on.piece)?;
                let face = b.face(on.face)?;
                Some(Plane {
                    frame: self.place(b, out, deep + 1).then(face.frame),
                })
            })
            .unwrap_or(Plane::GROUND);
        let f = p.frame_on(base);
        out.insert(p.id, f);
        f
    }

    /// The plane of the face `on` (the ground for none).
    pub fn plane(&self, on: Option<On>) -> Option<Plane> {
        let Some(on) = on else {
            return Some(Plane::GROUND);
        };
        let face = self.get(on.piece)?.face(on.face)?;
        let frame = *self.frames().get(&on.piece)?;
        Some(Plane {
            frame: frame.then(face.frame),
        })
    }

    /// The face `on` as a place to draw on. The ground has no edges.
    pub fn field(&self, on: On) -> Option<Field> {
        Some(Field { plane: self.plane(Some(on))?, ..self.flat(on)? })
    }

    /// The same in its own axes only, wherever the face is.
    pub(crate) fn flat(&self, on: On) -> Option<Field> {
        let p = self.get(on.piece)?;
        let out = if p.pull < Length::ZERO { -1.0 } else { 1.0 };
        let outline = match on.face {
            FaceId::Side(i) => {
                let c = p.corners();
                let (a, b) = (*c.get(i as usize)?, c[(i as usize + 1) % c.len()]);
                let half = q(b[0] - a[0]).hypot(q(b[1] - a[1])) / 2.0;
                let end = q(p.pull);
                Field::rect([-half, end.min(0.0)], [half, end.max(0.0)])
            }
            cap => {
                let flip = if cap == FaceId::End { out } else { -out };
                match p.profile()? {
                    // A beam sits on the box of a column, not on its web.
                    Profile::Section(s) => {
                        let h = s.half.map(q);
                        Field::rect([-h[0], -h[1]], h)
                    }
                    Profile::Polygon(pts) => Field::drawn(&pts, flip),
                }
            }
        };
        Some(Field { plane: Plane::GROUND, outline })
    }

    /// Refuses what could not be drawn: two pieces with one id, a piece on
    /// one that is not there or on itself, an outline of no points, a
    /// profile the library does not have.
    pub fn check(&self) -> Result<(), String> {
        for (i, p) in self.pieces.iter().enumerate() {
            let name = format!("Piece {}", p.id);
            if self.pieces[..i].iter().any(|o| o.id == p.id) {
                return Err(format!("{name} is there twice"));
            }
            if let Some(on) = p.on {
                if self.get(on.piece).is_none() {
                    return Err(format!("{name} sits on piece {}, which is not there", on.piece));
                }
                if on.piece == p.id || self.above(p.id).contains(&on.piece) {
                    return Err(format!("{name} sits on itself"));
                }
            }
            if self.leans_on(p.id, p.id) {
                return Err(format!("{name} is placed by a piece that is placed by it"));
            }
            if let Some(to) = p.upto {
                if self.get(to.piece).is_none() || p.detail().is_some() {
                    return Err(format!("{name} runs up to piece {}, which is not there", to.piece));
                }
            }
            self.check_kept(p)?;
            match (p.detail(), p.on, p.over) {
                (None, _, None) => {}
                (Some(d), Some(_), Some(over)) => {
                    if self.detail(d).is_none() {
                        return Err(format!("{name} is made to detail {d}, which is not there"));
                    }
                    if over.piece == p.id || self.get(over.piece).is_none() {
                        return Err(format!("{name} joins piece {}, which is not there", over.piece));
                    }
                    if p.pull <= Length::ZERO {
                        return Err(format!("{name} has no thickness"));
                    }
                }
                _ => return Err(format!("{name} does not join two faces")),
            }
            match &p.shape {
                Shape::Named(n) if ses_shapes::find(n).is_none() => {
                    return Err(format!("{name}: {n} is not in the library"));
                }
                Shape::Drawn { pts, closed } if pts.is_empty() || (*closed && pts.len() < 3) => {
                    return Err(format!("{name} has too few points"));
                }
                _ => {}
            }
        }
        for (i, d) in self.details.iter().enumerate() {
            if self.details[..i].iter().any(|o| o.id == d.id) {
                return Err(format!("Detail {} is there twice", d.id));
            }
            d.check()?;
        }
        self.check_views()?;
        self.check_sets()
    }

    /// What the window draws. Points and open lines have no surface; the
    /// session draws those as lines.
    pub fn scene(&self) -> Scene {
        let frames = self.frames();
        let nodes = self
            .pieces
            .iter()
            .filter(|p| p.thing().is_none())
            .filter_map(|p| {
                let profile = p.profile()?;
                let depth = if p.pull.is_zero() { sheet() } else { p.pull.abs() };
                let from = LVec3::new(Length::ZERO, Length::ZERO, p.pull.min(Length::ZERO));
                Some(Node {
                    key: key(p.id),
                    label: p.name(),
                    level: Level::Part,
                    tone: match &p.shape {
                        Shape::Named(n) => match ses_shapes::find(n).map(|s| s.family) {
                            Some(ses_shapes::Family::Lumber) => Tone::Wood,
                            _ => Tone::Steel,
                        },
                        Shape::Joint { .. } => Tone::Steel,
                        Shape::Drawn { .. } | Shape::Thing { .. } => Tone::Other,
                    },
                    parent: None,
                    frame: frames[&p.id],
                    pieces: match &p.shape {
                        Shape::Joint { made: Ok(m), .. } => m.parts(depth),
                        _ => vec![ScenePiece::add(
                            profile.prim(depth),
                            Frame::new(DQuat::IDENTITY, from),
                        )],
                    },
                })
            })
            .collect();
        Scene {
            name: "Drawing".into(),
            up: [0.0, 0.0, 1.0],
            nodes,
            ..Default::default()
        }
    }

    /// The drawing as a bigraph: pieces hold their distance fields (what is
    /// inside what), and links say what sits on what and which pieces share
    /// one library profile (what is joined to what).
    pub fn graph(&self) -> Bigraph {
        let mut g = Bigraph::default();
        let mut at = BTreeMap::new();
        for p in &self.pieces {
            let i = g.add(GraphNode::new(key(p.id), "piece", p.name()), None);
            at.insert(p.id, i);
            for e in p.profile().iter().flat_map(|x| x.edges()) {
                let id = format!("{}/{}", key(p.id), e.name);
                g.add(GraphNode::new(id, "sdf", e.name).field("math", e.math), Some(i));
            }
        }
        for p in &self.pieces {
            if let Some(on) = p.on
                && let (Some(&a), Some(&b)) = (at.get(&p.id), at.get(&on.piece))
            {
                g.link(Link::new("sits_on").at(a, "start").at(b, face_name(on.face)));
            }
            if let Some(over) = p.over
                && let (Some(&a), Some(&b)) = (at.get(&p.id), at.get(&over.piece))
            {
                g.link(Link::new("joins").at(a, "end").at(b, face_name(over.face)));
            }
            if let Some(to) = p.upto
                && let (Some(&a), Some(&b)) = (at.get(&p.id), at.get(&to.piece))
            {
                g.link(Link::new("up_to").at(a, "end").at(b, face_name(to.face)));
            }
        }
        for p in &self.pieces {
            for (way, keep) in ["across", "along"].into_iter().zip(p.kept) {
                if let Some(&b) = keep.and_then(|k| k.with()).and_then(|o| at.get(&o)) {
                    g.link(Link::new("lines_up").at(at[&p.id], way).at(b, "with"));
                }
            }
        }
        for s in &self.sets {
            let kind = match s.kind {
                Common::Even => "evenly_spaced",
                Common::Same => "same_length",
            };
            let members = s.members.iter().filter_map(|m| at.get(m));
            g.link(members.fold(Link::new(kind), |l, &n| l.at(n, "member")));
        }
        // One detail, and every place it is used.
        for d in &self.details {
            let uses: Vec<usize> = self.pieces.iter().filter(|p| p.detail() == Some(d.id)).map(|p| at[&p.id]).collect();
            let i = g.add(GraphNode::new(format!("detail-{}", d.id), "detail", d.name.clone()), None);
            let link = Link::new("made_to").at(i, "detail");
            g.link(uses.into_iter().fold(link, |l, n| l.at(n, "joint")));
        }
        for v in &self.views {
            let i = g.add(GraphNode::new(format!("view-{}", v.id), "view", v.name.clone()), None);
            let (to, role) = match v.to {
                Holds::Ground => continue,
                Holds::Face(on) => (key(on.piece), face_name(on.face)),
                Holds::Detail(d) => (format!("detail-{d}"), "detail".into()),
            };
            if let Some(to) = g.find(&to) {
                g.link(Link::new("looks_at").at(i, "view").at(to, role));
            }
        }
        let mut named: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for p in &self.pieces {
            if let Shape::Named(_) = &p.shape {
                named.entry(p.name()).or_default().push(at[&p.id]);
            }
        }
        for (name, nodes) in named {
            let i = g.add(GraphNode::new(format!("profile-{name}"), "profile", name), None);
            let link = Link::new("profile").at(i, "profile");
            g.link(nodes.into_iter().fold(link, |l, n| l.at(n, "piece")));
        }
        g
    }
}

pub fn face_name(f: FaceId) -> String {
    match f {
        FaceId::Start => "start".into(),
        FaceId::End => "end".into(),
        FaceId::Side(i) => format!("side {}", i + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ft(x: i64) -> Length {
        Length::feet(x)
    }
    const O: [Length; 2] = [Length::ZERO, Length::ZERO];

    fn column_and_beam() -> (Drawing, u32, u32) {
        let mut d = Drawing::default();
        let col = d.add(Piece {
            id: 0,
            on: None,
            over: None,
            at: O,
            kept: [None; 2],
            lay: None,
            shape: Shape::Named("W10x22".into()),
            pull: ft(9),
            upto: None,
            pins: [false; 3],
        });
        let beam = d.add(Piece {
            id: 0,
            on: Some(On { piece: col, face: FaceId::End }),
            over: None,
            at: [ft(-2), Length::ZERO],
            kept: [None; 2],
            lay: Some([ft(1), Length::ZERO]),
            shape: Shape::Named("W12x26".into()),
            pull: ft(20),
            upto: None,
            pins: [false; 3],
        });
        (d, col, beam)
    }

    #[test]
    fn a_longer_column_lifts_the_beam_on_it() {
        let (mut d, col, beam) = column_and_beam();
        let half = Length::from_in_f64(12.2 / 2.0);
        let f = d.frames()[&beam];
        assert_eq!(f.pos, LVec3::new(ft(-2), Length::ZERO, ft(9) + half));
        // Its length runs along x and its depth stands up.
        assert!((f.rot * DVec3::Z - DVec3::X).length() < 1e-9);
        assert!((f.rot * DVec3::Y - DVec3::Z).length() < 1e-9);
        d.get_mut(col).unwrap().pull = ft(10);
        assert_eq!(d.frames()[&beam].pos.z, ft(10) + half);
    }

    #[test]
    fn faces_point_outward_and_are_found_from_a_hit() {
        for ccw in [true, false] {
            let mut pts = vec![O, [ft(4), Length::ZERO], [ft(4), ft(2)], [Length::ZERO, ft(2)]];
            if !ccw {
                pts.reverse();
            }
            for pull in [ft(3), ft(-3)] {
                let p = Piece {
                    id: 1,
                    on: None,
                    over: None,
                    at: O,
                    kept: [None; 2],
                    lay: None,
                    shape: Shape::Drawn { pts: pts.clone(), closed: true },
                    pull,
                    upto: None,
            pins: [false; 3],
                };
                let mid = DVec3::new(q(ft(2)), q(ft(1)), q(pull) / 2.0);
                for id in [FaceId::Start, FaceId::End, FaceId::Side(0), FaceId::Side(1), FaceId::Side(3)] {
                    let f = p.face(id).unwrap();
                    // On the face, half way along the pull or in the middle of a cap.
                    let mut on = f.frame.pos.q();
                    match id {
                        FaceId::Side(_) => on.z = mid.z,
                        _ => (on.x, on.y) = (mid.x, mid.y),
                    }
                    assert!((on - mid).dot(f.normal()) > 0.0, "{id:?} {ccw} {pull:?}");
                    assert_eq!(p.face_at(on, f.normal()), id, "{ccw} {pull:?}");
                }
            }
        }
    }

    #[test]
    fn taking_out_a_piece_takes_what_sits_on_it() {
        let (mut d, col, _) = column_and_beam();
        assert_eq!(d.remove(col), 2);
        assert!(d.pieces.is_empty());
    }

    #[test]
    fn a_drawing_that_cannot_be_drawn_is_refused_but_never_loops() {
        let (mut d, col, beam) = column_and_beam();
        assert_eq!(d.check(), Ok(()));
        d.get_mut(col).unwrap().on = Some(On { piece: beam, face: FaceId::End });
        assert!(d.check().unwrap_err().contains("sits on itself"));
        assert_eq!(d.frames().len(), 2);
        let (mut d, col, _) = column_and_beam();
        d.get_mut(col).unwrap().shape = Shape::Named("W10x23".into());
        assert!(d.check().unwrap_err().contains("not in the library"));
    }

    #[test]
    fn a_piece_is_one_small_record() {
        let (d, _, _) = column_and_beam();
        let text = serde_json::to_string(&d.pieces[0]).unwrap();
        assert_eq!(text, r#"{"id":1,"at":[0,0],"shape":{"named":"W10x22"},"pull":1755648}"#);
        assert_eq!(serde_json::from_str::<Piece>(&text).unwrap(), d.pieces[0]);
    }

    #[test]
    fn the_graph_nests_the_fields_and_links_the_pieces() {
        let (d, _, _) = column_and_beam();
        let g = d.graph();
        g.check().unwrap();
        let col = g.find("piece-1").unwrap();
        let held: Vec<_> = g.children(col).iter().map(|&i| g.nodes[i].label.clone()).collect();
        assert_eq!(held, ["width", "depth", "pocket", "length"]);
        assert!(g.links.iter().any(|l| l.kind == "sits_on"));
    }
}
