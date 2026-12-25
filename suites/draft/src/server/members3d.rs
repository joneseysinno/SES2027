//! A set's posts, openings, beams and framing in the drawn model
//! (ADR 0183). Walls, floors and levels are drawn by `propose`; these stand
//! on them, and what bears on what is said as each is drawn, so a sheet
//! started in the 3D window finds its loads.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{Endpoint, NewEdge, NodeRef, Op, Principal, SesError, SesResult};
use ses_system::{Body, Constraint, Flow, Level, Meaning, Model, Place, Port, ProtoRef, Quantity, Share, Solved, Thing, ThingId};
use ses_system_store::protos::{self, Gesture};
use ses_units::Length;
use ses_view::LVec3;
use ses_units::length::Q_PER_IN;

use super::DraftService;
use super::propose::{AS, DRAWN, FROM, PROPOSED, status_word};
use crate::drawn::{self, openings};
use crate::scan::assembly::Filled;
use crate::scan::place::{Holds, Placed, What};

/// Room beside an opening for its king and trimmer.
const PACK_IN: i64 = 3;

/// What this proposal draws on.
pub(super) struct Stage<'a> {
    pub project: NodeRef,
    /// The set's name, for `proposed.from`.
    pub set: &'a str,
    pub levels: &'a BTreeMap<u32, ThingId>,
    /// From the set's frame (ft) to inches on a level.
    pub shift_in: [f64; 2],
}

type Box3 = ([f64; 3], [f64; 3]);

/// The drawn model as it stands, boxes in inches.
struct Now {
    sub: Model,
    solved: Solved,
}

impl Now {
    fn boxed(&self, id: &ThingId) -> Option<Box3> {
        let i = self.sub.index(id)?;
        let (lo, hi) = drawn::world_box(&self.solved.poses[i], [0.0; 3], self.solved.bodies[i].sizes().map(|l| l.quanta() as f64));
        let inch = |v: f64| v / Q_PER_IN as f64;
        Some((lo.map(inch), hi.map(inch)))
    }

    /// The walls standing on `level`.
    fn walls(&self, level: &ThingId) -> Vec<(ThingId, Box3)> {
        self.sub
            .things
            .iter()
            .filter(|t| t.kind.as_str().starts_with("wall") && t.place.as_ref().is_some_and(|p| p.on == *level))
            .filter_map(|t| Some((t.id.clone(), self.boxed(&t.id)?)))
            .collect()
    }
}

fn overlap(a: &Box3, b: &Box3, k: usize) -> f64 {
    a.1[k].min(b.1[k]) - a.0[k].max(b.0[k])
}

fn bears_on(to: &ThingId, face: &str, offset_in: f64) -> Constraint {
    Constraint {
        meaning: Meaning::BearsOn,
        own_face: "bottom".into(),
        to: to.clone(),
        face: face.into(),
        offset: Length::from_in_f64(offset_in),
        locked: false,
        said: BTreeMap::from([("made".to_string(), "drawn".to_string())]),
    }
}

impl DraftService {
    /// The things find `find` is drawn as.
    pub(super) fn drawn_from(&self, find: NodeRef) -> SesResult<Vec<NodeRef>> {
        Ok(self.graph.edges_at(&find, Some(DRAWN))?.into_iter().filter(|e| e.role("find") == Some(find)).filter_map(|e| e.role("thing")).collect())
    }

    fn now(&self, p: &Principal, project: NodeRef) -> SesResult<(ses_system_store::Saved, Now)> {
        let saved = self.system().load(p, project)?;
        let model = Self::model_id(&saved).ok_or_else(|| SesError::Invalid("This project has no drawn model".into()))?;
        let sub = drawn::sub_model(&saved.model, &model);
        let solved = ses_system::solve(&sub, &self.kind_library());
        Ok((saved, Now { sub, solved }))
    }

    /// Draw every one of `placed` that is not drawn yet, and answer how many
    /// things that made. What cannot be drawn is said in `notes`.
    pub(super) fn draw_placed(&self, p: &Principal, stage: &Stage<'_>, placed: &[Placed], notes: &mut Vec<String>) -> SesResult<usize> {
        let mut todo = Vec::new();
        for x in placed {
            let mut there = false;
            for n in self.drawn_from(x.find)? {
                there |= self.graph.get(&n)?.is_some();
            }
            if !there {
                todo.push(x);
            }
        }
        if todo.is_empty() {
            return Ok(0);
        }
        let mut made = 0;
        let mut no_floor: Vec<&str> = Vec::new();
        for x in &todo {
            let Some(level) = stage.levels.get(&x.storey) else {
                no_floor.push(&x.key);
                continue;
            };
            let done = match &x.what {
                What::Opening { .. } => self.put_opening(p, stage, x),
                What::Header { opening } => self.put_header(x, *opening),
                What::Post { at } => self.put_run(p, stage, x, level, "generic/column", &[*at]),
                What::Box { .. } => self.put_box(p, stage, x, level),
                What::Beam { a, b } => self.put_run(p, stage, x, level, "generic/beam", &[*a, *b]),
                What::Filled(f) => self.put_filled(p, stage, x, level, f, notes),
                What::Bay { at, .. } => {
                    let proto = if matches!(x.what, What::Bay { roof: true, .. }) { "generic/roof" } else { "generic/floor" };
                    self.put_run(p, stage, x, level, proto, &[[at[0], at[1]], [at[2], at[1]], [at[2], at[3]], [at[0], at[3]]])
                }
            };
            match done {
                Ok(n) => made += n,
                Err(SesError::Invalid(why)) => notes.push(format!("{} not drawn: {why}", x.key)),
                Err(e) => return Err(e),
            }
        }
        if !no_floor.is_empty() {
            notes.push(format!("Not drawn (no walls or floor were drawn on their storey): {}", no_floor.join(", ")));
        }
        Ok(made)
    }

    /// A post, beam or bay at the height of the walls it goes with, and what
    /// it bears on.
    fn put_run(&self, p: &Principal, stage: &Stage<'_>, x: &Placed, level: &ThingId, proto: &str, at_ft: &[[f64; 2]]) -> SesResult<usize> {
        let project = stage.project;
        let (saved, now) = self.now(p, project)?;
        let foot = now.boxed(level).map_or(0.0, |b| b.1[2]);
        let inch = |v: f64| (v * 16.0).round() / 16.0;
        let mut at: Vec<[f64; 2]> = at_ft.iter().map(|q| [0, 1].map(|k| inch(q[k] * 12.0 + stage.shift_in[k]))).collect();
        let (lo, hi) = at.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), q| ([0, 1].map(|k| l[k].min(q[k])), [0, 1].map(|k| h[k].max(q[k]))));
        let print: Box3 = ([lo[0] - 3.5, lo[1] - 3.5, 0.0], [hi[0] + 3.5, hi[1] + 3.5, 0.0]);
        let walls = now.walls(level);
        let over = |b: &Box3| (0..2).all(|k| overlap(&print, b, k) > 0.0);
        let tallest = walls.iter().map(|(_, b)| b.1[2]).reduce(f64::max).unwrap_or(foot + crate::scan::WALL_HEIGHT * 12.0);
        // A bay goes on most of the walls across it, a beam on the lowest.
        let up = x.bears.map(|h| foot + h * 12.0).unwrap_or_else(|| {
            let tops = walls.iter().filter(|(_, b)| over(b)).map(|(_, b)| b.1[2]);
            if matches!(x.what, What::Beam { .. }) { tops.reduce(f64::min) } else { tops.reduce(f64::max) }.unwrap_or(tallest)
        });
        let post = matches!(x.what, What::Post { .. });
        let own = self.own(project, proto)?;
        let gesture = |at: &[[f64; 2]]| {
            let pts: Vec<[Length; 2]> = at.iter().map(|q| q.map(Length::from_in_f64)).collect();
            match x.what {
                What::Post { .. } => Gesture::Point(pts[0]),
                What::Beam { .. } => Gesture::Path(pts),
                _ => Gesture::Outline(pts),
            }
        };
        if let What::Beam { .. } = x.what {
            // A run is drawn along its side: put its middle on the line.
            let r = protos::load_protos(self.graph.as_ref())?.resolve(&own).map_err(SesError::Invalid)?;
            let thick = ses_system::values_of(&r, &BTreeMap::new()).iter().find(|v| v.name == "thickness").and_then(|v| v.number()).unwrap_or(0.0);
            let along_x = at[1][0] != at[0][0];
            for q in &mut at {
                q[usize::from(along_x)] += if along_x { -thick / 2.0 } else { thick / 2.0 };
            }
        }
        let gap = if post { 0.0 } else { up - foot };
        let parent = saved.model.get(level).and_then(|t| t.parent.clone());
        let (rev, made) = protos::draw_at(&self.system(), self.graph.as_ref(), p, project, saved.revision, &own, level, "top", Length::from_in_f64(gap), parent, &gesture(&at))?;
        let mut revision = rev;
        for t in &made {
            if let Some(r) = protos::play_own_role(&self.system(), self.graph.as_ref(), p, project, revision, t, &own)? {
                revision = r;
            }
        }
        let (mut saved, now) = self.now(p, project)?;
        if !matches!(x.what, What::Bay { .. }) {
            // The posts under a beam go up to it.
            let mut touch = made.clone();
            let mine: Vec<Box3> = made.iter().filter(|_| !post).filter_map(|t| now.boxed(t)).collect();
            touch.extend(now.sub.things.iter().filter(|t| !post && t.kind.as_str().contains("column") && t.place.as_ref().is_some_and(|p| p.on == *level)).map(|t| t.id.clone()).filter(|t| now.boxed(t).is_some_and(|q| mine.iter().any(|m| (0..2).all(|k| overlap(m, &q, k) > 0.0)))));
            saved = self.link_contacts(p, project, saved, &touch)?;
        }
        let mut model = saved.model.clone();
        for id in &made {
            if let What::Bay { span_x, .. } = x.what {
                if let Some(t) = model.things.iter_mut().find(|t| t.id == *id) {
                    t.props.extend(["what", "spacing_in"].into_iter().filter_map(|k| Some((k.to_string(), x.says(k)?.clone()))));
                    if let Some(sx) = span_x {
                        t.props.insert("span".into(), if sx { "x" } else { "y" }.into());
                    }
                }
            } else if !post {
                posts_before_walls(&now, &mut model, id);
            }
            if let Some(t) = model.things.iter_mut().find(|t| t.id == *id) {
                t.name = match (&x.what, &x.mark) {
                    (What::Bay { .. }, None) => format!("{} {}", t.name, x.said.name.rsplit(' ').next().unwrap_or(&x.key)),
                    (_, Some(m)) => format!("{} {m}", t.name),
                    _ => format!("{} {}", t.name, x.key),
                };
            }
        }
        self.mark_proposed(p, stage, x, &saved, model, &made)?;
        Ok(made.len())
    }

    /// A floor or a roof a person added: the library's assembly of it, its
    /// members laid out by the values the set gives. A roof goes on the
    /// walls under it, a floor on those of the storey below, else with its
    /// top at its level.
    fn put_filled(&self, p: &Principal, stage: &Stage<'_>, x: &Placed, level: &ThingId, f: &Filled, notes: &mut Vec<String>) -> SesResult<usize> {
        let project = stage.project;
        let graph = self.graph.as_ref();
        let (saved, now) = self.now(p, project)?;
        let foot = now.boxed(level).map_or(0.0, |b| b.1[2]);
        let own = self.own(project, &f.proto)?;
        let all = protos::load_protos(graph)?;
        let r = all.resolve(&own).map_err(SesError::Invalid)?;
        let inch = |v: f64| (v * 16.0).round() / 16.0;
        let [x0, y0, x1, y1] = [0, 1, 2, 3].map(|k| inch(f.at[k] * 12.0 + stage.shift_in[k % 2]));
        let mut at = vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        let print: Box3 = ([x0 + 1.0, y0 + 1.0, 0.0], [x1 - 1.0, y1 - 1.0, 0.0]);
        // The tops of the walls it could sit on.
        let level_walls = |l: &ThingId| now.walls(l).into_iter().filter(|(_, b)| (0..2).all(|k| overlap(&print, b, k) > 0.0)).map(|(_, b)| b).collect::<Vec<Box3>>();
        let walls: Vec<Box3> = if f.roof { level_walls(level) } else { stage.levels.values().filter(|l| *l != level && now.boxed(l).is_some_and(|b| b.1[2] < foot - 12.0)).flat_map(level_walls).filter(|b| (foot - 48.0..=foot + 1.0).contains(&b.1[2])).collect() };
        let top = walls.iter().map(|b| b.1[2]).reduce(f64::max);
        // A roof is as wide as its walls, not as the hand was steady.
        if f.roof && drawn::roof::is_sloped(&r) {
            let q = |v: f64| v * Q_PER_IN as f64;
            let boxes: Vec<Box3> = walls.iter().map(|b| (b.0.map(q), b.1.map(q))).collect();
            let zero = now.boxed(level).map_or([0.0; 3], |b| [b.0[0], b.0[1], top.unwrap_or(foot)]);
            let plane = ses_view::DrawPlane { zero: LVec3::new(Length::from_in_f64(zero[0]), Length::from_in_f64(zero[1]), Length::from_in_f64(zero[2])), u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] };
            at = drawn::roof::squared(at, Some(&plane), &boxes);
        }
        let size = [0, 1].map(|k| (at[2][k] - at[0][k]).abs());
        let mut set: Vec<(String, Option<String>)> = f.values.iter().map(|(k, v)| (k.clone(), Some(v.clone()))).collect();
        set.push((ses_system::ALONG.into(), Some(f.along(size).into())));
        set.retain(|(k, _)| r.param(k).is_some());
        let texts: BTreeMap<String, String> = set.iter().filter_map(|(k, v)| Some((k.clone(), v.clone()?))).collect();
        let deep = ses_system::values_of(&r, &texts).iter().find(|v| v.name == "depth").and_then(|v| v.number()).unwrap_or(12.0);
        let low = match (f.up_ft, top) {
            (Some(up), _) if f.roof => foot + up * 12.0,
            (Some(up), _) => foot + up * 12.0 - deep,
            (None, Some(top)) => top,
            (None, None) if f.roof => foot + crate::scan::WALL_HEIGHT * 12.0,
            (None, None) => foot - deep,
        };
        if !f.roof && (low + deep - foot).abs() > 1.0 && f.up_ft.is_none() {
            notes.push(format!("{} sits on the walls below it, which puts its top {:.1}\" {} its level: check the depth or the wall heights.", x.key, (low + deep - foot).abs(), if low + deep > foot { "above" } else { "below" }));
        }
        let pts: Vec<[Length; 2]> = at.iter().map(|q| q.map(Length::from_in_f64)).collect();
        let parent = saved.model.get(level).and_then(|t| t.parent.clone());
        let (mut rev, made) = protos::draw_at(&self.system(), graph, p, project, saved.revision, &own, level, "top", Length::from_in_f64(low - foot), parent, &Gesture::Outline(pts))?;
        for t in &made {
            rev = protos::set_values_and_fit(&self.system(), graph, p, project, rev, t, &set)?;
            if let Some(r) = protos::play_own_role(&self.system(), graph, p, project, rev, t, &own)? {
                rev = r;
            }
        }
        let (mut saved, _) = self.now(p, project)?;
        // Where the set's own members are there, those bring the load down.
        if !f.proto.starts_with("generic/") {
            saved = self.link_contacts(p, project, saved, &made)?;
        }
        let mut model = saved.model.clone();
        for t in model.things.iter_mut().filter(|t| made.contains(&t.id)) {
            t.name = format!("{} {}", t.name, x.key);
        }
        self.mark_proposed(p, stage, x, &saved, model, &made)?;
        Ok(made.len())
    }

    /// Something the library has no prototype for: a plain box where the set
    /// has it.
    fn put_box(&self, p: &Principal, stage: &Stage<'_>, x: &Placed, level: &ThingId) -> SesResult<usize> {
        let What::Box { at, z, up } = &x.what else { return Ok(0) };
        let (saved, now) = self.now(p, stage.project)?;
        let foot = now.boxed(level).map_or(0.0, |b| b.1[2]);
        let above = stage.levels.values().filter_map(|l| now.boxed(l)).map(|b| b.0[2]).filter(|h| *h > foot + 12.0).reduce(f64::min);
        let sixteenth = |v: f64| Length::from_in_f64((v * 16.0).round() / 16.0);
        let [mut low, mut high] = z.map(|v| v * 12.0);
        if let Some(h) = above.filter(|_| *up).map(|h| h - foot) {
            if x.kind.contains("wall") { high = high.max(h) } else { (low, high) = (h, h + high - low) }
        }
        let one = Length::inches(1);
        let size = |k: usize| sixteenth((at[k + 2] - at[k]) * 12.0).max(one);
        let mut t = Thing::new(ThingId::new(format!("new:box:{}", x.find)), x.kind.as_str(), if x.kind.contains("wall") { Level::Assembly } else { Level::Element });
        t.name = x.said.name.clone();
        t.parent = saved.model.get(level).and_then(|l| l.parent.clone());
        t.body = Body::new_box(size(0), size(1), sixteenth(high - low).max(one));
        t.place = Some(Place { on: level.clone(), face: "top".into(), at: [0, 1].map(|k| sixteenth(at[k] * 12.0 + stage.shift_in[k])), gap: sixteenth(low), turn: 0, flip: false, locked: false });
        t.props.insert(PROPOSED.into(), status_word(x.status).into());
        t.props.insert(FROM.into(), format!("{} {}", stage.set, x.key));
        let mut model = saved.model.clone();
        let id = t.id.clone();
        model.things.push(t);
        self.system().save_then(p, stage.project, saved.revision, saved.root.as_ref(), &model, &saved.flows, move |ids| {
            let n = ids.get(&id).ok_or_else(|| SesError::Internal("a new thing was not saved".into()))?;
            Ok(vec![Op::Link(drawn_edge(x, *n))])
        })?;
        Ok(1)
    }

    /// Say what holds up each bay, beam and wall that is `new`, as the set
    /// reads it: a truss bay is on its bearing walls, not on every partition
    /// under it, and an upper wall on the one below.
    pub(super) fn link_holds(&self, p: &Principal, project: NodeRef, new: &dyn Fn(&ThingId) -> bool, holds: &Holds) -> SesResult<()> {
        let (saved, now) = self.now(p, project)?;
        let mut drawn: BTreeMap<NodeRef, Vec<ThingId>> = BTreeMap::new();
        for f in holds.iter().flat_map(|(f, on)| on.iter().chain([f])) {
            if !drawn.contains_key(f) {
                let things = self.drawn_from(*f)?.into_iter().map(|n| ThingId::new(n.to_string())).filter(|t| now.sub.get(t).is_some());
                drawn.insert(*f, things.collect());
            }
        }
        let is = |t: &ThingId, w: &str| now.sub.get(t).is_some_and(|t| t.kind.as_str().contains(w));
        let (mut model, mut flows) = (saved.model.clone(), saved.flows.clone());
        for (f, on) in holds {
            let under: Vec<&ThingId> = on.iter().flat_map(|h| &drawn[h]).collect();
            // A post hands its load to the pad it stands on (ADR 0164).
            for post in drawn[f].iter().filter(|t| is(t, "column")) {
                let Some(pad) = under.iter().find(|u| is(u, "footing")).filter(|_| !flows.iter().any(|x| x.from.thing == *post)) else { continue };
                flows.push(Flow { quantity: Quantity::new("force"), from: Port::new(post.clone(), "base"), to: vec![Port::new((*pad).clone(), "in")], share: Share::Each });
                if !new(post)
                    && let (Some(t), Some(me), Some(b)) = (model.things.iter_mut().find(|t| t.id == *post), now.boxed(post), now.boxed(pad))
                    && !t.rels.iter().any(|r| r.meaning == Meaning::BearsOn && r.to == **pad)
                {
                    t.rels.push(bears_on(pad, "top", me.0[2] - b.1[2]));
                }
            }
            for id in drawn[f].iter().filter(|t| new(t)) {
                let (Some(t), Some(me)) = (model.things.iter_mut().find(|t| t.id == *id), now.boxed(id)) else { continue };
                if is(id, "beam") {
                    // It is on what it touches; of walls, those the set says.
                    let keep = |r: &Constraint| r.meaning != Meaning::BearsOn || !is(&r.to, "wall") || under.contains(&&r.to);
                    if t.rels.iter().any(|r| r.meaning == Meaning::BearsOn && keep(r)) {
                        t.rels.retain(keep);
                    }
                    continue;
                }
                let wall = is(id, "wall");
                if !wall && !t.props.contains_key(FROM) {
                    continue;
                }
                for &u in &under {
                    let Some(b) = now.boxed(u).filter(|b| (0..2).all(|k| overlap(&me, b, k) > -18.0)) else { continue };
                    if (is(u, "wall") || is(u, "footing") || !wall && (is(u, "beam") || is(u, "roof"))) && !t.rels.iter().any(|r| r.meaning == Meaning::BearsOn && r.to == *u) {
                        t.rels.push(bears_on(u, "top", me.0[2] - b.1[2]));
                    }
                }
            }
        }
        self.system().save(p, project, saved.revision, saved.root.as_ref(), &model, &flows)?;
        Ok(())
    }

    /// Say where `made` came from and link it to its find.
    fn mark_proposed(&self, p: &Principal, stage: &Stage<'_>, x: &Placed, saved: &ses_system_store::Saved, mut model: Model, made: &[ThingId]) -> SesResult<()> {
        for t in model.things.iter_mut().filter(|t| made.contains(&t.id)) {
            t.props.insert(PROPOSED.into(), status_word(x.status).into());
            t.props.insert(FROM.into(), format!("{} {}", stage.set, x.key));
        }
        let links: Vec<Op> = made.iter().filter_map(|t| t.as_str().parse().ok()).map(|n| Op::Link(drawn_edge(x, n))).collect();
        self.system().save_then(p, stage.project, saved.revision, saved.root.as_ref(), &model, &saved.flows, move |_| Ok(links))?;
        Ok(())
    }

    fn put_opening(&self, p: &Principal, stage: &Stage<'_>, x: &Placed) -> SesResult<usize> {
        let What::Opening { wall, mid, width, height, head } = &x.what else { return Ok(0) };
        let (saved, now) = self.now(p, stage.project)?;
        let host = self
            .drawn_from(*wall)?
            .into_iter()
            .map(|n| ThingId::new(n.to_string()))
            .find(|t| now.sub.get(t).is_some())
            .ok_or_else(|| SesError::Invalid("its wall is not drawn".into()))?;
        let i = now.sub.index(&host).ok_or_else(|| SesError::Invalid("its wall is not drawn".into()))?;
        let at = [0, 1].map(|k| ((mid[k] * 12.0 + stage.shift_in[k]) * Q_PER_IN as f64).round() as i64);
        let along = Length::from_quanta(now.solved.poses[i].local([at[0], at[1], now.solved.poses[i].pos[2]])[0]);
        let [long, _, tall] = now.sub.things[i].body.sizes();
        let sixteenth = |ft: f64| Length::from_in_f64((ft * 12.0 * 16.0).round() / 16.0);
        let (wide, high) = (sixteenth(*width), sixteenth(*height));
        let left = openings::settle(along, wide, long, Length::inches(PACK_IN));
        if let Some(why) = openings::clash([left, left + wide], long, &openings::in_wall(&now.sub, &host)) {
            return Err(SesError::Invalid(why));
        }
        // No taller than the wall leaves room for a header over it.
        let head = sixteenth(*head).min(tall - Length::inches(6));
        let sill = if x.kind.starts_with("filler/window") { (head - high).max(Length::ZERO) } else { Length::ZERO };
        let proto = self.own(stage.project, self.opening_proto(stage.project, &x.kind, wide)?.as_str())?;
        let (rev, id) = protos::draw_opening(&self.system(), self.graph.as_ref(), p, stage.project, saved.revision, &proto, &host, left)?;
        let set = [("width", wide), ("height", head - sill), ("sill", sill)].map(|(k, v)| (k.to_string(), Some(ses_units::exact(v))));
        protos::set_values_and_fit(&self.system(), self.graph.as_ref(), p, stage.project, rev, &id, &set)?;
        let saved = self.system().load(p, stage.project)?;
        let mut model = saved.model.clone();
        if let Some(t) = model.things.iter_mut().find(|t| t.id == id) {
            // Its prototype's name says a size this one may not have.
            let word = t.name.split(',').next().unwrap_or_default().to_string();
            t.name = format!("{word} {}", x.key);
        }
        openings::note(&mut model);
        self.mark_proposed(p, stage, x, &saved, model, &[id])?;
        Ok(1)
    }

    /// The opening in the library of `kind`, nearest in width.
    fn opening_proto(&self, project: NodeRef, kind: &str, wide: Length) -> SesResult<ProtoRef> {
        let all = self.protos_of(project)?;
        let kinds = self.kind_library();
        let is = |want: &str| {
            all.protos
                .keys()
                .filter_map(|id| Some((id, all.resolve(id).ok()?)))
                .filter(|(_, r)| r.draw_by.as_deref() == Some(protos::OPENING) && kinds.is_a(&want.into(), &r.kind))
                .filter_map(|(id, r)| {
                    let w = ses_system::values_of(&r, &BTreeMap::new()).iter().find(|v| v.name == "width").and_then(|v| v.number())?;
                    Some((id.clone(), (w - wide.to_in_f64()).abs()))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(id, _)| id)
        };
        is(kind).or_else(|| is("void/opening")).ok_or_else(|| SesError::Invalid(format!("no prototype in the library is a {kind} put in a wall")))
    }

    /// A header read on the plans is the one its opening frames, so it is
    /// linked to that opening and nothing more is drawn.
    fn put_header(&self, x: &Placed, opening: NodeRef) -> SesResult<usize> {
        let Some(n) = self.drawn_from(opening)?.into_iter().next() else {
            return Err(SesError::Invalid("the opening it is over is not drawn".into()));
        };
        self.graph.apply(vec![Op::Link(drawn_edge(x, n))])?;
        Ok(0)
    }
}

fn drawn_edge(x: &Placed, thing: NodeRef) -> NewEdge {
    NewEdge::new(DRAWN, vec![Endpoint::new("find", x.find), Endpoint::new("thing", thing)]).attr("kind", x.kind.clone()).attr(AS, signature(x))
}

/// What a find says of the member, bay or opening to draw (ADR 0190).
pub(super) fn signature(x: &Placed) -> String {
    let at = |p: &[f64]| p.iter().map(|v| format!("{v:.2}")).collect::<Vec<_>>().join(",");
    let what = match &x.what {
        What::Beam { a, b } => format!("beam {}", at(&[a[0], a[1], b[0], b[1]])),
        What::Post { at: p } => format!("post {}", at(p)),
        What::Opening { wall, mid, width, height, head } => format!("in {wall} {}", at(&[mid[0], mid[1], *width, *height, *head])),
        What::Header { opening } => format!("over {opening}"),
        What::Box { at: r, z, up } => format!("box {} {} {up}", at(r), at(z)),
        What::Filled(f) => format!("{} {} {} {:?}", f.proto, at(&f.at), if f.run_x { "x" } else { "y" }, f.values),
        What::Bay { at: r, roof, span_x } => format!("bay {} {roof} {span_x:?}", at(r)),
    };
    format!("{}|{}|{}|{what}", x.kind, x.mark.as_deref().unwrap_or(""), x.bears.map_or(String::new(), |b| at(&[b])))
}

/// Where a post stands in the wall under the end of beam `id`, the post
/// takes that end: counted on both, each would be given half of it.
fn posts_before_walls(now: &Now, model: &mut Model, id: &ThingId) {
    let Some(t) = model.get(id) else { return };
    let on: Vec<ThingId> = t.rels.iter().filter(|r| r.meaning == Meaning::BearsOn).map(|r| r.to.clone()).collect();
    let is = |t: &ThingId, w: &str| now.sub.get(t).is_some_and(|t| t.kind.as_str().contains(w));
    let posts: Vec<Box3> = on.iter().filter(|t| is(t, "column")).filter_map(|t| now.boxed(t)).collect();
    let gone: BTreeSet<ThingId> = on
        .iter()
        .filter(|t| is(t, "wall"))
        .filter(|t| now.boxed(t).is_some_and(|w| posts.iter().any(|q| (0..2).all(|k| overlap(q, &w, k) > 0.0))))
        .cloned()
        .collect();
    if let Some(t) = model.things.iter_mut().find(|t| t.id == *id) {
        t.rels.retain(|r| !gone.contains(&r.to));
    }
}
