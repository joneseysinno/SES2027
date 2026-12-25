//! The usual CAD edits on what is drawn in the 3D model (ADR 0202): mirror,
//! array and offset make copies, align moves, trim and extend stretch. Each
//! is one edit: one step to undo, and one read of what now touches what.
//!
//! What a thing was linked to where it stood is not carried along. A link
//! the drawing found is found again where the thing ends up, and one a copy
//! has not earned (a check, a joint, being verified) it does not get.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{NodeRef, Principal, SesError, SesResult};
use ses_system::{Body, Constraint, Meaning, Model, Pose, Solved, Thing, ThingId};
use ses_system_store::{Saved, protos};
use ses_units::Length;

use super::systems::{around, held_by, in_assembly, new_assembly_ops};
use super::{DraftService, built, propose};
use crate::design::things;
use crate::drawn::edits::{I3, Stand, extend, line_up, line_up_axis, seat, trim};
use crate::drawn::{self, LEVEL, MODEL, is_built, openings};
use crate::dto::{Across, DrawnDto, Edit, EditRequest, Stop, Way};
use crate::kinds;

/// The most copies of one pick, and the most things one edit makes.
const COPIES: u32 = 200;
const THINGS: usize = 1000;

fn bad(m: impl Into<String>) -> SesError {
    SesError::Invalid(m.into())
}

/// A link the drawing found by itself, where two things touch.
fn found(r: &Constraint) -> bool {
    r.said.get("made").is_some_and(|m| m == "drawn")
}

fn read(v: f64) -> SesResult<i64> {
    if v.is_finite() { Ok(Length::from_in_f64(v).quanta()) } else { Err(bad("A distance must be a number")) }
}

/// Near enough to touch.
fn touch() -> i64 {
    Length::inch_fraction(1, 16).quanta()
}

/// What is picked, opened up, and the model it is in.
struct Work {
    saved: Saved,
    sub: Model,
    solved: Solved,
    /// Where each stands in `sub`, in its order.
    picked: Vec<usize>,
    /// The assemblies picked, and those in them.
    groups: BTreeSet<NodeRef>,
    /// There are pulled shapes in them.
    shapes: bool,
}

impl Work {
    fn stand(&self, i: usize) -> SesResult<Stand> {
        let t = &self.sub.things[i];
        Stand::of(&self.solved.poses[i], &self.solved.bodies[i]).ok_or_else(|| bad(format!("{} does not stand upright on something level, so it cannot be edited this way", t.name)))
    }

    /// The box round `l`: what it covers in the model.
    fn around(&self, l: &[usize]) -> Option<(I3, I3)> {
        l.iter()
            .map(|i| {
                let (lo, hi) = drawn::world_box(&self.solved.poses[*i], [0.0; 3], self.solved.bodies[*i].sizes().map(|v| v.quanta() as f64));
                (lo.map(|v| v.round() as i64), hi.map(|v| v.round() as i64))
            })
            .reduce(|(a, b), (c, d)| ([0, 1, 2].map(|k| a[k].min(c[k])), [0, 1, 2].map(|k| b[k].max(d[k]))))
    }

    /// The model's axis thing `i` runs along, when it is a run: a wall, a
    /// beam, a strip.
    fn run(&self, i: usize) -> Option<usize> {
        let t = &self.sub.things[i];
        let kind = t.kind.as_str();
        if kind.contains("column") || kind.contains("post") || is_built(kind) || matches!(kind, MODEL | LEVEL) {
            return None;
        }
        let s = Stand::of(&self.solved.poses[i], &self.solved.bodies[i])?;
        match &s.body {
            Body::Box { x, y, .. } if x >= y => Some(s.axis()),
            Body::Section { along, .. } if *along < 2 => Some(if *along == 0 { s.axis() } else { 1 - s.axis() }),
            _ => None,
        }
    }

    /// What one of the picked is called.
    fn name(&self) -> String {
        match self.picked.as_slice() {
            [one] => self.sub.things[*one].name.clone(),
            _ => "It".into(),
        }
    }

    /// The thing `s` goes on, that stood on `on`: that, while it is still
    /// over it, or else a level.
    fn host(&self, on: &ThingId, s: &Stand) -> Option<usize> {
        let mut h = self.sub.index(on)?;
        let kind = |i: usize| self.sub.things[i].kind.as_str();
        if !matches!(kind(h), MODEL | LEVEL) {
            let (lo, hi) = self.around(&[h])?;
            let there = s.hi();
            if (hi[2] - s.lo[2]).abs() <= touch() && (0..2).all(|k| s.lo[k] < hi[k] && lo[k] < there[k]) {
                return Some(h);
            }
            while !matches!(kind(h), MODEL | LEVEL) {
                h = self.sub.index(&self.sub.things[h].place.as_ref()?.on)?;
            }
        }
        // On top of a level, when it comes to one.
        let level = |i: &usize| kind(*i) == LEVEL && self.around(&[*i]).is_some_and(|b| (b.1[2] - s.lo[2]).abs() <= touch());
        if kind(h) == LEVEL && !level(&h) {
            h = (0..self.sub.things.len()).find(level).unwrap_or(h);
        }
        Some(h)
    }

    /// Give each of `to` (what it is or is a copy of, its id, where it goes)
    /// its place. What stood on another of them stands on that one's.
    fn put(&self, model: &mut Model, to: &[(usize, ThingId, Stand)]) -> SesResult<()> {
        let mut at: BTreeMap<&ThingId, (&ThingId, Pose, &Body)> = BTreeMap::new();
        let all: BTreeSet<&ThingId> = to.iter().map(|(i, ..)| &self.sub.things[*i].id).collect();
        let mut left: Vec<&(usize, ThingId, Stand)> = to.iter().collect();
        while !left.is_empty() {
            let n = left.len();
            let mut later = Vec::new();
            for one in left {
                let (i, id, s) = one;
                let t = &self.sub.things[*i];
                let pl = t.place.as_ref().ok_or_else(|| bad(format!("{} is not placed on anything", t.name)))?;
                let place = match at.get(&pl.on) {
                    Some((on, pose, body)) => seat(on, &pl.face, (pose, body), s),
                    None if all.contains(&pl.on) => {
                        later.push(one);
                        continue;
                    }
                    None => self.host(&pl.on, s).and_then(|h| {
                        let on = &self.sub.things[h];
                        let face = if on.id == pl.on { pl.face.as_str() } else { "top" };
                        seat(&on.id, face, (&self.solved.poses[h], &self.solved.bodies[h]), s)
                    }),
                };
                let mut place = place.ok_or_else(|| bad(format!("{} does not stand on something level, so it cannot be edited this way", t.name)))?;
                place.locked = pl.locked;
                let new = model.things.iter_mut().find(|x| x.id == *id).ok_or_else(|| SesError::Internal(format!("{id} is not in the model")))?;
                new.place = Some(place);
                new.body = s.body.clone();
                at.insert(&t.id, (id, s.pose(), &s.body));
            }
            if later.len() == n {
                return Err(bad("These stand on each other, so none of them comes first"));
            }
            left = later;
        }
        Ok(())
    }
}

/// `name`, or the next number after it that nothing has.
fn next_name(name: &str, taken: &mut BTreeSet<String>) -> String {
    let stem = match name.rsplit_once(' ') {
        Some((s, n)) if n.parse::<u32>().is_ok() => s,
        _ => name,
    };
    let new = (2..).map(|k| format!("{stem} {k}")).find(|n| !taken.contains(n)).unwrap_or_default();
    taken.insert(new.clone());
    new
}

impl DraftService {
    /// Do `body.edit` to what `body.things` names.
    pub fn edit_drawn(&self, p: &Principal, project: NodeRef, body: EditRequest) -> SesResult<DrawnDto> {
        let mut notes = Vec::new();
        let mut out = self.journaled(p, project, || {
            self.edit_access(p, project)?;
            let w = self.work(p, project, &body)?;
            match &body.edit {
                Edit::Mirror { across, keep } => self.mirror(p, project, &w, across, *keep, &mut notes),
                Edit::Array { copies, spacing_in, way } => self.array(p, project, &w, *copies, *spacing_in, *way, &mut notes),
                Edit::Align { to, by } => self.align(p, project, &w, to, *by, &mut notes),
                Edit::Trim { to, stop, shorter } => self.cut(p, project, &w, to, *stop, Some(*shorter), &mut notes),
                Edit::Extend { to, stop } => self.cut(p, project, &w, to, *stop, None, &mut notes),
            }
        })?;
        out.notes.splice(0..0, notes);
        Ok(out)
    }

    fn work(&self, p: &Principal, project: NodeRef, body: &EditRequest) -> SesResult<Work> {
        let saved = self.system().load(p, project)?;
        if saved.revision != body.revision {
            return Err(SesError::Conflict("The model changed since you opened it. Reload.".into()));
        }
        let holder = Self::model_id(&saved).ok_or_else(|| bad("Nothing is drawn yet"))?;
        let sub = drawn::sub_model(&saved.model, &holder);
        let solved = ses_system::solve(&sub, &self.kind_library());
        let mut w = Work { saved, sub, solved, picked: Vec::new(), groups: BTreeSet::new(), shapes: false };
        let mut picked = BTreeSet::new();
        // An opening is a wall's own, so it is not one of the members.
        let (own, rest): (Vec<&String>, Vec<&String>) = body.things.iter().partition(|id| w.sub.get(&ThingId::new(id.as_str())).and_then(openings::rough).is_some());
        picked.extend(own.iter().filter_map(|id| w.sub.index(&ThingId::new(id.as_str()))));
        let assemblies = self.assembly_nodes(project)?;
        let rest: Vec<String> = rest.into_iter().cloned().collect();
        let mut next: Vec<NodeRef> = self.members_named(p, project, &rest)?.into_iter().collect();
        while let Some(n) = next.pop() {
            if assemblies.contains(&n) {
                if w.groups.insert(n) {
                    next.extend(held_by(self.graph.as_ref(), n, kinds::IN_ASSEMBLY)?);
                }
            } else if let Some(i) = w.sub.index(&ThingId::new(n.to_string())) {
                picked.insert(i);
            } else {
                w.shapes = true;
            }
        }
        if picked.is_empty() {
            return Err(bad(if w.shapes { "A pulled shape is moved and copied by pulling it. These edits are for walls, beams and the rest of what is drawn" } else { "Pick what to edit first" }));
        }
        w.picked = picked.into_iter().collect();
        Ok(w)
    }

    /// The things `id` names in the model: one, or all in an assembly.
    fn named_in(&self, project: NodeRef, w: &Work, id: &str) -> SesResult<Vec<usize>> {
        let gone = || bad("What you clicked is not something drawn in the model");
        if let Some(i) = w.sub.index(&ThingId::new(id)) {
            return if matches!(w.sub.things[i].kind.as_str(), MODEL | LEVEL) { Err(gone()) } else { Ok(vec![i]) };
        }
        let node: NodeRef = id.parse().map_err(|_| gone())?;
        let all = self.opened(project, BTreeSet::from([node]))?;
        let l: Vec<usize> = all.iter().filter_map(|n| w.sub.index(&ThingId::new(n.to_string()))).collect();
        if l.is_empty() { Err(gone()) } else { Ok(l) }
    }

    #[allow(clippy::too_many_arguments)]
    fn mirror(&self, p: &Principal, project: NodeRef, w: &Work, across: &Across, keep: bool, notes: &mut Vec<String>) -> SesResult<DrawnDto> {
        for i in &w.picked {
            let t = &w.sub.things[*i];
            if openings::rough(t).is_some() {
                return Err(bad(format!("{} belongs to its wall. Mirror the wall, or drag it along", t.name)));
            }
            if is_built(t.kind.as_str()) {
                return Err(bad(format!("{} is built part by part, and its parts cannot be mirrored yet", t.name)));
            }
        }
        let (lo, hi) = w.around(&w.picked).ok_or_else(|| bad("Pick what to edit first"))?;
        let twice_mid = |k: usize| lo[k] + hi[k];
        // The axis it is reflected along, and twice where the mirror stands.
        let (k, twice) = match across {
            Across::Line([a, b]) => {
                let l = [read(a[0])?, read(a[1])?, read(b[0])?, read(b[1])?];
                let (dx, dy) = ((l[2] - l[0]).abs(), (l[3] - l[1]).abs());
                if dx.max(dy) < Length::inches(1).quanta() {
                    return Err(bad("Click two points for the mirror line"));
                }
                if dx < dy { (0, l[0] + l[2]) } else { (1, l[1] + l[3]) }
            }
            Across::Thing(id) => {
                let l = self.named_in(project, w, id)?;
                let (a, b) = w.around(&l).ok_or_else(|| bad("Click what it is mirrored across"))?;
                let off = |k: usize| (a[k] + b[k] - twice_mid(k)).abs();
                let k = match l.as_slice() {
                    [one] if w.run(*one).is_some() => 1 - w.run(*one).unwrap_or(0),
                    _ => usize::from(off(1) > off(0)),
                };
                (k, a[k] + b[k])
            }
        };
        if keep && twice == twice_mid(k) {
            return Err(bad("The copy would land on what it is a copy of. Choose Move it, or another line"));
        }
        let slopes = super::drawn::sloped(self.graph.as_ref(), project, &w.sub, &w.solved)?.0;
        let to = w.picked.iter().map(|i| Ok((*i, w.stand(*i)?.mirrored(k, twice, slopes.get(&w.sub.things[*i].id).map(|r| r.axis))))).collect::<SesResult<Vec<_>>>()?;
        if keep {
            return self.copy(p, project, w, &[to], true, notes);
        }
        self.no_shapes(w)?;
        // What reached to where it was stays as it is.
        let mut to = to;
        let ids: BTreeSet<&ThingId> = w.picked.iter().map(|i| &w.sub.things[*i].id).collect();
        for (i, t) in w.sub.things.iter().enumerate() {
            let reaches = t.rels.iter().any(|r| found(r) && ses_system::places(r.meaning) && ids.contains(&r.to));
            if reaches && !ids.contains(&t.id) && let Some(s) = Stand::of(&w.solved.poses[i], &w.solved.bodies[i]) {
                to.push((i, s));
            }
        }
        let mut model = w.saved.model.clone();
        for o in model.things.iter_mut().filter(|o| o.parent.as_ref().is_some_and(|h| ids.contains(h))) {
            reverse(o, &w.sub);
        }
        notes.push(format!("Mirrored {}", w.name()));
        self.finish(p, project, w, model, to)
    }

    #[allow(clippy::too_many_arguments)]
    fn array(&self, p: &Principal, project: NodeRef, w: &Work, copies: u32, spacing_in: f64, way: Way, notes: &mut Vec<String>) -> SesResult<DrawnDto> {
        if !(1..=COPIES).contains(&copies) {
            return Err(bad(format!("Make from 1 to {COPIES} copies")));
        }
        let by = read(spacing_in)?;
        if by.abs() < touch() {
            return Err(bad("Say how far apart they go"));
        }
        if w.picked.iter().any(|i| openings::rough(&w.sub.things[*i]).is_some()) {
            return self.array_in_wall(p, project, w, copies, by, way, notes);
        }
        // One runs its own way; several, the longer way of the box round them.
        let along = match w.picked.as_slice() {
            [one] => w.stand(*one)?.way,
            l => {
                let (lo, hi) = w.around(l).ok_or_else(|| bad("Pick what to edit first"))?;
                if hi[0] - lo[0] >= hi[1] - lo[1] { [1, 0, 0] } else { [0, 1, 0] }
            }
        };
        let dir = match way {
            Way::Along => along,
            Way::Across => [-along[1], along[0], 0],
            Way::Up => [0, 0, 1],
        };
        let mut sets = Vec::new();
        for n in 1..=i64::from(copies) {
            sets.push(w.picked.iter().map(|i| Ok((*i, w.stand(*i)?.moved(dir.map(|d| d * by * n))))).collect::<SesResult<Vec<_>>>()?);
        }
        self.copy(p, project, w, &sets, false, notes)
    }

    /// More of a door or window along its wall.
    #[allow(clippy::too_many_arguments)]
    fn array_in_wall(&self, p: &Principal, project: NodeRef, w: &Work, copies: u32, by: i64, way: Way, notes: &mut Vec<String>) -> SesResult<DrawnDto> {
        let [one] = w.picked.as_slice() else { return Err(bad("Pick one door or window at a time, or the walls themselves")) };
        let t = &w.sub.things[*one];
        if way != Way::Along {
            return Err(bad(format!("{} stays in its wall, so its copies go along it", t.name)));
        }
        let wall = t.parent.clone().ok_or_else(|| bad(format!("{} is not in a wall", t.name)))?;
        let long = w.sub.index(&wall).map(|i| w.solved.bodies[i].sizes()[0]).unwrap_or(Length::ZERO);
        let mut model = w.saved.model.clone();
        let mut new = Vec::new();
        for n in 1..=i64::from(copies) {
            let mut c = fresh(t, format!("new:copy:{n}"));
            if let Some(pl) = c.place.as_mut() {
                pl.at[0] += Length::from_quanta(by * n);
            }
            let x = openings::rough(&c).ok_or_else(|| bad(format!("{} is not in a wall", t.name)))?.x;
            if let Some(why) = openings::clash(x, long, &openings::in_wall(&model, &wall)) {
                return Err(bad(format!("Copy {n} does not fit. {why}")));
            }
            new.push((c.id.clone(), node(t)?));
            model.things.push(c);
        }
        openings::note(&mut model);
        let (done, _) = protos::save_copies(&self.system(), self.graph.as_ref(), p, project, &w.saved, &model, &new)?;
        notes.push(made(copies as usize, false));
        self.drawn_of(project, &done)
    }

    fn align(&self, p: &Principal, project: NodeRef, w: &Work, to: &str, by: Stop, notes: &mut Vec<String>) -> SesResult<DrawnDto> {
        self.no_shapes(w)?;
        if let Some(i) = w.picked.iter().find(|i| openings::rough(&w.sub.things[**i]).is_some()) {
            return Err(bad(format!("{} stays in its wall. Drag it along, or type where it is", w.sub.things[*i].name)));
        }
        let target = self.named_in(project, w, to)?;
        if target.iter().any(|i| w.picked.contains(i)) {
            return Err(bad("Click something else to line it up with"));
        }
        let (a, b) = (w.around(&w.picked), w.around(&target));
        let (Some(a), Some(b)) = (a, b) else { return Err(bad("Pick what to edit first")) };
        let flat = |(lo, hi): (I3, I3)| ([lo[0], lo[1]], [hi[0], hi[1]]);
        let run = if let [one] = w.picked.as_slice() { w.run(*one) } else { None };
        let k = line_up_axis(run, flat(a), flat(b), by);
        let d = line_up([a.0[k], a.1[k]], [b.0[k], b.1[k]], by);
        if d == 0 {
            return Err(bad(format!("{} is lined up with that already", w.name())));
        }
        let mut go = [0; 3];
        go[k] = d;
        let to = w.picked.iter().map(|i| Ok((*i, w.stand(*i)?.moved(go)))).collect::<SesResult<Vec<_>>>()?;
        notes.push(format!("Moved {} to line up", say(d.abs())));
        self.finish(p, project, w, w.saved.model.clone(), to)
    }

    /// Trim (`shorter`: which piece stays) or, with none, extend.
    #[allow(clippy::too_many_arguments)]
    fn cut(&self, p: &Principal, project: NodeRef, w: &Work, to: &str, stop: Option<Stop>, shorter: Option<bool>, notes: &mut Vec<String>) -> SesResult<DrawnDto> {
        let word = if shorter.is_some() { "Trim" } else { "Extend" };
        let [i] = *w.picked.as_slice() else { return Err(bad(format!("{word} works on one wall or beam at a time"))) };
        let t = &w.sub.things[i];
        let k = w.run(i).ok_or_else(|| bad(format!("{} has no length to change. {word} works on what is drawn from one point to another, like a wall or a beam", t.name)))?;
        let target = self.named_in(project, w, to)?;
        if target.contains(&i) {
            return Err(bad(format!("Click what to {} it to", word.to_lowercase())));
        }
        let s = w.stand(i)?;
        let (b_lo, b_hi) = w.around(&target).ok_or_else(|| bad("Click what it goes to"))?;
        let there = match target.as_slice() {
            [one] => w.sub.things[*one].name.clone(),
            _ => "that".into(),
        };
        // What lands on something goes on over it, to bear.
        let stop = stop.unwrap_or(if (s.lo[2] - b_hi[2]).abs() <= touch() { Stop::Far } else { Stop::Near });
        let (run, at) = ([s.lo[k], s.hi()[k]], [b_lo[k], b_hi[k]]);
        let new = match shorter {
            Some(shorter) => trim(run, at, stop, shorter).ok_or_else(|| {
                bad(if at[0] >= run[1] || at[1] <= run[0] { format!("{} does not reach {there}. Extend takes it there", t.name) } else { format!("Nothing of {} would be left on that side of {there}", t.name) })
            })?,
            None => extend(run, at, stop).ok_or_else(|| bad(format!("{} reaches {there} already. Trim cuts it back", t.name)))?,
        };
        let own = match s.body {
            Body::Section { along, .. } => usize::from(along),
            _ => 0,
        };
        let long = Length::from_quanta(new[1] - new[0]);
        if long < Length::inches(1) {
            return Err(bad("That would leave less than an inch"));
        }
        let mut moved = Stand { body: s.body.resized(own, long).map_err(bad)?, ..s.clone() };
        moved.lo[k] = new[0];
        // How far its own start went in.
        let start = if s.way[k] < 0 { run[1] - new[1] } else { new[0] - run[0] };

        let mut model = w.saved.model.clone();
        // What is on its sides goes by its start, and stays where it is.
        for o in model.things.iter_mut() {
            if let Some(pl) = o.place.as_mut().filter(|pl| pl.on == t.id && matches!(pl.face.as_str(), "front" | "back")) {
                pl.at[0] -= Length::from_quanta(start);
            }
        }
        if let Some(o) = openings::in_wall(&model, &t.id).iter().find(|o| o.x[0] < Length::ZERO || o.x[1] > long) {
            return Err(bad(format!("{} would be cut off. Move or delete it first", o.name)));
        }
        let mut to = vec![(i, moved)];
        // So does what stands on it.
        for (j, o) in w.sub.things.iter().enumerate() {
            if o.place.as_ref().is_some_and(|pl| pl.on == t.id && pl.face == "top") && let Some(s) = Stand::of(&w.solved.poses[j], &w.solved.bodies[j]) {
                to.push((j, s));
            }
        }
        notes.push(format!("{} is {} long now", t.name, say(long.quanta())));
        self.finish(p, project, w, model, to)
    }

    fn no_shapes(&self, w: &Work) -> SesResult<()> {
        if w.shapes { Err(bad("There are pulled shapes in this assembly, and they cannot be moved with it yet. Pick its members instead")) } else { Ok(()) }
    }

    /// Put what was changed where it goes, find again what it touches, and
    /// save.
    fn finish(&self, p: &Principal, project: NodeRef, w: &Work, mut model: Model, to: Vec<(usize, Stand)>) -> SesResult<DrawnDto> {
        let to: Vec<(usize, ThingId, Stand)> = to.into_iter().map(|(i, s)| (i, w.sub.things[i].id.clone(), s)).collect();
        w.put(&mut model, &to)?;
        let changed: BTreeSet<ThingId> = to.iter().map(|t| t.1.clone()).collect();
        // What stands on them went along.
        let mut went = changed.clone();
        loop {
            let more: Vec<ThingId> = w.sub.things.iter().filter(|t| !went.contains(&t.id) && t.place.as_ref().is_some_and(|pl| went.contains(&pl.on))).map(|t| t.id.clone()).collect();
            if more.is_empty() {
                break;
            }
            went.extend(more);
        }
        for t in &mut model.things {
            let (own, along) = (changed.contains(&t.id), went.contains(&t.id));
            t.rels.retain(|r| !(found(r) && (own || (r.meaning == Meaning::BearsOn && (along || went.contains(&r.to))))));
        }
        openings::note(&mut model);
        let done = self.system().save(p, project, w.saved.revision, w.saved.root.as_ref(), &model, &w.saved.flows)?;
        let done = self.link_contacts(p, project, done, &went.into_iter().collect::<Vec<_>>())?;
        self.drawn_of(project, &done)
    }

    /// Save a copy of each set of things where it goes, with its openings,
    /// type and values, in the same assembly or in a copy of a picked one.
    fn copy(&self, p: &Principal, project: NodeRef, w: &Work, sets: &[Vec<(usize, Stand)>], mirrored: bool, notes: &mut Vec<String>) -> SesResult<DrawnDto> {
        let graph = self.graph.as_ref();
        if let Some(i) = w.picked.iter().find(|i| w.sub.things[**i].kind.as_str() == drawn::MEASURED) {
            return Err(bad(format!("{} was measured in the field, so there is only one", w.sub.things[*i].name)));
        }
        if sets.iter().map(Vec::len).sum::<usize>() > THINGS {
            return Err(bad(format!("That is more than {THINGS} things at once. Make fewer copies")));
        }
        let mut model = w.saved.model.clone();
        let mut names: BTreeSet<String> = model.things.iter().map(|t| t.name.clone()).collect();
        let mut new: Vec<(ThingId, NodeRef)> = Vec::new();
        let mut roots: Vec<Vec<usize>> = Vec::new();
        for set in sets {
            let mut to = Vec::new();
            let mut own = Vec::new();
            for (i, s) in set {
                let t = &w.sub.things[*i];
                let id = ThingId::new(format!("new:copy:{}", new.len()));
                if t.kind.as_str() == things::KIND {
                    let name = next_name(&t.name, &mut names);
                    model.things.extend(built::again(&w.saved.model, t, &id, name)?);
                } else {
                    model.things.push(fresh(t, id.as_str()));
                }
                own.push(new.len());
                new.push((id.clone(), node(t)?));
                for o in w.sub.things.iter().filter(|o| o.parent.as_ref() == Some(&t.id) && openings::rough(o).is_some()) {
                    let mut c = fresh(o, format!("new:copy:{}", new.len()));
                    if mirrored {
                        reverse(&mut c, &w.sub);
                    }
                    c.parent = Some(id.clone());
                    if let Some(pl) = c.place.as_mut() {
                        pl.on = id.clone();
                    }
                    new.push((c.id.clone(), node(o)?));
                    model.things.push(c);
                }
                to.push((*i, id, s.clone()));
            }
            w.put(&mut model, &to)?;
            roots.push(own);
        }
        openings::note(&mut model);
        let system = self.system();
        let (mut done, nodes) = protos::save_copies(&system, graph, p, project, &w.saved, &model, &new)?;
        for ((_, of), at) in new.iter().zip(&nodes) {
            let plays = w.saved.model.get(&ThingId::new(of.to_string())).is_some_and(|t| t.plays.is_some());
            if let (true, Some(from)) = (plays, protos::made_from(graph, *of)?) {
                protos::play_own_role(&system, graph, p, project, done.revision, &ThingId::new(at.to_string()), &from.proto)?;
                done = system.load(p, project)?;
            }
        }
        let ids: Vec<ThingId> = roots.iter().flatten().map(|n| ThingId::new(nodes[*n].to_string())).collect();
        let done = self.link_contacts(p, project, done, &ids)?;

        // Beside the first in its assembly; a picked assembly is copied too.
        let mut taken: BTreeSet<String> = self.groups_of(project)?.assemblies.into_iter().map(|a| a.name).collect();
        let mut ops = Vec::new();
        for own in &roots {
            let mut again: BTreeMap<NodeRef, NodeRef> = BTreeMap::new();
            for g in &w.groups {
                let (n, l) = new_assembly_ops(graph, project, next_name(&self.assembly_name(*g)?, &mut taken))?;
                ops.extend(l);
                again.insert(*g, n);
            }
            let members = own.iter().map(|n| (new[*n].1, nodes[*n])).chain(again.iter().map(|(a, b)| (*a, *b)));
            for (of, copy) in members {
                if let Some((a, _)) = around(graph, of)? {
                    ops.push(in_assembly(copy, again.get(&a).copied().unwrap_or(a)));
                }
            }
        }
        notes.push(made(sets.len(), mirrored));
        if w.shapes {
            notes.push("The pulled shapes in it were not copied".into());
        }
        if ops.is_empty() { self.drawn_of(project, &done) } else { self.grouped(p, project, done.revision, ops) }
    }
}

fn made(n: usize, mirrored: bool) -> String {
    match (n, mirrored) {
        (_, true) => "Made the mirror image. Verify it when it is right".into(),
        (1, _) => "Made 1 copy. Verify it when it is right".into(),
        _ => format!("Made {n} copies. Verify them when they are right"),
    }
}

fn say(q: i64) -> String {
    ses_units::Format::default_for(ses_units::System::Imperial).format(Length::from_quanta(q))
}

fn node(t: &Thing) -> SesResult<NodeRef> {
    t.id.as_str().parse().map_err(|_| SesError::Internal(format!("{} is not a node", t.id)))
}

/// `t` again as a new thing: what it is, not what was read or worked out
/// about that one.
fn fresh(t: &Thing, id: impl Into<String>) -> Thing {
    let mut c = Thing { id: ThingId::new(id), rels: Vec::new(), plays: None, ..t.clone() };
    c.props.retain(|k, _| !(k.starts_with("scan.") || k.starts_with(propose::PROPOSED) || k == propose::UNDERLAY));
    c
}

/// An opening in a wall that was mirrored: as far from the other end.
fn reverse(o: &mut Thing, sub: &Model) {
    let Some(r) = openings::rough(o) else { return };
    let Some(long) = o.parent.as_ref().and_then(|w| sub.get(w)).map(|w| w.body.sizes()[0]) else { return };
    if let Some(pl) = o.place.as_mut() {
        pl.at[0] = long - r.x[1];
    }
}
