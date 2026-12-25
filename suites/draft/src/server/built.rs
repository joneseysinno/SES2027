//! Things in the 3D model that have a document of their own (ADR 0196):
//! what is built part by part ([`crate::design`]), and what was measured in
//! the field ([`crate::model::Assembly`]).
//!
//! To the model each is one thing: a box on a face, with its links, its
//! systems and its assembly. What is in it stays in its document, whole, so
//! its formulas, holes, repeats and relationships are never translated. The
//! model draws it from that document where the box stands.
//!
//! A document's zero is where its first part starts, not a corner, so the
//! thing keeps where its box's low corner is from there ([`LOW`]). When the
//! document grows, the box follows and the parts stay where they were.

use ses_ports::{NodeRef, Principal, SesError, SesResult, spaces};
use ses_system::{Body, Level, Model, Place, Thing, ThingId};
use ses_units::Length;
use ses_view::{Frame, LVec3, Scene};

use super::DraftService;
use crate::design::things;
use crate::drawn::{self, LEVEL, is_built};
use crate::dto::*;

/// The low corner of its box, from its document's zero, in quanta.
const LOW: &str = "built.low";
/// The field assembly it shows.
const FROM: &str = "built.from";
/// It was there before the model took it in, so deleting it from the model
/// only takes it back out.
const BROUGHT: &str = "built.brought";
/// Between what is brought in and what is there already.
const CLEAR_IN: f64 = 48.0;

fn bad(e: impl Into<String>) -> SesError {
    SesError::Invalid(e.into())
}

/// Why a document the model shows is not deleted from its list.
pub(super) fn still_shown(name: &str) -> SesError {
    bad(format!("{name} is in the 3D model. Delete it there first"))
}

fn low_of(t: &Thing) -> Option<[i64; 3]> {
    let l: Vec<i64> = t.props.get(LOW)?.split(',').filter_map(|v| v.parse().ok()).collect();
    l.try_into().ok()
}

/// Give `t` the box around `scene`. What was in it stays where it stands.
pub(super) fn fit(t: &mut Thing, scene: &Scene) {
    let Some((lo, hi)) = scene.extent() else { return };
    let (lo, hi) = (lo.to_array().map(|v| v.round() as i64), hi.to_array().map(|v| v.round() as i64));
    let l = |k: usize| Length::from_quanta(hi[k] - lo[k]);
    t.body = Body::new_box(l(0), l(1), l(2));
    if let (Some(was), Some(pl)) = (low_of(t), &mut t.place) {
        let [x, y, z] = [0, 1, 2].map(|k| lo[k] - was[k]);
        let (x, y) = match pl.turn % 4 {
            0 => (x, y),
            1 => (-y, x),
            2 => (-x, -y),
            _ => (y, -x),
        };
        let by = |a: Length, d: i64| Length::from_quanta(a.quanta() + d);
        pl.at = [by(pl.at[0], x), by(pl.at[1], y)];
        pl.gap = by(pl.gap, z);
    }
    t.props.insert(LOW.into(), lo.map(|v| v.to_string()).join(","));
}

/// A design that was brought in. (A field assembly is only shown.)
pub(super) fn was_brought(t: &Thing) -> bool {
    t.kind.as_str() == things::KIND && t.props.contains_key(BROUGHT)
}

/// Out of the model, and back among the project's designs.
pub(super) fn take_out(t: &mut Thing, root: Option<ThingId>) {
    t.parent = root;
    t.place = None;
    t.rels.clear();
    t.body = Body::new_box(Length::ZERO, Length::ZERO, Length::ZERO);
    t.props.remove(LOW);
    t.props.remove(BROUGHT);
}

/// The design `t` of `model` again, as a new one named `name` whose thing is
/// `id`: a document of its own from here on.
pub(super) fn again(model: &Model, t: &Thing, id: &ThingId, name: String) -> SesResult<Vec<Thing>> {
    let mut design = things::from_things(&t.id, model).map_err(SesError::Internal)?;
    design.name = name;
    let mut l = things::to_things(&design, id, t.parent.as_ref(), &Default::default());
    super::design::stamp_new(&mut l[0]);
    l[0].props.extend(t.props.get_key_value(LOW).map(|(k, v)| (k.clone(), v.clone())));
    // Its parts are named by their marks, and so are the next copy's.
    let own: std::collections::BTreeSet<ThingId> = l.iter().skip(1).map(|t| t.id.clone()).collect();
    let rename = |x: &mut ThingId| {
        if own.contains(x) {
            *x = ThingId::new(format!("{id}:{}", x.as_str().trim_start_matches("new:")));
        }
    };
    for t in &mut l {
        rename(&mut t.id);
        t.parent.iter_mut().for_each(rename);
        t.place.iter_mut().for_each(|p| rename(&mut p.on));
        t.rels.iter_mut().for_each(|r| rename(&mut r.to));
    }
    Ok(l)
}

impl DraftService {
    /// Its document, and the picture of it.
    fn built_scene(&self, model: &Model, t: &Thing) -> SesResult<Scene> {
        if t.kind.as_str() == things::KIND {
            let d = things::from_things(&t.id, model).map_err(SesError::Internal)?;
            return Ok(d.scene(&d.solve()));
        }
        let from = t.props.get(FROM).and_then(|n| n.parse().ok()).ok_or_else(|| SesError::Internal(format!("{} does not say what it shows", t.name)))?;
        Ok(crate::scene::from_assembly(&self.load(from)?.assembly))
    }

    /// What opens it, when `t` has a document of its own.
    pub(super) fn built_of(&self, model: &Model, t: &Thing) -> Option<BuiltDto> {
        let turn = t.place.as_ref().map_or(0, |pl| pl.turn);
        match t.kind.as_str() {
            things::KIND => Some(BuiltDto {
                id: t.id.as_str().parse().ok()?,
                parts: model.things.iter().filter(|x| x.level == Level::Part && model.within(&x.id, &t.id)).count(),
                measured: false,
                turn,
            }),
            drawn::MEASURED => {
                let id = t.props.get(FROM)?.parse().ok()?;
                Some(BuiltDto { id, parts: self.load(id).map_or(0, |r| r.assembly.parts.len()), measured: true, turn })
            }
            _ => None,
        }
    }

    /// Draw each such thing in the model's `scene` from its document.
    pub(super) fn add_built(&self, scene: &mut Scene, model: &Model, sub: &Model) {
        for t in sub.things.iter().filter(|t| is_built(t.kind.as_str())) {
            let Some(at) = scene.nodes.iter().position(|n| n.key == t.id.as_str()) else { continue };
            let inner = match self.built_scene(model, t) {
                Ok(s) => s,
                Err(e) => {
                    scene.notes.push(format!("{} could not be drawn: {e}", t.name));
                    continue;
                }
            };
            let low = low_of(t).unwrap_or_default().map(|v| Length::from_quanta(-v));
            let zero = scene.nodes[at].frame.then(Frame::new(Default::default(), LVec3::new(low[0], low[1], low[2])));
            scene.nodes[at].pieces.clear();
            let first = scene.nodes.len() as u32;
            for mut n in inner.nodes {
                n.key = format!("{}/{}", t.id, n.key);
                n.parent = Some(n.parent.map_or(at as u32, |p| p + first));
                n.frame = zero.then(n.frame);
                scene.nodes.push(n);
            }
            scene.notes.extend(inner.notes.into_iter().map(|n| format!("{}: {n}", t.name)));
        }
    }

    /// Whether `project`'s model shows what `id` names.
    pub(super) fn shows(model: &Model, id: NodeRef) -> bool {
        let id = id.to_string();
        model.things.iter().any(|t| t.props.get(FROM) == Some(&id))
    }

    /// Bring a design, a loose drawing or a field assembly into the model.
    pub fn bring(&self, p: &Principal, project: NodeRef, body: Bring) -> SesResult<DrawnDto> {
        self.edit_access(p, project)?;
        match body.id.space {
            s if s == spaces::PULL_DRAWING.id => self.bring_drawing(p, project, body),
            s if s == spaces::DRAFT_ASSEMBLY.id => {
                let rec = self.load(body.id)?;
                if rec.project != project {
                    return Err(SesError::NotFound("That assembly is not in this project".into()));
                }
                self.journaled(p, project, || {
                    self.put_built(p, project, body.revision, |model| {
                        if Self::shows(model, body.id) {
                            return Err(bad(format!("{} is in the model already", rec.assembly.name)));
                        }
                        let mut t = Thing::new("new:built", drawn::MEASURED, Level::Assembly);
                        t.name = rec.assembly.name.clone();
                        t.props.insert(FROM.into(), body.id.to_string());
                        fit(&mut t, &crate::scene::from_assembly(&rec.assembly));
                        model.things.push(t);
                        Ok(ThingId::new("new:built"))
                    })
                })
            }
            _ => {
                let (of, id, _) = self.open_design(p, body.id)?;
                if of != project {
                    return Err(SesError::NotFound("That design is not in this project".into()));
                }
                self.journaled(p, project, || {
                    self.put_built(p, project, body.revision, |model| {
                        let d = things::from_things(&id, model).map_err(SesError::Internal)?;
                        let t = model.things.iter_mut().find(|t| t.id == id).ok_or_else(|| bad("That design is gone"))?;
                        if t.place.is_some() {
                            return Err(bad(format!("{} is in the model already", t.name)));
                        }
                        t.props.insert(BROUGHT.into(), "yes".into());
                        fit(t, &d.scene(&d.solve()));
                        Ok(id.clone())
                    })
                })
            }
        }
    }

    /// Start one in the model, empty.
    pub fn new_built(&self, p: &Principal, project: NodeRef, body: NewBuilt) -> SesResult<DrawnDto> {
        self.journaled(p, project, || {
            self.put_built(p, project, body.revision, |model| {
                let taken = |n: &str| model.things.iter().any(|t| t.name == n);
                let name = match body.name.trim() {
                    "" => (1..).map(|k| format!("Built assembly {k}")).find(|n| !taken(n)).unwrap_or_default(),
                    n => n.to_string(),
                };
                let id = ThingId::new("new:built");
                let design = crate::design::Design { name, ..Default::default() };
                let mut l = things::to_things(&design, &id, None, &Default::default());
                super::design::stamp_new(&mut l[0]);
                model.things.extend(l);
                Ok(id)
            })
        })
    }

    /// `make` puts a thing in the model or names one; it is stood on the
    /// lowest level, clear of what is there. The first thing makes the model.
    fn put_built(&self, p: &Principal, project: NodeRef, revision: u64, make: impl FnOnce(&mut Model) -> SesResult<ThingId>) -> SesResult<DrawnDto> {
        let mut saved = self.system().load(p, project)?;
        if saved.revision != revision {
            return Err(SesError::Conflict("The model changed since you opened it. Reload.".into()));
        }
        let level_in = |m: &Model| m.things.iter().filter(|t| t.kind.as_str() == LEVEL).min_by_key(|t| drawn::elevation_of(t)).map(|t| t.id.clone());
        let level = match level_in(&saved.model) {
            Some(l) => l,
            None => {
                let size = Length::feet(60);
                self.add_level_sized(p, project, NewLevel { revision, name: "Ground".into(), elevation_in: 0.0 }, size, size)?;
                saved = self.system().load(p, project)?;
                level_in(&saved.model).ok_or_else(|| SesError::Internal("the level was not saved".into()))?
            }
        };
        let holder = Self::model_id(&saved).ok_or_else(|| SesError::Internal("the model was not saved".into()))?;
        let sub = drawn::sub_model(&saved.model, &holder);
        let solved = ses_system::solve(&sub, &self.kind_library());
        let boxed = |i: usize| drawn::world_box(&solved.poses[i], [0.0; 3], solved.bodies[i].sizes().map(|v| v.quanta() as f64));
        let ground = sub.index(&level).map(boxed).ok_or_else(|| SesError::Internal("the level is not in the model".into()))?;
        let there = sub.things.iter().enumerate().filter(|(_, t)| t.id != holder && t.kind.as_str() != LEVEL).map(|(i, _)| boxed(i)).reduce(|(a, b), (c, d)| ([0, 1, 2].map(|k| a[k].min(c[k])), [0, 1, 2].map(|k| b[k].max(d[k]))));
        let clear = Length::from_in_f64(CLEAR_IN).quanta() as f64;
        let at = match there {
            Some((lo, hi)) => [hi[0] + clear - ground.0[0], lo[1] - ground.0[1]],
            None => [0, 1].map(|k| (ground.1[k] - ground.0[k]) / 2.0),
        };
        let mut model = saved.model.clone();
        let id = make(&mut model)?;
        let t = model.things.iter_mut().find(|t| t.id == id).ok_or_else(|| SesError::Internal("nothing was put in the model".into()))?;
        t.parent = Some(holder);
        t.place = Some(Place {
            on: level,
            face: "top".into(),
            at: at.map(|v| Length::from_quanta(v.round() as i64)),
            gap: Length::ZERO,
            turn: 0,
            flip: false,
            locked: false,
        });
        let done = self.system().save(p, project, saved.revision, saved.root.as_ref(), &model, &saved.flows)?;
        self.drawn_of(project, &done)
    }

    /// The field assembly `id` was changed: its box in the model follows.
    pub(super) fn refit(&self, p: &Principal, project: NodeRef, id: NodeRef) -> SesResult<()> {
        let saved = self.system().load(p, project)?;
        let of = id.to_string();
        let mut model = saved.model.clone();
        let Some(t) = model.things.iter_mut().find(|t| t.props.get(FROM) == Some(&of)) else { return Ok(()) };
        let rec = self.load(id)?;
        t.name = rec.assembly.name.clone();
        fit(t, &crate::scene::from_assembly(&rec.assembly));
        if model != saved.model {
            self.system().save(p, project, saved.revision, saved.root.as_ref(), &model, &saved.flows)?;
        }
        Ok(())
    }
}
