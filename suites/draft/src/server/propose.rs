//! A drawing set proposed into the drawn model (ADR 0096): levels for its
//! storeys, a thing from the nearest prototype for each find nobody
//! rejected, each marked with where it came from and whether a person
//! has checked it. One edit: undo takes all of it back.

use std::collections::BTreeMap;

use ses_ports::{Endpoint, NewEdge, NodeRef, Op, Principal, SesError, SesResult};
use ses_system::{KindRef, ThingId};
use ses_system_store::protos::{self, Gesture};
use ses_units::Length;

use super::DraftService;
use crate::drawn::{self, LEVEL};
use crate::dto::{DrawnDto, NewLevel, ProposeRequest};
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
            let plan = propose::plan(&dto.views, &picks, &dto.facts.floors(), &self.candidates(p, project)?, &is_a, &learnt);
            notes.extend(plan.notes.iter().cloned());
            let graph = self.graph.as_ref();
            let drawn_of = |find: NodeRef| -> SesResult<Option<NodeRef>> {
                Ok(graph
                    .edges_at(&find, Some(DRAWN))?
                    .into_iter()
                    .filter(|e| e.role("find") == Some(find))
                    .find_map(|e| e.role("thing")))
            };
            let mut revision = body.revision;
            // What was proposed before: rejected since, or checked since.
            let saved = self.system().load(p, project)?;
            if saved.revision != revision {
                return Err(SesError::Conflict(format!("The model changed since you opened it (revision {} is newer than {revision}). Reload.", saved.revision)));
            }
            let mut model = saved.model.clone();
            let mut gone: Vec<ThingId> = Vec::new();
            let mut kept: BTreeMap<NodeRef, ThingId> = BTreeMap::new();
            for v in &dto.views {
                for f in &v.finds {
                    let Some(node) = drawn_of(f.id)? else { continue };
                    let id = ThingId::new(node.to_string());
                    let Some(t) = model.things.iter_mut().find(|t| t.id == id) else { continue };
                    let status = picks.get(&f.id).map(|x| x.status).unwrap_or(Status::Unchecked);
                    if status == Status::Rejected {
                        gone.push(id);
                    } else {
                        t.props.insert(PROPOSED.into(), status_word(status).into());
                        kept.insert(f.id, id);
                    }
                }
            }
            if !gone.is_empty() {
                for g in gone.clone() {
                    if let Ok(n) = g.as_str().parse::<NodeRef>() {
                        for j in protos::connections_at(graph, n)? {
                            gone.push(ThingId::new(j.conn.to_string()));
                        }
                    }
                }
                model.things.retain(|t| !gone.contains(&t.id));
                notes.push(format!("Took out {} things whose finds were rejected.", gone.len()));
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
                let Some(level) = level_of.get(&w.storey) else { continue };
                let saved = self.system().load(p, project)?;
                let parent = saved.model.get(level).and_then(|t| t.parent.clone());
                let pts: Vec<[Length; 2]> = w.points_in.iter().map(|[x, y]| [Length::from_in_f64(*x), Length::from_in_f64(*y)]).collect();
                let gesture = if w.outline { Gesture::Outline(pts) } else { Gesture::Path(pts) };
                let proto = self.own(project, w.proto.as_str())?;
                let (rev, made) = match protos::draw(&self.system(), graph, p, project, revision, &proto, level, "top", parent, &gesture) {
                    Ok(x) => x,
                    Err(SesError::Invalid(why)) => {
                        notes.push(format!("{} not drawn: {why}", w.key));
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                revision = rev;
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
                            .attr("guess", w.guess.clone());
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
            notes.insert(0, format!("Proposed {drawn_n} new things on {} levels from \"{}\"; {} were there already.", plan.levels.len(), dto.summary.name, kept.len()));
            let saved = self.system().load(p, project)?;
            self.drawn_of(project, &saved)
        })?;
        out.notes = notes;
        Ok(out)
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
        self.journaled(p, project, || {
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
        })
    }
}

impl DraftService {
    /// The lines of the plans each level was proposed from, laid on the
    /// level's top: `[ax, ay, az, bx, by, bz]` inches in the model's frame.
    pub fn drawn_underlay(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<[f64; 6]>> {
        self.access(p, project)?;
        let saved = self.system().load(p, project)?;
        let Some(m) = Self::model_id(&saved) else {
            return Ok(Vec::new());
        };
        let sub = drawn::sub_model(&saved.model, &m);
        let solved = ses_system::solve(&sub, &self.kind_library());
        let q = ses_units::length::Q_PER_IN as f64;
        let mut out = Vec::new();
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
            let col = |k: usize| pose.rot[k].map(|v| v as f64);
            let world = |x_in: f64, y_in: f64| -> [f64; 3] {
                let l = [x_in * q, y_in * q, top];
                let (c0, c1, c2) = (col(0), col(1), col(2));
                [0, 1, 2]
                    .map(|k| (pose.pos[k] as f64 + c0[k] * l[0] + c1[k] * l[1] + c2[k] * l[2]) / q)
            };
            for v in dto
                .views
                .iter()
                .filter(|v| want.contains(&v.id.to_string().as_str()))
            {
                for ln in &v.lines {
                    let at = |x: f32, y: f32| {
                        world(
                            (x as f64 + v.offset[0]) * 12.0 + shift[0],
                            (y as f64 + v.offset[1]) * 12.0 + shift[1],
                        )
                    };
                    let (a, b) = (at(ln[0], ln[1]), at(ln[2], ln[3]));
                    out.push([a[0], a[1], a[2], b[0], b[1], b[2]]);
                }
            }
        }
        Ok(out)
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
