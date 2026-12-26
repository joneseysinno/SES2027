//! A building's typed shape as things to draw (ADR 0210): the floors, walls,
//! roofs, beams and posts of `ses_criteria::parts`, and the beams and posts
//! framed under them before the model was drawn in 3D ([`crate::framed`]).
//!
//! What the shape does not say is left out and said in the notes, never
//! guessed.

use std::collections::{BTreeMap, BTreeSet};

use ses_criteria::geometry::{Axis, RoofForm, Side};
use ses_criteria::parts::{FoundationForm, Link, Overhangs, PartKind, Placed, Structure, post_stations};

use crate::framed::solve::Member;
use crate::framed::{Kind, Node, Solved, Tree};

/// How it is drawn on plan, ft.
#[derive(Clone, Debug, PartialEq)]
pub enum How {
    /// A wall or a footing: along `a` to `b`, all of it on the left.
    Run { a: [f64; 2], b: [f64; 2] },
    /// A beam: the line along its middle.
    Middle { a: [f64; 2], b: [f64; 2] },
    Point([f64; 2]),
    /// West, south, east, north.
    Outline([f64; 4]),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub name: String,
    pub proto: &'static str,
    pub how: How,
    /// The height of its bottom, ft above grade.
    pub bottom: f64,
    /// Values it is made with: lengths are inches.
    pub set: Vec<(&'static str, String)>,
    /// What it says of what it is made of.
    pub says: Vec<(&'static str, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct House {
    /// What things stand on: a name and its height, lowest first.
    pub levels: Vec<(String, f64)>,
    /// What holds a thing up comes before it.
    pub pieces: Vec<Piece>,
    pub notes: Vec<String>,
}

impl House {
    /// West, south, east, north of everything, ft.
    pub fn bounds(&self) -> [f64; 4] {
        let points = self.pieces.iter().flat_map(|p| match &p.how {
            How::Run { a, b } | How::Middle { a, b } => vec![*a, *b],
            How::Point(a) => vec![*a],
            How::Outline([w, s, e, n]) => vec![[*w, *s], [*e, *n]],
        });
        points.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
    }
}

/// Heights nearer than this are the same level.
const SAME_FT: f64 = 0.5 / 12.0;
/// A foundation wall whose thickness was never typed.
const FOUNDATION_IN: f64 = 8.0;
/// The thickness [`generic/wall`] starts with.
const WALL_IN: f64 = 6.0;

pub(crate) fn inches(v: f64) -> String {
    format!("{}\"", (v * 1000.0).round() / 1000.0)
}

fn rect(p: &Placed) -> [f64; 4] {
    [p.rect.x, p.rect.y, p.rect.x + p.rect.length, p.rect.y + p.rect.width]
}

/// The run of a wall `t` ft thick on `side` of a plan, its outside on the
/// edge. North and south go corner to corner; the others fit between.
fn side_of([w, s, e, n]: [f64; 4], side: Side, t: f64, ends: [bool; 2]) -> How {
    let (low, high) = (if ends[0] { t } else { 0.0 }, if ends[1] { t } else { 0.0 });
    let (a, b) = match side {
        Side::South => ([w, s], [e, s]),
        Side::East => ([e, s + low], [e, n - high]),
        Side::North => ([e, n], [w, n]),
        Side::West => ([w, n - high], [w, s + low]),
    };
    How::Run { a, b }
}

const SIDES: [Side; 4] = [Side::South, Side::East, Side::North, Side::West];

/// The two ends of a line of no width, and which axis it runs along.
fn line([w, s, e, n]: [f64; 4]) -> ([f64; 2], [f64; 2]) {
    if e - w >= n - s { ([w, (s + n) / 2.0], [e, (s + n) / 2.0]) } else { ([(w + e) / 2.0, s], [(w + e) / 2.0, n]) }
}

struct Drawing<'a> {
    s: &'a Structure,
    tree: &'a Tree,
    solved: &'a Solved,
    out: House,
}

impl Drawing<'_> {
    fn name(&self, id: &str, or: &str) -> String {
        match self.s.part(id) {
            Some(p) if !p.name.is_empty() => p.name.clone(),
            _ => or.to_string(),
        }
    }

    fn put(&mut self, name: String, proto: &'static str, how: How, bottom: f64, set: Vec<(&'static str, String)>) {
        self.out.pieces.push(Piece { name, proto, how, bottom, set, says: Vec::new() });
    }

    /// The parts `id` sits on.
    fn under(&self, id: &str) -> Vec<&str> {
        self.s.links.iter().filter_map(|l| match l {
            Link::On { upper, lower } if upper == id => Some(lower.iter().map(String::as_str)),
            _ => None,
        }).flatten().collect()
    }

    /// The framing of one kind under a part, which repeats.
    fn framing(&self, part: &str, kinds: &[Kind]) -> Option<(&Node, &Member)> {
        self.solved.members.values().filter(|m| kinds.contains(&m.kind) && self.tree.assembly_of(&m.node) == part).max_by_key(|m| m.stations.len()).and_then(|m| Some((self.tree.node(&m.node)?, m)))
    }

    fn footings(&mut self) {
        for p in &self.s.parts {
            let PartKind::Footing { width_ft, thickness_ft, .. } = p.kind else { continue };
            let name = self.name(&p.id, "Footing");
            let Some(at) = self.solved.parts.placed.get(&p.id) else { continue };
            if thickness_ft <= 0.0 || width_ft <= 0.0 {
                self.out.notes.push(format!("{name}: no thickness typed, so not drawn."));
                continue;
            }
            let set = vec![("height", inches(thickness_ft * 12.0)), ("thickness", inches(width_ft * 12.0))];
            let on = self.s.links.iter().find_map(|l| match l {
                Link::On { upper, lower } if lower.contains(&p.id) => self.s.part(upper),
                _ => None,
            });
            match on.map(|u| &u.kind) {
                Some(PartKind::Foundation { .. }) => {
                    // As far past the wall outside as inside.
                    let past = (width_ft - self.thick(&on.expect("just read").id)) / 2.0;
                    let [w, s, e, n] = rect(at);
                    for side in SIDES {
                        self.put(format!("{name} {}", side.label()), "generic/footing", side_of([w - past, s - past, e + past, n + past], side, width_ft, [true, true]), at.bottom, set.clone());
                    }
                }
                Some(PartKind::Posts { count, bays_ft, .. }) => {
                    for (k, [x, y]) in along(rect(at), *count, bays_ft).into_iter().enumerate() {
                        let how = How::Run { a: [x - width_ft / 2.0, y - width_ft / 2.0], b: [x + width_ft / 2.0, y - width_ft / 2.0] };
                        self.put(format!("{name} {}", k + 1), "generic/footing", how, at.bottom, set.clone());
                    }
                }
                _ => {}
            }
        }
    }

    /// A foundation wall's thickness, ft.
    fn thick(&self, id: &str) -> f64 {
        self.tree.assembly_num(id, "t", FOUNDATION_IN) / 12.0
    }

    fn foundations(&mut self) {
        for p in &self.s.parts {
            let PartKind::Foundation { form, .. } = p.kind else { continue };
            let name = self.name(&p.id, form.label());
            let Some(at) = self.solved.parts.placed.get(&p.id) else { continue };
            let footing = self.under(&p.id).into_iter().filter(|f| matches!(self.s.part(f).map(|p| &p.kind), Some(PartKind::Footing { .. }))).find_map(|f| self.solved.parts.placed.get(f));
            let Some(footing) = footing.filter(|_| form != FoundationForm::Slab) else {
                self.out.notes.push(format!("{name}: not drawn, because only its outline and its top were typed."));
                continue;
            };
            let (t, high) = (self.thick(&p.id), at.top - footing.top);
            let set = vec![("height", inches(high * 12.0)), ("thickness", inches(t * 12.0))];
            for side in SIDES {
                self.put(format!("{name} {}", side.label()), "generic/wall", side_of(rect(at), side, t, [true, true]), footing.top, set.clone());
            }
        }
    }

    /// Walls that only hold an open roof's place (ADR 0167).
    fn stand_ins(&self) -> BTreeSet<&str> {
        let open = self.s.parts.iter().filter(|p| matches!(p.kind, PartKind::Roof { open: true, .. }));
        open.flat_map(|p| self.under(&p.id)).filter(|w| matches!(self.s.part(w).map(|p| &p.kind), Some(PartKind::Wall { .. }))).collect()
    }

    fn walls(&mut self) {
        let skip: BTreeSet<String> = self.stand_ins().into_iter().map(String::from).collect();
        let sides: Vec<(&str, Side, [f64; 4], f64)> = self
            .s
            .parts
            .iter()
            .filter(|p| !skip.contains(&p.id))
            .filter_map(|p| match p.kind {
                PartKind::Wall { side, .. } => self.solved.parts.placed.get(&p.id).map(|at| (p.id.as_str(), side, rect(at), at.bottom)),
                _ => None,
            })
            .collect();
        for (id, side, at, bottom) in &sides {
            let PartKind::Wall { height_ft, parapet_ft, .. } = self.s.part(id).expect("just read").kind else { continue };
            let meets = |x: Side| sides.iter().any(|(_, s, r, b)| *s == x && r == at && b == bottom);
            let t = self.tree.assembly_num(id, "t", WALL_IN) / 12.0;
            let name = self.name(id, &format!("Wall {}", side.label()));
            let set = vec![("height", inches((height_ft + parapet_ft) * 12.0)), ("thickness", inches(t * 12.0))];
            self.put(name, "generic/wall", side_of(*at, *side, t, [meets(Side::South), meets(Side::North)]), *bottom, set);
        }
        if !skip.is_empty() {
            self.out.notes.push(format!("{} walls under an open roof only held its place, so they are not drawn.", skip.len()));
        }
    }

    fn posts(&mut self) {
        for p in &self.s.parts {
            let PartKind::Posts { count, bays_ft, .. } = &p.kind else { continue };
            let Some(at) = self.solved.parts.placed.get(&p.id) else { continue };
            let name = self.name(&p.id, "Post");
            for (k, q) in along(rect(at), *count, bays_ft).into_iter().enumerate() {
                self.put(format!("{name} {}", k + 1), "generic/column", How::Point(q), at.bottom, vec![("height", inches((at.top - at.bottom) * 12.0))]);
            }
        }
    }

    fn beams(&mut self) {
        for p in &self.s.parts {
            let PartKind::Beam { depth_ft } = p.kind else { continue };
            let Some(at) = self.solved.parts.placed.get(&p.id) else { continue };
            let (a, b) = line(rect(at));
            // With no depth typed it hangs down from what it holds.
            let deep = if depth_ft > 0.0 { depth_ft } else { 11.875 / 12.0 };
            if depth_ft <= 0.0 {
                self.out.notes.push(format!("{}: no depth typed, so drawn 11 7/8\" deep.", self.name(&p.id, "Beam")));
            }
            self.put(self.name(&p.id, "Beam"), "generic/beam", How::Middle { a, b }, at.top - deep, vec![("height", inches(deep * 12.0))]);
        }
        // Each one framed under a floor or a roof.
        for m in self.solved.members.values().filter(|m| matches!(m.kind, Kind::Beam | Kind::Header | Kind::Post) && m.profile.is_empty()) {
            let Some(node) = self.tree.node(&m.node) else { continue };
            let name = [node.mark.as_str(), node.label()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
            for st in &m.stations {
                let at = m.rect_at(*st);
                let size = |v: f64| inches(v * 12.0);
                if m.kind == Kind::Post {
                    self.put(name.clone(), "generic/column", How::Point([(at[0] + at[2]) / 2.0, (at[1] + at[3]) / 2.0]), m.z0, vec![("height", size(m.z1 - m.z0)), ("thickness", size(m.b)), ("width", size(m.b))]);
                } else {
                    let (a, b) = if m.run == 0 { ([m.start, *st], [m.end, *st]) } else { ([*st, m.start], [*st, m.end]) };
                    self.put(name.clone(), "generic/beam", How::Middle { a, b }, m.z0, vec![("height", size(m.d)), ("thickness", size(m.b))]);
                }
                if !node.spec.is_empty() {
                    self.out.pieces.last_mut().expect("just put").says.push(("what", node.spec.clone()));
                }
            }
        }
    }

    fn floors(&mut self) {
        for p in &self.s.parts {
            let PartKind::Floor { .. } = p.kind else { continue };
            let Some(at) = self.solved.parts.placed.get(&p.id) else { continue };
            let name = self.name(&p.id, "Floor");
            let deep = at.top - at.bottom;
            if deep <= 0.0 {
                self.out.notes.push(format!("{name}: no thickness typed, so not drawn."));
                continue;
            }
            let joists = self.framing(&p.id, &[Kind::Joist]).map(|(n, m)| {
                let mut says = vec![("span", if m.run == 0 { "x" } else { "y" }.to_string())];
                says.extend((!n.spec.is_empty()).then(|| ("what", n.spec.clone())));
                says.extend(m.spacing.map(|v| ("spacing_in", ((v * 1000.0).round() / 1000.0).to_string())));
                says
            });
            let holes = self.solved.members.values().filter(|m| m.kind == Kind::Opening && self.tree.assembly_of(&m.node) == p.id).count();
            if holes > 0 {
                self.out.notes.push(format!("{name}: {holes} stair or floor opening{} not drawn.", if holes == 1 { "" } else { "s" }));
            }
            self.put(name, "generic/floor", How::Outline(rect(at)), at.bottom, vec![("depth", inches(deep * 12.0))]);
            self.out.pieces.last_mut().expect("just put").says = joists.unwrap_or_default();
        }
    }

    fn roofs(&mut self) {
        for p in &self.s.parts {
            let PartKind::Roof { form, pitch, ridge, reversed, heel_ft, overhang, .. } = &p.kind else { continue };
            let Some(at) = self.solved.parts.placed.get(&p.id) else { continue };
            let name = self.name(&p.id, "Roof");
            let plan = rect(at);
            let bottom = at.bottom - heel_ft;
            let framed = self.framing(&p.id, &[Kind::Truss, Kind::Rafter]).map(|(n, m)| (n.kind, n.spec.clone(), m.spacing));
            if *form == RoofForm::Flat || *pitch <= 0.0 {
                self.put(name, "generic/roof", How::Outline(plan), bottom, vec![]);
                continue;
            }
            // Where it hangs says which way an attached one falls.
            let hung = self.s.attached_side(&p.id);
            let along = hung.map_or(*ridge, |s| s.axis().other());
            let trusses = framed.as_ref().is_some_and(|f| f.0 == Kind::Truss);
            let (proto, turned) = match form {
                RoofForm::Mono => ("roof/shed-rafters", hung.map_or(*reversed, |s| matches!(s, Side::North | Side::East))),
                RoofForm::Hip => (if trusses { "roof/hip-trusses" } else { "roof/hip-rafters" }, false),
                _ => (if trusses { "roof/gable-trusses" } else { "roof/gable-rafters" }, false),
            };
            let [l, w] = [plan[2] - plan[0], plan[3] - plan[1]];
            // `longer` is the plan's x when its sides are equal.
            let longer = (along == Axis::Y) == (w > l);
            let (eaves, rakes) = edges(overhang, along);
            let past = if hung.is_some() { 0.0 } else { eaves };
            if hung.is_some() && eaves > 0.0 {
                self.out.notes.push(format!("{name}: drawn to its beam, without the {} it runs past it.", inches(eaves * 12.0)));
            }
            let spacing = framed.as_ref().and_then(|f| f.2);
            let mut set = vec![
                ("pitch", ((pitch * 1000.0).round() / 1000.0).to_string()),
                (ses_system::ALONG, format!("{}{}", if longer { "longer" } else { "shorter" }, if turned { " turned" } else { "" })),
                ("overhang", inches(past * 12.0)),
                ("rake", inches(rakes * 12.0)),
            ];
            if *heel_ft > 0.0 {
                set.push(("heel", inches(heel_ft * 12.0)));
            }
            set.extend(spacing.map(|v| ("spacing", inches(v))));
            let says = framed.filter(|f| !f.1.is_empty()).map(|f| ("what", f.1));
            self.put(name, proto, How::Outline(plan), bottom, set);
            self.out.pieces.last_mut().expect("just put").says.extend(says);
        }
    }

    /// What the walls and posts stand on, and the lowest thing there is.
    fn levels(&mut self) {
        let mut at: Vec<(String, f64)> = Vec::new();
        for p in &self.s.parts {
            if matches!(p.kind, PartKind::Foundation { .. } | PartKind::Floor { .. })
                && let Some(x) = self.solved.parts.placed.get(&p.id)
            {
                let floor = matches!(p.kind, PartKind::Floor { .. });
                match at.iter_mut().find(|l| (l.1 - x.top).abs() < SAME_FT) {
                    // A floor names a level better than what is under it.
                    Some(l) if floor => l.0 = self.name(&p.id, "Floor"),
                    Some(_) => {}
                    None => at.push((self.name(&p.id, if floor { "Floor" } else { "Foundation" }), x.top)),
                }
            }
        }
        // Only the ones something stands on.
        let stands = |z: f64| self.out.pieces.iter().any(|p| matches!(p.how, How::Run { .. } | How::Point(_)) && (p.bottom - z).abs() < SAME_FT);
        at.retain(|l| stands(l.1));
        if at.is_empty() {
            at.push(("Ground".into(), 0.0));
        }
        at.sort_by(|a, b| a.1.total_cmp(&b.1));
        self.out.levels = at;
    }
}

/// Where each post of a line stands.
fn along(at: [f64; 4], count: u32, bays: &[f64]) -> Vec<[f64; 2]> {
    let (a, b) = line(at);
    let x = b[0] - a[0] >= b[1] - a[1];
    let long = if x { b[0] - a[0] } else { b[1] - a[1] };
    post_stations(count, bays, long).into_iter().map(|d| if x { [a[0] + d, a[1]] } else { [a[0], a[1] + d] }).collect()
}

/// The most a roof runs past its walls at its eaves and at its ends, ft.
fn edges(o: &Overhangs, along: Axis) -> (f64, f64) {
    let most = |a: Side, b: Side| o.get(a).max(o.get(b));
    let (ns, ew) = (most(Side::North, Side::South), most(Side::East, Side::West));
    if along == Axis::X { (ns, ew) } else { (ew, ns) }
}

/// What to draw for a building, or an empty one when nothing in it could be
/// placed.
pub fn of(s: &Structure, tree: &Tree) -> House {
    let solved = tree.solve(s);
    let mut d = Drawing { s, tree, solved: &solved, out: House::default() };
    d.footings();
    d.foundations();
    d.walls();
    d.posts();
    d.beams();
    d.floors();
    d.roofs();
    d.levels();
    d.out.notes.extend(solved.parts.flags.iter().cloned());
    let lost: BTreeMap<&str, &str> = solved.flags.iter().map(|f| (f.node.as_str(), f.text.as_str())).collect();
    d.out.notes.extend(lost.values().map(|t| t.to_string()));
    d.out.notes = by_reason(std::mem::take(&mut d.out.notes));
    d.out
}

/// One line for each reason, so seven slabs left out alike read as one.
fn by_reason(notes: Vec<String>) -> Vec<String> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for n in notes {
        let (who, why) = n.split_once(": ").map_or(("", n.as_str()), |(a, b)| (a, b));
        match out.iter_mut().find(|(w, _)| w == why) {
            Some((_, l)) => l.push(who.to_string()),
            None => out.push((why.to_string(), vec![who.to_string()])),
        }
    }
    out.into_iter()
        .map(|(why, who)| match who.as_slice() {
            [one] if one.is_empty() => why,
            [one] => format!("{one}: {why}"),
            [a, b] => format!("{a} and {b}: {why}"),
            [a, b, rest @ ..] => format!("{a}, {b} and {} more: {why}", rest.len()),
            [] => why,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framed::rickert::rickert;

    #[test]
    fn a_framed_house_is_drawn_whole() {
        let (s, tree) = rickert();
        let h = of(&s, &tree);
        let named = |n: &str| h.pieces.iter().filter(|p| p.name.starts_with(n)).collect::<Vec<_>>();
        assert_eq!((named("Main wall").len(), named("Knee wall").len(), named("Basement wall").len()), (4, 4, 4));
        // The south wall is on the outside edge, corner to corner, and the
        // west one fits between.
        let south = named("Main wall south")[0];
        assert_eq!(south.how, How::Run { a: [0.0, 0.0], b: [38.0, 0.0] });
        assert_eq!(named("Main wall west")[0].how, How::Run { a: [0.0, 27.5], b: [0.0, 0.5] });
        // The basement goes from its footing up to the floor.
        let base = named("Basement wall south")[0];
        assert!((base.bottom + 7.17).abs() < 1e-6 && base.set[0].1 == "98.04\"", "{base:?}");
        // Both decks: four posts and a beam each.
        assert_eq!(h.pieces.iter().filter(|p| p.proto == "generic/column").count(), 8);
        let framed: Vec<_> = h.pieces.iter().filter(|p| p.name.starts_with("B2-1")).collect();
        assert_eq!(framed.len(), 2, "both beams of the main floor");
        // Trusses keep their spacing, and a porch falls away from its wall.
        let roof = named("Main roof")[0];
        assert_eq!(roof.proto, "roof/gable-trusses");
        assert!(roof.set.contains(&("spacing", "24\"".into())) && roof.set.contains(&("along", "longer".into())), "{:?}", roof.set);
        assert!(named("Front deck roof")[0].set.contains(&("along", "longer".into())));
        assert!(named("Back deck roof")[0].set.contains(&("along", "longer turned".into())));
        // Floors say what they are framed with.
        assert!(named("Main floor")[0].says.iter().any(|(k, v)| *k == "what" && v.contains("TJI")));
        assert_eq!(h.levels.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["Main floor", "Second floor"]);
        assert!(h.notes.iter().any(|n| n.contains("opening")) && h.notes.iter().any(|n| n.contains("screws")), "{:?}", h.notes);
    }

    #[test]
    fn what_is_left_out_alike_is_said_once() {
        let l = ["A: thin.", "B: thin.", "C: thin.", "D: tall.", "Alone."].map(String::from).to_vec();
        assert_eq!(by_reason(l), ["A, B and 1 more: thin.", "D: tall.", "Alone."]);
    }

    #[test]
    fn a_shape_with_no_framing_is_drawn_too() {
        let h = of(&ses_criteria::parts::starters::one_story(), &Tree::default());
        assert_eq!(h.pieces.iter().filter(|p| p.proto == "generic/wall").count(), 4);
        assert_eq!(h.pieces.iter().filter(|p| p.proto.starts_with("roof/")).count(), 1);
        assert!(h.notes.iter().any(|n| n.contains("not drawn")), "a slab: {:?}", h.notes);
        assert!(!h.levels.is_empty());
        assert_eq!(of(&Structure::default(), &Tree::default()).pieces, []);
    }
}
