//! A drawing set proposed into the drawn model (ADR 0096): levels for its
//! storeys, a thing from the nearest prototype for each find nobody
//! rejected, each marked with where it came from and whether a person
//! has checked it. One edit: undo takes all of it back.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{Endpoint, NewEdge, NodeRef, Op, Principal, SesError, SesResult};
use ses_system::{Constraint, KindRef, Model, ThingId};
use ses_system_store::protos::{self, Gesture};
use ses_units::Length;

use super::DraftService;
use crate::drawn::{self, LEVEL};
use crate::dto::{DrawnDto, MoveSheetRequest, NewLevel, ProposeRequest, SheetDto};
use crate::kinds;
use crate::scan::model::{HEADER, SAID, Said};
use crate::scan::place::{self, Placed, What, over_opening};
use crate::scan::propose::{self, Candidate};
use crate::scan::{FindPick, Status};

/// A find (role `find`) proposed as a drawn thing (role `thing`).
pub const DRAWN: &str = "scan.drawn";

/// Props a proposed thing carries.
pub const PROPOSED: &str = "proposed";
pub const FROM: &str = "proposed.from";
/// A level's prop: `scan|view,view|shift_x,shift_y` (inches): the drawing
/// set's lines under it.
pub const UNDERLAY: &str = "underlay";

/// On the edge from a find to its thing: what the find said as it was drawn.
pub const AS: &str = "as";

/// Before what a person typed of a wall, in its signature.
const TYPED: &str = "|typed ";

struct DrawnAs {
    /// `None` for what was drawn before this was kept.
    sign: Option<String>,
    kind: String,
}

impl DrawnAs {
    /// Whether the find says something else now than when it was drawn.
    fn changed(&self, pick: Option<&FindPick>, kind: &str, now: Option<&String>) -> bool {
        // A header is its opening's, and is drawn by it.
        if over_opening(kind) {
            return false;
        }
        match (&self.sign, now) {
            // One drawn before typed values were kept says nothing of them.
            (Some(was), Some(now)) => match was.contains(TYPED) {
                true => was != now,
                false => Some(was.as_str()) != now.split(TYPED).next(),
            },
            // Not known: what a person did to it is what may not be drawn.
            (None, Some(_)) => kind != self.kind || pick.is_some_and(|p| p.moved.is_some() || p.value("pieces").is_some()),
            (_, None) => kind != self.kind,
        }
    }
}

/// What finds that are drawn again were part of.
#[derive(Default)]
struct Again {
    /// A thing that stays, the find it was linked to, and how.
    rels: Vec<(ThingId, NodeRef, Constraint)>,
    /// Find, edge kind, the group's role, the group.
    groups: Vec<(NodeRef, &'static str, &'static str, NodeRef)>,
    /// The kind it was read as and the prototype it was drawn with.
    protos: BTreeMap<NodeRef, (String, String)>,
}

/// What each find says of the thing to draw, in the set's own frame, so it
/// is the same until a person (or a better reading) changes it.
fn signatures(plan: &propose::Plan, placed: &[Placed]) -> BTreeMap<NodeRef, String> {
    let walls = plan.wanted.iter().map(|w| {
        let at: Vec<String> = w.points_ft.iter().map(|p| format!("{:.2},{:.2}", p[0], p[1])).collect();
        (w.find, format!("{}|{:.1}|{}{TYPED}{}", w.kind, w.thick_in.unwrap_or(0.0), at.join(" "), w.values.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(" ")))
    });
    walls.chain(placed.iter().map(|x| (x.find, super::members3d::signature(x)))).collect()
}

/// A set already hung in the model stays where it hangs, whatever was added
/// or taken off its edges since: new things go by the same shift.
fn keep_shift(plan: &mut propose::Plan, model: &Model, scan: NodeRef) {
    let had = model.things.iter().find_map(|t| {
        let mut parts = t.props.get(UNDERLAY)?.split('|');
        if parts.next()? != scan.to_string() {
            return None;
        }
        let at: Vec<f64> = parts.nth(1)?.split(',').filter_map(|v| v.parse().ok()).collect();
        <[f64; 2]>::try_from(at).ok()
    });
    let Some(had) = had else { return };
    let by = [had[0] - plan.shift_in[0], had[1] - plan.shift_in[1]];
    for q in plan.wanted.iter_mut().flat_map(|w| &mut w.points_in) {
        for k in 0..2 {
            q[k] = ((q[k] + by[k]) * 16.0).round() / 16.0;
        }
    }
    plan.shift_in = had;
}

/// Where the things drawn as plain boxes are, by storey.
fn boxes_on(placed: &[Placed]) -> BTreeMap<u32, [f64; 4]> {
    let mut out: BTreeMap<u32, [f64; 4]> = BTreeMap::new();
    for x in placed.iter().filter(|x| x.status != Status::Rejected) {
        let at = match &x.what {
            What::Box { at, .. } => *at,
            What::Filled(f) => f.at,
            _ => continue,
        };
        out.entry(x.storey).and_modify(|b| *b = [b[0].min(at[0]), b[1].min(at[1]), b[2].max(at[2]), b[3].max(at[3])]).or_insert(at);
    }
    out
}

fn bad(m: impl Into<String>) -> SesError {
    SesError::Invalid(m.into())
}

impl DraftService {
    /// What the library can make a find into.
    fn candidates(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<Candidate>> {
        let all = self.protos_of(project)?;
        // A thickness may be a formula (`= core + 2 * foam`): worked out.
        let thickness = |id: &str| -> Option<f64> {
            let r = all.resolve(&ses_system::ProtoRef::new(id)).ok()?;
            ses_system::values_of(&r, &BTreeMap::new())
                .into_iter()
                .find(|v| v.name == "thickness")
                .and_then(|v| v.number())
        };
        Ok(self
            .project_protos(p, project)?
            .into_iter()
            .filter(|p| !p.connection && !p.draw_by.is_empty())
            .map(|p| Candidate {
                thickness_in: thickness(&p.id),
                variation: p.from.is_some(),
                proto: p.id,
                kind: p.kind,
                draw_by: p.draw_by,
            })
            .collect())
    }

    /// Propose drawing set `body.scan` into the project's drawn model.
    /// Finds already proposed keep their thing (and a person's edits to
    /// it); a find rejected since takes its thing out; the rest are drawn.
    pub fn propose_scan(
        &self,
        p: &Principal,
        project: NodeRef,
        body: ProposeRequest,
    ) -> SesResult<DrawnDto> {
        let scan = body.scan;
        if self.scan_project(scan)? != project {
            return Err(bad("That drawing set is not in this project"));
        }
        let mut notes: Vec<String> = Vec::new();
        let mut out = self.journaled(p, project, || {
            self.edit_access(p, project)?;
            let dto = self.scan_dto(scan, true)?;
            let review = self.review_of(scan)?.review;
            let picks: BTreeMap<NodeRef, FindPick> = review.finds.iter().map(|f| (f.id, f.clone())).collect();
            let lib = self.kind_library();
            let is_a = |k: &str, a: &str| lib.is_a(&KindRef::new(k), &KindRef::new(a));
            let model = self.proto_learner()?;
            let group = self.profile_of(scan)?.map(|p| p.to_string());
            let learnt = |kind: &str, thick: Option<f64>, guess: &str| -> Option<String> {
                let s = model.suggest(&case(String::new(), group.clone(), kind, thick, guess));
                (!s.agrees && s.sure >= LEARNT_SURE && s.lessons > 0).then_some(s.label)
            };
            // Members, framing and openings go where the set's own builder
            // puts them, after the walls they stand on (ADR 0183).
            let mut read = dto.views.clone();
            crate::scan::settle(&mut read, &review);
            let place::Set { mut placed, holds, told } = place::placed(&read, &review, &dto.facts);
            let theirs: std::collections::BTreeSet<NodeRef> = placed.iter().map(|x| x.find).collect();
            let mut rest = dto.views.clone();
            rest.iter_mut().for_each(|v| v.finds.retain(|f| !theirs.contains(&f.id)));
            let mut plan = propose::plan(&rest, &picks, &dto.facts.floors(), &self.candidates(p, project)?, &is_a, &learnt, &boxes_on(&placed));
            notes.extend(plan.notes.iter().cloned());
            let graph = self.graph.as_ref();
            let mut revision = body.revision;
            // What was proposed before: rejected since, or checked since.
            let saved = self.system().load(p, project)?;
            if saved.revision != revision {
                return Err(SesError::Conflict(format!("The model changed since you opened it (revision {} is newer than {revision}). Reload.", saved.revision)));
            }
            let before = saved.model.clone();
            let mut model = saved.model.clone();
            keep_shift(&mut plan, &model, scan);
            let mut gone: Vec<ThingId> = Vec::new();
            let mut kept: BTreeMap<NodeRef, ThingId> = BTreeMap::new();
            // A find put right on its sheet since it was drawn is drawn
            // again, so the model follows the check (ADR 0190).
            let said = signatures(&plan, &placed);
            let mut corrected: Vec<(NodeRef, ThingId)> = Vec::new();
            let mut held: Vec<String> = Vec::new();
            for v in &dto.views {
                for f in &v.finds {
                    let kind = picks.get(&f.id).map(|x| x.kind.as_str()).filter(|k| !k.is_empty()).unwrap_or(&f.proposed);
                    for (node, drawn_as) in self.drawn_as(f.id)? {
                        let id = ThingId::new(node.to_string());
                        let Some(t) = model.things.iter_mut().find(|t| t.id == id) else { continue };
                        // A header is its opening's: the opening's own find
                        // says whether that is there.
                        if over_opening(kind) && drawn::openings::rough(t).is_some() {
                            continue;
                        }
                        let status = picks.get(&f.id).map(|x| x.status).unwrap_or(Status::Unchecked);
                        if status == Status::Rejected {
                            gone.push(id);
                        } else {
                            t.props.insert(PROPOSED.into(), status_word(status).into());
                            kept.insert(f.id, id.clone());
                            if drawn_as.changed(picks.get(&f.id), kind, said.get(&f.id)) {
                                match self.verified_there(&model, &id)? {
                                    true => held.push(f.key.clone()),
                                    false => corrected.push((f.id, id)),
                                }
                            }
                        }
                    }
                }
            }
            let rejected = gone.len();
            gone.extend(corrected.iter().map(|c| c.1.clone()));
            let mut again = Again::default();
            if !gone.is_empty() {
                for g in gone.clone() {
                    if let Ok(n) = g.as_str().parse::<NodeRef>() {
                        for j in protos::connections_at(graph, n)? {
                            gone.push(ThingId::new(j.conn.to_string()));
                        }
                    }
                }
                // What is in a wall goes with it.
                gone.extend(model.things.iter().filter(|t| t.parent.as_ref().is_some_and(|w| gone.contains(w))).map(|t| t.id.clone()).collect::<Vec<_>>());
                // An opening of a wall that is drawn again is too.
                let with: Vec<(NodeRef, ThingId)> = kept.iter().filter(|(_, id)| gone.contains(id)).map(|(f, id)| (*f, id.clone())).collect();
                kept.retain(|_, id| !gone.contains(id));
                again = self.again(&model, &with, &gone)?;
                model.things.retain(|t| !gone.contains(&t.id));
                for t in &mut model.things {
                    t.rels.retain(|r| !gone.contains(&r.to));
                }
                if rejected > 0 {
                    notes.push(format!("Took out {rejected} things whose finds were rejected."));
                }
                if !corrected.is_empty() {
                    notes.push(format!("Drew {} again as corrected on the sheet.", corrected.len()));
                }
            }
            if !held.is_empty() {
                notes.push(format!("Corrected on the sheet but verified in the model, so left as drawn: {}. Take the verification back to have them follow.", held.join(", ")));
            }
            revision = self.system().save(p, project, revision, saved.root.as_ref(), &model, &saved.flows)?.revision;
            // Levels: one per storey, matched by elevation, else added.
            let mut level_of: BTreeMap<u32, ThingId> = BTreeMap::new();
            let size_ft = |v: f64| ((v / 12.0).ceil() as i64).max(10);
            for l in &plan.levels {
                let saved = self.system().load(p, project)?;
                let existing = Self::model_id(&saved).and_then(|m| {
                    let sub = drawn::sub_model(&saved.model, &m);
                    sub.things
                        .iter()
                        .find(|t| t.kind.as_str() == LEVEL && (drawn::elevation_of(t).to_in_f64() - l.elevation_in).abs() < 0.5)
                        .map(|t| t.id.clone())
                });
                let id = match existing {
                    Some(id) => id,
                    None => {
                        let d = self.add_level_sized(
                            p,
                            project,
                            NewLevel { revision, name: l.name.clone(), elevation_in: l.elevation_in },
                            Length::feet(size_ft(plan.extent_in[0])),
                            Length::feet(size_ft(plan.extent_in[1])),
                        )?;
                        revision = d.revision;
                        let lv = d.levels.iter().find(|x| x.name == l.name && (x.elevation_in - l.elevation_in).abs() < 0.5).ok_or_else(|| bad("The new level was not saved"))?;
                        ThingId::new(lv.id.clone())
                    }
                };
                level_of.insert(l.storey, id.clone());
                // The plan's lines lie under the level in 3D (ADR 0096).
                let saved = self.system().load(p, project)?;
                let mut model = saved.model.clone();
                if let Some(t) = model.things.iter_mut().find(|t| t.id == id) {
                    let views: Vec<String> = l.views.iter().map(|v| v.to_string()).collect();
                    t.props.insert(UNDERLAY.into(), format!("{scan}|{}|{},{}", views.join(","), plan.shift_in[0], plan.shift_in[1]));
                    revision = self.system().save(p, project, revision, saved.root.as_ref(), &model, &saved.flows)?.revision;
                }
            }
            // The finds not drawn yet.
            let mut drawn_n = 0;
            for w in plan.wanted.iter().filter(|w| !kept.contains_key(&w.find)) {
                // Its type, where a person had changed it.
                let typed = again.protos.get(&w.find).filter(|(k, _)| *k == w.kind).map(|(_, p)| p.as_str());
                let Some(level) = level_of.get(&w.storey) else { continue };
                let saved = self.system().load(p, project)?;
                let parent = saved.model.get(level).and_then(|t| t.parent.clone());
                let pts: Vec<[Length; 2]> = w.points_in.iter().map(|[x, y]| [Length::from_in_f64(*x), Length::from_in_f64(*y)]).collect();
                let gesture = if w.outline { Gesture::Outline(pts) } else { Gesture::Path(pts) };
                let proto = self.own(project, typed.unwrap_or(w.proto.as_str()))?;
                let (rev, made) = match protos::draw(&self.system(), graph, p, project, revision, &proto, level, "top", parent, &gesture) {
                    Ok(x) => x,
                    Err(SesError::Invalid(why)) => {
                        notes.push(format!("{} not drawn: {why}", w.key));
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                revision = rev;
                // What its assembly works out for itself is not typed over.
                let set: Vec<(String, Option<String>)> = if w.values.is_empty() {
                    Vec::new()
                } else {
                    let r = protos::load_protos(graph)?.resolve(&proto).map_err(bad)?;
                    let takes = |k: &str| r.param(k).is_some_and(|x| !x.item.text.trim_start().starts_with('='));
                    w.values.iter().filter(|(k, _)| takes(k)).map(|(k, v)| (k.clone(), Some(v.clone()))).collect()
                };
                for t in made.iter().filter(|_| !set.is_empty()) {
                    revision = protos::set_values_and_fit(&self.system(), graph, p, project, revision, t, &set)?;
                }
                for t in &made {
                    if let Some(r) = protos::play_own_role(&self.system(), graph, p, project, revision, t, &proto)? {
                        revision = r;
                    }
                }
                // Mark it, and link it to its find.
                let saved = self.system().load(p, project)?;
                let mut model = saved.model.clone();
                for t in model.things.iter_mut().filter(|t| made.contains(&t.id)) {
                    t.props.insert(PROPOSED.into(), status_word(w.status).into());
                    t.props.insert(FROM.into(), format!("{} {}", dto.summary.name, w.key));
                }
                let links: Vec<Op> = made
                    .iter()
                    .filter_map(|t| t.as_str().parse::<NodeRef>().ok())
                    .map(|n| {
                        let mut e = NewEdge::new(DRAWN, vec![Endpoint::new("find", w.find), Endpoint::new("thing", n)])
                            .attr("kind", w.kind.clone())
                            .attr("guess", w.guess.clone())
                            .attr(AS, said.get(&w.find).cloned().unwrap_or_default());
                        if let Some(t) = w.thick_in {
                            e = e.attr("thick_in", format!("{t}"));
                        }
                        Op::Link(e)
                    })
                    .collect();
                revision = self
                    .system()
                    .save_then(p, project, revision, saved.root.as_ref(), &model, &saved.flows, move |_| Ok(links))?
                    .revision;
                drawn_n += made.len();
            }
            placed.retain(|x| x.status != Status::Rejected);
            let stage = super::members3d::Stage { project, set: &dto.summary.name, levels: &level_of, shift_in: plan.shift_in };
            drawn_n += self.draw_placed(p, &stage, &placed, &mut notes)?;
            self.link_holds(p, project, &|t| before.get(t).is_none(), &holds)?;
            self.join_again(p, project, &again)?;
            self.tell(p, project, &told)?;
            notes.insert(0, format!("Proposed {drawn_n} new things on {} levels from \"{}\"; {} were there already.", plan.levels.len(), dto.summary.name, kept.len()));
            let saved = self.system().load(p, project)?;
            self.drawn_of(project, &saved)
        })?;
        // The copy an earlier version built beside the model joins it. This
        // moves calculations, so undo starts again from here.
        let joined = self.bring_in(p, project, scan)?;
        if !joined.is_empty() {
            self.journals.lock().expect("journal lock").remove(&(project, p.person));
            let saved = self.system().load(p, project)?;
            out = self.drawn_of(project, &saved)?;
            notes.extend(joined);
        }
        out.notes.splice(0..0, notes);
        Ok(out)
    }

    /// Keep on each thing what the set says of it, for the sheets that are
    /// drawn from the model (ADR 0192). A header's is on its opening.
    fn tell(&self, p: &Principal, project: NodeRef, told: &BTreeMap<NodeRef, Vec<(Said, [f64; 4])>>) -> SesResult<()> {
        let saved = self.system().load(p, project)?;
        let mut model = saved.model.clone();
        let mut say: BTreeMap<(ThingId, &str), String> = BTreeMap::new();
        for (find, all) in told {
            let things: Vec<ThingId> = self.drawn_from(*find)?.into_iter().map(|n| ThingId::new(n.to_string())).filter(|t| model.get(t).is_some()).collect();
            let mut left: Vec<&Said> = all.iter().map(|x| &x.0).collect();
            for id in things {
                let t = model.get(&id).expect("only what is there");
                // The pieces of a split bay are told apart by the letter on
                // their names.
                let last = |n: &str| n.rsplit(' ').next().unwrap_or_default().to_string();
                let k = left.iter().position(|s| last(&s.name) == last(&t.name)).unwrap_or(0);
                if left.is_empty() {
                    continue;
                }
                let s = if left.len() > 1 { left.remove(k) } else { left[0] };
                let at = if over_opening(&s.kind) { HEADER } else { SAID };
                say.insert((id, at), serde_json::to_string(s).map_err(|e| SesError::Internal(e.to_string()))?);
            }
        }
        let mut new = false;
        // A header taken off the plan since is no longer over its opening.
        let ids: BTreeSet<&ThingId> = say.keys().map(|k| &k.0).collect();
        for t in model.things.iter_mut().filter(|t| ids.contains(&t.id) && !say.contains_key(&(t.id.clone(), HEADER))) {
            new |= t.props.remove(HEADER).is_some();
        }
        for ((id, at), text) in say {
            let t = model.things.iter_mut().find(|t| t.id == id).expect("only what is there");
            if t.props.get(at) != Some(&text) {
                t.props.insert(at.into(), text);
                new = true;
            }
        }
        if new {
            self.system().save(p, project, saved.revision, saved.root.as_ref(), &model, &saved.flows)?;
        }
        Ok(())
    }

    /// The things find `find` is drawn as, and what it said when it was.
    fn drawn_as(&self, find: NodeRef) -> SesResult<Vec<(NodeRef, DrawnAs)>> {
        Ok(self
            .graph
            .edges_at(&find, Some(DRAWN))?
            .into_iter()
            .filter(|e| e.role("find") == Some(find))
            .filter_map(|e| Some((e.role("thing")?, DrawnAs { sign: e.attr(AS).map(String::from), kind: e.attr("kind").unwrap_or_default().into() })))
            .collect())
    }

    /// Whether `id`, or something in it, is verified.
    fn verified_there(&self, model: &Model, id: &ThingId) -> SesResult<bool> {
        for t in model.things.iter().filter(|t| t.id == *id || t.parent.as_ref() == Some(id)) {
            if let Ok(n) = t.id.as_str().parse::<NodeRef>() && self.mark_of(n)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// What `with` were in and what stood on them, before they go.
    fn again(&self, model: &Model, with: &[(NodeRef, ThingId)], gone: &[ThingId]) -> SesResult<Again> {
        let mut out = Again::default();
        let find_of = |id: &ThingId| with.iter().find(|w| w.1 == *id).map(|w| w.0);
        for t in model.things.iter().filter(|t| !gone.contains(&t.id)) {
            out.rels.extend(t.rels.iter().filter_map(|r| Some((t.id.clone(), find_of(&r.to)?, r.clone()))));
        }
        for (find, id) in with {
            let Ok(node) = id.as_str().parse::<NodeRef>() else { continue };
            for (kind, group) in [(kinds::IN_SYSTEM, "system"), (kinds::IN_ASSEMBLY, "assembly")] {
                for e in self.graph.edges_at(&node, Some(kind))? {
                    if let (true, Some(g)) = (e.role("thing") == Some(node), e.role(group)) {
                        out.groups.push((*find, kind, group, g));
                    }
                }
            }
            if let (Some(made), Some((_, was))) = (protos::made_from(self.graph.as_ref(), node)?, self.drawn_as(*find)?.into_iter().find(|d| d.0 == node)) {
                out.protos.insert(*find, (was.kind, made.proto.as_str().to_string()));
            }
        }
        Ok(out)
    }

    /// Put what was drawn again back where it was: in its systems and its
    /// assembly, and under what stood on it.
    fn join_again(&self, p: &Principal, project: NodeRef, again: &Again) -> SesResult<()> {
        if again.rels.is_empty() && again.groups.is_empty() {
            return Ok(());
        }
        let saved = self.system().load(p, project)?;
        let mut model = saved.model.clone();
        let now = |find: NodeRef| -> SesResult<Option<ThingId>> {
            Ok(self.drawn_from(find)?.into_iter().map(|n| ThingId::new(n.to_string())).find(|t| saved.model.get(t).is_some()))
        };
        for (t, find, rel) in &again.rels {
            let (Some(to), Some(t)) = (now(*find)?, model.things.iter_mut().find(|x| x.id == *t)) else { continue };
            if !t.rels.iter().any(|r| r.meaning == rel.meaning && r.to == to) {
                t.rels.push(Constraint { to, ..rel.clone() });
            }
        }
        let mut ops = Vec::new();
        for (find, kind, role, group) in &again.groups {
            if let Some(n) = now(*find)?.and_then(|t| t.as_str().parse::<NodeRef>().ok()) {
                let there = self.graph.edges_at(&n, Some(kind))?.iter().any(|e| e.role(role) == Some(*group));
                if !there {
                    ops.push(Op::Link(NewEdge::new(*kind, vec![Endpoint::new("thing", n), Endpoint::new(*role, *group)])));
                }
            }
        }
        self.system().save_then(p, project, saved.revision, saved.root.as_ref(), &model, &saved.flows, move |_| Ok(ops))?;
        Ok(())
    }

    /// Say a proposed thing is right (it stays, no longer proposed) or not
    /// there (it goes); the find in its drawing set says the same, so the
    /// review and the model agree.
    pub fn check_proposed(
        &self,
        p: &Principal,
        project: NodeRef,
        thing: &str,
        right: bool,
        revision: u64,
    ) -> SesResult<DrawnDto> {
        self.journaled(p, project, || self.check_proposed_now(p, project, thing, right, revision))
    }

    pub(super) fn check_proposed_now(&self, p: &Principal, project: NodeRef, thing: &str, right: bool, revision: u64) -> SesResult<DrawnDto> {
        {
            self.edit_access(p, project)?;
            let node: NodeRef = thing
                .parse()
                .map_err(|_| bad(format!("{thing} is not a drawn thing")))?;
            let finds: Vec<NodeRef> = self
                .graph
                .edges_at(&node, Some(DRAWN))?
                .into_iter()
                .filter(|e| e.role("thing") == Some(node))
                .filter_map(|e| e.role("find"))
                .collect();
            for f in &finds {
                let scan = self.scan_of_find(*f)?;
                let mut review = self.review_of(scan)?.review;
                let status = if right {
                    Status::Confirmed
                } else {
                    Status::Rejected
                };
                match review.finds.iter_mut().find(|x| x.id == *f) {
                    Some(x) => x.status = status,
                    None => {
                        let kind = self
                            .scan_dto(scan, true)?
                            .views
                            .iter()
                            .flat_map(|v| &v.finds)
                            .find(|x| x.id == *f)
                            .map(|x| x.proposed.clone())
                            .unwrap_or_default();
                        review.finds.push(FindPick::new(*f, status, kind));
                    }
                }
                self.save_review(p, scan, None, review)?;
            }
            if right {
                let saved = self.system().load(p, project)?;
                if saved.revision != revision {
                    return Err(SesError::Conflict(
                        "The model changed since you opened it. Reload.".into(),
                    ));
                }
                let mut model = saved.model.clone();
                let t = model
                    .things
                    .iter_mut()
                    .find(|t| t.id.as_str() == thing)
                    .ok_or_else(|| bad(format!("{thing} is not in this project")))?;
                t.props
                    .insert(PROPOSED.into(), status_word(Status::Confirmed).into());
                let done = self.system().save(
                    p,
                    project,
                    revision,
                    saved.root.as_ref(),
                    &model,
                    &saved.flows,
                )?;
                self.drawn_of(project, &done)
            } else {
                self.delete_thing_now(p, project, thing, revision)
            }
        }
    }
}

impl DraftService {
    /// The lines of the plans each level was proposed from, laid on the
    /// level's top: `[ax, ay, az, bx, by, bz]` inches in the model's frame.
    pub fn drawn_underlay(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<[f64; 6]>> {
        Ok(self
            .drawn_sheets(p, project)?
            .into_iter()
            .flat_map(|s| s.lines)
            .collect())
    }

    /// The drawing sets' sheets hung in the model (ADR 0103), placed by
    /// how they relate, never by sheet coordinates: each plan lies on the
    /// level it was proposed on (plans of one set already line up, walls
    /// over walls); each elevation stands hinged on the edge of the
    /// lowest plan that faces its way, its floor on that plan, its
    /// heights from the set's level marks. A person's nudges
    /// (`sheet.<id>` = along, up / x, y inches) move a sheet relative to
    /// where it is hung.
    pub fn drawn_sheets(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<SheetDto>> {
        self.access(p, project)?;
        let saved = self.system().load(p, project)?;
        let Some(m) = Self::model_id(&saved) else {
            return Ok(Vec::new());
        };
        let sub = drawn::sub_model(&saved.model, &m);
        let solved = ses_system::solve(&sub, &self.kind_library());
        let q = ses_units::length::Q_PER_IN as f64;
        let mut out: Vec<SheetDto> = Vec::new();
        // Per set: the lowest level it lies on, with that plan's footprint.
        let mut lowest: BTreeMap<NodeRef, (f64, usize, [f64; 4])> = BTreeMap::new();
        for (i, t) in sub.things.iter().enumerate() {
            let (Some(u), Some(pose)) = (t.props.get(UNDERLAY), solved.poses.get(i)) else {
                continue;
            };
            let mut parts = u.split('|');
            let (Some(scan), Some(views), Some(shift)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let Ok(scan) = scan.parse::<NodeRef>() else {
                continue;
            };
            let shift: Vec<f64> = shift.split(',').filter_map(|v| v.parse().ok()).collect();
            if shift.len() != 2 {
                continue;
            }
            let want: Vec<&str> = views.split(',').collect();
            let Ok(dto) = self.scan_dto(scan, false) else {
                continue;
            };
            let top = drawn::level_thickness().quanta() as f64;
            let world = frame_of(pose, q);
            let mut foot = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            for v in dto
                .views
                .iter()
                .filter(|v| want.contains(&v.id.to_string().as_str()))
            {
                let id = format!("plan:{}", v.id);
                let nudge = nudge_of(t, &id);
                let mut lines = Vec::new();
                let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
                for ln in &v.lines {
                    let at = |x: f32, y: f32| {
                        let lx = (x as f64 + v.offset[0]) * 12.0 + shift[0] + nudge[0];
                        let ly = (y as f64 + v.offset[1]) * 12.0 + shift[1] + nudge[1];
                        (lx, ly)
                    };
                    let (a, c) = (at(ln[0], ln[1]), at(ln[2], ln[3]));
                    for (x, y) in [a, c] {
                        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
                    }
                    let (wa, wc) = (world([a.0, a.1, top / q]), world([c.0, c.1, top / q]));
                    lines.push([wa[0], wa[1], wa[2], wc[0], wc[1], wc[2]]);
                }
                if lines.is_empty() {
                    continue;
                }
                foot = [
                    foot[0].min(b[0]),
                    foot[1].min(b[1]),
                    foot[2].max(b[2]),
                    foot[3].max(b[3]),
                ];
                let corner = world([b[0], b[1], top / q]);
                let o = world([0.0, 0.0, 0.0]);
                let ux = world([1.0, 0.0, 0.0]);
                let vy = world([0.0, 1.0, 0.0]);
                out.push(SheetDto {
                    id,
                    level: t.id.as_str().to_string(),
                    title: format!("{} ({})", v.title, v.sheet),
                    kind: "plan".into(),
                    corner_in: corner,
                    zero_in: {
                        let z = [0, 1].map(|k| v.offset[k] * 12.0 + shift[k] + nudge[k]);
                        world([z[0], z[1], top / q])
                    },
                    u: [0, 1, 2].map(|k| ux[k] - o[k]),
                    v: [0, 1, 2].map(|k| vy[k] - o[k]),
                    size_in: [b[2] - b[0], b[3] - b[1]],
                    lines,
                });
            }
            let z = pose.pos[2] as f64;
            if foot[0] < foot[2] && lowest.get(&scan).is_none_or(|(lz, _, _)| z < *lz) {
                lowest.insert(scan, (z, i, foot));
            }
        }
        // Elevations, hinged on the lowest plan of their set.
        for (scan, (_, i, foot)) in lowest {
            let Ok(dto) = self.scan_dto(scan, false) else {
                continue;
            };
            let facts = &dto.facts;
            let t = &sub.things[i];
            let world = frame_of(&solved.poses[i], q);
            let floors: Vec<f64> = facts
                .levels
                .iter()
                .filter(|l| l.name.to_ascii_uppercase().contains("FLOOR"))
                .map(|l| l.elev_ft)
                .collect();
            let base = floors.iter().copied().fold(f64::MAX, f64::min);
            let base = if base.is_finite() {
                base
            } else {
                facts
                    .levels
                    .iter()
                    .map(|l| l.elev_ft)
                    .fold(f64::MAX, f64::min)
            };
            if !base.is_finite() {
                continue;
            }
            let mut faces: Vec<char> = facts.roofs.iter().map(|r| r.face).collect();
            faces.sort();
            faces.dedup();
            let th = (facts.north_deg as f64).to_radians();
            let north = (th.sin(), th.cos());
            for face in faces {
                let d = match face {
                    'N' => north,
                    'S' => (-north.0, -north.1),
                    'E' => (north.1, -north.0),
                    _ => (-north.1, north.0),
                };
                let id = format!("elevation:{scan}:{face}");
                let nudge = nudge_of(t, &id);
                // The footprint's edge that faces this way, and the
                // viewer's right along it.
                let edges = [
                    ((1.0, 0.0), [foot[2], foot[1]], [foot[2], foot[3]]),
                    ((-1.0, 0.0), [foot[0], foot[1]], [foot[0], foot[3]]),
                    ((0.0, 1.0), [foot[0], foot[3]], [foot[2], foot[3]]),
                    ((0.0, -1.0), [foot[0], foot[1]], [foot[2], foot[1]]),
                ];
                let (n, a, b) = edges
                    .iter()
                    .max_by(|x, y| {
                        (x.0.0 * d.0 + x.0.1 * d.1).total_cmp(&(y.0.0 * d.0 + y.0.1 * d.1))
                    })
                    .copied()
                    .unwrap();
                let right = (-n.1, n.0);
                let (left, len) = {
                    let da = a[0] * right.0 + a[1] * right.1;
                    let db = b[0] * right.0 + b[1] * right.1;
                    (
                        if da <= db { a } else { b },
                        ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt(),
                    )
                };
                let top = drawn::level_thickness().quanta() as f64 / q;
                // A point on the face: `f` across (0 = viewer's left), `elev` ft.
                let at = |f: f64, elev: f64| -> [f64; 3] {
                    let along = f * len + nudge[0];
                    world([
                        left[0] + right.0 * along,
                        left[1] + right.1 * along,
                        top + (elev - base) * 12.0 + nudge[1],
                    ])
                };
                let mut lines = Vec::new();
                let mut seg =
                    |a: [f64; 3], b: [f64; 3]| lines.push([a[0], a[1], a[2], b[0], b[1], b[2]]);
                let mut high = facts.levels.iter().map(|l| l.elev_ft).fold(base, f64::max);
                for r in facts.roofs.iter().filter(|r| r.face == face) {
                    high = high.max(r.high);
                    // A slope rising toward the face's middle (a gable's
                    // rake) unless it sits wholly past it.
                    let rises_right = (r.from + r.to) / 2.0 < 0.5;
                    let (lo, hi) = if rises_right {
                        (r.from, r.to)
                    } else {
                        (r.to, r.from)
                    };
                    seg(at(lo, r.low), at(hi, r.high));
                }
                for l in &facts.levels {
                    seg(at(0.0, l.elev_ft), at(1.0, l.elev_ft));
                }
                seg(at(0.0, base), at(0.0, high));
                seg(at(1.0, base), at(1.0, high));
                let corner = at(0.0, base);
                let ux = at(1.0, base);
                let up = at(0.0, base + 1.0 / 12.0);
                let unit = |p: [f64; 3]| {
                    let d = [p[0] - corner[0], p[1] - corner[1], p[2] - corner[2]];
                    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-9);
                    d.map(|x| x / l)
                };
                let name = match face {
                    'N' => "North",
                    'S' => "South",
                    'E' => "East",
                    _ => "West",
                };
                out.push(SheetDto {
                    id,
                    level: t.id.as_str().to_string(),
                    title: format!("{name} elevation ({})", dto.summary.name),
                    kind: "elevation".into(),
                    corner_in: corner,
                    zero_in: corner,
                    u: unit(ux),
                    v: unit(up),
                    size_in: [len, (high - base) * 12.0],
                    lines,
                });
            }
        }
        Ok(out)
    }

    /// Move a hung sheet relative to where it hangs: a plan by `dx`, `dy`
    /// on its level, an elevation along its edge and up (inches). Kept as
    /// a nudge on the level it hangs from, never as a position.
    pub fn move_sheet(
        &self,
        p: &Principal,
        project: NodeRef,
        body: MoveSheetRequest,
    ) -> SesResult<Vec<SheetDto>> {
        self.edit_access(p, project)?;
        let sheets = self.drawn_sheets(p, project)?;
        let sheet = sheets
            .iter()
            .find(|s| s.id == body.sheet)
            .ok_or_else(|| bad("No such sheet in the model"))?;
        let saved = self.system().load(p, project)?;
        if saved.revision != body.revision {
            return Err(SesError::Conflict(
                "The model changed since you opened it. Reload.".into(),
            ));
        }
        let mut model = saved.model.clone();
        let t = model
            .things
            .iter_mut()
            .find(|t| t.id.as_str() == sheet.level)
            .ok_or_else(|| bad("Its level is gone"))?;
        let key = format!("{SHEET}{}", body.sheet);
        let now = nudge_of(t, &body.sheet);
        let next = [now[0] + body.by_in[0], now[1] + body.by_in[1]];
        if !next.iter().all(|v| v.is_finite()) {
            return Err(bad("Move it by a number of inches"));
        }
        if next == [0.0, 0.0] {
            t.props.remove(&key);
        } else {
            t.props.insert(key, format!("{},{}", next[0], next[1]));
        }
        self.system().save(
            p,
            project,
            saved.revision,
            saved.root.as_ref(),
            &model,
            &saved.flows,
        )?;
        self.drawn_sheets(p, project)
    }
}

/// A level's prop holding a person's nudge to a sheet hung from it.
pub const SHEET: &str = "sheet.";

fn nudge_of(t: &ses_system::Thing, id: &str) -> [f64; 2] {
    t.props
        .get(&format!("{SHEET}{id}"))
        .and_then(|v| v.split_once(','))
        .and_then(|(a, b)| Some([a.parse().ok()?, b.parse().ok()?]))
        .unwrap_or([0.0, 0.0])
}

/// A thing's frame: a point in its own inches to the model's inches.
fn frame_of(pose: &ses_system::Pose, q: f64) -> impl Fn([f64; 3]) -> [f64; 3] + '_ {
    move |l: [f64; 3]| {
        let col = |k: usize| pose.rot[k].map(|v| v as f64);
        let (c0, c1, c2) = (col(0), col(1), col(2));
        [0, 1, 2]
            .map(|k| (pose.pos[k] as f64 + (c0[k] * l[0] + c1[k] * l[1] + c2[k] * l[2]) * q) / q)
    }
}

/// How sure the learner must be to make a find another prototype than
/// the nearest by thickness.
const LEARNT_SURE: f64 = 0.6;

/// A find as the prototype learner sees it.
fn case(
    id: String,
    group: Option<String>,
    kind: &str,
    thick: Option<f64>,
    guess: &str,
) -> ses_learn::Case {
    ses_learn::Case {
        id,
        name: String::new(),
        group,
        numbers: thick
            .map(|t| vec![("thickness, in".to_string(), t)])
            .unwrap_or_default(),
        words: vec![format!("kind {kind}")],
        guess: guess.to_string(),
        guess_sure: 0.6,
        links: Vec::new(),
    }
}

impl DraftService {
    /// What prototype people made finds into (ADR 0096): every find a
    /// person checked whose drawn thing is still there is a lesson, its
    /// answer the prototype the thing is made from now.
    fn proto_learner(&self) -> SesResult<ses_learn::Model> {
        let graph = self.graph.as_ref();
        let mut lessons = Vec::new();
        for (s, _) in graph.list(ses_ports::spaces::SCAN)? {
            let Ok(review) = self.review_of(s) else {
                continue;
            };
            let group = self.profile_of(s)?.map(|p| p.to_string());
            for pick in review
                .review
                .finds
                .iter()
                .filter(|f| f.status == Status::Confirmed)
            {
                for e in graph
                    .edges_at(&pick.id, Some(DRAWN))?
                    .into_iter()
                    .filter(|e| e.role("find") == Some(pick.id))
                {
                    let Some(thing) = e.role("thing") else {
                        continue;
                    };
                    if graph.get(&thing)?.is_none() {
                        continue;
                    }
                    let Some(made) = self.made_from(thing)? else {
                        continue;
                    };
                    let thick = e.attr("thick_in").and_then(|t| t.parse().ok());
                    let c = case(
                        pick.id.to_string(),
                        group.clone(),
                        e.attr("kind").unwrap_or(""),
                        thick,
                        e.attr("guess").unwrap_or(""),
                    );
                    lessons.push(ses_learn::Example::new(c, made.proto.as_str()));
                }
            }
        }
        // A handful of answers is enough to follow a habit here: the choice
        // is shown, checked and undone like any other.
        let settings = ses_learn::Settings {
            min_lessons: 3,
            ..ses_learn::Settings::default()
        };
        Ok(ses_learn::Model::train(lessons, Vec::new(), settings))
    }
}

/// How a proposed thing's status reads.
pub fn status_word(s: Status) -> &'static str {
    match s {
        Status::Unchecked => "unchecked",
        Status::Confirmed => "checked",
        Status::Rejected => "rejected",
    }
}
