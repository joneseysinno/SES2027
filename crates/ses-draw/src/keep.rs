//! [`Keep`]: why a piece is where it is on its face (ADR 0137).
//!
//! A snap is kept as what caught it, not as the distance it came to. A
//! piece has one answer each way along its face, so a new one replaces the
//! old and two can never disagree. [`Drawing::settle`] works the place out
//! again from the answers whenever the face changes.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use ses_units::{Format, Length};

use crate::drawing::{Drawing, On, Piece, Shape};
use crate::field::{Field, SHARES, Span};

/// What holds a piece one way along its face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    /// `n` parts of `of` of the way across: 1 of 2 is centered.
    Share { n: u8, of: u8 },
    /// This far in from one edge: the one ahead (`high`) or behind.
    /// Less than zero is past the edge.
    Offset { high: bool, by: Length },
}

/// One answer for each way along a face.
pub type Kept = [Option<Keep>; 2];

fn q(l: Length) -> f64 {
    l.quanta() as f64
}
fn l(q: f64) -> Length {
    Length::from_quanta(q.round() as i64)
}

impl Keep {
    /// What caught a spot: a share of the way, else the nearer edge.
    pub fn of(s: &Span) -> Keep {
        match s.caught() {
            Some((n, of)) => Keep::Share { n, of },
            None => Keep::edge(s),
        }
    }

    /// The distance from the nearer edge, whatever else it comes to.
    pub fn edge(s: &Span) -> Keep {
        let high = s.to_ahead() < s.to_behind();
        Keep::Offset { high, by: l(if high { s.to_ahead() } else { s.to_behind() }) }
    }

    /// Where that is on a face that now runs `s` this way.
    fn on(self, s: &Span) -> f64 {
        match self {
            Keep::Share { n, of } => s.behind + (s.ahead - s.behind) * n as f64 / of as f64,
            Keep::Offset { high: false, by } => s.behind + q(by),
            Keep::Offset { high: true, by } => s.ahead - q(by),
        }
    }

    fn valid(self) -> bool {
        match self {
            Keep::Share { n, of } => SHARES.iter().any(|s| s.share == (n, of)),
            Keep::Offset { .. } => true,
        }
    }

    /// `centered`, `6" from the edge`.
    pub fn say(self, format: Format) -> String {
        match self {
            Keep::Share { of: 2, .. } => "centered".into(),
            Keep::Share { of: 3, .. } => "a third in".into(),
            Keep::Share { .. } => "a quarter in".into(),
            Keep::Offset { by, .. } if by.is_zero() => "on the edge".into(),
            Keep::Offset { by, .. } if by < Length::ZERO => format!("{} past the edge", format.format(by.abs())),
            Keep::Offset { by, .. } => format!("{} from the edge", format.format(by)),
        }
    }
}

/// Both ways in one phrase; nothing when nothing is kept.
pub fn say(kept: Kept, format: Format) -> Option<String> {
    if let [Some(Keep::Offset { by: a, .. }), Some(Keep::Offset { by: b, .. })] = kept
        && a > Length::ZERO
        && b > Length::ZERO
        && a != b
    {
        return Some(format!("{} and {} from the edges", format.format(a), format.format(b)));
    }
    match kept.map(|k| k.map(|k| k.say(format))) {
        [None, None] => None,
        [Some(a), Some(b)] if a == b => Some(format!("{a} both ways")),
        [Some(a), Some(b)] => Some(format!("{a}, {b}")),
        [Some(a), None] | [None, Some(a)] => Some(a),
    }
}

/// As an edge of the graph holds it: `1/2`, or `low 97536` and `high 0` in
/// quanta from that edge.
impl fmt::Display for Keep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Keep::Share { n, of } => write!(f, "{n}/{of}"),
            Keep::Offset { high, by } => write!(f, "{} {}", if *high { "high" } else { "low" }, by.quanta()),
        }
    }
}

impl FromStr for Keep {
    type Err = ();
    fn from_str(s: &str) -> Result<Keep, ()> {
        let keep = if let Some((n, of)) = s.split_once('/') {
            Keep::Share { n: n.parse().map_err(|_| ())?, of: of.parse().map_err(|_| ())? }
        } else {
            let (edge, by) = s.split_once(' ').ok_or(())?;
            let high = match edge {
                "high" => true,
                "low" => false,
                _ => return Err(()),
            };
            Keep::Offset { high, by: Length::from_quanta(by.parse().map_err(|_| ())?) }
        };
        keep.valid().then_some(keep).ok_or(())
    }
}

impl Field {
    /// What a spot is kept by, each way. `typed` ways are kept as the
    /// distance typed, even where that is the middle.
    pub fn kept(&self, at: [f64; 2], typed: [bool; 2]) -> Kept {
        [0, 1].map(|k| {
            let s = self.run(at, k)?;
            Some(if typed[k] { Keep::edge(&s) } else { Keep::of(&s) })
        })
    }

    /// Where a piece last at `at` is now.
    fn place(&self, at: [Length; 2], kept: Kept) -> [Length; 2] {
        let mut at = at;
        // On a face with a notch, one way can move the edges of the other.
        for _ in 0..4 {
            let was = at;
            for k in 0..2 {
                if let Some(keep) = kept[k]
                    && let Some(s) = self.run(at.map(q), k)
                {
                    at[k] = l(keep.on(&s));
                }
            }
            if at == was {
                break;
            }
        }
        at
    }
}

impl Drawing {
    /// The face a piece's place is measured on. A beam that a joint lifts is
    /// still measured on the column: its plate is sized from the beam.
    pub fn measured_on(&self, p: &Piece) -> Option<On> {
        let on = p.on?;
        match self.get(on.piece) {
            Some(j) if j.detail().is_some() && j.over.is_some_and(|o| o.piece == p.id) => j.on,
            _ => Some(on),
        }
    }

    /// Bring every piece to where what it is kept by says it is now. One
    /// whose face cannot be found stays as last seen.
    pub(crate) fn settle(&mut self) {
        if self.pieces.iter().all(|p| p.kept == [None; 2] && p.upto.is_none()) {
            return;
        }
        // Each piece after those it is placed by and runs up to.
        let mut frames = BTreeMap::new();
        for i in self.in_turn() {
            let p = &self.pieces[i];
            if p.kept != [None; 2]
                && let Some(f) = self.measured_on(p).and_then(|on| self.flat(on))
            {
                self.pieces[i].at = f.place(p.at, p.kept);
            }
            self.place(&self.pieces[i], &mut frames, 0);
            self.run_up(i, &frames);
        }
    }

    /// The pieces in an order where none comes before what it leans on.
    fn in_turn(&self) -> Vec<usize> {
        let index: BTreeMap<u32, usize> = self.pieces.iter().enumerate().map(|(i, p)| (p.id, i)).collect();
        let mut out = Vec::with_capacity(self.pieces.len());
        let mut seen = vec![false; self.pieces.len()];
        for start in 0..self.pieces.len() {
            let mut todo = vec![(start, false)];
            while let Some((i, ready)) = todo.pop() {
                if ready {
                    out.push(i);
                } else if !std::mem::replace(&mut seen[i], true) {
                    todo.push((i, true));
                    let p = &self.pieces[i];
                    let on = [p.on, p.upto].into_iter().flatten();
                    todo.extend(on.filter_map(|o| index.get(&o.piece)).map(|&j| (j, false)));
                }
            }
        }
        out
    }

    pub(crate) fn check_kept(p: &Piece) -> Result<(), String> {
        match p.kept.iter().flatten().all(|k| k.valid()) {
            true => Ok(()),
            false => Err(format!("Piece {} is kept at a share there is no snap for", p.id)),
        }
    }
}

impl Piece {
    /// The same but for what is worked out: a kept place moves with its
    /// face and an end with what it runs up to, and that is nobody's change to the piece.
    pub(crate) fn same(&self, o: &Piece) -> bool {
        let mut o = o.clone();
        if self.on == o.on && self.kept == o.kept && !matches!(self.shape, Shape::Joint { .. }) {
            for k in 0..2 {
                if self.kept[k].is_some() {
                    o.at[k] = self.at[k];
                }
            }
        }
        if self.upto.is_some() && self.upto == o.upto {
            o.pull = self.pull;
        }
        *self == o
    }
}

#[cfg(test)]
mod tests;
