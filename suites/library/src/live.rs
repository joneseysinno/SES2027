//! Who has a set open right now, where they point, and the mark they are
//! still drawing (ADR 0204). None of it is stored.
//!
//! A place is in points from the top left of the page, as for a mark.

use serde::{Deserialize, Serialize};
use ses_ports::NodeRef;

use crate::markup::MarkKind;

/// One open window, for as long as it says so.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Seat {
    /// Picked by the window, so one person may have two.
    pub seat: u32,
    pub page: u32,
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// The part of the page on their screen: left, top, right, bottom.
    /// None while they follow someone else.
    #[serde(default)]
    pub view: Option<[f64; 4]>,
    /// They ask the others to follow them.
    #[serde(default)]
    pub calling: bool,
    #[serde(default)]
    pub doing: Option<Doing>,
}

/// A change to the sheet before the pointer lets go.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Doing {
    Draw(Stroke),
    /// A whole mark, by this much.
    Move { mark: NodeRef, by: [f64; 2] },
    /// One end or corner of a mark: all its points as they are now.
    Stretch { mark: NodeRef, points: Vec<[f64; 2]> },
}

/// A mark being drawn. Only its new points travel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    /// Counts this window's strokes, to tell one from the next.
    pub n: u32,
    pub kind: MarkKind,
    pub color: String,
    pub width: f64,
    /// How many points came before these.
    pub from: usize,
    pub points: Vec<[f64; 2]>,
}

impl Stroke {
    /// The points from `from` on.
    pub fn tail(&self, from: usize) -> Self {
        let from = from.min(self.points.len());
        Self { from, points: self.points[from..].to_vec(), ..self.clone() }
    }

    /// What to send when the server has the first `points` of stroke `n`.
    /// A line only grows; every other kind moves the points it has.
    pub fn unsent(&self, n: u32, points: usize) -> Self {
        let grows = matches!(self.kind, MarkKind::Pen | MarkKind::Highlight);
        self.tail(if grows && self.n == n { points } else { 0 })
    }
}

/// Take in what a window says now. `false`: points are missing before the
/// ones it sent, so the whole stroke is needed.
pub fn take_in(have: &mut Seat, mut next: Seat) -> bool {
    if let Some(Doing::Draw(new)) = &mut next.doing
        && new.from > 0
    {
        match &mut have.doing {
            Some(Doing::Draw(old)) if old.n == new.n && new.from <= old.points.len() => {
                old.points.truncate(new.from);
                old.points.append(&mut new.points);
                new.points = std::mem::take(&mut old.points);
                new.from = 0;
            }
            _ => {
                next.doing = None;
                *have = next;
                return false;
            }
        }
    }
    *have = next;
    true
}

/// Someone else with the set open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Here {
    pub person: NodeRef,
    #[serde(flatten)]
    pub now: Seat,
}

/// Everyone else, as of `turn`. A stroke has only its points since the turn
/// asked after.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Live {
    pub turn: u64,
    pub here: Vec<Here>,
}

/// The answer to what a window says.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Taken {
    /// Send the whole stroke next: the server does not have its start.
    pub whole: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pen(n: u32, from: usize, points: usize) -> Seat {
        let points = (from..from + points).map(|i| [i as f64, 0.0]).collect();
        Seat { seat: 1, page: 1, doing: Some(Doing::Draw(Stroke { n, kind: MarkKind::Pen, color: "#d32f2f".into(), width: 1.5, from, points })), ..Default::default() }
    }

    #[test]
    fn a_stroke_grows_by_its_new_points() {
        let mut have = Seat::default();
        assert!(take_in(&mut have, pen(1, 0, 3)));
        assert!(take_in(&mut have, pen(1, 3, 2)));
        // The same points twice, after a lost answer.
        assert!(take_in(&mut have, pen(1, 3, 2)));
        assert_eq!(have, pen(1, 0, 5));
        // A gap, and another stroke's points, are not drawn as this one.
        assert!(!take_in(&mut have.clone(), pen(1, 9, 1)));
        assert!(!take_in(&mut have, pen(2, 5, 1)));
        assert_eq!(have.doing, None);
    }

    #[test]
    fn a_cloud_is_sent_whole_as_it_stretches() {
        let Some(Doing::Draw(line)) = pen(4, 0, 2).doing else { panic!() };
        let cloud = Stroke { kind: MarkKind::Cloud, ..line.clone() };
        assert_eq!((line.unsent(4, 1).points.len(), line.unsent(3, 1).points.len()), (1, 2));
        assert_eq!(cloud.unsent(4, 2), cloud);
    }
}
