//! What rests on things that got taller or shorter goes up or down with
//! them (ADR 0204). A floor drawn on one wall's top follows that wall by
//! itself; one read from a plan stands on its level, and only says it bears
//! on the walls under it. When all that something bears on moved by the same
//! amount it moves by that too, and then what rests on it. When they did not,
//! it is left where it is and said.

use std::collections::BTreeSet;

use ses_system::{Library, Meaning, Model, Solved, ThingId, solve};
use ses_units::Length;

use super::{level_thickness, world_box};

/// Bottom and top of each thing, quanta.
fn heights(sub: &Model, solved: &Solved) -> Vec<Option<[f64; 2]>> {
    (0..sub.things.len())
        .map(|i| {
            let (pose, body) = (solved.poses.get(i)?, solved.bodies.get(i)?);
            let (lo, hi) = world_box(pose, [0.0; 3], body.sizes().map(|l| l.quanta() as f64));
            Some([lo[2], hi[2]])
        })
        .collect()
}

#[derive(Default, Debug, PartialEq)]
pub struct Lifted {
    /// What was moved, and by how much.
    pub moved: Vec<(ThingId, Length)>,
    /// What was left: it rests on several, and only some of them moved (the
    /// ones that did not).
    pub left: Vec<(ThingId, Vec<ThingId>)>,
}

/// Move what rests on the changed things of `now`. `was` is the same model
/// before the change.
pub fn lift(was: &Model, now: &mut Model, kinds: &Library) -> Lifted {
    let tol = level_thickness().quanta() as f64;
    let before = heights(was, &solve(was, kinds));
    let mut out = Lifted::default();
    let mut done = BTreeSet::new();
    loop {
        let after = heights(now, &solve(now, kinds));
        // How far a side of thing `id` went.
        let went = |id: &ThingId, side: usize| Some(after[now.index(id)?]?[side] - before[was.index(id)?]?[side]);
        out.left.clear();
        let mut up: Vec<(usize, f64)> = Vec::new();
        for (i, t) in now.things.iter().enumerate() {
            // A column that runs up to it follows it, not the other way.
            let follows = |id: &ThingId| now.get(id).is_some_and(|s| s.rels.iter().any(|r| r.meaning == Meaning::UpTo && r.to == t.id));
            let on: BTreeSet<&ThingId> = t.rels.iter().filter(|r| r.meaning == Meaning::BearsOn && !follows(&r.to)).map(|r| &r.to).collect();
            let by: Vec<(&ThingId, f64)> = on.into_iter().filter_map(|s| Some((s, went(s, 1)?))).collect();
            let (Some(&(_, d)), Some(own)) = (by.first(), went(&t.id, 0)) else { continue };
            if by.iter().any(|x| (x.1 - d).abs() > tol) {
                out.left.push((t.id.clone(), by.iter().filter(|x| x.1.abs() <= tol).map(|x| x.0.clone()).collect()));
            } else if (d - own).abs() > tol && !done.contains(&t.id) && t.place.as_ref().is_some_and(|p| p.face == "top" && !p.locked) {
                up.push((i, d - own));
            }
        }
        // The lowest first: what is on it may follow it by itself.
        let Some(z) = up.iter().filter_map(|u| after[u.0].map(|h| h[0])).min_by(f64::total_cmp) else { return out };
        for (i, d) in up.into_iter().filter(|u| after[u.0].is_some_and(|h| h[0] - z <= tol)) {
            let d = Length::from_quanta(d.round() as i64);
            let t = &mut now.things[i];
            if let Some(p) = t.place.as_mut() {
                p.gap += d;
            }
            done.insert(t.id.clone());
            out.moved.push((t.id.clone(), d));
        }
    }
}
