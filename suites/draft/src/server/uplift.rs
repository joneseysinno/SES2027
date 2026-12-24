//! What the shear wall checks ask of a wall's holdowns (ADR 0143), and
//! saying which sheet checks a wall. A wall and its check are joined by
//! `check.of` alone; drafting reads it through [`ses_ports::WallChecks`].

use std::collections::BTreeMap;

use ses_ports::{NodeRef, Principal, SesError, SesResult, WallCheck};
use ses_system::{Model, Pose, Solved};

use super::DraftService;
use super::hardware::seen_from;
use crate::drawn::corners::{self, Hole, Laid, Strap};
use crate::drawn::hardware::{Spot, Wall, both_ends, place_name, say};
use crate::drawn::uplift::{Fit, Place, Stands, carried, openings_fit, over, through_floor};
use crate::dto::{CornerDto, CornersDto, DrawnDto, UpliftDto, UpliftFromDto, UpliftPlaceDto, WallCheckRequest, WallSheetDto};

/// The walls of a model and what their checks say, each asked once.
pub(super) struct Checks<'a> {
    draft: &'a DraftService,
    sub: &'a Model,
    solved: &'a Solved,
    /// Every drawn wall, by its place in the model.
    walls: Vec<usize>,
    asked: BTreeMap<usize, Result<Option<WallCheck>, String>>,
}

fn feet(v: f64) -> String {
    ses_units::Format::default_for(ses_units::System::Imperial).format(ses_units::Length::from_in_f64(v * 12.0))
}

/// A floor this near a wall meets it; one past it by more runs on. Inches.
const NEAR: f64 = 1.0;

const STALE: &str = "something its check reads has changed since it ran; open it to run it again";

/// Thing `k` as a box in the frame of `pose`, inches.
fn seen(sub: &Model, solved: &Solved, pose: &Pose, k: usize) -> Option<Stands> {
    let size = solved.bodies.get(k).unwrap_or(&sub.things[k].body).sizes().map(|l| l.quanta() as f64);
    let (lo, hi) = seen_from(pose, crate::drawn::world_box(solved.poses.get(k)?, [0.0; 3], size));
    Some(Stands { lo, hi })
}

/// The openings drawn in wall `i`, in order along it, inches.
fn openings(sub: &Model, solved: &Solved, i: usize) -> Vec<Hole> {
    let Some(pose) = solved.poses.get(i) else { return Vec::new() };
    let wall = &sub.things[i].id;
    let mut out: Vec<Hole> = (0..sub.things.len())
        .filter(|k| sub.things[*k].parent.as_ref() == Some(wall) && crate::scene::is_hole(sub.things[*k].kind.as_str()))
        .filter_map(|k| seen(sub, solved, pose, k))
        .map(|b| Hole { x: [b.lo[0], b.hi[0]], z: [b.lo[2], b.hi[2]] })
        .collect();
    out.sort_by(|a, b| a.x[0].total_cmp(&b.x[0]));
    out
}

impl<'a> Checks<'a> {
    pub(super) fn new(draft: &'a DraftService, sub: &'a Model, solved: &'a Solved, walls: Vec<usize>) -> Self {
        Checks { draft, sub, solved, walls, asked: BTreeMap::new() }
    }

    pub(super) fn size(&self, i: usize) -> [f64; 3] {
        self.solved.bodies.get(i).unwrap_or(&self.sub.things[i].body).sizes().map(|l| l.to_in_f64())
    }

    /// The check that asks most of a wall's ends, one that is ready first.
    fn check(&mut self, i: usize) -> Result<Option<WallCheck>, String> {
        let (draft, sub) = (self.draft, self.sub);
        self.asked
            .entry(i)
            .or_insert_with(|| {
                let node: NodeRef = sub.things[i].id.as_str().parse().map_err(|_| "it is not a saved wall".to_string())?;
                let all = draft.walls.checks(node).map_err(|e| format!("its check could not be read: {e}"))?;
                Ok(all.into_iter().max_by(|a, b| {
                    (a.not_ready.is_none(), a.tension_lb()).partial_cmp(&(b.not_ready.is_none(), b.tension_lb())).unwrap_or(std::cmp::Ordering::Equal)
                }))
            })
            .clone()
    }

    fn fit(&self, i: usize, c: &WallCheck) -> Fit {
        let sheet: Vec<[f64; 2]> = c.openings.iter().map(|o| o.x.map(|v| v * 12.0)).collect();
        let drawn: Vec<[f64; 2]> = openings(self.sub, self.solved, i).iter().map(|o| o.x).collect();
        openings_fit(&sheet, &drawn, c.length_ft * 12.0)
    }

    /// The corner straps wall `i`'s check asks for (ADR 0165), and whether
    /// it has a check at all.
    pub(super) fn corners(&mut self, i: usize, wall: &Wall) -> (bool, Option<(CornersDto, Laid)>) {
        let Ok(Some(c)) = self.check(i) else { return (false, None) };
        let Some(s) = c.corners.clone() else { return (true, None) };
        let long = wall.size[0];
        let fit = self.fit(i, &c);
        // The sheet's openings as this wall has them, each with its pulls.
        let mut at: Vec<(Hole, [f64; 2], [f64; 2])> = c
            .openings
            .iter()
            .zip(&s.pulls)
            .zip(&s.reach_in)
            .map(|((o, pull), reach)| {
                let (x, z) = (o.x.map(|v| v * 12.0), o.z.map(|v| v * 12.0));
                if fit == Fit::Turned { (Hole { x: [long - x[1], long - x[0]], z }, [pull[1], pull[0]], [reach[1], reach[0]]) } else { (Hole { x, z }, *pull, *reach) }
            })
            .collect();
        at.sort_by(|a, b| a.0.x[0].total_cmp(&b.0.x[0]));
        let mut says = Vec::new();
        if fit == Fit::Differ {
            says.push(self.differ(i, &c));
        } else {
            // The corners are the drawn ones; the sheet may round.
            for ((hole, ..), drawn) in at.iter_mut().zip(openings(self.sub, self.solved, i)) {
                if (0..2).any(|k| (hole.z[k] - drawn.z[k]).abs() > 3.0) {
                    says.push(format!("the drawn opening at {} is {} to {} high and its check has {} to {}", say(drawn.x[0]), say(drawn.z[0]), say(drawn.z[1]), say(hole.z[0]), say(hole.z[1])));
                }
                *hole = drawn;
            }
        }
        if c.stale {
            says.push(STALE.into());
        }
        let holes: Vec<Hole> = at.iter().map(|(h, ..)| *h).collect();
        let reach: Vec<[f64; 2]> = at.iter().map(|(.., r)| *r).collect();
        let laid = corners::lay(&holes, &reach, Strap { length: s.length_in, width: s.width_in }, wall, self.outside_is_front(i, wall));
        let most = s.pulls.iter().flatten().copied().fold(0.0, f64::max);
        let mut wrong = laid.wrong.clone();
        if most > s.allowable_lb {
            wrong.push(format!("{} holds {:.0} lb and {most:.0} lb is asked of it", s.model, s.allowable_lb));
        }
        let openings = at
            .iter()
            .map(|(h, p, r)| CornerDto { x_in: h.x, z_in: h.z, at: format!("{} to {} from the wall's start", say(h.x[0]), say(h.x[1])), start_lb: p[0], end_lb: p[1], start_in: r[0], end_in: r[1] })
            .collect();
        (true, Some((CornersDto { sheet: c.sheet, title: c.title, product: s.model, fasteners: s.fasteners, holds_lb: s.allowable_lb, openings, says, wrong }, laid)))
    }

    /// The outside of wall `i` is its front (y = 0) when the floors at its
    /// top and bottom run back from it. With none, or on both sides, it is
    /// the back, where the wall type has its sheathing.
    fn outside_is_front(&self, i: usize, wall: &Wall) -> bool {
        let Some(pose) = self.solved.poses.get(i) else { return false };
        let [long, thick, tall] = wall.size;
        let floors = || {
            (0..self.sub.things.len())
                .filter(|k| self.sub.things[*k].kind.as_str().split('/').next() == Some("floor"))
                .filter_map(|k| seen(self.sub, self.solved, pose, k))
                .filter(move |f| f.lo[0] < long && f.hi[0] > 0.0 && f.lo[2] < tall + NEAR && f.hi[2] > -NEAR && f.lo[1] < thick + NEAR && f.hi[1] > -NEAR)
        };
        floors().any(|f| f.hi[1] > thick + NEAR) && !floors().any(|f| f.lo[1] < -NEAR)
    }

    /// In words, how the sheet's openings differ from the drawn ones.
    fn differ(&self, i: usize, c: &WallCheck) -> String {
        let n = |k: usize| match k {
            0 => "no openings".to_string(),
            1 => "1 opening".to_string(),
            k => format!("{k} openings"),
        };
        let (sheet, drawn) = (c.openings.len(), openings(self.sub, self.solved, i).len());
        if sheet == drawn {
            "its check has the openings in other places than the drawing".into()
        } else {
            format!("its check has {} and the drawing has {}", n(sheet), n(drawn))
        }
    }

    /// Where wall `i`'s check holds it down, inches from the wall's start.
    fn holds(&self, i: usize, c: &WallCheck) -> Vec<Place> {
        let long = self.size(i)[0];
        let turned = self.fit(i, c) == Fit::Turned;
        let mut out: Vec<Place> = c
            .holds
            .iter()
            .map(|h| {
                // A sheet for a group has the shortest of its walls; the
                // sheet's end is still this wall's.
                let last = h.ends && h.x_ft > c.length_ft - 0.01;
                let x = if last { long } else { (h.x_ft * 12.0).min(long) };
                let at = if turned { Spot { x: long - x, ends: !h.ends } } else { Spot { x, ends: h.ends } };
                Place { at, lb: h.tension_lb }
            })
            .collect();
        out.sort_by(|a, b| a.at.x.total_cmp(&b.at.x));
        out
    }

    /// One wall's own part, and its check when that has a number.
    fn part(&mut self, i: usize) -> (UpliftFromDto, Option<WallCheck>) {
        let t = &self.sub.things[i];
        let mut from = UpliftFromDto { wall: t.id.as_str().into(), name: t.name.clone(), sheet: None, title: String::new(), lb: None, says: Vec::new(), past: false, follow: false };
        let c = match self.check(i) {
            Ok(Some(c)) => c,
            Ok(None) => {
                from.says.push("no shear wall check yet".into());
                return (from, None);
            }
            Err(why) => {
                from.says.push(why);
                return (from, None);
            }
        };
        (from.sheet, from.title) = (Some(c.sheet), c.title.clone());
        from.follow = self.fit(i, &c) == Fit::Differ && !openings(self.sub, self.solved, i).is_empty();
        if let Some(why) = &c.not_ready {
            from.says.push(format!("its check {why}"));
            if from.follow {
                from.says.push(self.differ(i, &c));
            }
            return (from, None);
        }
        from.lb = Some(c.tension_lb());
        if c.stale {
            from.says.push(STALE.into());
        }
        // A sheet for a group has the shortest and tallest wall of it.
        let [long, _, tall] = self.size(i).map(|v| v / 12.0);
        if c.length_ft > long + 0.1 || c.height_ft < tall - 0.1 {
            from.says.push(format!("its check is for a wall {} long and {} high; this one is {} by {}", feet(c.length_ft), feet(c.height_ft), feet(long), feet(tall)));
        }
        if self.fit(i, &c) == Fit::Differ {
            from.says.push(self.differ(i, &c));
        }
        (from, Some(c))
    }

    /// What wall `i`'s own check says of it, for the wall's panel.
    pub(super) fn own(&mut self, i: usize) -> UpliftFromDto {
        UpliftFromDto { name: "This wall".into(), ..self.part(i).0 }
    }

    /// The uplift at the bottom of wall `i`, place by place.
    pub(super) fn under(&mut self, i: usize) -> UpliftDto {
        let (Some(pose), Some(at)) = (self.solved.poses.get(i), self.walls.iter().position(|w| *w == i)) else {
            return UpliftDto::default();
        };
        let boxes: Vec<Stands> = self.walls.iter().filter_map(|w| seen(self.sub, self.solved, pose, *w)).collect();
        if boxes.len() != self.walls.len() {
            return UpliftDto::default();
        }
        let long = self.size(i)[0];
        let (mut own, check) = self.part(i);
        // Drawn walls mostly share a name, so each is said by where it is.
        own.name = "This wall".into();
        // The method places them, before there are loads too. With no check
        // they are shown at the wall's ends.
        let held = match self.check(i) {
            Ok(Some(c)) => self.holds(i, &c),
            _ => both_ends(long).map(|at| Place { at, lb: 0.0 }).into(),
        };
        let method = self.check(i).ok().flatten().map(|c| c.method).unwrap_or_default();
        let spots: Vec<Spot> = held.iter().map(|p| p.at).collect();
        // Each wall's own sheet height: the arm its check already counts.
        let mut heights = BTreeMap::from([(at, check.as_ref().map(|c| c.height_ft))]);
        let mut from = vec![own];
        // What each wall adds at each place.
        let mut adds = vec![held.iter().map(|p| p.lb).collect::<Vec<f64>>()];
        let stack = over(at, &boxes);
        let mut up = BTreeMap::from([(at, 0)]);
        for o in &stack {
            let k = self.walls[o.wall];
            let (mut part, check) = self.part(k);
            let stories = up.get(&o.on).copied().unwrap_or(0) + 1;
            up.insert(o.wall, stories);
            part.name = if stories == 1 { "The wall above".into() } else { format!("The wall {stories} stories up") };
            heights.insert(o.wall, check.as_ref().map(|c| c.height_ft));
            let mut add = vec![0.0; spots.len()];
            if o.past {
                part.past = true;
                part.lb = None;
                part.says = vec!["it reaches past the wall below, so its pull is not at that wall's ends; work it out by hand and type the uplift".into()];
            } else if let (Some(c), Some(Some(below))) = (&check, heights.get(&o.on)) {
                let more = through_floor(c.shear_plf, boxes[o.wall].lo[2] - boxes[o.on].lo[2], *below);
                // Drawn from its other end, it runs the other way.
                let same = (0..3).map(|a| pose.rot[0][a] as i64 * self.solved.poses[k].rot[0][a] as i64).sum::<i64>() > 0;
                let pulls: Vec<Place> = self
                    .holds(k, c)
                    .into_iter()
                    .map(|p| {
                        let at = if same { Spot { x: boxes[o.wall].lo[0] + p.at.x, ..p.at } } else { Spot { x: boxes[o.wall].hi[0] - p.at.x, ends: !p.at.ends } };
                        Place { at, lb: p.lb + more }
                    })
                    .collect();
                match carried(&pulls, &spots) {
                    Ok(a) => {
                        add = a;
                        if more >= 0.5 {
                            part.says.push(format!("{more:.0} lb of it is its shear crossing the floor"));
                        }
                    }
                    Err(p) => {
                        part.past = true;
                        part.lb = None;
                        part.says.push(format!(
                            "it pulls up with {:.0} lb {} along, where this wall's check has no holdown under it; work out how that gets down and type the uplift",
                            p.lb,
                            feet(p.at.x / 12.0)
                        ));
                    }
                }
            }
            adds.push(add);
            from.push(part);
        }
        let known = from.iter().all(|f| f.lb.is_some());
        let totals: Vec<f64> = (0..spots.len()).map(|k| adds.iter().map(|a| a[k]).sum()).collect();
        // Each wall's part is the one at the place that asks most, so the
        // parts add up to the number shown.
        let most = (0..spots.len()).max_by(|a, b| totals[*a].total_cmp(&totals[*b]));
        for (f, add) in from.iter_mut().zip(&adds) {
            f.lb = f.lb.and(most.map(|k| add[k]));
        }
        let places = spots
            .iter()
            .zip(&totals)
            .map(|(s, lb)| UpliftPlaceDto { along_in: s.x, ends: s.ends, at: place_name(*s, long), lb: known.then_some(*lb) })
            .collect();
        UpliftDto { checked_lb: most.filter(|_| known).map(|k| totals[k]), typed_lb: None, from, method, places }
    }
}

impl DraftService {
    pub fn wall_sheets(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<WallSheetDto>> {
        self.access(p, project)?;
        Ok(self.walls.sheets(p, project)?.into_iter().map(|(id, title)| WallSheetDto { id, title }).collect())
    }

    /// Give a drawn wall its shear wall check: a sheet the project has, or
    /// a new one that reads the wall's length and height.
    pub fn set_wall_check(&self, p: &Principal, project: NodeRef, wall: &str, body: WallCheckRequest) -> SesResult<DrawnDto> {
        self.edit_access(p, project)?;
        let saved = self.system().load(p, project)?;
        let thing = saved
            .model
            .things
            .iter()
            .find(|t| t.id.as_str() == wall)
            .ok_or_else(|| SesError::NotFound("That wall is not in the model any more.".into()))?;
        let node: NodeRef = wall.parse().map_err(|_| SesError::Invalid(format!("{wall} is not a wall")))?;
        match (body.sheet, body.off) {
            (Some(sheet), true) => self.walls.unlink(p, project, node, sheet)?,
            (Some(sheet), false) if body.follow => self.walls.follow_openings(p, project, node, sheet)?,
            (Some(sheet), false) => self.walls.link(p, project, node, sheet)?,
            (None, true) => return Err(SesError::Invalid("Say which sheet to take off.".into())),
            (None, false) => {
                self.walls.start(p, project, node, &thing.name)?;
            }
        }
        let mut dto = self.drawn_of(project, &saved)?;
        (dto.undo, dto.redo) = self.steps(p, project);
        Ok(dto)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_system::{Level, Thing, ThingId};

    #[test]
    fn a_drawn_opening_is_measured_from_its_walls_start() {
        let inch = |v: f64| ses_units::Length::from_in_f64(v);
        let mut wall = Thing::new(ThingId::new("wall"), "wall", Level::Assembly);
        wall.body = ses_system::Body::Box { x: inch(144.0), y: inch(6.0), z: inch(109.0) };
        let mut door = Thing::new(ThingId::new("door"), "filler/door", Level::Element);
        door.body = ses_system::Body::Box { x: inch(36.0), y: inch(6.0), z: inch(80.0) };
        door.parent = Some(wall.id.clone());
        let mut other = Thing::new(ThingId::new("other"), "void/opening", Level::Element);
        other.body = door.body.clone();
        let sub = Model { things: vec![wall, door, other] };
        let mut solved = ses_system::solve(&sub, &ses_system::builtin().unwrap());
        // The wall runs up the page from (100, 50); its door is 4 ft along.
        let q = |v: f64| inch(v).quanta();
        let up = [[0, 1, 0], [-1, 0, 0], [0, 0, 1]];
        solved.poses[0] = Pose { rot: up, pos: [q(100.0), q(50.0), 0] };
        solved.poses[1] = Pose { rot: up, pos: [q(100.0), q(98.0), 0] };
        assert_eq!(openings(&sub, &solved, 0), [Hole { x: [48.0, 84.0], z: [0.0, 80.0] }]);
    }
}
