//! [`Set`]: what several pieces have in common, as one hyperedge (ADR 0140).
//!
//! * **Even**: a row, in order. Its two ends have their own places and the
//!   ones between are worked out from them, so moving an end respaces the
//!   row and nothing has to be solved.
//! * **Same**: all as long as the first. Changing any one changes them all.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_units::Length;

use crate::drawing::{Drawing, Piece};
use crate::keep::Keep;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Common {
    Even,
    Same,
}

impl Common {
    /// Fewer than this and there is nothing to say.
    fn least(self) -> usize {
        match self {
            Common::Even => 3,
            Common::Same => 2,
        }
    }
}

/// Pieces with something in common, in order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Set {
    pub kind: Common,
    pub members: Vec<u32>,
}

impl Drawing {
    /// The set of this kind piece `id` is in.
    pub fn set_of(&self, kind: Common, id: u32) -> Option<&Set> {
        self.sets.iter().find(|s| s.kind == kind && s.members.contains(&id))
    }

    /// Whether `id` is between the ends of a row, which place it.
    pub fn between(&self, id: u32) -> bool {
        self.set_of(Common::Even, id)
            .is_some_and(|s| s.members.first() != Some(&id) && s.members.last() != Some(&id))
    }

    /// The pieces that `p` has its place or its length from.
    pub fn leans(&self, p: &Piece) -> Vec<u32> {
        let mut out: Vec<u32> = [p.on, p.upto].into_iter().flatten().map(|o| o.piece).collect();
        out.extend(p.kept.iter().flatten().filter_map(|k| k.with()));
        if self.between(p.id)
            && let Some(s) = self.set_of(Common::Even, p.id)
        {
            out.extend([s.members[0], s.members[s.members.len() - 1]]);
        }
        if let Some(first) = self.set_of(Common::Same, p.id).map(|s| s.members[0])
            && first != p.id
        {
            out.push(first);
        }
        out
    }

    /// Where a piece between the ends of a row is.
    pub(crate) fn spaced(&self, id: u32) -> Option<[Length; 2]> {
        let s = self.set_of(Common::Even, id)?;
        let i = s.members.iter().position(|m| *m == id)?;
        let last = s.members.len() - 1;
        if i == 0 || i == last {
            return None;
        }
        let (a, b) = (self.get(s.members[0])?.at, self.get(s.members[last])?.at);
        Some([0, 1].map(|k| {
            let far = (b[k] - a[k]).quanta() as f64;
            a[k] + Length::from_quanta((far * i as f64 / last as f64).round() as i64)
        }))
    }

    /// Make `members`, in order, an evenly spaced row, in place of any rows
    /// they were in. False when that would go round in a circle or they sit
    /// on different faces.
    pub fn space_evenly(&mut self, members: Vec<u32>) -> bool {
        let was = self.clone();
        let face = |d: &Drawing, id: u32| d.get(id).map(|p| p.on);
        let one_face = members.iter().all(|m| face(self, *m).is_some() && face(self, *m) == face(self, members[0]));
        if members.len() < 3 || !one_face {
            return false;
        }
        self.sets.retain(|s| s.kind != Common::Even || !s.members.iter().any(|m| members.contains(m)));
        let ends = [members[0], members[members.len() - 1]];
        for &m in &members[1..members.len() - 1] {
            if let Some(p) = self.get_mut(m) {
                p.kept = [None; 2];
            }
        }
        // An end in line with one between them is in line with the other end.
        for (end, other) in [(ends[1], ends[0]), (ends[0], ends[1])] {
            let free = !self.leans_on(other, end);
            if let Some(p) = self.get_mut(end) {
                for keep in &mut p.kept {
                    if let Some(Keep::With { piece, .. }) = keep
                        && members[1..members.len() - 1].contains(piece)
                    {
                        if free { *piece = other } else { *keep = None }
                    }
                }
            }
        }
        self.sets.push(Set { kind: Common::Even, members: members.clone() });
        if members.iter().any(|m| self.leans_on(*m, *m)) {
            *self = was;
            return false;
        }
        true
    }

    /// Have `id` stay as long as `like` is. False when that would go round
    /// in a circle.
    pub fn same_length(&mut self, id: u32, like: u32) -> bool {
        let was = self.clone();
        self.part(Common::Same, id);
        match self.sets.iter_mut().find(|s| s.kind == Common::Same && s.members.contains(&like)) {
            Some(s) => s.members.push(id),
            None => self.sets.push(Set { kind: Common::Same, members: vec![like, id] }),
        }
        if self.leans_on(id, id) {
            *self = was;
            return false;
        }
        true
    }

    /// Give `id` this length, and with it all that are the same length.
    pub(crate) fn lengthen(&mut self, id: u32, pull: Length) {
        let all = self.set_of(Common::Same, id).map_or_else(|| vec![id], |s| s.members.clone());
        for p in self.pieces.iter_mut().filter(|p| all.contains(&p.id)) {
            p.pull = pull;
        }
    }

    /// Take `id` out of its set of this kind. The rest stay where they are:
    /// a row that loses one from between its ends is two rows, or none.
    pub fn part(&mut self, kind: Common, id: u32) {
        let Some(i) = self.sets.iter().position(|s| s.kind == kind && s.members.contains(&id)) else { return };
        let s = self.sets.remove(i);
        let parts: Vec<Vec<u32>> = match kind {
            Common::Even => s.members.split(|m| *m == id).map(<[u32]>::to_vec).collect(),
            Common::Same => vec![s.members.into_iter().filter(|m| *m != id).collect()],
        };
        self.sets.extend(parts.into_iter().filter(|m| m.len() >= kind.least()).map(|members| Set { kind, members }));
        self.sets.sort();
    }

    /// Take pieces that are gone out of the sets they were in.
    pub(crate) fn mend_sets(&mut self) {
        let gone: Vec<(Common, u32)> = self
            .sets
            .iter()
            .flat_map(|s| s.members.iter().map(|m| (s.kind, *m)))
            .filter(|(_, m)| self.get(*m).is_none())
            .collect();
        for (kind, m) in gone {
            self.part(kind, m);
        }
    }

    /// The sets of `mine`, made from `base`, put into this one.
    pub(crate) fn rebase_sets(&mut self, base: &Drawing, mine: &Drawing, renamed: &BTreeMap<u32, u32>) {
        self.sets.retain(|s| mine.sets.contains(s) || !base.sets.contains(s));
        for s in mine.sets.iter().filter(|s| !base.sets.contains(s)) {
            let members: Vec<u32> = s.members.iter().map(|m| renamed.get(m).copied().unwrap_or(*m)).collect();
            // One piece, one row: mine wins.
            self.sets.retain(|o| o.kind != s.kind || !o.members.iter().any(|m| members.contains(m)));
            self.sets.push(Set { kind: s.kind, members });
        }
        self.sets.sort();
        self.mend_sets();
    }

    pub(crate) fn check_sets(&self) -> Result<(), String> {
        for (i, s) in self.sets.iter().enumerate() {
            let mut seen = s.members.clone();
            seen.sort();
            seen.dedup();
            if seen.len() != s.members.len() || seen.len() < s.kind.least() {
                return Err("A row has too few pieces, or one of them twice".into());
            }
            if let Some(m) = seen.iter().find(|m| self.get(**m).is_none()) {
                return Err(format!("A row has piece {m}, which is not there"));
            }
            if self.sets[..i].iter().any(|o| o.kind == s.kind && o.members.iter().any(|m| seen.contains(m))) {
                return Err("A piece is in two rows".into());
            }
        }
        Ok(())
    }
}
