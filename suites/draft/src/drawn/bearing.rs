//! Which walls of the 3D window hold up what is on them (ADR 0208): every
//! outside wall, and an inside wall when it is marked bearing. Any other
//! inside wall may be a partition.

use std::collections::BTreeSet;

use ses_system::{Model, Solved, Thing, ThingId};
use ses_units::length::Q_PER_IN;

use super::world_box;
use crate::scan::model::{SAID, Said};

/// How closely a wall's length is looked at, in.
const STEP_IN: f64 = 12.0;

fn is_wall(t: &Thing) -> bool {
    t.kind.as_str().starts_with("wall")
}

/// The walls that bear. `marked`: what is in the bearing system. Of a wall
/// drawn from a set, what was checked there says whether it bears, outside
/// or not.
pub fn bearing_walls(sub: &Model, solved: &Solved, marked: &BTreeSet<ThingId>) -> BTreeSet<ThingId> {
    let boxes: Vec<Option<[[f64; 3]; 2]>> = sub
        .things
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let (pose, body) = (solved.poses.get(i)?, solved.bodies.get(i)?);
            let (lo, hi) = world_box(pose, [0.0; 3], body.sizes().map(|l| l.quanta() as f64));
            is_wall(t).then_some([lo, hi])
        })
        .collect();
    let bears = |i: usize, t: &Thing| marked.contains(&t.id) || Said::of(t, SAID).map_or_else(|| outside(&boxes, i), |s| s.is("bearing"));
    sub.things.iter().enumerate().filter(|(i, t)| boxes[*i].is_some() && bears(*i, t)).map(|(_, t)| t.id.clone()).collect()
}

/// Whether, off one face of wall `i`, at least half its length has no other
/// wall of its storey in front of it. A wall that faces another wing over a
/// court is not found, and has to be marked.
fn outside(boxes: &[Option<[[f64; 3]; 2]>], i: usize) -> bool {
    let Some([lo, hi]) = boxes[i] else { return false };
    let along = usize::from(hi[1] - lo[1] > hi[0] - lo[0]);
    let across = 1 - along;
    let (mid, high) = ((lo[across] + hi[across]) / 2.0, (lo[2] + hi[2]) / 2.0);
    let others: Vec<[[f64; 3]; 2]> = boxes.iter().enumerate().filter(|(k, _)| *k != i).filter_map(|(_, b)| *b).filter(|[l, h]| l[2] < high && high < h[2]).collect();
    let n = ((hi[along] - lo[along]) / (STEP_IN * Q_PER_IN as f64)).ceil().max(1.0) as usize;
    let mut open = [0; 2];
    for j in 0..n {
        let at = lo[along] + (j as f64 + 0.5) * (hi[along] - lo[along]) / n as f64;
        let front = |[l, h]: &&[[f64; 3]; 2]| l[along] <= at && at <= h[along];
        let mids: Vec<f64> = others.iter().filter(front).map(|[l, h]| (l[across] + h[across]) / 2.0).collect();
        open[0] += usize::from(!mids.iter().any(|m| *m < mid));
        open[1] += usize::from(!mids.iter().any(|m| *m > mid));
    }
    open.iter().any(|o| o * 2 >= n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall 9 ft high: x and y of its low and high corners, ft.
    fn wall(at: [f64; 4], z: f64) -> Option<[[f64; 3]; 2]> {
        let q = 12.0 * Q_PER_IN as f64;
        Some([[at[0] * q, at[1] * q, z * q], [at[2] * q, at[3] * q, (z + 9.0) * q]])
    }

    #[test]
    fn outside_walls_are_found_round_an_l_and_not_inside_it() {
        // 40 x 30 ft with a 20 x 15 ft corner left out, a partition across
        // each wing, and a storey over the first one.
        let walls = [
            wall([0.0, 0.0, 40.0, 0.5], 0.0),
            wall([39.5, 0.0, 40.0, 15.0], 0.0),
            wall([20.0, 14.5, 40.0, 15.0], 0.0),
            wall([20.0, 15.0, 20.5, 30.0], 0.0),
            wall([0.0, 29.5, 20.0, 30.0], 0.0),
            wall([0.0, 0.0, 0.5, 30.0], 0.0),
            wall([0.5, 14.5, 20.0, 15.0], 0.0),
            wall([20.0, 0.5, 20.5, 14.5], 0.0),
            wall([8.0, 0.5, 8.5, 5.0], 0.0),
            wall([0.0, 14.5, 20.0, 15.0], 10.0),
        ];
        let found: Vec<bool> = (0..walls.len()).map(|i| outside(&walls, i)).collect();
        assert_eq!(found, [true, true, true, true, true, true, false, false, false, true]);
    }
}
