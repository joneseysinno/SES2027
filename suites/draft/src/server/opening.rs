//! Doors, windows and plain openings put in a drawn wall (ADR 0177).

use ses_ports::{NodeRef, Principal, SesError, SesResult};
use ses_system::{Model, Thing, ThingId};
use ses_system_store::{Saved, protos};
use ses_units::Length;

use super::DraftService;
use crate::drawn::openings::{self, Framing, Rough};
use crate::dto::{DrawRequest, DrawnDto, PlaceRequest};

fn bad(message: impl Into<String>) -> SesError {
    SesError::Invalid(message.into())
}

/// How a prototype that goes in a wall by one click is drawn.
pub(super) const DRAW_BY: &str = protos::OPENING;

/// Room left beside an opening clicked near the end of its wall: a king and
/// a trimmer.
fn pack() -> Length {
    Length::inches(3)
}

fn typed(l: Length) -> String {
    ses_units::exact(l)
}

impl DraftService {
    /// Put an opening in the wall that was clicked, its middle at the click
    /// or as near as the wall allows. Its height is its own sill's, not the
    /// click's.
    pub(super) fn draw_opening(&self, p: &Principal, project: NodeRef, saved: &Saved, model: &ThingId, body: &DrawRequest) -> SesResult<DrawnDto> {
        let sub = crate::drawn::sub_model(&saved.model, model);
        // A piece of the wall (a stud), or an opening already in it, stands
        // for the wall.
        let started = ThingId::new(body.on.split('#').next().unwrap_or_default());
        let kinds = self.kind_library();
        let is_wall = |t: &Thing| kinds.is_a(&t.kind, &"wall".into());
        let wall = sub
            .get(&started)
            .and_then(|t| if is_wall(t) { Some(t) } else { t.parent.as_ref().and_then(|w| sub.get(w)).filter(|w| is_wall(w)) })
            .ok_or_else(|| bad("Click on a wall: a door or window goes in one"))?;
        let click = body.points.first().filter(|c| c.iter().all(|v| v.is_finite())).ok_or_else(|| bad("Click where it goes"))?;
        let along = match &body.plane {
            None => Length::from_in_f64(click[0]),
            Some(plane) => {
                let solved = ses_system::solve(&sub, &kinds);
                let pose = sub.index(&wall.id).and_then(|i| solved.poses.get(i)).ok_or_else(|| bad("That wall could not be placed"))?;
                let zero = [plane.zero.x, plane.zero.y, plane.zero.z].map(|l| l.quanta() as f64);
                let at = click.map(|v| v * ses_units::length::Q_PER_IN as f64);
                let world = [0, 1, 2].map(|k| (zero[k] + plane.u[k] * at[0] + plane.v[k] * at[1]).round() as i64);
                Length::from_quanta(pose.local(world)[0])
            }
        };
        let proto = self.own(project, body.proto.as_str())?;
        let r = protos::load_protos(self.graph.as_ref())?.resolve(&proto).map_err(bad)?;
        let width = ses_system::values_of(&r, &Default::default())
            .iter()
            .find(|v| v.name == "width")
            .and_then(ses_system::ValueOf::number)
            .map(Length::from_in_f64)
            .ok_or_else(|| bad(format!("{} has no width", r.name)))?;
        let long = wall.body.sizes()[0];
        let left = openings::settle(along, width, long, pack());
        if let Some(why) = openings::clash([left, left + width], long, &openings::in_wall(&sub, &wall.id)) {
            return Err(bad(why));
        }
        let (rev, _) = protos::draw_opening(&self.system(), self.graph.as_ref(), p, project, body.revision, &proto, &wall.id, left)?;
        self.note_openings(p, project, rev)
    }

    /// Bring what the walls keep of their openings up to date, and answer
    /// the model.
    pub(super) fn note_openings(&self, p: &Principal, project: NodeRef, revision: u64) -> SesResult<DrawnDto> {
        let saved = self.system().load(p, project)?;
        let mut model = saved.model.clone();
        openings::note(&mut model);
        let saved = if model == saved.model { saved } else { self.system().save(p, project, revision, saved.root.as_ref(), &model, &saved.flows)? };
        self.drawn_of(project, &saved)
    }

    /// The openings of `wall` with how each is framed.
    pub(super) fn framed_openings(&self, sub: &Model, wall: &ThingId) -> SesResult<Vec<(Rough, Framing)>> {
        openings::in_wall(sub, wall)
            .into_iter()
            .map(|o| {
                let values = o.id.as_str().parse::<NodeRef>().ok().map(|n| self.values_of(n, None)).transpose()?.unwrap_or_default();
                Ok((o, Framing::of(&values)))
            })
            .collect()
    }

    /// Move or size opening `thing`. Its width and sill are values of its
    /// own, so a drag sets those.
    pub(super) fn place_opening(&self, p: &Principal, project: NodeRef, saved: &Saved, thing: &ThingId, body: &PlaceRequest) -> SesResult<DrawnDto> {
        let t = saved.model.get(thing).ok_or_else(|| bad(format!("{thing} is not in this project")))?;
        let now = openings::rough(t).ok_or_else(|| bad(format!("{} is not in a wall", t.name)))?;
        let wall = t.parent.as_ref().and_then(|w| saved.model.get(w)).ok_or_else(|| bad(format!("{} is not in a wall", t.name)))?;
        let read = |v: f64| if v.is_finite() { Ok(Length::from_in_f64(v)) } else { Err(bad("A position must be numbers")) };
        let (was, high) = (now.x[1] - now.x[0], now.z[1] - now.z[0]);
        let width = body.length_in.map(read).transpose()?.unwrap_or(was);
        if width < Length::inches(1) {
            return Err(bad("An opening's width must be an inch or more"));
        }
        let (left, sill) = match body.at_in {
            Some([u, v]) => (read(u)?, read(v)? - high),
            None => (now.x[0], now.z[0]),
        };
        // A door stays on the floor whichever way it is dragged.
        let sill = if t.kind.as_str().starts_with("filler/door") { now.z[0] } else { sill.max(Length::ZERO) };
        let others: Vec<Rough> = openings::in_wall(&saved.model, &wall.id).into_iter().filter(|o| o.id != *thing).collect();
        if let Some(why) = openings::clash([left, left + width], wall.body.sizes()[0], &others) {
            return Err(bad(why));
        }
        let mut set = Vec::new();
        if width != was {
            set.push(("width".to_string(), Some(typed(width))));
        }
        if sill != now.z[0] {
            set.push(("sill".to_string(), Some(typed(sill))));
        }
        let mut rev = saved.revision;
        if !set.is_empty() {
            rev = protos::set_values_and_fit(&self.system(), self.graph.as_ref(), p, project, rev, thing, &set)?;
        }
        if left != now.x[0] {
            let fitted = self.system().load(p, project)?;
            let mut model = fitted.model.clone();
            if let Some(pl) = model.things.iter_mut().find(|t| t.id == *thing).and_then(|t| t.place.as_mut()) {
                pl.at[0] = left;
            }
            rev = self.system().save(p, project, rev, fitted.root.as_ref(), &model, &fitted.flows)?.revision;
        }
        self.note_openings(p, project, rev)
    }

    /// The sheets that read the drawing follow an edit to it at once, so the
    /// answer has what they now say. What cannot be run stays stale and says
    /// so.
    pub(super) fn sheets_follow(&self, p: &Principal, project: NodeRef, done: DrawnDto) -> SesResult<DrawnDto> {
        let sized = self.size_again(p, project)?;
        if !(done.follows_checks && self.walls.drawing_changed(p, project)) && !sized {
            return Ok(done);
        }
        let saved = self.system().load(p, project)?;
        Ok(DrawnDto { undo: done.undo, redo: done.redo, ..self.drawn_of(project, &saved)? })
    }
}
