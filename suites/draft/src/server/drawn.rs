//! A model drawn from prototypes (ADR 0086): the library's prototypes,
//! levels to draw on, drawing with a prototype, and the scene with each
//! thing's members laid out.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{Graph, NodeRef, Principal, SesError, SesResult};
use ses_system::{Level, Made, ProtoRef, Thing, ThingId};
use ses_system_store::Saved;
use ses_system_store::library;
use ses_system_store::protos::{self, Gesture};
use ses_units::Length;

use super::DraftService;
use super::design::PROJECT_ROOT;
use crate::drawn::section::{self, Piece, Plane, Shown};
use crate::drawn::{self, LEVEL, MODEL};
use crate::dto::{
    ConnectRequest, ConnectionDto, DetailOfferDto, DrawRequest, DrawnDto, DrawnPieceDto, DrawnThingDto, LevelWordsDto, LinkDto,
    ChangeProtoRequest, JunctionDto, JunctionQuery, SetValuesRequest, ThingPropsDto, ThingValueDto,
    NewVariation, ProtoAction, ProtoEditRequest, ProtoSourceDto, SplitRequest, PlaceRequest, DragRequest, HandleDto, VariationRequest, LevelDto, NewLevel, TopDto, ProtoDto, ProtoValueDto, SectionDto,
};

/// What a thing's prototype comes to with the thing's own values.
struct Laid {
    /// The prototype, by plain id, and what it is called.
    proto: ProtoRef,
    name: String,
    /// The thing's values, a length always written the same way.
    values: Vec<(String, String)>,
    members: Vec<Made>,
    /// What could not be drawn.
    flags: Vec<String>,
}

/// What each thing with a prototype comes to, by thing id.
type Members = BTreeMap<String, Laid>;

/// For each prototype, the names of the values its things do not all agree on.
fn differing(members: &Members) -> BTreeMap<&ProtoRef, BTreeSet<&str>> {
    let mut first: BTreeMap<&ProtoRef, &Laid> = BTreeMap::new();
    let mut out: BTreeMap<&ProtoRef, BTreeSet<&str>> = BTreeMap::new();
    for l in members.values() {
        let f = *first.entry(&l.proto).or_insert(l);
        let names = l.values.iter().filter(|v| !f.values.contains(v)).chain(f.values.iter().filter(|v| !l.values.contains(v))).map(|v| v.0.as_str());
        out.entry(&l.proto).or_default().extend(names);
    }
    out
}

/// Ports closer than this (quanta: one inch) touch.
const TOUCH_Q: f64 = ses_units::length::Q_PER_IN as f64;
/// ...and must touch along more than this (a foot), so a wall's end
/// grazing a floor's side is not a junction.
const ALONG_Q: f64 = 12.0 * ses_units::length::Q_PER_IN as f64;

/// The root port kind: a detail joining this takes any port.
const GENERIC_PORT: &str = "port";

/// A new level is this big until something is drawn past it.
const LEVEL_FT: i64 = 60;

/// Where a copy came from, as a person reads it.
fn came_from_text(from: &ProtoRef) -> String {
    match library::owner(from) {
        None => format!("office library: {from}"),
        Some(_) => format!("another project: {}", library::base(from)),
    }
}

fn bad(message: impl Into<String>) -> SesError {
    SesError::Invalid(message.into())
}

/// The kinds of things in the database, else the shipped ones.
pub(super) fn kinds_in(graph: &dyn Graph) -> ses_system::Library {
    ses_system::load(graph)
        .ok()
        .filter(|l| !l.kinds.is_empty())
        .or_else(|| ses_system::builtin().ok())
        .unwrap_or_else(|| ses_system::Library::new(Vec::new()))
}

impl DraftService {
    pub(super) fn kind_library(&self) -> ses_system::Library {
        kinds_in(self.graph.as_ref())
    }

    /// What project `project` sees of the prototypes (ADR 0101): its own
    /// copies under their plain ids, then the office's it has none of.
    pub(super) fn lib_of(&self, project: NodeRef) -> SesResult<library::Library> {
        library::library(self.graph.as_ref(), project)
    }

    /// [`Self::lib_of`]'s prototypes, by plain id.
    pub(super) fn protos_of(&self, project: NodeRef) -> SesResult<ses_system::Protos> {
        Ok(self.lib_of(project)?.protos)
    }

    /// The project's own copy of plain id `base`, copied in now when it
    /// has none: the full id to write with.
    pub(super) fn own(&self, project: NodeRef, base: &str) -> SesResult<ProtoRef> {
        library::adopt(self.graph.as_ref(), project, &ProtoRef::new(base))
    }

    /// What drawn thing `node` is made from, by the plain id the project
    /// sees (ADR 0101).
    pub(super) fn made_from(&self, node: NodeRef) -> SesResult<Option<protos::MadeFrom>> {
        Ok(protos::made_from(self.graph.as_ref(), node)?.map(|mut m| {
            m.proto = library::base(&m.proto);
            m
        }))
    }

    /// Every value of drawn thing `node`, each saying which prototype (by
    /// plain id) or the thing itself set it. `host`: how big it is, for a
    /// value worked out from that (a roof's depth).
    pub(super) fn values_of(&self, node: NodeRef, host: Option<[Length; 3]>) -> SesResult<Vec<ses_system::ValueOf>> {
        Ok(protos::values(self.graph.as_ref(), node, host)?
            .into_iter()
            .map(|mut v| {
                if let ses_system::Source::Proto(p) = &v.source {
                    v.source = ses_system::Source::Proto(library::base(p));
                }
                v
            })
            .collect())
    }

    /// Every value of drawn thing `node` made from `r` (already resolved
    /// from the project's library): no library read per thing.
    pub(super) fn values_in(&self, r: &ses_system::Resolved, node: NodeRef, host: Option<[Length; 3]>) -> SesResult<Vec<ses_system::ValueOf>> {
        Ok(ses_system::values_in(r, &protos::overrides(self.graph.as_ref(), node)?, host)
            .into_iter()
            .map(|mut v| {
                if let ses_system::Source::Proto(p) = &v.source {
                    v.source = ses_system::Source::Proto(library::base(p));
                }
                v
            })
            .collect())
    }

    /// The office library, systems first (what a project may copy in).
    pub fn protos(&self) -> SesResult<Vec<ProtoDto>> {
        let all = protos::load_protos(self.graph.as_ref())?;
        let office = ses_system::Protos::new(all.protos.into_values().filter(|p| library::owner(&p.id).is_none())).map_err(bad)?;
        Self::proto_dtos(&office, None)
    }

    /// Project `project`'s library: its own first, then the office's it
    /// may copy in, systems first in each.
    pub fn project_protos(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<ProtoDto>> {
        self.access(p, project)?;
        let lib = self.lib_of(project)?;
        Self::proto_dtos(&lib.protos, Some(&lib))
    }

    fn proto_dtos(all: &ses_system::Protos, lib: Option<&library::Library>) -> SesResult<Vec<ProtoDto>> {
        let mut out = Vec::new();
        for id in all.protos.keys() {
            let r = all.resolve(id).map_err(bad)?;
            let p = &all.protos[id];
            let entry = lib.and_then(|l| l.entries.get(id));
            out.push(ProtoDto {
                own: entry.is_some_and(|e| e.own),
                came_from: entry.and_then(|e| e.came_from.as_ref()).map(|c| came_from_text(&c.from)),
                office_changed: entry.and_then(|e| e.came_from.as_ref()).is_some_and(|c| c.changed()),
                id: id.as_str().to_string(),
                name: r.name.clone(),
                kind: r.kind.as_str().to_string(),
                draw_by: r.draw_by.clone().unwrap_or_default(),
                from: p.from.as_ref().map(|f| f.as_str().to_string()),
                connection: r.is_connection(),
                checked: r.checked,
                values: r
                    .params
                    .iter()
                    .map(|v| ProtoValueDto {
                        name: v.item.name.clone(),
                        text: v.item.text.clone(),
                        from: v.by.as_str().to_string(),
                    })
                    .collect(),
                ports: r.ports.iter().map(|p| p.item.name.clone()).collect(),
            });
        }
        out.sort_by_key(|p| (!p.own, p.draw_by.is_empty(), p.connection, p.id.clone()));
        Ok(out)
    }

    pub(super) fn model_id(saved: &Saved) -> Option<ThingId> {
        saved
            .model
            .things
            .iter()
            .find(|t| t.kind.as_str() == MODEL)
            .map(|t| t.id.clone())
    }

    /// The project's drawn model: its levels and what is drawn on them.
    pub fn drawn_model(&self, p: &Principal, project: NodeRef) -> SesResult<DrawnDto> {
        self.access(p, project)?;
        let saved = self.system().load(p, project)?;
        // A project drawn before ADR 0101 gets its own copies once, when
        // someone who may edit it opens it.
        if self.edit_access(p, project).is_ok() {
            let things = saved.model.things.iter().filter_map(|t| t.id.as_str().parse::<NodeRef>().ok());
            library::adopt_things(self.graph.as_ref(), project, things)?;
        }
        let mut dto = self.drawn_of(project, &saved)?;
        (dto.undo, dto.redo) = self.steps(p, project);
        Ok(dto)
    }

    pub(super) fn drawn_of(&self, project: NodeRef, saved: &Saved) -> SesResult<DrawnDto> {
        let groups = self.groups_of(project)?;
        let pieces = self
            .pulled_pieces(project)?
            .into_iter()
            .map(|x| DrawnPieceDto { systems: groups.systems_of(&x.node), part_of: groups.assembly_of(&x.node), id: x.key, name: x.name, on: x.on })
            .collect();
        let words = LevelWordsDto { member: self.systems.words.member.clone(), assembly: self.systems.words.assembly.clone() };
        let Some(model) = Self::model_id(saved) else {
            return Ok(DrawnDto {
                revision: saved.revision,
                systems: groups.systems,
                assemblies: groups.assemblies,
                pieces,
                words,
                ..DrawnDto::default()
            });
        };
        let sub = drawn::sub_model(&saved.model, &model);
        let mut levels: Vec<LevelDto> = sub
            .things
            .iter()
            .filter(|t| t.kind.as_str() == LEVEL)
            .map(|t| LevelDto {
                id: t.id.as_str().to_string(),
                name: t.name.clone(),
                elevation_in: drawn::elevation_of(t).to_in_f64(),
            })
            .collect();
        levels.sort_by(|a, b| a.elevation_in.total_cmp(&b.elevation_in));
        let members = self.members_of(project, &sub)?;
        let apart = differing(&members);
        let library = self.kind_library();
        let solved = ses_system::solve(&sub, &library);
        let mut corners = self.corners_of(project, &sub, &solved)?;
        let mut verified = self.verified_in(project, &sub)?;
        let mut things = Vec::new();
        for (i, t) in sub.things.iter().enumerate() {
            if t.id == model || t.kind.as_str() == LEVEL {
                continue;
            }
            let node = t.id.as_str().parse::<NodeRef>().ok();
            let made = match node {
                Some(n) => self.made_from(n)?,
                None => None,
            };
            let laid = members.get(t.id.as_str());
            let differs = |l: &Laid| l.values.iter().filter(|v| apart[&l.proto].contains(v.0.as_str())).cloned().collect();
            things.push(DrawnThingDto {
                id: t.id.as_str().to_string(),
                name: t.name.clone(),
                kind: t.kind.as_str().to_string(),
                proto: made.map(|m| m.proto.as_str().to_string()),
                on: t.place.as_ref().map(|pl| pl.on.as_str().to_string()),
                members: laid.map(|l| l.members.len()).unwrap_or_default(),
                flags: laid.map(|l| l.flags.clone()).unwrap_or_default(),
                handles: Self::handles_at(&sub, &solved, i),
                proposed: t.props.get(super::propose::PROPOSED).cloned(),
                proposed_from: t.props.get(super::propose::FROM).cloned(),
                links: Self::links_of(&sub, i),
                systems: node.map(|n| groups.systems_of(&n)).unwrap_or_default(),
                part_of: node.and_then(|n| groups.assembly_of(&n)),
                kind_name: library.get(&t.kind).map(|k| k.name.clone()).unwrap_or_default(),
                type_name: laid.map(|l| l.name.clone()).unwrap_or_default(),
                differs: laid.map(differs).unwrap_or_default(),
                can_join: drawn::may_join_system(t.kind.as_str()),
                verified: verified.remove(&t.id),
                corners: corners.walls.remove(t.id.as_str()).map(|(said, _)| said),
                check: corners.parts.remove(t.id.as_str()),
                built: self.built_of(&saved.model, t),
            });
        }
        let junctions = self.junctions_of(project, &sub)?;
        let hardware: Vec<_> = self.hardware_of(project, &sub, &solved)?.into_iter().map(|h| h.said).collect();
        let tops = drawn::tops(&sub, &solved, &model)
            .into_iter()
            .map(|t| TopDto {
                elevation_in: t.elevation.to_in_f64(),
                name: t.name,
                things: t.things.iter().map(|x| x.as_str().to_string()).collect(),
            })
            .collect();
        Ok(DrawnDto {
            revision: saved.revision,
            model: Some(model.as_str().to_string()),
            levels,
            tops,
            things,
            systems: groups.systems,
            assemblies: groups.assemblies,
            takes: self.takes_of(project)?,
            pieces,
            words,
            junctions,
            follows_checks: corners.checked || !hardware.is_empty(),
            hardware,
            ..DrawnDto::default()
        })
    }

    /// The handles of thing `i` when it is placed on a level (ADR 0095).
    fn handles_at(sub: &ses_system::Model, solved: &ses_system::Solved, i: usize) -> Vec<HandleDto> {
        let t = &sub.things[i];
        let (Some(body), Some(pose)) = (solved.bodies.get(i), solved.poses.get(i)) else {
            return Vec::new();
        };
        // Anything placed on a face can be dragged on it (ADR 0099).
        if t.place.as_ref().is_none_or(|pl| sub.index(&pl.on).is_none()) {
            return Vec::new();
        }
        let q = ses_units::length::Q_PER_IN as f64;
        drawn::handles::handles(body, pose)
            .into_iter()
            // Its own document says how long it is.
            .filter(|h| h.name == "move" || !drawn::is_built(t.kind.as_str()))
            .map(|h| HandleDto {
                name: h.name.to_string(),
                at_in: h.at.map(|v| v / q),
                along: h.along,
            })
            .collect()
    }

    /// Drag a handle of a drawn thing to a point (ADR 0095): stretch a run
    /// from either end or move the thing on its level. One edit: undo
    /// takes it back.
    pub fn drag_handle(&self, p: &Principal, project: NodeRef, thing: &str, body: DragRequest) -> SesResult<DrawnDto> {
        self.edit_access(p, project)?;
        let saved = self.system().load(p, project)?;
        let model = Self::model_id(&saved).ok_or_else(|| bad("This project has no drawn model"))?;
        let sub = drawn::sub_model(&saved.model, &model);
        let i = sub
            .things
            .iter()
            .position(|t| t.id.as_str() == thing)
            .ok_or_else(|| bad(format!("{thing} is not in the drawn model")))?;
        let t = &sub.things[i];
        let place = t.place.clone().ok_or_else(|| bad(format!("{} is not placed on anything", t.name)))?;
        let l = sub.index(&place.on).ok_or_else(|| bad(format!("{} is not placed in the drawn model", t.name)))?;
        let solved = ses_system::solve(&sub, &self.kind_library());
        let (Some(b), Some(pose), Some(on_pose), Some(on_body)) =
            (solved.bodies.get(i), solved.poses.get(i), solved.poses.get(l), solved.bodies.get(l))
        else {
            return Err(bad(format!("{} could not be placed", t.name)));
        };
        // The face it sits on, as a frame of its own (ADR 0099).
        let level = &drawn::face_pose(on_pose, on_body, &place.face)
            .ok_or_else(|| bad(format!("{} sits on no face {}", t.name, place.face)))?;
        let q = ses_units::length::Q_PER_IN as f64;
        let d = drawn::handles::drag(t, b, pose, level, &body.handle, body.to_in.map(|v| v * q)).map_err(bad)?;
        let slide = match d.length {
            Some(l) if body.handle == "start" => l - b.sizes()[0],
            _ => Length::ZERO,
        };
        self.place_thing_by(
            p,
            project,
            thing,
            PlaceRequest {
                revision: body.revision,
                at_in: Some(d.at.map(|l| l.to_in_f64())),
                length_in: d.length.map(|l| l.to_in_f64()),
                turn: None,
            },
            slide,
        )
    }

    /// Where drawn things' ports touch and a detail in the library fits
    /// both (ADR 0089). Each pair of ports is one junction; the
    /// connection already joining them there is named.
    fn junctions_of(&self, project: NodeRef, sub: &ses_system::Model) -> SesResult<Vec<JunctionDto>> {
        let graph = self.graph.as_ref();
        let all = self.protos_of(project)?;
        let kinds = self.kind_library();
        let solved = ses_system::solve(sub, &kinds);
        let mut faces = Vec::new();
        for (i, t) in sub.things.iter().enumerate() {
            let Ok(node) = t.id.as_str().parse::<NodeRef>() else {
                continue;
            };
            let Some(made) = self.made_from(node)? else {
                continue;
            };
            let Ok(r) = all.resolve(&made.proto) else {
                continue;
            };
            if r.is_connection() {
                continue;
            }
            let Some(pose) = solved.poses.get(i) else {
                continue;
            };
            let size = solved.bodies.get(i).map(|b| b.sizes().map(|l| l.quanta() as f64)).unwrap_or_else(|| t.body.sizes().map(|l| l.quanta() as f64));
            faces.push((node, drawn::port_faces(t, pose, &r), drawn::world_box(pose, [0.0; 3], size)));
        }
        // The details that fit two port kinds, worked out once per pair
        // of kinds: every port pair asks, and the library is resolved
        // whole for each answer (ADR 0098).
        let mut fits: BTreeMap<(String, String), Vec<(ProtoRef, String, String)>> = BTreeMap::new();
        let mut out = Vec::new();
        // Only things whose boxes come within touching distance can meet:
        // the rest are skipped before any port or library work.
        let near = |a: &([f64; 3], [f64; 3]), b: &([f64; 3], [f64; 3])| (0..3).all(|k| a.0[k] <= b.1[k] + TOUCH_Q as f64 && b.0[k] <= a.1[k] + TOUCH_Q as f64);
        for (i, (an, af, abox)) in faces.iter().enumerate() {
            if !faces[i + 1..].iter().any(|(_, _, bbox)| near(abox, bbox)) {
                continue;
            }
            let joined = protos::connections_at(graph, *an)?;
            for (bn, bf, bbox) in &faces[i + 1..] {
                if !near(abox, bbox) {
                    continue;
                }
                let mut pair: Vec<(bool, JunctionDto)> = Vec::new();
                for pa in af {
                    for pb in bf {
                        let key = (pa.kind.as_str().to_string(), pb.kind.as_str().to_string());
                        let offers = fits
                            .entry(key)
                            .or_insert_with(|| all.connections_for(&kinds, &pa.kind, &pb.kind))
                            .clone();
                        if offers.is_empty() {
                            continue;
                        }
                        let along = if pa.any || pb.any { 0.0 } else { ALONG_Q };
                        let Some(at) = drawn::touching(pa, pb, TOUCH_Q, along) else {
                            continue;
                        };
                        // A detail made for these port kinds, not one that
                        // takes any port (nailing, clips).
                        let specific = |proto: &ProtoRef| {
                            all.resolve(proto)
                                .map(|r| {
                                    r.joins.iter().all(|j| j.item.port.as_str() != GENERIC_PORT)
                                })
                                .unwrap_or(false)
                        };
                        let mut offers = offers;
                        offers.sort_by_key(|(proto, _, _)| (!specific(proto), proto.clone()));
                        let has_specific = offers.iter().any(|(proto, _, _)| specific(proto));
                        let connected = joined
                            .iter()
                            .find(|j| {
                                let has = |n: &NodeRef, port: &str| {
                                    j.ends.iter().any(|(_, en, ep)| en == n && ep == port)
                                };
                                has(an, &pa.port) && has(bn, &pb.port)
                            })
                            .map(|j| ConnectionDto {
                                id: j.conn.to_string(),
                                proto: j.proto.as_ref().map(|p| library::base(p).as_str().to_string()),
                            });
                        pair.push((
                            has_specific,
                            JunctionDto {
                                a: an.to_string(),
                                a_port: pa.port.clone(),
                                b: bn.to_string(),
                                b_port: pb.port.clone(),
                                at_in: at.map(|q| q / ses_units::length::Q_PER_IN as f64),
                                details: offers
                                    .iter()
                                    .map(|(proto, _, _)| DetailOfferDto {
                                        proto: proto.as_str().to_string(),
                                        name: all
                                            .resolve(proto)
                                            .map(|r| r.name.clone())
                                            .unwrap_or_default(),
                                    })
                                    .collect(),
                                connected,
                            },
                        ));
                    }
                }
                // Where two things meet at several ports (a floor's edge and
                // its underside both on a wall's top), the ports a detail is
                // made for name the junction; the rest are the same meeting.
                // Where only the general details fit (a corner, where one
                // wall's end meets the next one's start and face), the
                // first pair of ports names it (ADR 0098).
                let any_specific = pair.iter().any(|(s, _)| *s);
                out.extend(
                    pair.into_iter()
                        .filter(|(s, _)| *s || !any_specific)
                        .take(if any_specific { usize::MAX } else { 1 })
                        .map(|(_, j)| j),
                );
            }
        }
        Ok(out)
    }

    /// Join a junction's two things with a detail: the detail's ends are
    /// matched to the two ports by their kinds.
    pub fn connect(
        &self,
        p: &Principal,
        project: NodeRef,
        body: ConnectRequest,
    ) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            self.edit_access(p, project)?;
            let graph = self.graph.as_ref();
            let saved = self.system().load(p, project)?;
            let model = Self::model_id(&saved).ok_or_else(|| bad("This project has no drawn model"))?;
            let sub = drawn::sub_model(&saved.model, &model);
            let detail = ProtoRef::new(body.detail.as_str());
            let here = self
                .junctions_of(project, &sub)?
                .into_iter()
                .find(|j| {
                    let same = |a: &str, ap: &str, b: &str, bp: &str| {
                        j.a == a && j.a_port == ap && j.b == b && j.b_port == bp
                    };
                    same(&body.a, &body.a_port, &body.b, &body.b_port)
                        || same(&body.b, &body.b_port, &body.a, &body.a_port)
                })
                .ok_or_else(|| bad("Those two ports do not meet in the drawn model"))?;
            if let Some(c) = &here.connected {
                return Err(SesError::Conflict(format!(
                    "They are already joined by {}",
                    c.id
                )));
            }
            if !here.details.iter().any(|d| d.proto == body.detail) {
                return Err(bad(format!("{} does not fit this junction", body.detail)));
            }
            let all = self.protos_of(project)?;
            let kinds = self.kind_library();
            let kind_of = |thing: &str, port: &str| -> SesResult<ses_system::KindRef> {
                let node: NodeRef = thing
                    .parse()
                    .map_err(|_| bad(format!("{thing} is not a thing")))?;
                let made = self.made_from(node)?
                    .ok_or_else(|| bad(format!("{thing} is not made from a prototype")))?;
                let r = all.resolve(&made.proto).map_err(bad)?;
                r.ports
                    .iter()
                    .find(|x| x.item.name == port)
                    .map(|x| x.item.kind.clone())
                    .ok_or_else(|| bad(format!("{thing} has no port {port}")))
            };
            let (ka, kb) = (
                kind_of(&here.a, &here.a_port)?,
                kind_of(&here.b, &here.b_port)?,
            );
            let (_, ra, rb) = all
                .connections_for(&kinds, &ka, &kb)
                .into_iter()
                .find(|(proto, _, _)| *proto == detail)
                .ok_or_else(|| bad(format!("{} does not fit this junction", body.detail)))?;
            let ends = [
                protos::End {
                    role: ra,
                    thing: ThingId::new(here.a.clone()),
                    port: here.a_port.clone(),
                },
                protos::End {
                    role: rb,
                    thing: ThingId::new(here.b.clone()),
                    port: here.b_port.clone(),
                },
            ];
            let (rev, conn) = protos::connect(
                &self.system(),
                graph,
                p,
                project,
                body.revision,
                &self.own(project, detail.as_str())?,
                Some(model),
                &ends,
            )?;
            // The detail's own role (its check, ADR 0091) is played by the
            // connection.
            protos::play_own_role(&self.system(), graph, p, project, rev, &conn, &self.own(project, detail.as_str())?)?;
            let saved = self.system().load(p, project)?;
            self.drawn_of(project, &saved)
        })
    }

    /// The members each thing's prototype lays out, with what could not
    /// be drawn.
    fn members_of(&self, project: NodeRef, sub: &ses_system::Model) -> SesResult<Members> {
        let all = self.protos_of(project)?;
        let verified = self.verified_in(project, sub)?;
        let mut out = BTreeMap::new();
        for t in &sub.things {
            let Ok(node) = t.id.as_str().parse::<NodeRef>() else {
                continue;
            };
            let Some(made) = self.made_from(node)? else {
                continue;
            };
            let Ok(r) = all.resolve(&made.proto) else {
                continue;
            };
            let values = self.values_in(&r, node, Some(t.body.sizes()))?;
            let proto = made.proto;
            let (mut made, mut flags) = drawn::members(&r, &values, &t.body);
            flags.extend(drawn::roof::notes(&r, &values, &t.body).0);
            let mut holes = self.framed_openings(sub, &t.id)?;
            // A header its sheet has sized is that size (ADR 0180).
            if let Some(v) = verified.get(&t.id) {
                for (o, f) in &mut holes {
                    if let Some((b, d)) = v.header(&o.id) {
                        f.header = format!("{} x {}", ses_units::exact(Length::from_in_f64(b)), ses_units::exact(Length::from_in_f64(d)));
                    }
                }
            }
            if !holes.is_empty() {
                flags.extend(drawn::openings::frame(&mut made, &holes, t.body.sizes()[0]));
            }
            flags.extend(drawn::apply_splits(&mut made, &drawn::splits_of(t)));
            // 9' and 108" are one height.
            let said = |v: ses_system::ValueOf| (v.name, super::takes::plain(&v.text));
            let laid = Laid { proto, name: r.name.clone(), values: values.into_iter().map(said).collect(), members: made, flags };
            out.insert(t.id.as_str().to_string(), laid);
        }
        Ok(out)
    }

    /// Add a level; the first one makes the drawn model too.
    pub fn add_level(
        &self,
        p: &Principal,
        project: NodeRef,
        body: NewLevel,
    ) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            let size = Length::feet(LEVEL_FT);
            self.add_level_sized(p, project, body, size, size)
        })
    }

    /// Add a level `x` by `y` (not journaled: the caller's edit is).
    pub(super) fn add_level_sized(&self, p: &Principal, project: NodeRef, body: NewLevel, x: Length, y: Length) -> SesResult<DrawnDto> {
        self.edit_access(p, project)?;
        let name = body.name.trim();
        if name.is_empty() {
            return Err(bad("A level needs a name"));
        }
        if !body.elevation_in.is_finite() {
            return Err(bad("A level's elevation must be a number"));
        }
        let saved = self.system().load(p, project)?;
        if saved.revision != body.revision {
            return Err(SesError::Conflict(format!(
                "The model changed since you opened it (revision {} is newer than {}). Reload.",
                saved.revision, body.revision
            )));
        }
        let mut model = saved.model.clone();
        let (root, holder) = Self::with_model(&saved, &mut model, x, y);
        model.things.push(drawn::level_thing(
            ThingId::new("new:level"),
            &holder,
            name,
            Length::from_in_f64(body.elevation_in),
            x,
            y,
        ));
        let done = self.system().save(
            p,
            project,
            saved.revision,
            root.as_ref(),
            &model,
            &saved.flows,
        )?;
        self.drawn_of(project, &done)
    }

    /// The project root and drawn model, added to `model` when the project
    /// has none yet.
    fn with_model(saved: &Saved, model: &mut ses_system::Model, x: Length, y: Length) -> (Option<ThingId>, ThingId) {
        let mut root = saved.root.clone();
        if root.is_none() {
            let mut top = Thing::new("new:project", PROJECT_ROOT, Level::System);
            top.body = ses_system::Body::new_box(Length::ZERO, Length::ZERO, Length::ZERO);
            model.things.push(top);
            root = Some(ThingId::new("new:project"));
        }
        let holder = match Self::model_id(saved) {
            Some(id) => id,
            None => {
                let id = ThingId::new("new:model");
                model.things.push(drawn::model_thing(id.clone(), root.clone(), x, y));
                id
            }
        };
        (root, holder)
    }

    /// Draw with a prototype on any face of a drawn thing, or free on a
    /// work plane anywhere (ADR 0099). The first drawing makes the model.
    pub fn draw(&self, p: &Principal, project: NodeRef, mut body: DrawRequest) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            self.edit_access(p, project)?;
            let mut saved = self.system().load(p, project)?;
            if Self::model_id(&saved).is_none() {
                if saved.revision != body.revision {
                    return Err(SesError::Conflict("The model changed since you opened it. Reload.".into()));
                }
                let mut model = saved.model.clone();
                let size = Length::from_in_f64(480.0);
                let (root, _) = Self::with_model(&saved, &mut model, size, size);
                saved = self.system().save(p, project, saved.revision, root.as_ref(), &model, &saved.flows)?;
                body.revision = saved.revision;
            }
            let model = Self::model_id(&saved).ok_or_else(|| bad("This project has no drawn model"))?;
            // On the face of the thing it was started on, or free on a
            // work plane anywhere, placed off the model (ADR 0099).
            // A piece of a drawn thing (a stud of a wall) stands for the thing.
            // So does a part of what has its own document.
            let started = body.on.split(['#', '/']).next().unwrap_or_default().to_string();
            let sub = drawn::sub_model(&saved.model, &model);
            let free = started.is_empty();
            let mut on = if free { model.clone() } else { ThingId::new(started.clone()) };
            if sub.index(&on).is_none() {
                return Err(bad(format!("{started} is not in the drawn model")));
            }
            // How the prototype is drawn: a column by one point (ADR 0110).
            let of = self.protos_of(project)?.resolve(&ses_system::ProtoRef::new(body.proto.as_str())).ok();
            let sloped = of.as_ref().is_some_and(drawn::roof::is_sloped);
            let draw_by = of.and_then(|r| r.draw_by).unwrap_or_default();
            if draw_by == super::opening::DRAW_BY {
                return self.draw_opening(p, project, &saved, &model, &body);
            }
            let need = if draw_by == "point" { 1 } else { 2 };
            if body.points.len() < need || body.points.iter().flatten().any(|v| !v.is_finite()) {
                return Err(bad(if need == 1 { "Click where it stands" } else { "Draw at least two points" }));
            }
            // A roof is as wide as its walls, not as the hand was steady.
            if sloped {
                let solved = ses_system::solve(&sub, &self.kind_library());
                let holds = |k: &str| k.starts_with("wall") || k.contains("beam");
                let walls: Vec<_> = sub.things.iter().zip(&solved.poses).filter(|(t, _)| holds(t.kind.as_str())).map(|(t, pose)| drawn::world_box(pose, [0.0; 3], t.body.sizes().map(|v| v.quanta() as f64))).collect();
                body.points = drawn::roof::squared(std::mem::take(&mut body.points), body.plane.as_ref(), &walls);
            }
            let points: Vec<[Length; 2]> = body
                .points
                .iter()
                .map(|[x, y]| [Length::from_in_f64(*x), Length::from_in_f64(*y)])
                .collect();
            let (face, gap, points) = match &body.plane {
                None => ("top".to_string(), Length::ZERO, points),
                Some(plane) => {
                    let solved = ses_system::solve(&sub, &self.kind_library());
                    let i = sub.index(&on).ok_or_else(|| bad("Not in the drawn model"))?;
                    match drawn::on_face(&solved.poses[i], &solved.bodies[i], plane, &points, !free) {
                        Ok(f) => f,
                        // Not on one of its faces (a sloped face, or the plane
                        // was moved off it): drawn free, related later.
                        Err(_) if !free => {
                            on = model.clone();
                            let m = sub.index(&on).ok_or_else(|| bad("Not in the drawn model"))?;
                            drawn::on_face(&solved.poses[m], &solved.bodies[m], plane, &points, false).map_err(bad)?
                        }
                        Err(e) => return Err(bad(e)),
                    }
                }
            };
            let gesture = if draw_by == "point" {
                Gesture::Point(points[0])
            } else if body.outline || draw_by == "polygon" {
                Gesture::Outline(points)
            } else {
                Gesture::Path(points)
            };
            let (mut revision, made) = protos::draw_at(
                &self.system(),
                self.graph.as_ref(),
                p,
                project,
                body.revision,
                &self.own(project, body.proto.as_str())?,
                &on,
                &face,
                gap,
                Some(model.clone()),
                &gesture,
            )?;
            // Each drawn thing plays its prototype's own role (a wall's shear
            // wall check), so the check has a slot for it (ADR 0091).
            let proto = self.own(project, body.proto.as_str())?;
            for t in &made {
                if let Some(r) = protos::play_own_role(&self.system(), self.graph.as_ref(), p, project, revision, t, &proto)? {
                    revision = r;
                }
            }
            // Where it lands on something, or something already drawn rests
            // on it, that is a link (ADR 0110): bears on, and an end that
            // follows what it lands on.
            let saved = self.system().load(p, project)?;
            debug_assert_eq!(saved.revision, revision);
            let saved = self.link_contacts(p, project, saved, &made)?;
            self.drawn_of(project, &saved)
        })
    }

    /// A drawn thing's links read from its side (ADR 0110): its own
    /// relationships, then other things' relationships to it (a thing that
    /// bears on it is one it carries).
    fn links_of(sub: &ses_system::Model, i: usize) -> Vec<LinkDto> {
        let t = &sub.things[i];
        let name = |id: &ThingId| sub.get(id).map(|x| if x.name.is_empty() { x.id.as_str().to_string() } else { x.name.clone() }).unwrap_or_else(|| id.as_str().to_string());
        let mut out: Vec<LinkDto> = t
            .rels
            .iter()
            .map(|r| LinkDto {
                meaning: r.meaning.id().into(),
                word: r.meaning.word().into(),
                to: r.to.as_str().into(),
                to_name: name(&r.to),
                own: true,
                face: r.face.clone(),
            })
            .collect();
        for o in &sub.things {
            for r in o.rels.iter().filter(|r| r.to == t.id) {
                let word = r.meaning.back().to_string();
                out.push(LinkDto { meaning: r.meaning.id().into(), word, to: o.id.as_str().into(), to_name: name(&o.id), own: false, face: r.own_face.clone() });
            }
        }
        out
    }

    /// Record what the newly drawn things touch as links (ADR 0110): each
    /// bears on what its bottom rests on, what rests on its top bears on
    /// it, and a run's far end follows the thing it lands on (up to that
    /// thing's far face, at the same distance), so moving that thing
    /// moves the end. Saved in one step with the drawing.
    pub(crate) fn link_contacts(&self, p: &Principal, project: NodeRef, saved: ses_system_store::Saved, made: &[ThingId]) -> SesResult<ses_system_store::Saved> {
        let Some(model) = Self::model_id(&saved) else { return Ok(saved) };
        let sub = drawn::sub_model(&saved.model, &model);
        let solved = ses_system::solve(&sub, &self.kind_library());
        let mut links = drawn::contact_links(&sub, &solved, made);
        links.extend(drawn::roof::rests(&sub, &solved, &sloped(self.graph.as_ref(), project, &sub, &solved)?.1, made));
        if links.is_empty() {
            return Ok(saved);
        }
        let mut next = saved.model.clone();
        for (on, rel) in links {
            if let Some(t) = next.things.iter_mut().find(|t| t.id == on)
                && !t.rels.iter().any(|r| r.same_as(&rel))
            {
                t.rels.push(rel);
            }
        }
        self.system().save(p, project, saved.revision, saved.root.as_ref(), &next, &saved.flows)
    }

    /// A detail's section at a junction (ADR 0090): the two things'
    /// members cut by a plane square to where they meet, the detail's own
    /// members standing on the lower one, its values as notes.
    pub fn section(&self, p: &Principal, project: NodeRef, q: JunctionQuery) -> SesResult<SectionDto> {
        self.access(p, project)?;
        let saved = self.system().load(p, project)?;
        let model = Self::model_id(&saved).ok_or_else(|| bad("This project has no drawn model"))?;
        let sub = drawn::sub_model(&saved.model, &model);
        let here = self
            .junctions_of(project, &sub)?
            .into_iter()
            .find(|j| {
                (j.a == q.a && j.a_port == q.a_port && j.b == q.b && j.b_port == q.b_port)
                    || (j.a == q.b && j.a_port == q.b_port && j.b == q.a && j.b_port == q.a_port)
            })
            .ok_or_else(|| bad("Those two ports do not meet in the drawn model"))?;
        let all = self.protos_of(project)?;
        let kinds = self.kind_library();
        let solved = ses_system::solve(&sub, &kinds);
        let members = self.members_of(project, &sub)?;
        let qin = ses_units::length::Q_PER_IN as f64;

        let mut faces = Vec::new();
        let mut parts = Vec::new();
        let mut bodies = Vec::new();
        for (id, port) in [(&here.a, &here.a_port), (&here.b, &here.b_port)] {
            let tid = ThingId::new(id.clone());
            let i = sub.index(&tid).ok_or_else(|| bad(format!("{id} is not drawn")))?;
            let t = &sub.things[i];
            let pose = &solved.poses[i];
            let node: NodeRef = id.parse().map_err(|_| bad(format!("{id} is not a thing")))?;
            let made = self.made_from(node)?.ok_or_else(|| bad(format!("{id} has no prototype")))?;
            let r = all.resolve(&made.proto).map_err(bad)?;
            let face = drawn::port_faces(t, pose, &r)
                .into_iter()
                .find(|f| &f.port == port)
                .ok_or_else(|| bad(format!("{id} has no port {port}")))?;
            faces.push(face);
            let size = t.body.sizes().map(|v| v.quanta() as f64);
            let (lo, hi) = drawn::world_box(pose, [0.0; 3], size);
            bodies.push(Piece { thing: id.clone(), label: t.name.clone(), lo, hi, corners: None });
            for m in members.get(id.as_str()).map(|l| l.members.as_slice()).unwrap_or(&[]) {
                let (lo, hi) = m.bounds();
                let q = |c: [Length; 3]| c.map(|v| v.quanta() as f64);
                let (lo, hi) = drawn::world_box(pose, q(lo), q(hi));
                let corners = m.upright().map(|u| u.corners().map(|p| drawn::world_box(pose, p, p).0));
                let label = match &m.body {
                    ses_system::Body::Section { shape, .. } => format!("{shape} {}", m.role.trim_start_matches('$')),
                    _ => m.role.trim_start_matches('$').to_string(),
                };
                parts.push(Piece { thing: id.clone(), label, lo, hi, corners });
            }
        }
        let along = if faces[0].any || faces[1].any {
            0.0
        } else {
            ALONG_Q
        };
        let meet = drawn::meeting(&faces[0], &faces[1], TOUCH_Q, along)
            .ok_or_else(|| bad("Those two ports do not meet in the drawn model"))?;
        let plane = Plane::across(&meet);
        let mut shown = section::slice(&plane, &parts, &bodies, 24.0 * qin);

        // The detail: the connection made here, else the first that fits.
        let (detail, values): (Option<ProtoRef>, Vec<(String, String)>) = match &here.connected {
            Some(c) => {
                let vals = match c.id.parse::<NodeRef>() {
                    Ok(n) => self.values_of(n, None)?.into_iter().map(|v| (v.name, v.text)).collect(),
                    Err(_) => Vec::new(),
                };
                (c.proto.as_deref().map(ProtoRef::new), vals)
            }
            None => (here.details.first().map(|d| ProtoRef::new(d.proto.as_str())), Vec::new()),
        };
        let mut notes = Vec::new();
        let mut title = "Section at junction".to_string();
        if let Some(d) = &detail {
            let r = all.resolve(d).map_err(bad)?;
            title = r.name.to_uppercase();
            let value = |name: &str| -> String {
                values
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, t)| t.clone())
                    .or_else(|| r.params.iter().find(|x| x.item.name == name).map(|x| x.item.text.clone()))
                    .unwrap_or_else(|| name.to_string())
            };
            let (b0, b1) = (plane_box(&plane, &bodies[0]), plane_box(&plane, &bodies[1]));
            let (lower, upper) = if b0.0[1] <= b1.0[1] { (b0, b1) } else { (b1, b0) };
            for g in r.gens.iter().map(|g| &g.item) {
                let text = value(&g.size);
                let Some((w, dp)) = drawn::section_size(&text) else { continue };
                if plane.normal == 2 {
                    continue;
                }
                let (lo, hi) = section::stand_on(
                    lower,
                    upper,
                    (meet.0[plane.u] + meet.1[plane.u]) / 2.0,
                    w.quanta() as f64,
                    dp.quanta() as f64,
                );
                // Where a member of the things already fills that spot (an
                // edge joist over a wall that runs with the joists), the
                // detail's member is not added.
                let area = (hi[0] - lo[0]) * (hi[1] - lo[1]);
                let filled = shown.iter().filter(|d| d.shown == Shown::Cut).any(|d| {
                    let ow = (hi[0].min(d.hi[0]) - lo[0].max(d.lo[0])).max(0.0);
                    let oh = (hi[1].min(d.hi[1]) - lo[1].max(d.lo[1])).max(0.0);
                    ow * oh > area / 2.0
                });
                let role = g.role.trim_start_matches('$');
                if filled {
                    notes.push(format!("{role} ({text}): a member already fills its place here, so none is added."));
                    continue;
                }
                shown.push(section::Drawn {
                    label: format!("{text} {role}"),
                    shown: Shown::Detail,
                    lo,
                    hi,
                    outline: None,
                });
            }
            for u in r.uses.iter().map(|u| &u.item) {
                let name = all.resolve(&u.proto).map(|x| x.name).unwrap_or_else(|_| u.proto.as_str().to_string());
                let set: Vec<String> = u
                    .set
                    .iter()
                    .map(|(k, v)| {
                        let v = match v.strip_prefix("from ") {
                            Some(from) => value(from.trim()),
                            None => v.clone(),
                        };
                        format!("{k} {v}")
                    })
                    .collect();
                notes.push(format!("{name}: {}", set.join(", ")));
            }
            for n in r.notes.iter() {
                notes.push(n.item.clone());
            }
            if !r.checked {
                notes.push("Unchecked: an engineer has not checked this detail yet.".into());
            }
            if here.connected.is_none() {
                notes.push("Not joined yet: shown with the first detail that fits.".into());
            }
        }
        let mid = [(meet.0[plane.u] + meet.1[plane.u]) / 2.0, (meet.0[plane.v] + meet.1[plane.v]) / 2.0];
        let around = ([mid[0] - 30.0 * qin, mid[1] - 24.0 * qin], [mid[0] + 30.0 * qin, mid[1] + 24.0 * qin]);
        let cut = shown.iter().filter(|d| d.shown == Shown::Cut).count();
        let svg = section::svg(&title, &shown, &notes, around, 640.0);
        Ok(SectionDto { title, detail: detail.map(|d| d.as_str().to_string()), cut, notes, svg })
    }

    /// One permit sheet of the drawn model (ADR 0092): the framing plan
    /// of the highest level with things on it over the walls below, a
    /// callout and a detail for each kind of joined junction (or, before
    /// any is joined, each junction a made-for detail fits), the checks
    /// the things carry and the notes of every prototype used.
    pub fn sheet(&self, p: &Principal, project: NodeRef) -> SesResult<String> {
        use crate::drawn::sheet::{Callout, Detail, PlanBox, PlanStyle, Sheet};
        self.access(p, project)?;
        let graph = self.graph.as_ref();
        let saved = self.system().load(p, project)?;
        let model = Self::model_id(&saved).ok_or_else(|| SesError::NotFound("This project has no drawn model yet: add a level first.".into()))?;
        let sub = drawn::sub_model(&saved.model, &model);
        let all = self.protos_of(project)?;
        let kinds = self.kind_library();
        let solved = ses_system::solve(&sub, &kinds);
        let members = self.members_of(project, &sub)?;
        let qin = ses_units::length::Q_PER_IN as f64;

        let mut levels: Vec<&Thing> = sub.things.iter().filter(|t| t.kind.as_str() == LEVEL).collect();
        levels.sort_by(|a, b| drawn::elevation_of(a).quanta().cmp(&drawn::elevation_of(b).quanta()));
        let on = |t: &Thing| t.place.as_ref().map(|pl| pl.on.clone());
        let top = levels
            .iter()
            .rev()
            .find(|l| sub.things.iter().any(|t| on(t).as_ref() == Some(&l.id)))
            .copied();
        // Drafted anywhere (ADR 0099, 0106): no level holds them. The plan
        // is cut under the highest floor or roof drawn: what sits at or
        // above its underside is the framing, the rest is below.
        let free: Vec<usize> = sub
            .things
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind.as_str() != LEVEL && t.kind.as_str() != drawn::MODEL && t.parent.is_some())
            .filter(|(_, t)| on(t).and_then(|l| sub.get(&l)).is_none_or(|l| l.kind.as_str() != LEVEL))
            .map(|(i, _)| i)
            .collect();
        if top.is_none() && free.is_empty() {
            return Err(bad("Nothing is drawn yet"));
        }
        let boxes: Vec<([f64; 3], [f64; 3])> = (0..sub.things.len())
            .map(|i| drawn::world_box(&solved.poses[i], [0.0; 3], sub.things[i].body.sizes().map(|v| v.quanta() as f64)))
            .collect();
        let cut = free
            .iter()
            .filter(|&&i| {
                let k = sub.things[i].kind.as_str();
                k.starts_with("floor") || k.starts_with("roof")
            })
            .map(|&i| boxes[i].0[2])
            .fold(f64::NEG_INFINITY, f64::max);
        let cut = if cut.is_finite() { cut } else { free.iter().map(|&i| boxes[i].1[2]).fold(f64::NEG_INFINITY, f64::max) };
        let top_el = top.map(|t| drawn::elevation_of(t).quanta()).unwrap_or(i64::MAX);
        let top_name = top.map(|t| t.name.clone()).unwrap_or_else(|| "Model".into());
        let verified = self.verified_in(project, &sub)?;
        let mut plan = Vec::new();
        let mut used: Vec<ProtoRef> = Vec::new();
        let tol = drawn::level_thickness().quanta() as f64;
        for (i, t) in sub.things.iter().enumerate() {
            let level = on(t).and_then(|l| sub.get(&l)).filter(|l| l.kind.as_str() == LEVEL);
            let framing = match level {
                Some(level) if top.is_some_and(|x| x.id == level.id) => true,
                Some(level) if drawn::elevation_of(level).quanta() < top_el => false,
                Some(_) => continue,
                None if top.is_none() && free.contains(&i) => boxes[i].1[2] > cut + tol,
                None => continue,
            };
            let Ok(node) = t.id.as_str().parse::<NodeRef>() else { continue };
            if let Some(made) = self.made_from(node)?
                && !used.contains(&made.proto)
            {
                used.push(made.proto);
            }
            let pose = &solved.poses[i];
            let size = t.body.sizes().map(|v| v.quanta() as f64);
            let (mut lo, mut hi) = drawn::world_box(pose, [0.0; 3], size);
            if let Some((_, d)) = verified.get(&t.id).and_then(|v| v.own(t)) {
                (lo, hi) = plan_of(lo, hi, d);
            }
            let flat = |lo: [f64; 3], hi: [f64; 3]| ([lo[0] / qin, lo[1] / qin], [hi[0] / qin, hi[1] / qin]);
            if framing {
                let (l, h) = flat(lo, hi);
                plan.push(PlanBox { lo: l, hi: h, style: PlanStyle::Outline, turned: None });
                for m in members.get(t.id.as_str()).map(|l| l.members.as_slice()).unwrap_or(&[]) {
                    let (mlo, mhi) = m.bounds();
                    let q = |c: [Length; 3]| c.map(|v| v.quanta() as f64);
                    let (mlo, mhi) = drawn::world_box(pose, q(mlo), q(mhi));
                    let (l, h) = flat(mlo, mhi);
                    // A hip runs across the plan: its own four corners.
                    let turned = m.upright().filter(|u| u.way.iter().all(|w| w.abs() > 1e-6)).map(|u| {
                        u.footprint().map(|p| {
                            let w = drawn::world_box(pose, p, p).0;
                            [w[0] / qin, w[1] / qin]
                        })
                    });
                    plan.push(PlanBox { lo: l, hi: h, style: PlanStyle::Member, turned });
                }
            } else {
                let (l, h) = flat(lo, hi);
                plan.push(PlanBox { lo: l, hi: h, style: PlanStyle::WallBelow, turned: None });
            }
        }
        // Walls first so the framing draws over them.
        plan.sort_by_key(|b| match b.style {
            PlanStyle::WallBelow => 0,
            PlanStyle::Outline => 1,
            PlanStyle::Member => 2,
        });

        let junctions = self.junctions_of(project, &sub)?;
        let joined: Vec<&JunctionDto> = junctions.iter().filter(|j| j.connected.is_some()).collect();
        let shown: Vec<&JunctionDto> = if joined.is_empty() {
            junctions
                .iter()
                .filter(|j| j.details.first().and_then(|d| all.resolve(&ProtoRef::new(d.proto.as_str())).ok()).is_some_and(|r| r.joins.iter().all(|x| x.item.port.as_str() != GENERIC_PORT)))
                .collect()
        } else {
            joined
        };
        let detail_of = |j: &JunctionDto| -> Option<String> {
            j.connected.as_ref().and_then(|c| c.proto.clone()).or_else(|| j.details.first().map(|d| d.proto.clone()))
        };
        let mut marks: Vec<(String, &JunctionDto)> = Vec::new();
        let mut callouts = Vec::new();
        for j in &shown {
            let Some(d) = detail_of(j) else { continue };
            let n = match marks.iter().position(|(p, _)| *p == d) {
                Some(n) => n,
                None => {
                    marks.push((d.clone(), *j));
                    marks.len() - 1
                }
            };
            callouts.push(Callout { at: [j.at_in[0], j.at_in[1]], mark: (n + 1).to_string() });
        }
        let mut details = Vec::new();
        for (k, (d, j)) in marks.iter().enumerate() {
            let s = self.section(p, project, JunctionQuery { a: j.a.clone(), a_port: j.a_port.clone(), b: j.b.clone(), b_port: j.b_port.clone() })?;
            let pr = ProtoRef::new(d.as_str());
            if !used.contains(&pr) {
                used.push(pr);
            }
            details.push(Detail { mark: (k + 1).to_string(), title: s.title.clone(), svg: s.svg });
        }

        let ids: Vec<NodeRef> = sub.things.iter().filter_map(|t| t.id.as_str().parse().ok()).collect();
        let name_of = |n: &NodeRef| sub.things.iter().find(|t| t.id.as_str() == n.to_string()).map(|t| t.name.clone()).unwrap_or_else(|| n.to_string());
        let mut checks: Vec<[String; 3]> = ses_system_store::types::expected(graph, project)?
            .into_iter()
            .filter(|x| ids.contains(&x.thing))
            .map(|x| [name_of(&x.thing), x.role, x.method])
            .collect();
        checks.extend(sub.things.iter().filter_map(|t| Some((t, verified.get(&t.id)?))).flat_map(|(t, v)| v.sheets.iter().map(|c| [t.name.clone(), v.state(c), c.title.clone()])));
        let mut notes: Vec<String> = Vec::new();
        let mut unchecked = false;
        for pr in &used {
            let Ok(r) = all.resolve(pr) else { continue };
            unchecked |= !r.checked;
            for n in &r.notes {
                if !notes.contains(&n.item) {
                    notes.push(n.item.clone());
                }
            }
        }
        // Kept sizes (ADR 0110): the drawn one, then the builder's options.
        for t in &sub.things {
            // The sheet's size stands, not one kept before there was a sheet.
            let name_of = |o: &str| sub.get(&ThingId::new(o)).map_or_else(|| o.to_string(), |x| x.name.clone());
            let lines = verified.get(&t.id).map(|v| v.lines(&t.name, &name_of)).unwrap_or_default();
            if !lines.is_empty() {
                notes.extend(lines);
                continue;
            }
            let kept = drawn::kept_sizes(&t.props);
            if kept.is_empty() {
                continue;
            }
            let d: usize = t.props.get(drawn::SIZE_DRAWN).and_then(|x| x.parse().ok()).unwrap_or(0);
            let shown = kept.get(d).map(|o| o.label.clone()).unwrap_or_default();
            let others: Vec<String> = kept.iter().enumerate().filter(|(i, _)| *i != d).map(|(_, o)| o.label.clone()).collect();
            notes.push(if others.is_empty() {
                format!("{}: {shown}.", t.name)
            } else {
                format!("{}: {shown} as drawn. Builder's options, any one: {}.", t.name, others.join("; "))
            });
        }
        let project_name = self.work.summary(project).map(|x| x.name).unwrap_or_default();
        Ok(crate::drawn::sheet::svg(&Sheet {
            project: project_name,
            number: "S1".into(),
            title: format!("{top_name} framing plan and details"),
            plan_title: format!("{top_name} framing plan"),
            plan,
            callouts,
            details,
            checks,
            notes,
            unchecked,
            date: String::new(),
        }))
    }

    /// The sheet as a one-page PDF.
    pub fn sheet_pdf(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<u8>> {
        let svg = self.sheet(p, project)?;
        crate::drawn::pdf::from_svg(&svg).map_err(SesError::Internal)
    }

    /// A drawn thing's properties (ADR 0093).
    pub fn thing_props(&self, p: &Principal, project: NodeRef, thing: &str) -> SesResult<ThingPropsDto> {
        self.access(p, project)?;
        let graph = self.graph.as_ref();
        let saved = self.system().load(p, project)?;
        let t = saved.model.get(&ThingId::new(thing)).ok_or_else(|| SesError::NotFound(format!("{thing} is not in this project")))?;
        let node: NodeRef = thing.parse().map_err(|_| bad(format!("{thing} is not a saved thing")))?;
        let made = self.made_from(node)?.ok_or_else(|| bad(format!("{} is a plain shape, at the size it was read. The library has no part for it yet, so it has no values to change here.", t.name)))?;
        let all = self.protos_of(project)?;
        let r = all.resolve(&made.proto).map_err(bad)?;
        let mine = protos::overrides(graph, node)?;
        let values = self.values_of(node, Some(t.body.sizes()))?;
        let facts = drawn::roof::notes(&r, &values, &t.body).1;
        let values = values
            .into_iter()
            .map(|v| {
                let here = matches!(v.source, ses_system::Source::Here);
                let worth = match &v.worth {
                    ses_system::Worth::Formula(n) => format!("= {}", ses_units::Format::default_for(ses_units::System::Imperial).format(Length::from_in_f64(*n))),
                    ses_system::Worth::Bad(why) => format!("! {why}"),
                    _ => String::new(),
                };
                ThingValueDto {
                    default: if here { r.param(&v.name).map(|x| x.item.text.clone()) } else { None },
                    from: match &v.source {
                        ses_system::Source::Here => "here".into(),
                        ses_system::Source::Proto(id) => id.as_str().to_string(),
                    },
                    name: v.name,
                    text: v.text,
                    worth,
                }
            })
            .collect();
        let _ = mine;
        let kinds = self.kind_library();
        let mut alternatives = Vec::new();
        let mut family: Vec<String> = r.chain.iter().map(|c| c.as_str().to_string()).collect();
        let root = r.chain.last().cloned();
        for id in all.protos.keys() {
            let Ok(o) = all.resolve(id) else { continue };
            if *id != made.proto && o.draw_by == r.draw_by && (kinds.is_a(&o.kind, &r.kind) || kinds.is_a(&r.kind, &o.kind)) {
                alternatives.push(DetailOfferDto { proto: id.as_str().to_string(), name: o.name.clone() });
            }
            if root.is_some() && o.chain.last() == root.as_ref() && !family.contains(&id.as_str().to_string()) {
                family.push(id.as_str().to_string());
            }
        }
        let full = protos::made_from(graph, node)?.map(|m| m.proto).unwrap_or_else(|| made.proto.clone());
        let now = graph.version(&protos::proto_node(&full))?;
        let pl = t.place.clone();
        Ok(ThingPropsDto {
            revision: saved.revision,
            at_in: pl.as_ref().map(|x| [x.at[0].to_in_f64(), x.at[1].to_in_f64()]).unwrap_or_default(),
            length_in: matches!(t.body, ses_system::Body::Box { .. }).then(|| t.body.sizes()[0].to_in_f64()),
            turn: pl.as_ref().map(|x| x.turn).unwrap_or(0),
            in_wall_in: crate::drawn::openings::rough(&t).and(t.parent.as_ref()).and_then(|w| saved.model.get(w)).map(|w| w.body.sizes()[0].to_in_f64()),
            id: thing.to_string(),
            name: t.name.clone(),
            kind: t.kind.as_str().to_string(),
            proto: made.proto.as_str().to_string(),
            proto_name: r.name.clone(),
            out_of_date: made.pinned < now,
            checked: r.checked,
            values,
            facts,
            alternatives,
            family,
            loads: self.loads_on(project, &saved, thing)?,
            sizing: self.sizing_of(project, &saved, thing, &r)?,
        })
    }

    /// What the member calculators offer for a drafted beam or column from
    /// its loads, and the options kept on it (ADR 0110).
    fn sizing_of(&self, project: NodeRef, saved: &ses_system_store::Saved, thing: &str, r: &ses_system::Resolved) -> SesResult<Option<crate::dto::SizingDto>> {
        use crate::drawn::size::{self, End};
        let Some(model) = Self::model_id(saved) else { return Ok(None) };
        let sub = drawn::sub_model(&saved.model, &model);
        let Some(t) = sub.get(&ThingId::new(thing)) else { return Ok(None) };
        let kind = t.kind.as_str();
        let is_beam = kind.contains("beam");
        let is_column = kind.contains("column") || kind.contains("post");
        if !is_beam && !is_column {
            return Ok(None);
        }
        let solved = ses_system::solve(&sub, &self.kind_library());
        let areas = self.areas_of(project)?;
        let l = drawn::loads::loads(&sub, &solved, &areas, &self.bearing_in(project)?, &sloped(self.graph.as_ref(), project, &sub, &solved)?.0, &t.id);
        let wood: ses_wood::WoodStock = self.building.wood(project)?.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        let starts: ses_wood::SheetStarts = self.building.sheet_starts(project)?.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        let steel = r.chain.iter().any(|c| c.as_str().contains("steel"));
        let mut s = if steel {
            size::Sizing { notes: vec!["Steel has no calculator yet: size it by hand and keep it here".into()], ..Default::default() }
        } else if is_beam {
            let end = |id: &ThingId| {
                let k = sub.get(id).map(|x| x.kind.as_str().to_string()).unwrap_or_default();
                if k.contains("column") || k.contains("post") {
                    End::Post
                } else if k.contains("wall") && !k.contains("icf") && !k.contains("concrete") {
                    End::Wall
                } else {
                    End::Hard
                }
            };
            let ends: Vec<End> = l.supports.iter().map(end).collect();
            let a = ends.first().copied().unwrap_or(End::Hard);
            let b = ends.last().copied().unwrap_or(a);
            size::beam(&l, [a, b], &wood, &starts)
        } else {
            size::column(&l, &wood)
        };
        s.notes.extend(l.notes.iter().cloned());
        let offer = |o: &size::Offer| crate::dto::SizeOfferDto { family: o.family.clone(), label: o.label.clone(), width_in: o.width_in, depth_in: o.depth_in, ratio: o.ratio, governs: o.governs.clone() };
        let kept = drawn::kept_sizes(&t.props);
        let signature = drawn::loads_signature(&l);
        let recheck = !kept.is_empty() && t.props.get(drawn::SIZE_LOADS).is_some_and(|x| *x != signature);
        Ok(Some(crate::dto::SizingDto {
            method: s.method.clone(),
            offers: s.offers.iter().map(offer).collect(),
            drawn: t.props.get(drawn::SIZE_DRAWN).and_then(|x| x.parse().ok()).filter(|&i: &usize| i < kept.len()),
            kept,
            recheck,
            notes: s.notes,
        }))
    }

    pub(super) fn areas_of(&self, project: NodeRef) -> SesResult<Vec<drawn::loads::Area>> {
        Ok(self
            .building
            .surface_loads(project)?
            .into_iter()
            .map(|a| drawn::loads::Area { id: a.id, kind: a.kind, name: a.name, psf: a.psf })
            .collect())
    }

    /// Keep size options on a drafted thing (builder options): the drawn
    /// one sets its box (thickness across, height up; a column's width
    /// too), the others print as alternates (ADR 0110).
    pub fn keep_sizes(&self, p: &Principal, project: NodeRef, thing: &str, body: crate::dto::KeepSizesRequest) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            self.edit_access(p, project)?;
            let saved = self.system().load(p, project)?;
            if saved.revision != body.revision {
                return Err(SesError::Conflict("The model changed since you opened it. Reload.".into()));
            }
            if !body.keep.is_empty() && body.drawn >= body.keep.len() {
                return Err(bad("Pick which kept option is drawn"));
            }
            let model_id = Self::model_id(&saved).ok_or_else(|| bad("This project has no drawn model"))?;
            let sub = drawn::sub_model(&saved.model, &model_id);
            let id = ThingId::new(thing);
            let t0 = sub.get(&id).ok_or_else(|| bad(format!("{thing} is not drawn")))?;
            let column = t0.kind.as_str().contains("column") || t0.kind.as_str().contains("post");
            let solved = ses_system::solve(&sub, &self.kind_library());
            let l = drawn::loads::loads(&sub, &solved, &self.areas_of(project)?, &self.bearing_in(project)?, &sloped(self.graph.as_ref(), project, &sub, &solved)?.0, &id);
            let mut model = saved.model.clone();
            let t = model.things.iter_mut().find(|t| t.id == id).ok_or_else(|| bad("Not drawn"))?;
            t.props.retain(|k, _| !k.starts_with(drawn::SIZE));
            for (i, o) in body.keep.iter().enumerate() {
                t.props.insert(format!("{}{i}", drawn::SIZE_OPTION), drawn::kept_text(o));
            }
            if !body.keep.is_empty() {
                t.props.insert(drawn::SIZE_DRAWN.into(), body.drawn.to_string());
                t.props.insert(drawn::SIZE_LOADS.into(), drawn::loads_signature(&l));
            }
            let done = self.system().save(p, project, saved.revision, saved.root.as_ref(), &model, &saved.flows)?;
            let Some(o) = body.keep.get(body.drawn) else { return self.drawn_of(project, &done) };
            let node: NodeRef = thing.parse().map_err(|_| bad(format!("{thing} is not a saved thing")))?;
            let names: Vec<String> = self.values_of(node, None)?.into_iter().map(|v| v.name).collect();
            let inch = |x: f64| format!("{x:.3}\"");
            let mut set: Vec<(String, Option<String>)> = Vec::new();
            for (name, v) in [("thickness", o.width_in), (if column { "width" } else { "height" }, o.depth_in)] {
                if names.iter().any(|n| n == name) {
                    set.push((name.to_string(), Some(inch(v))));
                }
            }
            if !set.is_empty() {
                protos::set_values_and_fit(&self.system(), self.graph.as_ref(), p, project, done.revision, &id, &set)?;
            }
            let saved = self.system().load(p, project)?;
            self.drawn_of(project, &saved)
        })
    }

    /// What a drawn thing carries, from its links and the project's
    /// Building criteria (ADR 0110).
    pub(crate) fn loads_on(&self, project: NodeRef, saved: &ses_system_store::Saved, thing: &str) -> SesResult<Option<crate::dto::ThingLoadsDto>> {
        let Some(model) = Self::model_id(saved) else { return Ok(None) };
        let sub = drawn::sub_model(&saved.model, &model);
        if sub.index(&ThingId::new(thing)).is_none() {
            return Ok(None);
        }
        let solved = ses_system::solve(&sub, &self.kind_library());
        let l = drawn::loads::loads(&sub, &solved, &self.areas_of(project)?, &self.bearing_in(project)?, &sloped(self.graph.as_ref(), project, &sub, &solved)?.0, &ThingId::new(thing));
        if l.supports.is_empty() && l.uniform.is_empty() && l.points.is_empty() {
            return Ok(None);
        }
        let name = |id: &ThingId| sub.get(id).map(|t| t.name.clone()).unwrap_or_else(|| id.as_str().to_string());
        let mut lines: Vec<crate::dto::LoadLineDto> = l
            .uniform
            .iter()
            .map(|u| crate::dto::LoadLineDto { load: u.load.clone(), plf: Some(u.plf), lb: None, at_in: None, from: name(&u.from), why: u.why.clone() })
            .collect();
        lines.extend(l.points.iter().map(|q| crate::dto::LoadLineDto { load: q.load.clone(), plf: None, lb: Some(q.lb), at_in: Some(q.at_in), from: name(&q.from), why: q.why.clone() }));
        Ok(Some(crate::dto::ThingLoadsDto {
            span_in: l.span_in,
            length_in: l.length_in,
            supports: l.supports.iter().map(name).collect(),
            lines,
            totals: l.totals().into_iter().collect(),
            notes: l.notes.clone(),
        }))
    }

    /// Set or clear values on a drawn thing; its body follows.
    pub fn set_thing_values(&self, p: &Principal, project: NodeRef, thing: &str, body: SetValuesRequest) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            self.edit_access(p, project)?;
            let set: Vec<(String, Option<String>)> = body
                .set
                .into_iter()
                .map(|(n, t)| (n, t.map(|x| x.trim().to_string()).filter(|x| !x.is_empty())))
                .map(|(n, t)| if n == "pitch" { (n, t.map(|x| drawn::roof::pitch(&x))) } else { (n, t) })
                .collect();
            self.give_connector_values(project, thing, &set)?;
            let rev = protos::set_values_and_fit(&self.system(), self.graph.as_ref(), p, project, body.revision, &ThingId::new(thing), &set)?;
            self.note_openings(p, project, rev)
        })
    }

    /// Make a drawn thing from another prototype.
    pub fn change_thing_proto(&self, p: &Principal, project: NodeRef, thing: &str, body: ChangeProtoRequest) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            self.edit_access(p, project)?;
            let to = self.own(project, body.proto.as_str())?;
            let (rev, _) = protos::change_proto(&self.system(), self.graph.as_ref(), p, project, body.revision, &ThingId::new(thing), &to)?;
            let rev = protos::play_own_role(&self.system(), self.graph.as_ref(), p, project, rev, &ThingId::new(thing), &to)?.unwrap_or(rev);
            self.note_openings(p, project, rev)
        })
    }

    /// Take the prototype's newest version on a drawn thing.
    pub fn update_thing(&self, p: &Principal, project: NodeRef, thing: &str, revision: u64) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            self.edit_access(p, project)?;
            let id = ThingId::new(thing);
            let rev = protos::update_pin(&self.system(), self.graph.as_ref(), p, project, revision, &id)?;
            let rev = protos::fit(&self.system(), self.graph.as_ref(), p, project, rev, &id)?;
            self.note_openings(p, project, rev)
        })
    }

    /// Save what was changed on a thing as a variation of its prototype.
    pub fn save_variation(&self, p: &Principal, project: NodeRef, thing: &str, body: VariationRequest) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            self.edit_access(p, project)?;
            let id = body.id.trim();
            if id.is_empty() || id.contains(char::is_whitespace) {
                return Err(bad("A variation needs an id with no spaces, like wall/wood-2x6-16-mine"));
            }
            let name = if body.name.trim().is_empty() { id } else { body.name.trim() };
            protos::save_as_variation(&self.system(), self.graph.as_ref(), p, project, body.revision, &ThingId::new(thing), &library::owned(project, id), name)?;
            let saved = self.system().load(p, project)?;
            self.drawn_of(project, &saved)
        })
    }

    /// Move, stretch or turn a drawn thing on its level.
    pub fn place_thing(&self, p: &Principal, project: NodeRef, thing: &str, body: PlaceRequest) -> SesResult<DrawnDto> {
        self.place_thing_by(p, project, thing, body, Length::ZERO)
    }

    /// [`Self::place_thing`], and slide the openings in it `slide` along: a
    /// wall stretched from its start keeps its doors where they stand.
    fn place_thing_by(&self, p: &Principal, project: NodeRef, thing: &str, body: PlaceRequest, slide: Length) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            self.edit_access(p, project)?;
            let saved = self.system().load(p, project)?;
            if saved.revision != body.revision {
                return Err(SesError::Conflict(format!("The model changed since you opened it (revision {} is newer than {}). Reload.", saved.revision, body.revision)));
            }
            let id = ThingId::new(thing);
            if saved.model.get(&id).and_then(drawn::openings::rough).is_some() {
                return self.place_opening(p, project, &saved, &id, &body);
            }
            let mut model = saved.model.clone();
            for o in model.things.iter_mut().filter(|t| t.parent.as_ref() == Some(&id) && drawn::openings::rough(t).is_some()) {
                if let Some(pl) = o.place.as_mut() {
                    pl.at[0] += slide;
                }
            }
            let t = model.things.iter_mut().find(|t| t.id == id).ok_or_else(|| bad(format!("{thing} is not in this project")))?;
            let pl = t.place.as_mut().ok_or_else(|| bad(format!("{} is not placed on anything", t.name)))?;
            if let Some([u, v]) = body.at_in {
                if !(u.is_finite() && v.is_finite()) {
                    return Err(bad("A position must be numbers"));
                }
                pl.at = [Length::from_in_f64(u), Length::from_in_f64(v)];
            }
            if let Some(turn) = body.turn {
                pl.turn = turn % 4;
            }
            if let Some(l) = body.length_in {
                if drawn::is_built(t.kind.as_str()) {
                    return Err(bad(format!("Go inside {} to change its sizes", t.name)));
                }
                if !(l.is_finite() && l > 0.0) {
                    return Err(bad("A length must be more than zero"));
                }
                if !matches!(t.body, ses_system::Body::Box { .. }) {
                    return Err(bad(format!("{} is an outline: change its corners, not a length", t.name)));
                }
                t.body = t.body.resized(0, Length::from_in_f64(l)).map_err(bad)?;
            }
            drawn::openings::note(&mut model);
            let done = self.system().save(p, project, saved.revision, saved.root.as_ref(), &model, &saved.flows)?;
            self.drawn_of(project, &done)
        })
    }

    /// Take a drawn thing out of the model, with what is inside it and
    /// every connection that joins it to something.
    pub fn delete_thing(&self, p: &Principal, project: NodeRef, thing: &str, revision: u64) -> SesResult<DrawnDto> {
        self.journaled(p, project, || self.delete_thing_now(p, project, thing, revision))
    }

    /// Delete without journaling (the caller's edit is).
    pub(super) fn delete_thing_now(&self, p: &Principal, project: NodeRef, thing: &str, revision: u64) -> SesResult<DrawnDto> {
        self.delete_things_now(p, project, &[thing.to_string()], revision)
    }

    /// Delete several without journaling.
    pub(super) fn delete_things_now(&self, p: &Principal, project: NodeRef, things: &[String], revision: u64) -> SesResult<DrawnDto> {
        self.edit_access(p, project)?;
        let graph = self.graph.as_ref();
        let saved = self.system().load(p, project)?;
        if saved.revision != revision {
            return Err(SesError::Conflict(format!("The model changed since you opened it (revision {} is newer than {revision}). Reload.", saved.revision)));
        }
        let mut gone: Vec<ThingId> = Vec::new();
        // What was brought in has a document from before: it goes back there.
        let mut back: Vec<ThingId> = Vec::new();
        for thing in things {
            let id = ThingId::new(thing.as_str());
            let t = saved.model.get(&id).ok_or_else(|| bad(format!("{thing} is not in this project")))?;
            if matches!(t.kind.as_str(), MODEL | LEVEL) {
                return Err(bad("Levels and the model itself are not deleted here"));
            }
            if super::built::was_brought(t) { back.push(id) } else { gone.push(id) }
            if let Ok(node) = thing.parse::<NodeRef>() {
                for j in protos::connections_at(graph, node)? {
                    gone.push(ThingId::new(j.conn.to_string()));
                }
            }
        }
        // And everything inside what goes.
        let mut k = 0;
        while k < gone.len() {
            let parent = gone[k].clone();
            for c in saved.model.things.iter().filter(|c| c.parent.as_ref() == Some(&parent)) {
                if !gone.contains(&c.id) {
                    gone.push(c.id.clone());
                }
            }
            k += 1;
        }
        let mut model = saved.model.clone();
        model.things.retain(|t| !gone.contains(&t.id));
        // Links to what went go too (a floor that bore on a deleted wall
        // now bears on nothing there; ADR 0110).
        for t in &mut model.things {
            t.rels.retain(|r| !gone.contains(&r.to) && !back.contains(&r.to));
            if back.contains(&t.id) {
                super::built::take_out(t, saved.root.clone());
            }
        }
        drawn::openings::note(&mut model);
        let done = self.system().save(p, project, saved.revision, saved.root.as_ref(), &model, &saved.flows)?;
        self.leave_groups(&back)?;
        self.drawn_of(project, &done)
    }

    /// Make a variation of library prototype `of` holding only the
    /// values it changes; it starts unchecked.
    pub fn new_variation(&self, p: &Principal, project: NodeRef, body: NewVariation) -> SesResult<Vec<ProtoDto>> {
        self.edit_access(p, project)?;
        let graph = self.graph.as_ref();
        let of = body.of.trim().to_string();
        let parent = ProtoRef::new(of.as_str());
        let all = self.protos_of(project)?;
        let r = all.resolve(&parent).map_err(bad)?;
        let id = body.id.trim();
        if id.is_empty() || id.contains(char::is_whitespace) {
            return Err(bad("A variation needs an id with no spaces"));
        }
        if all.protos.contains_key(&ProtoRef::new(id)) {
            return Err(SesError::Conflict(format!("There is already a prototype {id}")));
        }
        let mut set = BTreeMap::new();
        for (k, v) in body.set {
            let (k, v) = (k.trim().to_string(), v.trim().to_string());
            if v.is_empty() {
                continue;
            }
            if r.param(&k).is_none() {
                return Err(bad(format!("{of} has no value {k}")));
            }
            set.insert(k, v);
        }
        if set.is_empty() {
            return Err(bad("A variation changes at least one value"));
        }
        let name = if body.name.trim().is_empty() { id } else { body.name.trim() };
        // In the project, deriving from the project's own copy (ADR 0101).
        let parent = self.own(project, parent.as_str())?;
        let id = library::owned(project, id);
        protos::save_proto(graph, &ses_system::Prototype::variation(id, name, &parent, &set))?;
        self.project_protos(p, project)
    }

    /// Copy `body.proto` into the project: from the office library, or
    /// from project `body.from_project` when given (ADR 0101).
    pub fn copy_proto(&self, p: &Principal, project: NodeRef, body: ProtoAction) -> SesResult<Vec<ProtoDto>> {
        self.edit_access(p, project)?;
        let proto = ProtoRef::new(body.proto.trim());
        if body.from_project.trim().is_empty() {
            self.own(project, proto.as_str())?;
        } else {
            let source: NodeRef = body.from_project.trim().parse().map_err(|_| bad("Pick a project to copy from"))?;
            // Only a project the person may open is a source.
            self.access(p, source)?;
            library::copy_from_project(self.graph.as_ref(), project, source, &proto)?;
        }
        self.project_protos(p, project)
    }

    /// One prototype of the project's library as a bigraph (ADR 0102),
    /// what it holds nested `depth` deep.
    pub fn proto_graph(&self, p: &Principal, project: NodeRef, proto: &str, depth: usize) -> SesResult<ses_bigraph::Bigraph> {
        self.access(p, project)?;
        let all = self.protos_of(project)?;
        ses_system::bigraph::of_proto(&all, &ProtoRef::new(proto.trim()), depth.min(4)).map_err(bad)
    }

    /// Change one prototype of the project's library through its graph:
    /// on the project's own copy (copied in first), never the office's.
    pub fn edit_proto(&self, p: &Principal, project: NodeRef, body: ProtoEditRequest) -> SesResult<Vec<ProtoDto>> {
        self.edit_access(p, project)?;
        let proto = ProtoRef::new(body.proto.trim());
        use ses_system::bigraph::Edit;
        let kind = match &body.edit {
            Edit::SetPortKind { kind, .. } => Some(kind),
            Edit::SetPattern { field, text, .. } if field == "kind" => Some(text),
            _ => None,
        };
        if let Some(k) = kind
            && self.kind_library().get(&ses_system::KindRef::new(k.trim())).is_none()
        {
            return Err(bad(format!("There is no kind {k}")));
        }
        library::edit(self.graph.as_ref(), project, &proto, &body.edit)?;
        // It must still resolve and lay out.
        self.protos_of(project)?.resolve(&proto).map_err(bad)?;
        self.project_protos(p, project)
    }

    /// A drawn thing as a bigraph: its prototype's graph with the thing's
    /// own values, each pattern's member count, and the members split out
    /// of it as nodes of their own.
    pub fn thing_graph(&self, p: &Principal, project: NodeRef, thing: &str) -> SesResult<ses_bigraph::Bigraph> {
        self.access(p, project)?;
        let saved = self.system().load(p, project)?;
        let t = saved.model.get(&ThingId::new(thing)).ok_or_else(|| bad(format!("{thing} is not drawn")))?.clone();
        let node: NodeRef = thing.parse().map_err(|_| bad(format!("{thing} is not a thing")))?;
        let made = self.made_from(node)?.ok_or_else(|| bad(format!("{} is not made from a prototype", t.name)))?;
        let all = self.protos_of(project)?;
        let mut g = ses_system::bigraph::of_proto(&all, &made.proto, 2).map_err(bad)?;
        g.nodes[0].id = thing.to_string();
        g.nodes[0].label = t.name.clone();
        for v in self.values_of(node, Some(t.body.sizes()))? {
            if let Some(i) = g.find(&format!("value:{}", v.name)) {
                g.nodes[i].fields.insert("text".into(), v.text.clone());
                if matches!(v.source, ses_system::Source::Here) {
                    g.nodes[i].fields.insert("by".into(), "here".into());
                }
            }
        }
        let r = all.resolve(&made.proto).map_err(bad)?;
        let values = self.values_of(node, Some(t.body.sizes()))?;
        let (mut members, _) = drawn::members(&r, &values, &t.body);
        let holes = self.framed_openings(&saved.model, &t.id)?;
        if !holes.is_empty() {
            drawn::openings::frame(&mut members, &holes, t.body.sizes()[0]);
        }
        let mut count: BTreeMap<String, usize> = BTreeMap::new();
        for m in &members {
            *count.entry(m.maker.clone()).or_default() += 1;
        }
        for (name, n) in &count {
            if let Some(i) = g.find(&format!("pattern:{name}")) {
                g.nodes[i].fields.insert(ses_bigraph::COUNT.into(), n.to_string());
            }
        }
        for ((pattern, index), size) in drawn::splits_of(&t) {
            if let Some(i) = g.find(&format!("pattern:{pattern}")) {
                g.split(i, index, [("size".to_string(), size)].into()).map_err(bad)?;
            }
        }
        Ok(g)
    }

    /// Split one member out of a drawn thing's pattern with a size of its
    /// own (an empty size puts it back with the rest).
    pub fn split_member(&self, p: &Principal, project: NodeRef, thing: &str, body: SplitRequest) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            self.edit_access(p, project)?;
            let saved = self.system().load(p, project)?;
            if saved.revision != body.revision {
                return Err(SesError::Conflict("The model changed since you opened it. Reload.".into()));
            }
            let graph = self.thing_graph(p, project, thing)?;
            let pattern = graph.find(&format!("pattern:{}", body.pattern)).ok_or_else(|| bad(format!("It has no pattern {}", body.pattern)))?;
            let count: usize = graph.nodes[pattern].fields.get(ses_bigraph::COUNT).and_then(|c| c.parse().ok()).unwrap_or(0);
            if body.index >= count {
                return Err(bad(format!("{} has {count} members", body.pattern)));
            }
            let size = body.size.trim();
            if !size.is_empty() && drawn::section_size(size).is_none() {
                return Err(bad(format!("\"{size}\" is not a size the drawing knows (2x8, 1 3/4\" x 11 7/8\" LVL)")));
            }
            let mut model = saved.model.clone();
            let t = model.things.iter_mut().find(|t| t.id.as_str() == thing).ok_or_else(|| bad("Not drawn"))?;
            let key = format!("{}{}.{}", drawn::SPLIT, body.pattern, body.index);
            if size.is_empty() {
                t.props.remove(&key);
            } else {
                t.props.insert(key, size.to_string());
            }
            let done = self.system().save(p, project, saved.revision, saved.root.as_ref(), &model, &saved.flows)?;
            self.drawn_of(project, &done)
        })
    }

    /// Other projects the person may open that own prototypes, each with
    /// its own ids: where a copy between projects can come from.
    pub fn proto_sources(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<ProtoSourceDto>> {
        self.access(p, project)?;
        let all = protos::load_protos(self.graph.as_ref())?;
        let mut by: BTreeMap<NodeRef, Vec<String>> = BTreeMap::new();
        for id in all.protos.keys() {
            if let Some(o) = library::owner(id)
                && o != project
            {
                by.entry(o).or_default().push(library::base(id).as_str().to_string());
            }
        }
        let mut out = Vec::new();
        for (o, protos) in by {
            if self.access(p, o).is_err() {
                continue;
            }
            let Ok(s) = self.work.summary(o) else { continue };
            out.push(ProtoSourceDto { project: o.to_string(), code: s.code, name: s.name, protos });
        }
        Ok(out)
    }

    /// Take the newer version of what the project's `body.proto` was
    /// copied from. Things made from it show as out of date until each
    /// is updated.
    pub fn take_proto_update(&self, p: &Principal, project: NodeRef, body: ProtoAction) -> SesResult<Vec<ProtoDto>> {
        self.edit_access(p, project)?;
        library::take_update(self.graph.as_ref(), project, &ProtoRef::new(body.proto.trim()))?;
        self.project_protos(p, project)
    }

    /// Save the project's `body.proto` to the office library, on purpose.
    pub fn proto_to_office(&self, p: &Principal, project: NodeRef, body: ProtoAction) -> SesResult<Vec<ProtoDto>> {
        self.edit_access(p, project)?;
        if !crate::drafts(p) {
            return Err(SesError::Forbidden("Only admins, engineers and drafters change the company library".into()));
        }
        let proto = ProtoRef::new(body.proto.trim());
        if !self.lib_of(project)?.owns(&proto) {
            return Err(bad(format!("This project has no copy of {proto}")));
        }
        library::save_to_office(self.graph.as_ref(), project, &proto)?;
        self.project_protos(p, project)
    }

    /// The drawn model in 3D: each thing as the members its prototype
    /// lays out.
    pub fn drawn_scene(&self, p: &Principal, project: NodeRef) -> SesResult<ses_view::Scene> {
        self.access(p, project)?;
        let saved = self.system().load(p, project)?;
        let Some(model) = Self::model_id(&saved) else {
            return Err(SesError::NotFound(
                "This project has no drawn model yet: add a level first.".into(),
            ));
        };
        let mut sub = drawn::sub_model(&saved.model, &model);
        // Generic elements show as see-through boxes (ADR 0110).
        for t in sub.things.iter_mut() {
            let generic = t
                .id
                .as_str()
                .parse::<NodeRef>()
                .ok()
                .and_then(|n| self.made_from(n).ok().flatten())
                .is_some_and(|m| is_generic(&m.proto));
            if generic {
                t.props.insert(crate::scene::GENERIC.into(), "yes".into());
            }
        }
        let members: BTreeMap<String, Vec<Made>> = self
            .members_of(project, &sub)?
            .into_iter()
            .map(|(k, l)| (k, l.members))
            .collect();
        let name = self
            .work
            .summary(project)
            .map(|x| x.name)
            .unwrap_or_default();
        let mut scene = crate::scene::from_things_with(
            &name,
            &sub,
            &model,
            &self.kind_library(),
            &members,
        );
        let solved = ses_system::solve(&sub, &self.kind_library());
        // What its sheet sized is drawn at that size (ADR 0180).
        for (id, v) in self.verified_in(project, &sub)? {
            let Some(t) = sub.get(&id) else { continue };
            crate::scene::add_verified(&mut scene, id.as_str(), &v, v.own(t).map(|(_, d)| d));
        }
        // A joined detail is where its things meet; it is not lost.
        let details: Vec<&str> = sub.things.iter().filter(|t| t.kind.as_str().starts_with("connection")).map(|t| t.id.as_str()).collect();
        scene.notes.retain(|n| !(n.contains("is not related to any thing yet") && details.iter().any(|d| n.starts_with(d))));
        for h in self.hardware_of(project, &sub, &solved)? {
            crate::scene::add_hardware(&mut scene, &h.wall, &h.said.connection, &h.laid);
        }
        for (wall, (_, laid)) in self.corners_of(project, &sub, &solved)?.walls {
            crate::scene::add_corners(&mut scene, &wall, &laid);
        }
        self.add_built(&mut scene, &saved.model, &sub);
        Ok(scene)
    }
}

/// The sloped roofs of a drawn model (ADR 0189): how each that spans one way
/// spans, and every one's members, by its id.
pub(super) fn sloped(graph: &dyn Graph, project: NodeRef, sub: &ses_system::Model, solved: &ses_system::Solved) -> SesResult<(drawn::loads::Roofs, BTreeMap<String, Vec<Made>>)> {
    let mut out = (drawn::loads::Roofs::new(), BTreeMap::new());
    let mut lib = None;
    for (i, t) in sub.things.iter().enumerate().filter(|(_, t)| t.kind.as_str().starts_with("roof")) {
        let (Ok(node), Some(pose)) = (t.id.as_str().parse::<NodeRef>(), solved.poses.get(i)) else { continue };
        let Some(from) = protos::made_from(graph, node)? else { continue };
        let protos = &match &mut lib {
            Some(l) => l,
            none => none.insert(library::library(graph, project)?),
        }
        .protos;
        let Ok(r) = protos.resolve(&library::base(&from.proto)) else { continue };
        if !drawn::roof::is_sloped(&r) {
            continue;
        }
        let values = ses_system::values_in(&r, &protos::overrides(graph, node)?, Some(t.body.sizes()));
        let made = drawn::members(&r, &values, &t.body).0;
        if let Some(runs) = drawn::roof::runs(&r, &values, &made, pose) {
            out.0.insert(t.id.clone(), runs);
        }
        out.1.insert(t.id.as_str().to_string(), made);
    }
    Ok(out)
}

/// The joists each floor of a drawn model is made of (ADR 0209), read from
/// the members its assembly lays out.
pub(super) fn joists(graph: &dyn Graph, project: NodeRef, sub: &ses_system::Model, solved: &ses_system::Solved) -> SesResult<BTreeMap<ThingId, crate::scan::model::Joists>> {
    let mut out = BTreeMap::new();
    let mut lib = None;
    for (i, t) in sub.things.iter().enumerate().filter(|(_, t)| t.kind.as_str().starts_with("floor") && t.kind.as_str() != "floor/deck") {
        let (Ok(node), Some(pose)) = (t.id.as_str().parse::<NodeRef>(), solved.poses.get(i)) else { continue };
        let Some(from) = protos::made_from(graph, node)? else { continue };
        let protos = &match &mut lib {
            Some(l) => l,
            none => none.insert(library::library(graph, project)?),
        }
        .protos;
        let Ok(r) = protos.resolve(&library::base(&from.proto)) else { continue };
        let values = ses_system::values_in(&r, &protos::overrides(graph, node)?, Some(t.body.sizes()));
        if let Some(j) = drawn::floor_joists(&r, &values, &t.body, pose) {
            out.insert(t.id.clone(), j);
        }
    }
    Ok(out)
}

/// A generic element's prototype (ADR 0110): drafted with no system yet.
pub(crate) fn is_generic(proto: &ProtoRef) -> bool {
    proto.as_str().starts_with("generic/")
}

/// A thing's box on plan (quanta) at the size its sheet settled on, about
/// the middle it was drawn at.
fn plan_of(mut lo: [f64; 3], mut hi: [f64; 3], size: drawn::Sized) -> ([f64; 3], [f64; 3]) {
    let long = usize::from(hi[1] - lo[1] > hi[0] - lo[0]);
    let mut want = [None, None];
    match size {
        drawn::Sized::Beam([b, _]) => want[1 - long] = Some(b),
        drawn::Sized::Post([b, d]) => (want[1 - long], want[long]) = (Some(b), Some(d)),
        drawn::Sized::Footing { plan: (w, l), .. } => (want[1 - long], want[long]) = (Some(w), l),
    }
    for k in 0..2 {
        if let Some(v) = want[k] {
            let (mid, half) = ((lo[k] + hi[k]) / 2.0, v * ses_units::length::Q_PER_IN as f64 / 2.0);
            (lo[k], hi[k]) = (mid - half, mid + half);
        }
    }
    (lo, hi)
}

/// A body as a box in the section's coordinates.
fn plane_box(plane: &Plane, b: &Piece) -> ([f64; 2], [f64; 2]) {
    ([b.lo[plane.u], b.lo[plane.v]], [b.hi[plane.u], b.hi[plane.v]])
}
