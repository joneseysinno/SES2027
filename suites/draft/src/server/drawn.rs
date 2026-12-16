//! A model drawn from prototypes (ADR 0086): the library's prototypes,
//! levels to draw on, drawing with a prototype, and the scene with each
//! thing's members laid out.

use std::collections::BTreeMap;

use ses_ports::{NodeRef, Principal, SesError, SesResult};
use ses_system::{Level, Made, ProtoRef, Thing, ThingId};
use ses_system_store::Saved;
use ses_system_store::protos::{self, Gesture};
use ses_units::Length;

use super::DraftService;
use super::design::PROJECT_ROOT;
use crate::drawn::{self, LEVEL, MODEL};
use crate::dto::{
    ConnectRequest, ConnectionDto, DetailOfferDto, DrawRequest, DrawnDto, DrawnThingDto,
    JunctionDto, LevelDto, NewLevel, ProtoDto, ProtoValueDto,
};

/// Each thing's members and what could not be drawn, by thing id.
type Members = BTreeMap<String, (Vec<Made>, Vec<String>)>;

/// Ports closer than this (quanta: one inch) touch.
const TOUCH_Q: f64 = ses_units::length::Q_PER_IN as f64;
/// ...and must touch along more than this (a foot), so a wall's end
/// grazing a floor's side is not a junction.
const ALONG_Q: f64 = 12.0 * ses_units::length::Q_PER_IN as f64;

/// The root port kind: a detail joining this takes any port.
const GENERIC_PORT: &str = "port";

/// A new level is this big until something is drawn past it.
const LEVEL_FT: i64 = 60;

fn bad(message: impl Into<String>) -> SesError {
    SesError::Invalid(message.into())
}

impl DraftService {
    fn kind_library(&self) -> ses_system::Library {
        ses_system::load(self.graph.as_ref())
            .ok()
            .filter(|l| !l.kinds.is_empty())
            .or_else(|| ses_system::builtin().ok())
            .unwrap_or_else(|| ses_system::Library::new(Vec::new()))
    }

    /// Every prototype in the library, systems first.
    pub fn protos(&self) -> SesResult<Vec<ProtoDto>> {
        let all = protos::load_protos(self.graph.as_ref())?;
        let mut out = Vec::new();
        for id in all.protos.keys() {
            let r = all.resolve(id).map_err(bad)?;
            let p = &all.protos[id];
            out.push(ProtoDto {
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
        out.sort_by_key(|p| (p.draw_by.is_empty(), p.connection, p.id.clone()));
        Ok(out)
    }

    fn model_id(saved: &Saved) -> Option<ThingId> {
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
        self.drawn_of(&saved)
    }

    fn drawn_of(&self, saved: &Saved) -> SesResult<DrawnDto> {
        let Some(model) = Self::model_id(saved) else {
            return Ok(DrawnDto {
                revision: saved.revision,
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
        let members = self.members_of(&sub)?;
        let mut things = Vec::new();
        for t in &sub.things {
            if t.id == model || t.kind.as_str() == LEVEL {
                continue;
            }
            let made = match t.id.as_str().parse::<NodeRef>() {
                Ok(n) => protos::made_from(self.graph.as_ref(), n)?,
                Err(_) => None,
            };
            let (count, flags) = members
                .get(t.id.as_str())
                .map(|(m, f)| (m.len(), f.clone()))
                .unwrap_or_default();
            things.push(DrawnThingDto {
                id: t.id.as_str().to_string(),
                name: t.name.clone(),
                kind: t.kind.as_str().to_string(),
                proto: made.map(|m| m.proto.as_str().to_string()),
                on: t.place.as_ref().map(|pl| pl.on.as_str().to_string()),
                members: count,
                flags,
            });
        }
        let junctions = self.junctions_of(&sub)?;
        Ok(DrawnDto {
            revision: saved.revision,
            model: Some(model.as_str().to_string()),
            levels,
            things,
            junctions,
        })
    }

    /// Where drawn things' ports touch and a detail in the library fits
    /// both (ADR 0089). Each pair of ports is one junction; the
    /// connection already joining them there is named.
    fn junctions_of(&self, sub: &ses_system::Model) -> SesResult<Vec<JunctionDto>> {
        let graph = self.graph.as_ref();
        let all = protos::load_protos(graph)?;
        let kinds = self.kind_library();
        let solved = ses_system::solve(sub, &kinds);
        let mut faces = Vec::new();
        for (i, t) in sub.things.iter().enumerate() {
            let Ok(node) = t.id.as_str().parse::<NodeRef>() else {
                continue;
            };
            let Some(made) = protos::made_from(graph, node)? else {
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
            faces.push((node, drawn::port_faces(t, pose, &r)));
        }
        let mut out = Vec::new();
        for (i, (an, af)) in faces.iter().enumerate() {
            let joined = protos::connections_at(graph, *an)?;
            for (bn, bf) in &faces[i + 1..] {
                let mut pair: Vec<(bool, JunctionDto)> = Vec::new();
                for pa in af {
                    for pb in bf {
                        let offers = all.connections_for(&kinds, &pa.kind, &pb.kind);
                        if offers.is_empty() {
                            continue;
                        }
                        let Some(at) = drawn::touching(pa, pb, TOUCH_Q, ALONG_Q) else {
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
                                proto: j.proto.as_ref().map(|p| p.as_str().to_string()),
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
                let any_specific = pair.iter().any(|(s, _)| *s);
                out.extend(
                    pair.into_iter()
                        .filter(|(s, _)| *s || !any_specific)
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
        self.edit_access(p, project)?;
        let graph = self.graph.as_ref();
        let saved = self.system().load(p, project)?;
        let model = Self::model_id(&saved).ok_or_else(|| bad("This project has no drawn model"))?;
        let sub = drawn::sub_model(&saved.model, &model);
        let detail = ProtoRef::new(body.detail.as_str());
        let here = self
            .junctions_of(&sub)?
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
        let all = protos::load_protos(graph)?;
        let kinds = self.kind_library();
        let kind_of = |thing: &str, port: &str| -> SesResult<ses_system::KindRef> {
            let node: NodeRef = thing
                .parse()
                .map_err(|_| bad(format!("{thing} is not a thing")))?;
            let made = protos::made_from(graph, node)?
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
        protos::connect(
            &self.system(),
            graph,
            p,
            project,
            body.revision,
            &detail,
            Some(model),
            &ends,
        )?;
        let saved = self.system().load(p, project)?;
        self.drawn_of(&saved)
    }

    /// The members each thing's prototype lays out, with what could not
    /// be drawn.
    fn members_of(&self, sub: &ses_system::Model) -> SesResult<Members> {
        let all = protos::load_protos(self.graph.as_ref())?;
        let mut out = BTreeMap::new();
        for t in &sub.things {
            let Ok(node) = t.id.as_str().parse::<NodeRef>() else {
                continue;
            };
            let Some(made) = protos::made_from(self.graph.as_ref(), node)? else {
                continue;
            };
            let Ok(r) = all.resolve(&made.proto) else {
                continue;
            };
            let values = protos::values(self.graph.as_ref(), node)?;
            out.insert(
                t.id.as_str().to_string(),
                drawn::members(&r, &values, &t.body),
            );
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
        let mut root = saved.root.clone();
        if root.is_none() {
            let mut top = Thing::new("new:project", PROJECT_ROOT, Level::System);
            top.body = ses_system::Body::new_box(Length::ZERO, Length::ZERO, Length::ZERO);
            model.things.push(top);
            root = Some(ThingId::new("new:project"));
        }
        let size = Length::feet(LEVEL_FT);
        let holder = match Self::model_id(&saved) {
            Some(id) => id,
            None => {
                let id = ThingId::new("new:model");
                model
                    .things
                    .push(drawn::model_thing(id.clone(), root.clone(), size, size));
                id
            }
        };
        model.things.push(drawn::level_thing(
            ThingId::new("new:level"),
            &holder,
            name,
            Length::from_in_f64(body.elevation_in),
            size,
            size,
        ));
        let done = self.system().save(
            p,
            project,
            saved.revision,
            root.as_ref(),
            &model,
            &saved.flows,
        )?;
        self.drawn_of(&done)
    }

    /// Draw with a prototype on a level.
    pub fn draw(&self, p: &Principal, project: NodeRef, body: DrawRequest) -> SesResult<DrawnDto> {
        self.edit_access(p, project)?;
        let saved = self.system().load(p, project)?;
        let level = ThingId::new(body.level.clone());
        let on = saved
            .model
            .get(&level)
            .filter(|t| t.kind.as_str() == LEVEL)
            .ok_or_else(|| bad(format!("{} is not a level", body.level)))?;
        let parent = on.parent.clone();
        if body.points.len() < 2 || body.points.iter().flatten().any(|v| !v.is_finite()) {
            return Err(bad("Draw at least two points"));
        }
        let points: Vec<[Length; 2]> = body
            .points
            .iter()
            .map(|[x, y]| [Length::from_in_f64(*x), Length::from_in_f64(*y)])
            .collect();
        let points = match &body.plane {
            None => points,
            Some(plane) => {
                let model =
                    Self::model_id(&saved).ok_or_else(|| bad("This project has no drawn model"))?;
                let sub = drawn::sub_model(&saved.model, &model);
                let solved = ses_system::solve(&sub, &self.kind_library());
                let i = sub
                    .index(&level)
                    .ok_or_else(|| bad("The level is not in the drawn model"))?;
                drawn::on_level(&solved.poses[i], plane, &points).map_err(bad)?
            }
        };
        let gesture = if body.outline {
            Gesture::Outline(points)
        } else {
            Gesture::Path(points)
        };
        let (revision, _) = protos::draw(
            &self.system(),
            self.graph.as_ref(),
            p,
            project,
            body.revision,
            &ProtoRef::new(body.proto.as_str()),
            &level,
            "top",
            parent,
            &gesture,
        )?;
        let saved = self.system().load(p, project)?;
        debug_assert_eq!(saved.revision, revision);
        self.drawn_of(&saved)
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
        let sub = drawn::sub_model(&saved.model, &model);
        let members: BTreeMap<String, Vec<Made>> = self
            .members_of(&sub)?
            .into_iter()
            .map(|(k, (m, _))| (k, m))
            .collect();
        let name = self
            .work
            .summary(project)
            .map(|x| x.name)
            .unwrap_or_default();
        Ok(crate::scene::from_things_with(
            &name,
            &sub,
            &model,
            &self.kind_library(),
            &members,
        ))
    }
}
