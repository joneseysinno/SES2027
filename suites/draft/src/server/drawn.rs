//! A model drawn from prototypes (ADR 0086): the library's prototypes,
//! levels to draw on, drawing with a prototype, and the scene with each
//! thing's members laid out.

use std::collections::BTreeMap;

use ses_ports::{NodeRef, Principal, SesError, SesResult};
use ses_system::{Level, Made, ProtoRef, Thing, ThingId};
use ses_system_store::protos::{self, Gesture};
use ses_system_store::Saved;
use ses_units::Length;

use super::DraftService;
use super::design::PROJECT_ROOT;
use crate::drawn::{self, LEVEL, MODEL};
use crate::dto::{
    DrawRequest, DrawnDto, DrawnThingDto, LevelDto, NewLevel, ProtoDto, ProtoValueDto,
};

/// Each thing's members and what could not be drawn, by thing id.
type Members = BTreeMap<String, (Vec<Made>, Vec<String>)>;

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
        Ok(DrawnDto {
            revision: saved.revision,
            model: Some(model.as_str().to_string()),
            levels,
            things,
        })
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
            out.insert(t.id.as_str().to_string(), drawn::members(&r, &values, &t.body));
        }
        Ok(out)
    }

    /// Add a level; the first one makes the drawn model too.
    pub fn add_level(&self, p: &Principal, project: NodeRef, body: NewLevel) -> SesResult<DrawnDto> {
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
                let model = Self::model_id(&saved).ok_or_else(|| bad("This project has no drawn model"))?;
                let sub = drawn::sub_model(&saved.model, &model);
                let solved = ses_system::solve(&sub, &self.kind_library());
                let i = sub.index(&level).ok_or_else(|| bad("The level is not in the drawn model"))?;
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
        let name = self.work.summary(project).map(|x| x.name).unwrap_or_default();
        Ok(crate::scene::from_things_with(
            &name,
            &sub,
            &model,
            &self.kind_library(),
            &members,
        ))
    }
}
