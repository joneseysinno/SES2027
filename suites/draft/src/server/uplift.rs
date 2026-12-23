//! What the shear wall checks ask of a wall's holdowns (ADR 0143), and
//! saying which sheet checks a wall. A wall and its check are joined by
//! `check.of` alone; drafting reads it through [`ses_ports::WallChecks`].

use std::collections::BTreeMap;

use ses_ports::{NodeRef, Principal, SesError, SesResult, WallCheck};

use super::DraftService;
use super::hardware::seen_from;
use crate::drawn::uplift::{Stands, over, through_floor};
use crate::dto::{DrawnDto, UpliftDto, UpliftFromDto, WallCheckRequest, WallSheetDto};

/// The walls of a model and what their checks say, each asked once.
pub(super) struct Checks<'a> {
    draft: &'a DraftService,
    sub: &'a ses_system::Model,
    solved: &'a ses_system::Solved,
    /// Every drawn wall, by its place in the model.
    walls: Vec<usize>,
    asked: BTreeMap<usize, Result<Option<WallCheck>, String>>,
}

fn feet(v: f64) -> String {
    ses_units::Format::default_for(ses_units::System::Imperial).format(ses_units::Length::from_in_f64(v * 12.0))
}

impl<'a> Checks<'a> {
    pub(super) fn new(draft: &'a DraftService, sub: &'a ses_system::Model, solved: &'a ses_system::Solved, walls: Vec<usize>) -> Self {
        Checks { draft, sub, solved, walls, asked: BTreeMap::new() }
    }

    fn size(&self, i: usize) -> [f64; 3] {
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
                    (a.not_ready.is_none(), a.tension_lb).partial_cmp(&(b.not_ready.is_none(), b.tension_lb)).unwrap_or(std::cmp::Ordering::Equal)
                }))
            })
            .clone()
    }

    /// One wall's own part, and its check when that has a number.
    fn part(&mut self, i: usize) -> (UpliftFromDto, Option<WallCheck>) {
        let t = &self.sub.things[i];
        let mut from = UpliftFromDto { wall: t.id.as_str().into(), name: t.name.clone(), sheet: None, title: String::new(), lb: None, says: Vec::new(), past: false };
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
        if let Some(why) = &c.not_ready {
            from.says.push(format!("its check {why}"));
            return (from, None);
        }
        from.lb = Some(c.tension_lb);
        if c.stale {
            from.says.push("something its check reads has changed since it ran; open it to run it again".into());
        }
        // A sheet for a group has the shortest and tallest wall of it.
        let [long, _, tall] = self.size(i).map(|v| v / 12.0);
        if c.length_ft > long + 0.1 || c.height_ft < tall - 0.1 {
            from.says.push(format!("its check is for a wall {} long and {} high; this one is {} by {}", feet(c.length_ft), feet(c.height_ft), feet(long), feet(tall)));
        }
        if c.segments > 1 {
            from.says.push(format!("its check has {} separate lengths of wall; the ones inside need holdowns at the openings too, which are not drawn", c.segments));
        }
        (from, Some(c))
    }

    /// The uplift at the bottom of wall `i`.
    pub(super) fn under(&mut self, i: usize) -> UpliftDto {
        let (Some(pose), Some(at)) = (self.solved.poses.get(i), self.walls.iter().position(|w| *w == i)) else {
            return UpliftDto::default();
        };
        let boxes: Vec<Stands> = self
            .walls
            .iter()
            .map(|w| {
                let size = self.solved.bodies.get(*w).unwrap_or(&self.sub.things[*w].body).sizes().map(|l| l.quanta() as f64);
                let (lo, hi) = seen_from(pose, crate::drawn::world_box(&self.solved.poses[*w], [0.0; 3], size));
                Stands { lo, hi }
            })
            .collect();
        let (mut own, check) = self.part(i);
        // Drawn walls mostly share a name, so each is said by where it is.
        own.name = "This wall".into();
        // Each wall's own sheet height: the arm its check already counts.
        let mut heights = BTreeMap::from([(at, check.as_ref().map(|c| c.height_ft))]);
        let mut from = vec![own];
        let stack = over(at, &boxes);
        let mut up = BTreeMap::from([(at, 0)]);
        for o in &stack {
            let (mut part, check) = self.part(self.walls[o.wall]);
            let stories = up.get(&o.on).copied().unwrap_or(0) + 1;
            up.insert(o.wall, stories);
            part.name = if stories == 1 { "The wall above".into() } else { format!("The wall {stories} stories up") };
            heights.insert(o.wall, check.as_ref().map(|c| c.height_ft));
            if o.past {
                part.past = true;
                part.lb = None;
                part.says = vec!["it reaches past the wall below, so its pull is not at that wall's ends; work it out by hand and type the uplift".into()];
            } else if let (Some(c), Some(Some(below))) = (&check, heights.get(&o.on)) {
                let more = through_floor(c.shear_plf, boxes[o.wall].lo[2] - boxes[o.on].lo[2], *below);
                if more >= 0.5 {
                    part.lb = part.lb.map(|lb| lb + more);
                    part.says.push(format!("{more:.0} lb of it is its shear crossing the floor"));
                }
            }
            from.push(part);
        }
        UpliftDto { checked_lb: from.iter().map(|f| f.lb).sum(), typed_lb: None, from }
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
