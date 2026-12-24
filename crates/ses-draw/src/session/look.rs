//! Where to look from (ADR 0145): the best angle on a joint, kept views,
//! and the second camera's eye.

use ses_view::{Glass, Subject, best_angle};

use super::*;
use crate::view::{Holds, View};

/// A kept view being looked through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Through {
    view: u32,
    /// Which of the places it is a view of.
    place: usize,
    /// As it was put there: once the camera is moved, it is let go.
    camera: Camera,
}

/// Going round the joints of one piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Tour {
    piece: u32,
    at: usize,
}

/// The second camera's eye, and what it is for.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Second {
    parts: Vec<u32>,
    shown: u64,
    eye: Option<(Camera, LVec3)>,
}

/// Where two pieces meet.
#[derive(Clone, Debug, PartialEq)]
struct Meet {
    parts: Vec<u32>,
    joint: Option<u32>,
    at: LVec3,
    /// How far round it matters, quanta.
    reach: f64,
}

/// Node `key` of the scene and all in it.
fn nodes_of(s: &Scene, key: &str) -> Vec<usize> {
    let Some(top) = s.nodes.iter().position(|n| n.key == key) else { return Vec::new() };
    let within = |mut i: usize| loop {
        if i == top {
            return true;
        }
        match s.nodes[i].parent {
            Some(p) => i = p as usize,
            None => return false,
        }
    };
    (0..s.nodes.len()).filter(|&i| within(i)).collect()
}

/// The middle of a piece's profile in its own axes, and how far its corners
/// are from there.
fn girth(p: &Piece) -> ([f64; 2], f64) {
    if let Some(Profile::Section(s)) = p.profile() {
        return ([0.0; 2], q(s.half[0]).hypot(q(s.half[1])));
    }
    let c = p.corners();
    let side = |k: usize| {
        let v = c.iter().map(|c| q(c[k]));
        (v.clone().fold(f64::INFINITY, f64::min), v.fold(f64::NEG_INFINITY, f64::max))
    };
    if c.is_empty() {
        return ([0.0; 2], 0.0);
    }
    let ((x0, x1), (y0, y1)) = (side(0), side(1));
    ([(x0 + x1) / 2.0, (y0 + y1) / 2.0], (x1 - x0).hypot(y1 - y0) / 2.0)
}

/// The same view, whatever the size of the window.
fn alike(a: &Camera, b: &Camera) -> bool {
    Camera { size: b.size, ..*a } == *b
}

impl Session {
    /// Everywhere piece `id` meets another.
    fn meets_of(&self, id: u32) -> Vec<Meet> {
        let d = &self.drawing;
        let frames = d.frames();
        // The middle of a piece's profile, `z` along its pull.
        let mid = |p: &Piece, z: Length| {
            let ([x, y], _) = girth(p);
            frames[&p.id].then(Frame::new(DQuat::IDENTITY, LVec3::new(l(x), l(y), z))).pos
        };
        let meet = |a: &Piece, b: &Piece, joint: Option<u32>, at: LVec3| {
            let small = girth(a).1.min(girth(b).1);
            Meet {
                parts: [Some(a.id), joint, Some(b.id)].into_iter().flatten().collect(),
                joint,
                at,
                reach: (small * 2.5).max(q(Length::inches(8))),
            }
        };
        let mut out = Vec::new();
        for p in &d.pieces {
            let to = |on: Option<On>| on.and_then(|on| Some((on, d.get(on.piece)?)));
            if p.detail().is_some() {
                if let (Some((_, a)), Some((_, b))) = (to(p.on), to(p.over))
                    && [a.id, p.id, b.id].contains(&id)
                {
                    out.push(meet(a, b, Some(p.id), frames[&p.id].pos));
                }
                continue;
            }
            if let Some((on, b)) = to(p.on)
                && b.detail().is_none()
                && [p.id, b.id].contains(&id)
            {
                // A beam laid over a column meets it at the column.
                let cap = !matches!(on.face, FaceId::Side(_)) && b.thing().is_none();
                let at = if p.lay.is_some() && cap {
                    mid(b, if on.face == FaceId::End { b.pull } else { Length::ZERO })
                } else {
                    mid(p, Length::ZERO)
                };
                out.push(meet(b, p, None, at));
            }
            if let Some((_, b)) = to(p.upto)
                && [p.id, b.id].contains(&id)
            {
                out.push(meet(p, b, None, mid(p, p.pull)));
            }
        }
        out
    }

    /// The best camera on `m`: the one its detail carries, or worked out.
    fn eye_on(&self, c: &Controls, m: &Meet, size: (f64, f64)) -> Option<(Camera, LVec3)> {
        if let Some(v) = m.joint.and_then(|j| self.drawing.view_of_joint(j)) {
            let axes = self.drawing.axes(On { piece: m.joint?, face: FaceId::End })?;
            return Some(v.camera(axes, &Camera { size, ..c.camera }));
        }
        let s = c.scene.as_ref()?;
        let parts = m.parts.iter().map(|p| nodes_of(s, &self.scene_key(*p))).collect();
        let subject = Subject { parts, at: m.at, reach: m.reach };
        let cam = best_angle(s, &c.drawn_solid(), &subject, c.camera.eye.rel(m.at), size)?;
        Some((cam, m.at))
    }

    /// The whole of node `key`, from its best side.
    fn eye_on_all(&self, c: &Controls, key: &str) -> Option<(Camera, LVec3)> {
        let s = c.scene.as_ref()?;
        let (lo, hi) = box_of(s, s.nodes.iter().position(|n| n.key == key)?)?;
        let half = (hi - lo).q() / 2.0;
        let at = lo + LVec3::from_q(half);
        let subject = Subject { parts: vec![nodes_of(s, key)], at, reach: half.length() };
        let cam = best_angle(s, &c.drawn_solid(), &subject, c.camera.eye.rel(at), c.camera.size)?;
        Some((cam, at))
    }

    /// B: turn to the best angle on the picked joint, or on a joint of the
    /// picked piece; again for its next one. With nothing picked, on what is
    /// under the cursor.
    pub(super) fn best(&mut self, c: &mut Controls) {
        let under = c.cursor.and_then(|px| self.hit_at(c, px));
        let piece = self.selected.or_else(|| Some(under?.0.piece).filter(|_| c.picked.is_none()));
        let meets = piece.map(|p| self.meets_of(p)).unwrap_or_default();
        let eye = match piece {
            Some(p) if !meets.is_empty() => {
                let near = under.filter(|u| u.0.piece == p).map(|u| u.1);
                let first = || {
                    let far = |m: &Meet| near.map_or(0.0, |n| m.at.rel(n).length());
                    (0..meets.len()).min_by(|&a, &b| far(&meets[a]).total_cmp(&far(&meets[b]))).unwrap_or(0)
                };
                let at = match self.tour {
                    Some(t) if t.piece == p => (t.at + 1) % meets.len(),
                    _ => first(),
                };
                self.tour = Some(Tour { piece: p, at });
                self.eye_on(c, &meets[at], c.camera.size)
            }
            Some(p) => self.eye_on_all(c, &self.scene_key(p)),
            None => c
                .picked
                .and_then(|i| Some(c.scene.as_ref()?.nodes.get(i)?.key.clone()))
                .and_then(|k| self.eye_on_all(c, &k)),
        };
        self.said = None;
        match eye {
            Some((cam, at)) => c.fly(cam, at),
            None => self.said = Some("Pick a joint or a piece first, then B".into()),
        }
    }

    /// Give the second camera its eye: the best angle on the joint nearest
    /// the cursor on the piece there. It is worked out once for each joint.
    pub fn second_eye(&mut self, c: &mut Controls) {
        c.second = None;
        if c.glass != Some(Glass::Angle) || self.held.is_some() {
            return;
        }
        let Some((on, hit)) = c.cursor.and_then(|px| self.hit_at(c, px)) else { return };
        let far = |m: &Meet| m.at.rel(hit).length();
        let near = self.meets_of(on.piece).into_iter().filter(|m| far(m) < m.reach * 2.0).min_by(|a, b| far(a).total_cmp(&far(b)));
        let Some(m) = near else { return };
        if !self.second.as_ref().is_some_and(|s| s.parts == m.parts && s.shown == self.shown) {
            let eye = self.eye_on(c, &m, (240.0, 240.0));
            self.second = Some(Second { parts: m.parts, shown: self.shown, eye });
        }
        c.second = self.second.as_ref().and_then(|s| s.eye);
    }

    // --- kept views ---------------------------------------------------------

    /// What the middle of the picture is on, as something to hold a view to.
    fn middle_of(&mut self, c: &Controls) -> (Holds, LVec3) {
        let px = (c.camera.size.0 / 2.0, c.camera.size.1 / 2.0);
        let ray = c.camera.ray(px);
        let ahead = c.camera.eye + LVec3::from_q(ray.at(c.depth_under(px)));
        let Some(hit) = c.pick(px) else { return (Holds::Ground, ahead) };
        // A thing of the model joins the drawing to be held to.
        if let Some((name, lo, hi)) = self.thing_hit(&hit)
            && self.drawing.thing(&name).is_none()
        {
            self.drawing.add(Piece::of_thing(&name, lo, hi));
        }
        let Some((on, at)) = self.hit_at(c, px) else { return (Holds::Ground, hit.at) };
        let far = |m: &Meet| m.at.rel(at).length();
        let joint = self
            .meets_of(on.piece)
            .into_iter()
            .filter(|m| m.joint.is_some() && far(m) < m.reach)
            .min_by(|a, b| far(a).total_cmp(&far(b)))
            .and_then(|m| m.joint);
        let on = joint.map_or(on, |piece| On { piece, face: FaceId::End });
        (Holds::Face(on), at)
    }

    /// V: keep what the window shows, held to what is in the middle of it.
    /// With `id`, that view becomes this one, of the same thing.
    pub fn keep_view(&mut self, c: &mut Controls, id: Option<u32>) {
        if self.held.is_some() {
            return;
        }
        let now = Camera { size: c.camera.size, ..c.headed() };
        c.land();
        c.camera = now;
        let base = self.drawing.clone();
        let old = id.and_then(|id| self.drawing.view(id).cloned());
        let (to, aim) = self.middle_of(c);
        let (to, spot) = match &old {
            // Of the place it was looked through at.
            Some(v) => {
                let spots = self.drawing.spots(v);
                let k = self.through.filter(|t| t.view == v.id).map_or(0, |t| t.place);
                match spots.get(k).or(spots.first()) {
                    Some(s) => (v.to, s.axes),
                    None => {
                        self.said = Some("No place has this view now".into());
                        return;
                    }
                }
            }
            None => match to {
                Holds::Face(on) => match self.drawing.axes(on) {
                    Some(axes) => (to, axes),
                    None => (Holds::Ground, Frame::IDENTITY),
                },
                _ => (Holds::Ground, Frame::IDENTITY),
            },
        };
        let mut v = View { to, ..View::of(&now, aim, spot) };
        let (id, name) = match old {
            Some(o) => {
                (v.id, v.name) = (o.id, o.name.clone());
                let name = v.name.clone();
                if let Some(x) = self.drawing.views.iter_mut().find(|x| x.id == o.id) {
                    *x = v;
                }
                (o.id, name)
            }
            None => {
                v.name = self.view_name(to);
                let name = v.name.clone();
                (self.drawing.add_view(v), name)
            }
        };
        self.keep(base);
        self.said = Some(format!("Kept as {name}"));
        let place = self.through.filter(|t| t.view == id).map_or(0, |t| t.place);
        self.through = Some(Through { view: id, place, camera: now });
        self.show(c);
    }

    /// `Cap plate 2`: what it is a view of, and the first number free.
    fn view_name(&self, to: Holds) -> String {
        let of = match to {
            Holds::Face(on) => self.name_of(on.piece).unwrap_or_else(|| "View".into()),
            _ => "View".into(),
        };
        let mut n = 1;
        while self.drawing.views.iter().any(|v| v.name == format!("{of} {n}")) {
            n += 1;
        }
        format!("{of} {n}")
    }

    /// Look through kept view `id`; again for the next place it is a view
    /// of. Answers which place that is.
    pub fn look_through(&mut self, c: &mut Controls, id: u32) -> Result<String, String> {
        let v = self.drawing.view(id).ok_or("That view is gone")?;
        let spots = self.drawing.spots(v);
        if spots.is_empty() {
            return Err("No place uses this detail now".into());
        }
        let place = match self.through.filter(|t| t.view == id) {
            Some(t) if alike(&c.headed(), &t.camera) => (t.place + 1) % spots.len(),
            Some(t) => t.place.min(spots.len() - 1),
            None => 0,
        };
        let (camera, aim) = v.camera(spots[place].axes, &c.camera);
        let said = match spots.len() {
            1 => v.name.clone(),
            n => format!("{}, place {} of {n}", v.name, place + 1),
        };
        c.fly(camera, aim);
        self.through = Some(Through { view: id, place, camera });
        Ok(said)
    }

    /// Go along with the view being looked through, when what it is held to
    /// has moved.
    pub(super) fn go_along(&mut self, c: &mut Controls) {
        let Some(t) = self.through.filter(|_| self.held.is_none()) else { return };
        if !alike(&c.headed(), &t.camera) {
            return;
        }
        let Some(v) = self.drawing.view(t.view) else {
            self.through = None;
            return;
        };
        let Some(spot) = self.drawing.spots(v).get(t.place).copied() else { return };
        let (camera, aim) = v.camera(spot.axes, &c.camera);
        if !alike(&camera, &t.camera) {
            c.fly(camera, aim);
        }
        self.through = Some(Through { camera, ..t });
    }
}

#[cfg(test)]
mod tests;
