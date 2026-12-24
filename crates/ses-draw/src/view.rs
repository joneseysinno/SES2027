//! Kept views (ADR 0145): a camera that is part of the graph.
//!
//! A view says what it is held to, and where the eye is in that thing's own
//! axes. So it holds no position in space, like a piece: when the column
//! under a joint gets longer, the view of the joint goes up with it. One held
//! to a detail is a view of every place the detail is used.

use std::collections::BTreeMap;

use glam::DVec3;
use serde::{Deserialize, Serialize};
use ses_units::Length;
use ses_view::{Camera, Frame, LVec3, Projection};

use crate::drawing::{Drawing, FaceId, On, turned};

/// What a view goes along with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    /// Nothing: it stays where it is.
    #[default]
    Ground,
    /// A face of a piece. Any face of a joint is the joint itself.
    Face(On),
    /// Every place a detail is used, in any version.
    Detail(u32),
}

/// How much it takes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lens {
    /// From top to bottom, millionths of a degree.
    Angle(u32),
    /// Without perspective: this much from top to bottom.
    Flat(Length),
}

/// One node of the drawing, and one stored record. The three points are in
/// the axes of what it is held to ([`Drawing::axes`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub to: Holds,
    pub eye: [Length; 3],
    /// What it looks at.
    pub aim: [Length; 3],
    /// A point straight over the eye in the picture: which way is up.
    pub head: [Length; 3],
    pub lens: Lens,
}

const MICRO: f64 = 1e6;
/// The longest name kept, in letters.
const NAME: usize = 80;

fn dv(p: [Length; 3]) -> DVec3 {
    DVec3::from_array(p.map(|x| x.quanta() as f64))
}

impl View {
    /// What `c` sees, looking at `aim`, as seen from `axes`.
    pub fn of(c: &Camera, aim: LVec3, axes: Frame) -> View {
        let c = c.centred();
        let own = |p: LVec3| {
            let v = axes.rot.inverse() * p.rel(axes.pos);
            v.to_array().map(|x| Length::from_quanta(x.round() as i64))
        };
        let far = aim.rel(c.eye).length();
        View {
            id: 0,
            name: String::new(),
            to: Holds::Ground,
            eye: own(c.eye),
            aim: own(aim),
            head: own(c.eye + LVec3::from_q(c.cam_up() * far)),
            lens: match c.projection {
                Projection::Perspective { fov_y } => Lens::Angle((fov_y.to_degrees() * MICRO).round() as u32),
                Projection::Ortho { height } => Lens::Flat(Length::from_quanta(height.round() as i64)),
            },
        }
    }

    /// The camera, and what it looks at, when what it is held to is at
    /// `axes`. `like` gives the size of the picture and which way is up in
    /// the model.
    pub fn camera(&self, axes: Frame, like: &Camera) -> (Camera, LVec3) {
        let at = |p| axes.pos + LVec3::from_q(axes.rot * dv(p));
        let (eye, aim) = (at(self.eye), at(self.aim));
        let projection = match self.lens {
            Lens::Angle(a) => Projection::Perspective { fov_y: (a as f64 / MICRO).to_radians() },
            Lens::Flat(h) => Projection::Ortho { height: h.quanta() as f64 },
        };
        let over = axes.rot * (dv(self.head) - dv(self.eye));
        let c = Camera::looking_at(eye, aim, over, projection, like.size);
        (Camera { up: like.up, ..c }, aim)
    }

    pub fn check(&self) -> Result<(), String> {
        let name = format!("View {}", self.id);
        let (ahead, over) = (dv(self.aim) - dv(self.eye), dv(self.head) - dv(self.eye));
        if ahead.normalize_or_zero().cross(over.normalize_or_zero()).length() < 1e-3 {
            return Err(format!("{name} looks nowhere"));
        }
        let some = match self.lens {
            Lens::Angle(a) => (1..170 * MICRO as u32).contains(&a),
            Lens::Flat(h) => h > Length::ZERO,
        };
        if !some {
            return Err(format!("{name} has no lens"));
        }
        if self.name.trim().is_empty() || self.name.chars().count() > NAME {
            return Err(format!("{name} needs a name of up to {NAME} letters"));
        }
        Ok(())
    }
}

/// One place a view shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// The joint there, for a view of a detail.
    pub joint: Option<u32>,
    pub axes: Frame,
}

impl Drawing {
    pub fn view(&self, id: u32) -> Option<&View> {
        self.views.iter().find(|v| v.id == id)
    }

    pub fn add_view(&mut self, mut v: View) -> u32 {
        v.id = self.views.iter().map(|v| v.id).max().unwrap_or(0) + 1;
        let id = v.id;
        self.views.push(v);
        id
    }

    /// The axes a view held to `on` is measured in: the face's own, or for a
    /// joint, out of the face it sits on and along the beam over it, so they
    /// are the same at every place of a detail.
    pub fn axes(&self, on: On) -> Option<Frame> {
        let p = self.get(on.piece)?;
        let Some(over) = p.over.filter(|_| p.detail().is_some()) else {
            return Some(self.plane(Some(on))?.frame);
        };
        let frames = self.frames();
        let (own, beam) = (frames.get(&p.id)?, frames.get(&over.piece)?);
        let n = own.rot * DVec3::Z;
        let run = beam.rot * DVec3::Z;
        let x = (run - n * run.dot(n)).normalize_or(own.rot * DVec3::X);
        Some(Frame::new(turned(x, n.cross(x)), own.pos))
    }

    /// Everywhere `v` is a view of. Empty when nothing uses its detail now.
    pub fn spots(&self, v: &View) -> Vec<Spot> {
        match v.to {
            Holds::Ground => vec![Spot { joint: None, axes: Frame::IDENTITY }],
            Holds::Face(on) => self.axes(on).map(|axes| Spot { joint: None, axes }).into_iter().collect(),
            Holds::Detail(d) => self
                .pieces
                .iter()
                .filter(|p| p.detail().is_some_and(|x| self.latest(x) == self.latest(d)))
                .filter_map(|p| Some(Spot { joint: Some(p.id), axes: self.axes(On { piece: p.id, face: FaceId::End })? }))
                .collect(),
        }
    }

    /// The view the detail of joint `id` carries, the last one kept.
    pub fn view_of_joint(&self, id: u32) -> Option<&View> {
        let d = self.latest(self.get(id)?.detail()?);
        self.views.iter().rev().find(|v| matches!(v.to, Holds::Detail(x) if self.latest(x) == d))
    }

    /// Use view `id`, now of one joint, at every place of its detail.
    pub fn view_everywhere(&mut self, id: u32) -> Result<usize, String> {
        let detail = match self.view(id).ok_or(GONE)?.to {
            Holds::Face(on) => self.get(on.piece).and_then(|p| p.detail()),
            _ => None,
        };
        let detail = detail.ok_or("Only a view of a joint can be used at every one like it")?;
        let to = Holds::Detail(self.latest(detail));
        let v = self.views.iter_mut().find(|v| v.id == id).ok_or(GONE)?;
        v.to = to;
        let v = v.clone();
        Ok(self.spots(&v).len())
    }

    pub fn name_view(&mut self, id: u32, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME {
            return Err(format!("A name has 1 to {NAME} letters"));
        }
        self.views.iter_mut().find(|v| v.id == id).ok_or(GONE)?.name = name.into();
        Ok(())
    }

    pub fn drop_view(&mut self, id: u32) -> Result<(), String> {
        let i = self.views.iter().position(|v| v.id == id).ok_or(GONE)?;
        self.views.remove(i);
        Ok(())
    }

    /// Views of a detail are of its latest version, and one whose piece is
    /// gone stays where it was in `before`.
    pub(crate) fn mend_views(&mut self, before: &[&Drawing]) {
        for i in 0..self.views.len() {
            let to = match self.views[i].to {
                Holds::Face(on) if self.get(on.piece).is_none() => {
                    let axes = before.iter().find_map(|d| d.axes(on)).unwrap_or_default();
                    let v = &mut self.views[i];
                    for p in [&mut v.eye, &mut v.aim, &mut v.head] {
                        let w = axes.pos + LVec3::from_q(axes.rot * dv(*p));
                        *p = [w.x, w.y, w.z];
                    }
                    Holds::Ground
                }
                Holds::Detail(d) => Holds::Detail(self.latest(d)),
                as_is => as_is,
            };
            self.views[i].to = to;
        }
    }

    /// The views of `mine` put into this one, as pieces are.
    pub(crate) fn rebase_views(&mut self, base: &Drawing, mine: &Drawing, pieces: &BTreeMap<u32, u32>, details: &BTreeMap<u32, u32>) {
        self.views.retain(|v| base.view(v.id).is_none() || mine.view(v.id).is_some());
        for v in mine.views.iter().filter(|v| base.view(v.id) != Some(v)) {
            let v = v.renamed(pieces, details);
            match self.views.iter_mut().find(|o| o.id == v.id) {
                Some(o) if *o == v => {}
                Some(_) if base.view(v.id).is_none() => {
                    self.add_view(v);
                }
                Some(o) => *o = v,
                None => self.views.push(v),
            }
        }
        self.views.sort_by_key(|v| v.id);
        self.mend_views(&[mine, base]);
    }

    pub(crate) fn check_views(&self) -> Result<(), String> {
        for (i, v) in self.views.iter().enumerate() {
            if self.views[..i].iter().any(|o| o.id == v.id) {
                return Err(format!("View {} is there twice", v.id));
            }
            v.check()?;
            let there = match v.to {
                Holds::Ground => true,
                Holds::Face(on) => self.get(on.piece).is_some(),
                Holds::Detail(d) => self.detail(d).is_some(),
            };
            if !there {
                return Err(format!("View {} is held to something that is not there", v.id));
            }
        }
        Ok(())
    }
}

const GONE: &str = "That view is gone";

impl View {
    /// Held to the same things under their new ids.
    pub(crate) fn renamed(&self, pieces: &BTreeMap<u32, u32>, details: &BTreeMap<u32, u32>) -> View {
        let to = match self.to {
            Holds::Ground => Holds::Ground,
            Holds::Face(on) => Holds::Face(On { piece: pieces.get(&on.piece).copied().unwrap_or(on.piece), ..on }),
            Holds::Detail(d) => Holds::Detail(details.get(&d).copied().unwrap_or(d)),
        };
        View { to, ..self.clone() }
    }
}

#[cfg(test)]
mod tests;
