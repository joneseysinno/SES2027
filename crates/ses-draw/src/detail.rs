//! [`Detail`]: how two faces join, said once and used wherever they meet
//! (ADR 0134).
//!
//! The first detail is a **cap plate**: it joins the end of a steel shape
//! that stands to the bottom of an I-shape laid over it, with a plate and
//! bolts. Each place it is used is a node of the drawing like any other
//! piece ([`Shape::Joint`]): it sits on the column's end, the beam sits on
//! it, and so its plate lifts the beam. What it looks like is never stored:
//! [`Drawing::fit`] sizes it from the two faces it joins.
//!
//! A detail in use is never rewritten. A change makes a new one that says
//! which it replaces, and the places still on the old one are said to be
//! ([`Joint::old`]) until someone moves them over.

use glam::DVec3;
use serde::{Deserialize, Serialize};
use ses_shapes::{Family, Outline};
use ses_units::{Format, Length};
use ses_view::{Frame, LVec3, Piece as ScenePiece, Prim};

use crate::drawing::{Drawing, FaceId, On, Piece, Shape};
use crate::profile::Profile;

/// A cap plate: its own sizes. What it takes from the faces it joins is
/// worked out at each place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detail {
    pub id: u32,
    pub name: String,
    /// The plate's thickness.
    pub thick: Length,
    /// Bolt diameter.
    pub bolt: Length,
    /// From the outside of the column to the middle of a bolt.
    pub clear: Length,
    /// From the middle of a bolt to the end of the plate.
    pub edge: Length,
    /// The one it replaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<u32>,
}

/// What a detail comes to at one place, in the column end's own axes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Made {
    /// The plate's corners, counter-clockwise.
    pub plate: Vec<[Length; 2]>,
    pub bolts: Vec<[Length; 2]>,
    /// Bolt diameter.
    pub bolt: Length,
    /// The beam's flange, that the bolts go through.
    pub flange: Length,
    /// From the column's end to the beam's bottom.
    pub gap: Length,
}

/// Two faces a detail could join.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The end that holds up.
    pub under: On,
    /// The face held up.
    pub over: On,
    /// The beam is placed by this end, so the plate lifts it.
    pub seat: bool,
}

/// A place joined by a detail, as a list shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Joint {
    pub piece: u32,
    pub detail: u32,
    /// Its plate was given a thickness of its own here.
    pub own: bool,
    /// The detail was changed since: this place still has the old one.
    pub old: bool,
    /// What does not fit, in words.
    pub wrong: Option<String>,
}

/// A change to the details asked for from outside the window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edit {
    /// Join every place detail `id` fits.
    Join(u32),
    /// Give a detail other sizes.
    Change(Detail),
    /// Bring every place still on an older version to detail `id`.
    Renew(u32),
    /// Use a view of one joint at every place of its detail (ADR 0145).
    ViewEverywhere(u32),
    NameView(u32, String),
    DropView(u32),
}

fn q(l: Length) -> f64 {
    l.quanta() as f64
}
fn l(q: f64) -> Length {
    Length::from_quanta(q.round() as i64)
}

/// Not sized yet, as a joint comes from storage.
pub(crate) fn unfitted() -> Result<Made, &'static str> {
    Err("Not worked out yet")
}

/// Closer than this is touching.
fn touch() -> Length {
    Length::inch_fraction(1, 32)
}

/// The thinnest plate a pull leaves.
pub(crate) fn thinnest() -> Length {
    Length::inch_fraction(1, 8)
}

impl Detail {
    /// A plate and bolts to start from, not from a calculation.
    pub fn cap_plate() -> Detail {
        Detail {
            id: 0,
            name: "Cap plate".into(),
            thick: Length::inch_fraction(1, 2),
            bolt: Length::inch_fraction(3, 4),
            clear: Length::inch_fraction(3, 2),
            edge: Length::inch_fraction(5, 4),
            was: None,
        }
    }

    pub fn check(&self) -> Result<(), String> {
        for (what, n) in [("plate", self.thick), ("bolt", self.bolt), ("bolt's distance from the column", self.clear), ("bolt's edge distance", self.edge)] {
            if n <= Length::ZERO {
                return Err(format!("{}: the {what} needs a size more than zero", self.name));
            }
        }
        Ok(())
    }

    fn same_sizes(&self, o: &Detail) -> bool {
        (self.thick, self.bolt, self.clear, self.edge) == (o.thick, o.bolt, o.clear, o.edge)
    }
}

/// Depth, flange width, web and flange thickness of a steel I-shape.
fn i_shape(p: &Piece) -> Option<(f64, f64, f64, f64)> {
    let Shape::Named(n) = &p.shape else { return None };
    match ses_shapes::find(n)?.outline {
        Outline::I { d, bf, tw, tf } => Some((d, bf, tw, tf)),
        _ => None,
    }
}

/// A steel shape that stands: its ends can hold something up.
fn stands(p: &Piece) -> bool {
    p.lay.is_none()
        && !p.pull.is_zero()
        && matches!(&p.shape, Shape::Named(n) if ses_shapes::find(n).is_some_and(|s| s.family != Family::Lumber))
}

/// An I-shape laid down: its bottom is a flange with room for bolts.
fn lies(p: &Piece) -> bool {
    p.lay.is_some() && p.pull > Length::ZERO && i_shape(p).is_some()
}

/// The bottom of a laid library shape.
pub(crate) const BOTTOM: FaceId = FaceId::Side(0);

/// The plate and bolts between the end of `under` and the bottom of `over`,
/// or why there are none.
fn made(d: &Detail, end: Frame, under: &Piece, beam: Frame, over: &Piece) -> Result<Made, &'static str> {
    let (depth, bf, tw, tf) = i_shape(over).ok_or("What it holds up is not an I-shape")?;
    let Some(Profile::Section(s)) = under.profile() else {
        return Err("What it sits on is not a steel shape");
    };
    let inch = |x: f64| q(Length::from_in_f64(x));
    let (u, v, n) = (end.rot * DVec3::X, end.rot * DVec3::Y, end.rot * DVec3::Z);
    if (beam.rot * DVec3::Y).dot(n) < 0.999 {
        return Err("The beam does not lie flat over it");
    }
    let to = (beam.pos - end.pos).q();
    let run = beam.rot * DVec3::Z;
    let dir = [run.dot(u), run.dot(v)];
    let side = [-dir[1], dir[0]];
    let at = [to.dot(u), to.dot(v)];
    let dot = |a: [f64; 2], b: [f64; 2]| a[0] * b[0] + a[1] * b[1];
    // From the column's middle, along the beam and across it.
    let (from, off) = (dot(at, dir), dot(at, side));
    let till = from + q(over.pull);
    let half = s.half.map(q);
    let (along, across) = (
        half[0] * dir[0].abs() + half[1] * dir[1].abs(),
        half[0] * dir[1].abs() + half[1] * dir[0].abs(),
    );
    if off.abs() > across || from >= along || till <= -along {
        return Err("The beam no longer passes over it");
    }
    let (clear, edge) = (q(d.clear), q(d.edge));
    let has = |s: f64| from + edge <= s * (along + clear) && s * (along + clear) <= till - edge;
    let ends = [-1.0, 1.0].map(|s| s * (along + if has(s) { clear + edge } else { 0.0 }));
    let wide = [(-across).min(off - inch(bf) / 2.0), across.max(off + inch(bf) / 2.0)];
    let place = |a: f64, b: f64| [l(a * dir[0] + b * side[0]), l(a * dir[1] + b * side[1])];
    // Midway between the web and the flange's edge, to the quarter inch.
    let gage = ((tw + bf) / 2.0 * 4.0).round() / 4.0;
    let bolts = [-1.0, 1.0]
        .into_iter()
        .filter(|s| has(*s))
        .flat_map(|s| [-1.0, 1.0].map(|t| place(s * (along + clear), off + t * inch(gage) / 2.0)))
        .collect();
    Ok(Made {
        plate: vec![place(ends[0], wide[0]), place(ends[1], wide[0]), place(ends[1], wide[1]), place(ends[0], wide[1])],
        bolts,
        bolt: d.bolt,
        flange: Length::from_in_f64(tf),
        gap: l(to.dot(n) - inch(depth / 2.0)),
    })
}

impl Made {
    /// The plate `thick` and its bolts, from the column's end up.
    pub fn parts(&self, thick: Length) -> Vec<ScenePiece> {
        let up = |at: [Length; 2], z: Length| Frame::new(glam::DQuat::IDENTITY, LVec3::new(at[0], at[1], z));
        let plate = Prim::Extrusion {
            outer: self.plate.clone(),
            holes: Vec::new(),
            depth: thick,
        };
        let mut out = vec![ScenePiece::add(plate, Frame::IDENTITY)];
        let d = q(self.bolt);
        // A head below, a nut above, and a little thread past it.
        let (head, nut, wide) = (l(d * 0.625), l(d), l(d * 0.8));
        let top = self.gap.max(thick) + self.flange;
        for &b in &self.bolts {
            out.push(ScenePiece::add(Prim::Cylinder { r: wide, h: head }, up(b, -head)));
            out.push(ScenePiece::add(Prim::Cylinder { r: wide, h: nut }, up(b, top)));
            out.push(ScenePiece::add(Prim::Cylinder { r: l(d / 2.0), h: top + nut + l(d * 0.25) }, up(b, Length::ZERO)));
        }
        out
    }
}

impl Drawing {
    pub fn detail(&self, id: u32) -> Option<&Detail> {
        self.details.iter().find(|d| d.id == id)
    }

    /// The details to pick from: each one's latest version, or the cap
    /// plate to start with (id 0 until it is used or changed).
    pub fn offered(&self) -> Vec<Detail> {
        let latest: Vec<Detail> = self
            .details
            .iter()
            .filter(|d| !self.details.iter().any(|n| n.was == Some(d.id)))
            .cloned()
            .collect();
        if latest.is_empty() { vec![Detail::cap_plate()] } else { latest }
    }

    /// The latest version of detail `id`.
    pub fn latest(&self, id: u32) -> u32 {
        let mut at = id;
        // As many steps as there are, should they go round.
        for _ in 0..self.details.len() {
            match self.details.iter().find(|d| d.was == Some(at)) {
                Some(d) => at = d.id,
                None => break,
            }
        }
        at
    }

    fn uses(&self, id: u32) -> bool {
        self.pieces.iter().any(|p| p.detail() == Some(id))
    }

    fn add_detail(&mut self, mut d: Detail) -> u32 {
        d.id = self.details.iter().map(|d| d.id).max().unwrap_or(0) + 1;
        let id = d.id;
        self.details.push(d);
        id
    }

    /// Forget old versions no place has any more.
    pub(crate) fn keep_details(&mut self) {
        let keep: Vec<u32> = self
            .details
            .iter()
            .filter(|d| self.uses(d.id) || self.latest(d.id) == d.id)
            .map(|d| d.id)
            .collect();
        for i in 0..self.details.len() {
            // What a kept one replaced may be gone: then the one before it.
            let mut was = self.details[i].was;
            for _ in 0..self.details.len() {
                match was {
                    Some(w) if !keep.contains(&w) => was = self.detail(w).and_then(|d| d.was),
                    _ => break,
                }
            }
            self.details[i].was = was.filter(|w| keep.contains(w));
        }
        self.details.retain(|d| keep.contains(&d.id));
    }

    /// Size every joint from the two faces it joins.
    /// Bring kept pieces to where their faces are now first, since a joint is
    /// sized from where the beam is, and again after, for what sits on a
    /// plate that changed.
    pub fn fit(&mut self) {
        self.settle();
        if !self.pieces.iter().any(|p| p.detail().is_some()) {
            return;
        }
        let frames = self.frames();
        let now: Vec<(u32, Result<Made, &'static str>)> = self
            .pieces
            .iter()
            .filter_map(|p| {
                let d = self.detail(p.detail()?);
                let made = || {
                    let (on, over) = (p.on?, self.get(p.over?.piece)?);
                    let end = self.plane(Some(on))?.frame;
                    Some(made(d?, end, self.get(on.piece)?, frames[&over.id], over))
                };
                Some((p.id, made().unwrap_or(Err("What it joined is gone"))))
            })
            .collect();
        for (id, m) in now {
            if let Some(Shape::Joint { made, .. }) = self.get_mut(id).map(|p| &mut p.shape) {
                *made = m;
            }
        }
        self.settle();
    }

    /// Everywhere detail `d` fits and nothing joins yet: where a beam sits
    /// on a column's end, and where it passes over another one that it
    /// would then meet.
    pub fn places(&self, d: &Detail) -> Vec<Place> {
        let frames = self.frames();
        let fits = |under: On, beam: &Piece| {
            let col = self.get(under.piece)?;
            let end = self.plane(Some(under))?.frame;
            made(d, end, col, frames[&beam.id], beam).ok().filter(|m| !m.bolts.is_empty())
        };
        let mut out = Vec::new();
        for beam in self.pieces.iter().filter(|p| lies(p)) {
            let over = On { piece: beam.id, face: BOTTOM };
            let seat = beam
                .on
                .filter(|on| !matches!(on.face, FaceId::Side(_)) && self.get(on.piece).is_some_and(stands))
                .filter(|on| fits(*on, beam).is_some());
            out.extend(seat.map(|under| Place { under, over, seat: true }));
            let lift = if seat.is_some() { d.thick } else { Length::ZERO };
            for col in self.pieces.iter().filter(|p| stands(p)) {
                for face in [FaceId::End, FaceId::Start] {
                    let under = On { piece: col.id, face };
                    let taken = beam.on == Some(under)
                        || self.pieces.iter().any(|j| j.on == Some(under) && j.over == Some(over));
                    if !taken
                        && let Some(m) = fits(under, beam)
                        // One that runs up to the beam makes room for the plate.
                        && (col.upto == Some(over) && face == FaceId::End
                            || (m.gap + lift - d.thick).abs() <= touch())
                    {
                        out.push(Place { under, over, seat: false });
                    }
                }
            }
        }
        out
    }

    /// Join every place detail `id` fits. Answers how many.
    pub fn join(&mut self, id: u32) -> usize {
        let Some(d) = self.detail(id).cloned().or_else(|| (id == 0).then(Detail::cap_plate)) else {
            return 0;
        };
        let places = self.places(&d);
        if places.is_empty() {
            return 0;
        }
        let detail = if self.detail(id).is_some() { id } else { self.add_detail(d.clone()) };
        for p in &places {
            let j = self.add(Piece {
                id: 0,
                on: Some(p.under),
                over: Some(p.over),
                at: [Length::ZERO; 2],
                kept: [None; 2],
                lay: None,
                shape: Shape::Joint { detail, made: unfitted() },
                pull: d.thick,
                upto: None,
                pins: [false; 3],
            });
            if p.seat && let Some(b) = self.get_mut(p.over.piece) {
                b.on = Some(On { piece: j, face: FaceId::End });
            }
        }
        self.fit();
        places.len()
    }

    /// Do what was asked from outside the window. Answers how many places
    /// it changed.
    pub fn edit(&mut self, e: Edit) -> Result<usize, String> {
        match e {
            Edit::Join(id) => Ok(self.join(id)),
            Edit::Change(new) => {
                new.check()?;
                match self.detail(new.id).cloned() {
                    Some(old) if old.same_sizes(&new) => {}
                    // Places have it: they keep it until they are moved over.
                    Some(old) if self.uses(old.id) => {
                        self.add_detail(Detail { was: Some(old.id), ..new });
                    }
                    Some(old) => {
                        self.details.retain(|d| d.id != old.id);
                        self.details.push(Detail { was: old.was, ..new });
                        self.details.sort_by_key(|d| d.id);
                    }
                    None => {
                        self.add_detail(Detail { was: None, ..new });
                    }
                }
                self.mend_views(&[]);
                Ok(0)
            }
            Edit::ViewEverywhere(id) => self.view_everywhere(id),
            Edit::NameView(id, name) => self.name_view(id, &name).map(|_| 0),
            Edit::DropView(id) => self.drop_view(id).map(|_| 0),
            Edit::Renew(id) => {
                let to = self.detail(id).cloned().ok_or("That detail is gone")?;
                let old: Vec<(u32, bool)> = self
                    .joints()
                    .into_iter()
                    .filter(|j| j.detail != id && self.latest(j.detail) == id)
                    .map(|j| (j.piece, j.own))
                    .collect();
                for &(piece, own) in &old {
                    if let Some(p) = self.get_mut(piece) {
                        p.shape = Shape::Joint { detail: id, made: unfitted() };
                        // A plate given its own thickness keeps it.
                        if !own {
                            p.pull = to.thick;
                        }
                    }
                }
                self.fit();
                Ok(old.len())
            }
        }
    }

    /// Every joined place, and what is to be said about it. The drawing is
    /// [`Drawing::fit`] first.
    pub fn joints(&self) -> Vec<Joint> {
        self.pieces
            .iter()
            .filter_map(|p| {
                let Shape::Joint { detail, made } = &p.shape else { return None };
                Some(Joint {
                    piece: p.id,
                    detail: *detail,
                    own: self.detail(*detail).is_some_and(|d| d.thick != p.pull),
                    old: self.latest(*detail) != *detail,
                    wrong: wrong(made, p.pull),
                })
            })
            .collect()
    }
}

/// What does not fit where a plate `thick` was made, in words.
pub(crate) fn wrong(m: &Result<Made, &'static str>, thick: Length) -> Option<String> {
    let m = match m {
        Ok(m) => m,
        Err(e) => return Some((*e).into()),
    };
    let say = |x: Length| Format::default_for(ses_units::System::Imperial).format(x.abs());
    let off = m.gap - thick;
    if off > touch() {
        Some(format!("A gap of {} between the plate and the beam", say(off)))
    } else if off < -touch() {
        Some(format!("The plate runs {} into the beam", say(off)))
    } else if m.bolts.is_empty() {
        Some("The beam is too short here for any bolts".into())
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
