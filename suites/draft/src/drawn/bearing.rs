//! Which walls of the 3D window hold up what is on them (ADR 0208): every
//! outside wall, and an inside wall when it is marked bearing. Any other
//! inside wall may be a partition. A foundation wall never is one: it bears
//! when a floor or a roof is on it.

use std::collections::BTreeSet;

use ses_system::{Meaning, Model, Solved, Thing, ThingId};
use ses_units::length::Q_PER_IN;

use super::world_box;
use crate::scan::model::{SAID, Said};
use crate::scan::takedown::any_wall;

/// How closely a wall's length is looked at, in.
const STEP_IN: f64 = 12.0;

/// The walls that bear. `marked`: what is in the bearing system. Of a wall
/// drawn from a set, what was checked there says whether it bears, outside
/// or not.
pub fn bearing_walls(sub: &Model, solved: &Solved, marked: &BTreeSet<ThingId>) -> BTreeSet<ThingId> {
    let boxes = boxes(sub, solved);
    let area = |t: &Thing| t.kind.as_str().starts_with("floor") || t.kind.as_str().starts_with("roof");
    let loaded: BTreeSet<&ThingId> = sub.things.iter().filter(|t| area(t)).flat_map(|t| &t.rels).filter(|r| r.meaning == Meaning::BearsOn).map(|r| &r.to).collect();
    let drawn = |i: usize, t: &Thing| if t.kind.as_str().starts_with("wall") { outside(&boxes, i) } else { loaded.contains(&t.id) };
    let bears = |i: usize, t: &Thing| marked.contains(&t.id) || Said::of(t, SAID).map_or_else(|| drawn(i, t), |s| s.is("bearing"));
    sub.things.iter().enumerate().filter(|(i, t)| boxes[*i].is_some() && bears(*i, t)).map(|(_, t)| t.id.clone()).collect()
}

/// Low and high corner of every wall, and `None` for the rest.
fn boxes(sub: &Model, solved: &Solved) -> Vec<Option<[[f64; 3]; 2]>> {
    sub
        .things
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let (pose, body) = (solved.poses.get(i)?, solved.bodies.get(i)?);
            let (lo, hi) = world_box(pose, [0.0; 3], body.sizes().map(|l| l.quanta() as f64));
            any_wall(t).then_some([lo, hi])
        })
        .collect()
}

/// The framed walls that have the weather on one face.
pub fn outside_walls(sub: &Model, solved: &Solved) -> BTreeSet<ThingId> {
    let boxes = boxes(sub, solved);
    sub.things.iter().enumerate().filter(|(i, t)| t.kind.as_str().starts_with("wall") && outside(&boxes, *i)).map(|(_, t)| t.id.clone()).collect()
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
    use ses_system::{Body, Constraint, Level, Pose};
    use ses_units::Length;

    /// A basement: concrete walls round it, a framed partition in it.
    #[test]
    fn foundation_walls_bear_and_shut_a_partition_in() {
        let mut model = Model::default();
        let mut poses = Vec::new();
        let mut put = |id: &str, kind: &str, at: [f64; 4]| {
            let mut t = Thing::new(id, kind, Level::Element);
            t.body = Body::new_box(Length::from_ft_f64(at[2] - at[0]), Length::from_ft_f64(at[3] - at[1]), Length::from_ft_f64(9.0));
            model.things.push(t);
            poses.push(Pose { pos: [at[0], at[1], 0.0].map(|v| (v * 12.0) as i64 * Q_PER_IN), ..Pose::START });
        };
        put("north", "support/stem-wall", [0.0, 20.0, 30.0, 21.0]);
        put("south", "support/stem-wall", [0.0, 0.0, 30.0, 1.0]);
        put("partition", "wall", [0.0, 10.0, 30.0, 11.0]);
        put("set", "support/stem-wall", [0.0, 1.0, 1.0, 20.0]);
        put("floor", "floor", [0.0, 0.0, 30.0, 21.0]);
        let on = |to: &str| Constraint { meaning: Meaning::BearsOn, own_face: "bottom".into(), to: ThingId::new(to), face: "top".into(), offset: Length::from_quanta(0), locked: false, said: Default::default() };
        model.things[4].rels = vec![on("north"), on("partition")];
        model.things[3].props.insert(SAID.into(), serde_json::to_string(&Said { kind: "support/stem-wall".into(), props: [("bearing".to_string(), "true".to_string())].into(), ..Said::default() }).unwrap());
        let solved = Solved { bodies: model.things.iter().map(|t| t.body.clone()).collect(), poses, flags: Vec::new() };
        let found: Vec<String> = bearing_walls(&model, &solved, &BTreeSet::new()).iter().map(|t| t.to_string()).collect();
        assert_eq!(found, ["north", "set"]);
    }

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
