//! Finishing the job, and showing what a relationship does (ADR 0140).
//!
//! Do the same thing on two alike pieces and the rest are offered: a ghost
//! on each, and Enter puts them there. Nothing is put down before that.

use super::hold::Blank;
use super::*;
use crate::sets::Common;

/// The same piece again, on each of these.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Offer {
    pub like: Piece,
    pub on: Vec<On>,
}

impl Session {
    /// What finishing the job would add, after `id` was put down or pulled.
    pub(super) fn offer_for(&self, id: u32) -> Option<Offer> {
        let d = &self.drawing;
        let p = d.get(id)?;
        let on = p.on?;
        // Placed by what is there on every one of them, not by other pieces.
        let own = p.kept.iter().all(|k| k.is_some_and(|k| k.with().is_none()));
        let plain = p.upto.is_none() && p.lay.is_none() && matches!(p.shape, Shape::Named(_) | Shape::Drawn { closed: true, .. });
        if !own || !plain {
            return None;
        }
        let twin = |o: &Piece| o.id != id && o.shape == p.shape && o.pull == p.pull && o.kept == p.kept && o.lay == p.lay;
        let base = d.get(on.piece)?;
        let alike = |b: &Piece| b.thing().is_none() && b.shape == base.shape && b.pull == base.pull && b.lay == base.lay;
        let bases: Vec<u32> = d.pieces.iter().filter(|b| alike(b)).map(|b| b.id).collect();
        let there = |b: u32| On { piece: b, face: on.face };
        let done = |b: u32| d.pieces.iter().any(|o| o.id != id && o.on == Some(there(b)));
        let twice = d.pieces.iter().any(|o| twin(o) && o.on.is_some_and(|x| x != on && x.face == on.face && bases.contains(&x.piece)));
        let rest: Vec<On> = bases.into_iter().filter(|b| *b != on.piece && !done(*b)).map(there).collect();
        (twice && !rest.is_empty()).then(|| Offer { like: p.clone(), on: rest })
    }

    pub(super) fn offered_words(&self) -> Option<String> {
        let n = self.offer.as_ref()?.on.len();
        Some(match n {
            1 => "1 more place like these. Enter to fill it".into(),
            n => format!("{n} more places like these. Enter to fill them"),
        })
    }

    /// Put down everything that was offered: one step of undo.
    pub(super) fn finish(&mut self, c: &mut Controls) -> bool {
        let Some(offer) = self.offer.take() else { return false };
        let base = self.drawing.clone();
        for on in offer.on {
            self.drawing.add(Piece { on: Some(on), ..offer.like.clone() });
        }
        self.drawing.fit();
        self.keep(base);
        self.last = None;
        self.show(c);
        true
    }

    /// The places offered, as they would be.
    pub(super) fn ghosts(&self, out: &mut Vec<(Seg, f32)>) {
        let Some(offer) = &self.offer else { return };
        let mut d = self.drawing.clone();
        let ids: Vec<u32> = offer.on.iter().map(|on| d.add(Piece { on: Some(*on), ..offer.like.clone() })).collect();
        d.fit();
        let frames = d.frames();
        for p in ids.iter().filter_map(|id| d.get(*id)) {
            let faces = [FaceId::Start, FaceId::End].into_iter().chain((0..p.corners().len() as u16).map(FaceId::Side));
            for face in faces.filter(|f| !p.pull.is_zero() || *f == FaceId::Start) {
                loop_of(&around(p, frames[&p.id], face), true, GHOST, 1.5, out);
            }
        }
    }

    /// Rock the model gently, so it shows what one answer of the picked
    /// piece does: `swing` from -1 to 1. None puts it back. Only what is
    /// shown moves; the drawing does not change.
    pub fn rock(&mut self, c: &mut Controls, blank: Blank, swing: Option<f64>) -> bool {
        let moved = swing.filter(|_| self.held.is_none()).and_then(|s| self.rocked(blank, s));
        // The window stays where it is while the model rocks.
        let through = self.through.take();
        let rocking = match moved {
            Some(d) => {
                let was = std::mem::replace(&mut self.drawing, d);
                self.show(c);
                self.drawing = was;
                true
            }
            None => {
                self.show(c);
                false
            }
        };
        self.through = through;
        rocking
    }

    /// The drawing with what answers `blank` moved a little.
    fn rocked(&self, blank: Blank, swing: f64) -> Option<Drawing> {
        let mut d = self.drawing.clone();
        let p = d.get(self.selected?)?.clone();
        let by = q(Length::inches(6)) * swing;
        // Move or stretch the piece that says where this one is.
        let slide = |d: &mut Drawing, id: u32, way: DVec3| {
            let plane = d.plane(d.get(id)?.on)?;
            let o = d.get_mut(id)?;
            o.at = [0, 1].map(|k| o.at[k] + l(way.dot([plane.u(), plane.v()][k]) * by));
            o.kept = [None; 2];
            Some(())
        };
        match blank {
            Blank::Across | Blank::Along => {
                let k = (blank == Blank::Along) as usize;
                let plane = d.plane(p.on)?;
                let way = [plane.u(), plane.v()][k];
                match p.kept[k]? {
                    Keep::With { piece, .. } => slide(&mut d, piece, way)?,
                    _ => {
                        // The face grows on one side, so a share moves half as
                        // far, and a distance goes with its edge.
                        let base = d.measured_on(&p)?.piece;
                        let turn = d.frames().get(&base)?.rot.inverse() * way;
                        match &mut d.get_mut(base)?.shape {
                            Shape::Drawn { pts, closed: true } if turn.z.abs() < 0.5 => {
                                let along = |v: &[Length; 2]| q(v[0]) * turn.x + q(v[1]) * turn.y;
                                let far = pts.iter().map(along).fold(f64::NEG_INFINITY, f64::max);
                                for v in pts.iter_mut().filter(|v| (along(v) - far).abs() < 2.0) {
                                    *v = moved(*v, [turn.x * by, turn.y * by]);
                                }
                            }
                            _ => slide(&mut d, base, way)?,
                        }
                    }
                }
            }
            Blank::Long => match p.upto {
                Some(to) => {
                    let way = d.frames().get(&p.id)?.rot * DVec3::Z;
                    let o = d.get(to.piece)?;
                    let up = d.plane(o.on)?.normal();
                    // What cannot slide that way is lifted by what it is on.
                    match (way.dot(up).abs() > 0.7, o.on) {
                        (true, Some(on)) => {
                            let on = d.measured_on(o).unwrap_or(on);
                            let b = d.get_mut(on.piece)?;
                            b.upto = None;
                            b.pull += l(by * b.pull.quanta().signum() as f64);
                        }
                        _ => slide(&mut d, to.piece, way)?,
                    }
                }
                None => {
                    d.set_of(Common::Same, p.id)?;
                    d.lengthen(p.id, p.pull + l(by));
                }
            },
            Blank::Row => {
                let s = d.set_of(Common::Even, p.id)?.members.clone();
                let (a, b) = (d.get(s[0])?.at, d.get(s[s.len() - 1])?.at);
                let u = unit(sub(b, a))?;
                let o = d.get_mut(s[s.len() - 1])?;
                o.at = moved(o.at, [u[0] * by * 2.0, u[1] * by * 2.0]);
                o.kept = [None; 2];
            }
        }
        d.fit();
        Some(d)
    }
}
