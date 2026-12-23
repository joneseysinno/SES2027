//! Which snap wins for a spot, on a face or on open ground (ADR 0140).
//!
//! Each way along the face has a list of what is within reach, best first:
//! touching another piece or an edge, the middle of the face or flush with
//! a piece, in line with one, a third or a quarter, and last a whole step.
//! Tab goes down the list. Only the face and the pieces that are **awake**
//! are looked at: the last few pointed at or put down.

use super::*;
use crate::line::{Part, Run, foot, runs};
use crate::sets::Common;

/// So many pieces stay awake.
const AWAKE: usize = 3;
/// What a piece is held by holds on this far.
const HOLD_PX: f64 = 18.0;

// Which goes first.
const HELD: u8 = 1;
const TOUCH: u8 = 2;
const CENTERED: u8 = 3;
const FLUSH: u8 = 4;
const IN_LINE: u8 = 5;
const EVEN: u8 = 6;
const SHARE: u8 = 7;
const STEP: u8 = 8;

/// One place to settle, one way along the face.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Reach {
    at: f64,
    keep: Option<Keep>,
    rank: u8,
}

/// Where a new piece would be in an evenly spaced row with `a` and `b`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    /// As far past `b` as `b` is from `a`.
    Past { a: u32, b: u32 },
    Between { a: u32, b: u32 },
}

/// Where a spot settled, and why.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Spot {
    pub at: [f64; 2],
    pub kept: Kept,
    pub row: Option<Row>,
    /// How many other answers Tab has.
    pub others: usize,
}

/// What is being put down or moved, and where the hand is.
pub(super) struct Hand<'a> {
    pub piece: &'a Piece,
    /// It is in the drawing already, and moves.
    pub moving: bool,
    pub raw: [f64; 2],
    /// Quanta per pixel there.
    pub per_px: f64,
    pub step: f64,
    /// How often Tab was pressed.
    pub turn: usize,
}

impl Drawing {
    /// Put `id` in the row it settled in.
    pub(super) fn join_row(&mut self, row: Row, id: u32) -> bool {
        let (a, b) = match row {
            Row::Past { a, b } | Row::Between { a, b } => (a, b),
        };
        let mut members = match row {
            Row::Between { .. } => vec![a, id, b],
            Row::Past { .. } => match self.set_of(Common::Even, b) {
                Some(s) if s.members.contains(&a) => {
                    let mut m = s.members.clone();
                    if m.first() == Some(&b) {
                        m.reverse();
                    }
                    m.push(id);
                    m
                }
                _ => vec![a, b, id],
            },
        };
        members.dedup();
        self.space_evenly(members)
    }
}

impl Session {
    /// Wake a piece: line up with it from now on.
    pub(super) fn wake(&mut self, id: u32) {
        self.awake.retain(|a| *a != id);
        self.awake.push(id);
        if self.awake.len() > AWAKE {
            self.awake.remove(0);
        }
    }

    pub(super) fn awake_in(&self, d: &Drawing) -> Vec<u32> {
        self.awake.iter().copied().filter(|a| d.get(*a).is_some()).collect()
    }

    /// Where the hand settles in `d`.
    pub(super) fn settle_spot(&self, d: &Drawing, hand: Hand) -> Spot {
        let p = hand.piece;
        let near = hand.per_px * SNAP_PX;
        let frames = d.frames();
        let on = d.measured_on(p).or(p.on);
        let Some(plane) = d.plane(on) else { return Spot { at: hand.raw, ..Spot::default() } };
        let field = on.and_then(|on| d.field(on));
        let own = foot(p);
        let others: Vec<(u32, [Run; 2])> = self
            .awake_in(d)
            .into_iter()
            .rev()
            .filter(|&w| w != p.id && on.is_none_or(|on| on.piece != w))
            .filter(|&w| !hand.moving || !d.leans_on(w, p.id))
            .filter_map(|w| Some((w, runs(d.get(w)?, frames.get(&w)?, &plane))))
            .collect();

        let mut spot = hand.raw;
        let mut lists: [Vec<Reach>; 2] = [Vec::new(), Vec::new()];
        for k in 0..2 {
            let mut list = Vec::new();
            let mut offer = |at: f64, keep: Keep, rank: u8, reach: f64| {
                if (at - hand.raw[k]).abs() < reach {
                    list.push(Reach { at: at.round(), keep: Some(keep), rank });
                }
            };
            for (w, there) in &others {
                let with = |its, mine| Keep::With { piece: *w, its, mine, by: Length::ZERO };
                let at = |its, mine| there[k].part(its) - own[k].part(mine);
                offer(at(Part::Mid, Part::Mid), with(Part::Mid, Part::Mid), IN_LINE, near);
                // Too thin on screen to tell its sides from its middle.
                if there[k].size().max(own[k].size()) < near * 4.0 {
                    continue;
                }
                // Of one size, flush and in line are the same place.
                let alike = (there[k].size() - own[k].size()).abs() < 2.0;
                for side in [Part::Low, Part::High].into_iter().filter(|_| !alike) {
                    offer(at(side, side), with(side, side), FLUSH, near);
                }
                let o = 1 - k;
                let beside = there[o].low < spot[o] + own[o].high && spot[o] + own[o].low < there[o].high;
                if beside {
                    offer(at(Part::High, Part::Low), with(Part::High, Part::Low), TOUCH, near);
                    offer(at(Part::Low, Part::High), with(Part::Low, Part::High), TOUCH, near);
                }
            }
            if let Some(f) = &field
                && let Some(s) = f.span(spot, k).or_else(|| hand.moving.then(|| f.run(spot, k)).flatten())
            {
                offer(s.behind, Keep::Offset { high: false, by: Length::ZERO }, TOUCH, near);
                offer(s.ahead, Keep::Offset { high: true, by: Length::ZERO }, TOUCH, near);
                let size = s.ahead - s.behind;
                for c in &crate::field::SHARES {
                    let (n, of) = c.share;
                    // Shares too close together on screen would catch everything.
                    if of == 2 || size / 12.0 >= near * 1.5 {
                        let at = s.behind + size * n as f64 / of as f64;
                        offer(at, Keep::Share { n, of }, if of == 2 { CENTERED } else { SHARE }, near);
                    }
                }
            }
            // What it is held by now holds a little further.
            if hand.moving
                && let Some(keep) = p.kept[k].filter(|k| !k.loose())
            {
                offer(q(p.at[k]), keep, HELD, hand.per_px * HOLD_PX);
            }
            list.sort_by(|a, b| a.rank.cmp(&b.rank).then((a.at - hand.raw[k]).abs().total_cmp(&(b.at - hand.raw[k]).abs())));
            // The same place twice: the better reason.
            let mut best: Vec<Reach> = Vec::new();
            for r in list {
                if best.iter().all(|b| (b.at - r.at).abs() > 1.0) {
                    best.push(r);
                }
            }
            let last = match &field {
                Some(f) => {
                    let at = f.stepped(spot, k, hand.step).round();
                    let mut there = spot;
                    there[k] = at;
                    Reach { at, keep: f.kept(there, [false; 2])[k], rank: STEP }
                }
                None => Reach { at: ground_step(hand.raw[k], k, &others, hand.step, near), keep: None, rank: STEP },
            };
            if best.iter().all(|b| (b.at - last.at).abs() > 1.0) {
                best.push(last);
            }
            spot[k] = best[0].at;
            lists[k] = best;
        }

        let mut all: Vec<Spot> = Vec::new();
        let sums = lists[0].len() + lists[1].len() - 1;
        for sum in 0..sums {
            for (i, a) in lists[0].iter().enumerate() {
                if let Some(b) = sum.checked_sub(i).and_then(|j| lists[1].get(j)) {
                    all.push(Spot { at: [a.at, b.at], kept: [a.keep, b.keep], row: None, others: 0 });
                }
            }
        }
        if let Some((at, row)) = self.even(d, p, hand.raw, near) {
            // A row goes before a third or a whole step, and after the rest.
            let first = all[0].at;
            let gives = [0, 1].iter().all(|&k| lists[k][0].rank > EVEN || (first[k] - at[k]).abs() <= 1.0);
            let kept = [0, 1].map(|k| lists[k].iter().find(|r| (r.at - at[k]).abs() <= 1.0).and_then(|r| r.keep).filter(|k| !k.loose()));
            all.insert(if gives { 0 } else { 1 }, Spot { at, kept, row: Some(row), others: 0 });
        }
        let others = all.len() - 1;
        Spot { others, ..all[hand.turn % all.len()] }
    }

    /// The spot that would space `p` evenly with two pieces that are awake.
    fn even(&self, d: &Drawing, p: &Piece, raw: [f64; 2], near: f64) -> Option<([f64; 2], Row)> {
        let on = p.on;
        let alike = |id: &u32| *id != p.id && d.get(*id).is_some_and(|o| o.on == on && o.name() == p.name() && !d.leans_on(*id, p.id));
        let awake: Vec<u32> = self.awake_in(d).into_iter().filter(alike).collect();
        let mut best: Option<(f64, [f64; 2], Row)> = None;
        for &a in &awake {
            for &b in awake.iter().filter(|b| **b != a) {
                let at = |id: u32| d.get(id).map(|p| p.at.map(q)).unwrap_or_default();
                let (pa, pb) = (at(a), at(b));
                if (pa[0] - pb[0]).hypot(pa[1] - pb[1]) < near * 2.0 {
                    continue;
                }
                let past = ([0, 1].map(|k| 2.0 * pb[k] - pa[k]), Row::Past { a, b });
                let mid = ([0, 1].map(|k| ((pa[k] + pb[k]) / 2.0).round()), Row::Between { a, b });
                let (ra, rb) = (d.set_of(Common::Even, a), d.set_of(Common::Even, b));
                let ends = match (ra, rb) {
                    (None, None) => [true, true],
                    // The last two of a row, out past its end.
                    (Some(x), Some(y)) if x == y && !x.members.contains(&p.id) => {
                        let m = &x.members;
                        let n = m.len();
                        [[m[n - 2], m[n - 1]] == [a, b] || [m[1], m[0]] == [a, b], false]
                    }
                    _ => [false, false],
                };
                for ((spot, row), _) in [past, mid].into_iter().zip(ends).filter(|(_, ok)| *ok) {
                    let far = (spot[0] - raw[0]).abs().max((spot[1] - raw[1]).abs());
                    if far < near && best.is_none_or(|(f, ..)| far < f) {
                        best = Some((far, spot, row));
                    }
                }
            }
        }
        best.map(|(_, at, row)| (at, row))
    }

    /// The piece a typed distance on open ground is measured from: the last
    /// one pointed at or put down.
    pub(super) fn measured_from(&self) -> Option<u32> {
        self.awake_in(&self.drawing).last().copied()
    }

    /// Lines through what the spot at `at` is lined up with, each way.
    pub(super) fn line_up_lines(&self, c: &Controls, on: Option<On>, at: [f64; 2], kept: Kept, out: &mut Vec<(Seg, f32)>) {
        let frames = self.drawing.frames();
        let Some(plane) = self.drawing.plane(on) else { return };
        for k in 0..2 {
            let Some(Keep::With { piece, its, by, .. }) = kept[k] else { continue };
            let (Some(o), Some(f)) = (self.drawing.get(piece), frames.get(&piece)) else { continue };
            let there = runs(o, f, &plane);
            let color = if by.is_zero() { CAUGHT } else { NEAR };
            let mut ends = [[0.0; 2]; 2];
            if by.is_zero() {
                // Along the line they share, a little past both.
                let line = there[k].part(its);
                let past = self.per_px(c, plane.point(at.map(l))) * 40.0;
                let (lo, hi) = (there[1 - k].low.min(at[1 - k]) - past, there[1 - k].high.max(at[1 - k]) + past);
                for (e, x) in ends.iter_mut().zip([lo, hi]) {
                    e[k] = line;
                    e[1 - k] = x;
                }
            } else {
                ends = [at, at];
                ends[1][k] = there[k].part(its);
            }
            let [a, b] = ends.map(|e| plane.point(e.map(l)));
            dashed(c, a, b, color, out);
        }
    }

    /// A tie along the row a new piece would be in.
    pub(super) fn row_line(&self, on: Option<On>, row: Option<Row>, at: [Length; 2], out: &mut Vec<(Seg, f32)>) {
        let Some(Row::Past { a, b } | Row::Between { a, b }) = row else { return };
        let ids = match self.drawing.set_of(Common::Even, b) {
            Some(s) => s.members.clone(),
            None => vec![a, b],
        };
        let mut all: Vec<[Length; 2]> = ids.iter().filter_map(|id| Some(self.drawing.get(*id)?.at)).collect();
        all.push(at);
        self.ticks(on, &all, out);
    }

    /// What a piece has in common with others: a tie along its row, and a
    /// line along each one of the same length.
    pub(super) fn set_lines(&self, c: &Controls, p: &Piece, out: &mut Vec<(Seg, f32)>) {
        if let Some(s) = self.drawing.set_of(Common::Even, p.id) {
            let all: Vec<_> = s.members.iter().filter_map(|m| Some(self.drawing.get(*m)?.at)).collect();
            self.ticks(p.on, &all, out);
        }
        if let Some(s) = self.drawing.set_of(Common::Same, p.id) {
            let frames = self.drawing.frames();
            for o in s.members.iter().filter_map(|m| self.drawing.get(*m)) {
                let Some(f) = frames.get(&o.id) else { continue };
                let end = f.pos + LVec3::from_q(f.rot * DVec3::Z * q(o.pull));
                dashed(c, f.pos, end, CAUGHT, out);
            }
        }
    }

    /// Equal ticks between places on a face.
    fn ticks(&self, on: Option<On>, all: &[[Length; 2]], out: &mut Vec<(Seg, f32)>) {
        let Some(plane) = self.drawing.plane(on) else { return };
        let on: Vec<LVec3> = all.iter().map(|a| plane.point(*a)).collect();
        out.extend(on.iter().map(|&a| (Seg { a, b: a, color: CAUGHT }, 8.0)));
        let ends = on.iter().flat_map(|a| on.iter().map(move |b| (*a, *b)));
        if let Some((a, b)) = ends.max_by(|x, y| (x.1 - x.0).q().length().total_cmp(&(y.1 - y.0).q().length())) {
            out.push((Seg { a, b, color: CAUGHT }, 2.0));
        }
    }

    /// Edges round the pieces that are awake, faintly.
    pub(super) fn awake_lines(&self, out: &mut Vec<(Seg, f32)>) {
        let frames = self.drawing.frames();
        for id in self.awake_in(&self.drawing) {
            if let Some(p) = self.drawing.get(id) {
                for face in [FaceId::Start, FaceId::End] {
                    loop_of(&around(p, frames[&id], face), true, AWAKE_LINE, 1.0, out);
                }
            }
        }
    }
}

const AWAKE_LINE: [f32; 4] = [0.45, 0.85, 1.0, 0.35];

/// A whole step on open ground: from the last piece awake, so the distance
/// between them is a round one, else from the zero.
fn ground_step(raw: f64, k: usize, others: &[(u32, [Run; 2])], step: f64, near: f64) -> f64 {
    let zero = others.first().map_or(0.0, |o| o.1[k].part(Part::Mid));
    if raw.abs() < near { 0.0 } else { zero + ((raw - zero) / step).round() * step }
}

/// A line in dashes about 9 pixels long.
fn dashed(c: &Controls, a: LVec3, b: LVec3, color: [f32; 4], out: &mut Vec<(Seg, f32)>) {
    let px = match (c.camera.project(a), c.camera.project(b)) {
        (Some(p), Some(r)) => (p.0 - r.0).hypot(p.1 - r.1),
        _ => 400.0,
    };
    let n = ((px / 18.0).ceil() as usize).clamp(1, 120);
    let d = (b - a).q();
    let at = |t: f64| a + LVec3::from_q(d * t);
    out.extend((0..n).map(|i| {
        let t = i as f64 / n as f64;
        (Seg { a: at(t), b: at(t + 0.5 / n as f64), color }, 2.0)
    }));
}
