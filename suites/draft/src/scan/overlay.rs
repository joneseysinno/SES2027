//! Another set of plans laid over this one, and where the two disagree (ADR
//! 0178): the architect's final sheets over the structural drawing.
//!
//! The two are lined up by their walls, not by their corners: every pair of
//! parallel walls votes for the shift that would put one on the other, and
//! the shift with the most wall length behind it wins. One wing that moved
//! is then a difference, not the reason everything else looks wrong.
//! Nothing here changes the set.
//!
//! A picture is read less surely than a PDF. Laid over a set it is `rough`:
//! walls within 3 in agree, openings are left out, and what the picture
//! shows besides (a counter, a dimension line taken for a wall) is counted,
//! not listed.

use serde::{Deserialize, Serialize};

use super::combine::{family, shifted};
use super::{FindShape, storey_of};

/// Closer than this is the same place, ft (1 in).
const SAME: f64 = 1.0 / 12.0;
/// The same, when one of the two was read from a picture, ft.
const SAME_ROUGH: f64 = 3.0 / 12.0;
/// A wall this near is the same wall moved, not another, ft.
const NEAR: f64 = 2.0;
/// An opening's middle may be this far along and still be the same one, ft.
const NEAR_OPENING: f64 = 3.0;
/// An opening is drawn this loosely along its wall, ft (2 in).
const SAME_OPENING: f64 = 2.0 / 12.0;
/// Shorter bits of wall are jambs and returns, ft.
const SHORT: f64 = 1.5;

/// One thing on a plan, in the plan's own frame, ft.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// What a person calls it ("W3").
    pub name: String,
    /// A library kind path.
    pub kind: String,
    pub shape: FindShape,
    /// A wall with the outdoors on one side.
    pub outside: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub title: String,
    pub sheet: String,
    pub items: Vec<Item>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Differs {
    Moved,
    Size,
    /// On the other plan only.
    Theirs,
    /// On this set's plan only.
    Ours,
}

/// One disagreement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mismatch {
    pub how: Differs,
    /// In words, with how far.
    pub what: String,
    /// Where, in this set's plan, ft.
    pub at: [f64; 2],
}

/// One storey laid over.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverlayPlan {
    pub title: String,
    pub sheet: String,
    pub their_title: String,
    pub their_sheet: String,
    /// Walls and openings found in the same place on both.
    pub agree: usize,
    /// Lines on a picture that may be walls this set does not have.
    #[serde(default)]
    pub unsure: usize,
    pub mismatches: Vec<Mismatch>,
    /// Both plans, this set's grey and the other's blue, with a numbered
    /// ring at each mismatch.
    pub svg: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OverlayDto {
    pub plans: Vec<OverlayPlan>,
    /// What could not be compared, and why.
    pub notes: Vec<String>,
}

/// Feet and inches to the nearest eighth ("12'-4 1/2\"").
fn ft(v: f64) -> String {
    let e = (v.abs() * 96.0).round() as i64;
    let (f, e) = (e / 96, e % 96);
    let (i, n) = (e / 8, e % 8);
    let part = match n {
        0 => String::new(),
        4 => " 1/2".into(),
        2 | 6 => format!(" {}/4", n / 2),
        _ => format!(" {n}/8"),
    };
    if f > 0 { format!("{f}'-{i}{part}\"") } else if i == 0 && n > 0 { format!("{}\"", part.trim()) } else { format!("{i}{part}\"") }
}

/// A wall or an opening standing square to the sheet.
#[derive(Clone, Copy)]
struct Bar {
    /// Runs east-west.
    x: bool,
    /// Along, from and to.
    s: [f64; 2],
    /// Across, one face and the other.
    c: [f64; 2],
}

impl Bar {
    fn of(s: &FindShape) -> Option<Bar> {
        let x = matches!(s, FindShape::Line { .. }).then(|| s.runs_x())??;
        let b = s.bounds();
        Some(if x { Bar { x, s: [b[0], b[2]], c: [b[1], b[3]] } } else { Bar { x, s: [b[1], b[3]], c: [b[0], b[2]] } })
    }
    fn len(&self) -> f64 {
        self.s[1] - self.s[0]
    }
    fn mid(&self) -> f64 {
        (self.s[0] + self.s[1]) / 2.0
    }
    fn at(&self) -> [f64; 2] {
        let c = (self.c[0] + self.c[1]) / 2.0;
        if self.x { [self.mid(), c] } else { [c, self.mid()] }
    }
    fn overlap(&self, o: &Bar) -> f64 {
        self.s[1].min(o.s[1]) - self.s[0].max(o.s[0])
    }
    /// How far `o` stands off this one, across: by whichever face is nearer,
    /// since the two may draw different thicknesses (studs or finish).
    fn off(&self, o: &Bar) -> f64 {
        let d = [o.c[0] - self.c[0], o.c[1] - self.c[1], (o.c[0] + o.c[1] - self.c[0] - self.c[1]) / 2.0];
        d.into_iter().min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0)
    }
}

fn bars(p: &Plan, fam: &str) -> Vec<(String, Bar)> {
    p.items.iter().filter(|i| family(&i.kind) == fam).filter_map(|i| Some((i.name.clone(), Bar::of(&i.shape)?))).collect()
}

/// The shift that puts `theirs` on `ours`, and the share of their wall
/// length that then stands on a wall, 0 to 1.
pub fn line_up(ours: &Plan, theirs: &Plan, rough: bool) -> ([f64; 2], f64) {
    let near_by = if rough { SAME_ROUGH } else { SAME };
    let (a, b) = (bars(ours, "wall"), bars(theirs, "wall"));
    let mut d = [0.0; 2];
    for (k, x) in [(0, false), (1, true)] {
        let votes: Vec<(f64, f64)> = b
            .iter()
            .filter(|w| w.1.x == x)
            .flat_map(|(_, w)| a.iter().filter(move |o| o.1.x == x).map(move |(_, o)| (w.off(o), w.len().min(o.len()))))
            .collect();
        let score = |at: f64| votes.iter().map(|(v, w)| if (v - at).abs() <= near_by { *w } else { 0.0 }).sum::<f64>();
        // Of two shifts as good, the smaller: a plan of equal bays.
        if let Some(best) = votes.iter().map(|v| v.0).max_by(|p, q| score(*p).total_cmp(&score(*q)).then(q.abs().total_cmp(&p.abs()))) {
            let near: Vec<&(f64, f64)> = votes.iter().filter(|v| (v.0 - best).abs() <= near_by).collect();
            d[k] = near.iter().map(|v| v.0 * v.1).sum::<f64>() / near.iter().map(|v| v.1).sum::<f64>().max(1e-9);
        }
    }
    let moved = moved(theirs, d);
    let all: f64 = b.iter().map(|w| w.1.len()).sum();
    let on: f64 = bars(&moved, "wall").iter().map(|(_, w)| a.iter().filter(|o| o.1.x == w.x && o.1.off(w).abs() <= near_by).map(|o| o.1.overlap(w).max(0.0)).sum::<f64>().min(w.len())).sum();
    (d, if all > 0.0 { on / all } else { 0.0 })
}

fn moved(p: &Plan, d: [f64; 2]) -> Plan {
    Plan { items: p.items.iter().map(|i| Item { shape: shifted(&i.shape, d), ..i.clone() }).collect(), ..p.clone() }
}

fn way(x: bool, d: f64) -> &'static str {
    match (x, d > 0.0) {
        (true, true) => "north",
        (true, false) => "south",
        (false, true) => "east",
        (false, false) => "west",
    }
}

/// The outside walls of a floor over the foundation that holds them up:
/// each one off its foundation wall, or with none under it. What the
/// foundation has besides (porches, inside bearing lines) is not a
/// disagreement.
pub fn compare_under(foundation: &Plan, floor: &Plan, rough: bool) -> OverlayPlan {
    let walls = Plan { items: floor.items.iter().filter(|i| i.outside && family(&i.kind) == "wall").cloned().collect(), ..floor.clone() };
    let mut out = compare(foundation, &walls, rough);
    out.mismatches.retain(|m| m.how != Differs::Ours);
    for m in out.mismatches.iter_mut().filter(|m| m.how == Differs::Theirs) {
        m.what = m.what.replace("Their plan has a wall", "Their plan has an outside wall").replace("here (", "(").replace("; this set does not.", " with no foundation wall under it.");
    }
    let (d, _) = line_up(foundation, &walls, rough);
    out.svg = draw(foundation, &moved(&walls, d), &out.mismatches);
    out
}

/// `theirs` over `ours`, both the same storey.
pub fn compare(ours: &Plan, theirs: &Plan, rough: bool) -> OverlayPlan {
    let same_by = if rough { SAME_ROUGH } else { SAME };
    let (d, _) = line_up(ours, theirs, rough);
    let theirs = moved(theirs, d);
    let mut out = Vec::new();
    let (mut agree, mut unsure) = (0, 0);

    let (a, b) = (bars(ours, "wall"), bars(&theirs, "wall"));
    let same = |o: &Bar, w: &Bar| o.x == w.x && o.off(w).abs() <= NEAR && o.overlap(w) >= 0.5 * o.len().min(w.len());
    let nearest = |w: &Bar, list: &[(String, Bar)]| {
        list.iter().enumerate().filter(|(_, (_, o))| same(o, w)).min_by(|p, q| p.1.1.off(w).abs().total_cmp(&q.1.1.off(w).abs())).map(|(i, _)| i)
    };
    // A wall of ours one of theirs stands on has not moved, whatever else
    // runs near it.
    let mut told: Vec<bool> = a.iter().map(|(_, o)| b.iter().any(|(_, w)| w.len() >= SHORT && same(o, w) && o.off(w).abs() <= same_by)).collect();
    for (name, w) in b.iter().filter(|w| w.1.len() >= SHORT) {
        match nearest(w, &a) {
            Some(i) => {
                let off = a[i].1.off(w);
                if off.abs() <= same_by {
                    agree += 1;
                } else if !std::mem::replace(&mut told[i], true) {
                    out.push(Mismatch { how: Differs::Moved, what: format!("Wall {} stands {} further {} on their plan.", a[i].0, if rough { format!("about {}", ft((off * 12.0).round() / 12.0)) } else { ft(off) }, way(w.x, off)), at: a[i].1.at() });
                }
            }
            None if rough => unsure += 1,
            None => out.push(Mismatch { how: Differs::Theirs, what: format!("Their plan has a wall {} long here ({name}); this set does not.", ft(w.len())), at: w.at() }),
        }
    }
    for (name, o) in a.iter().filter(|o| o.1.len() >= SHORT) {
        if nearest(o, &b).is_none() {
            out.push(Mismatch { how: Differs::Ours, what: if rough { format!("Wall {name}, {} long, was not seen in the picture.", ft(o.len())) } else { format!("Wall {name}, {} long, is not on their plan.", ft(o.len())) }, at: o.at() });
        }
    }

    // Openings, each with the nearest one free in about the same wall.
    let openings = |p: &Plan| if rough { Vec::new() } else { bars(p, "opening") };
    let (a, b) = (openings(ours), openings(&theirs));
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (i, (_, o)) in a.iter().enumerate() {
        for (j, (_, w)) in b.iter().enumerate() {
            let along = (o.mid() - w.mid()).abs();
            if o.x == w.x && along <= NEAR_OPENING && o.off(w).abs() <= NEAR {
                pairs.push((along + o.off(w).abs(), i, j));
            }
        }
    }
    pairs.sort_by(|p, q| p.0.total_cmp(&q.0));
    let (mut ours_of, mut theirs_of) = (vec![None; a.len()], vec![false; b.len()]);
    for (_, i, j) in pairs {
        if ours_of[i].is_none() && !theirs_of[j] {
            ours_of[i] = Some(j);
            theirs_of[j] = true;
        }
    }
    for (i, (name, o)) in a.iter().enumerate() {
        let Some((_, w)) = ours_of[i].map(|j| &b[j]) else {
            out.push(Mismatch { how: Differs::Ours, what: format!("Opening {name}, {} wide, is not on their plan.", ft(o.len())), at: o.at() });
            continue;
        };
        let (wider, along) = (w.len() - o.len(), w.mid() - o.mid());
        // One jamb the same and the other not is a size, not a move.
        let jamb = (w.s[0] - o.s[0]).abs().min((w.s[1] - o.s[1]).abs());
        if wider.abs() > SAME_OPENING {
            out.push(Mismatch { how: Differs::Size, what: format!("Opening {name} is {} wide here and {} on their plan.", ft(o.len()), ft(w.len())), at: o.at() });
        } else if jamb > SAME_OPENING {
            out.push(Mismatch { how: Differs::Moved, what: format!("Opening {name} is {} further {} on their plan.", ft(along), way(!o.x, along)), at: o.at() });
        } else {
            agree += 1;
        }
    }
    for (_, w) in b.iter().zip(&theirs_of).filter(|(_, used)| !**used).map(|(w, _)| w) {
        out.push(Mismatch { how: Differs::Theirs, what: format!("Their plan has an opening {} wide here; this set does not.", ft(w.len())), at: w.at() });
    }

    // Read across the plan from the north-west, as a person would.
    out.sort_by(|p, q| ((q.at[1] / 8.0).round()).total_cmp(&(p.at[1] / 8.0).round()).then(p.at[0].total_cmp(&q.at[0])));
    let svg = draw(ours, &theirs, &out);
    OverlayPlan { title: ours.title.clone(), sheet: ours.sheet.clone(), their_title: theirs.title.clone(), their_sheet: theirs.sheet.clone(), agree, unsure, mismatches: out, svg }
}

fn draw(ours: &Plan, theirs: &Plan, out: &[Mismatch]) -> String {
    let all = || ours.items.iter().chain(&theirs.items).filter(|i| matches!(family(&i.kind), "wall" | "opening"));
    let b = all().map(|i| i.shape.bounds()).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let pad = 3.0;
    let y = |v: f64| b[3] - v;
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{:.2} {:.2} {:.2} {:.2}\" class=\"sc-overlay\">",
        b[0] - pad,
        -pad,
        b[2] - b[0] + 2.0 * pad,
        b[3] - b[1] + 2.0 * pad
    );
    // Openings over their walls, so a gap shows as one.
    for (p, wall, open) in [(ours, "fill=\"#9aa0a6\"", "fill=\"#fff\" stroke=\"#9aa0a6\" stroke-width=\"0.08\""), (theirs, "fill=\"#1a73e8\" fill-opacity=\"0.28\" stroke=\"#1a73e8\" stroke-width=\"0.08\"", "fill=\"none\" stroke=\"#1a73e8\" stroke-width=\"0.12\" stroke-dasharray=\"0.4 0.25\"")] {
        for (fam, look) in [("wall", wall), ("opening", open)] {
            for i in p.items.iter().filter(|i| family(&i.kind) == fam) {
                let q = i.shape.bounds();
                s.push_str(&format!("<rect x=\"{:.3}\" y=\"{:.3}\" width=\"{:.3}\" height=\"{:.3}\" {look}/>", q[0], y(q[3]), q[2] - q[0], q[3] - q[1]));
            }
        }
    }
    for (n, m) in out.iter().enumerate() {
        let (cx, cy) = (m.at[0], y(m.at[1]));
        s.push_str(&format!("<circle cx=\"{cx:.2}\" cy=\"{cy:.2}\" r=\"1.1\" fill=\"#fff\" fill-opacity=\"0.85\" stroke=\"#d93025\" stroke-width=\"0.15\"/><text x=\"{cx:.2}\" y=\"{:.2}\" font-size=\"1.2\" font-family=\"Arial, sans-serif\" text-anchor=\"middle\" fill=\"#d93025\">{}</text>", cy + 0.42, n + 1));
    }
    s.push_str("</svg>");
    s
}

/// Lay every plan of `theirs` over the one of `ours` that shows the same
/// storey: by title, then by whose walls it fits best. `rough`: theirs was
/// read from a picture.
pub fn overlay(ours: &[Plan], theirs: &[Plan], rough: bool) -> OverlayDto {
    let mut out = OverlayDto::default();
    let mut used = vec![false; theirs.len()];
    // Laid over a foundation, and still free for a plan of its own storey.
    let mut under = used.clone();
    for o in ours {
        let storey = storey_of(&o.title);
        let fit = (0..theirs.len())
            .filter(|j| !used[*j])
            .filter(|j| { let t = storey_of(&theirs[*j].title); t == storey || t.is_none() || storey.is_none() })
            .map(|j| (line_up(o, &theirs[j], rough).1, j))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        match fit.filter(|f| f.0 >= 0.3) {
            Some((_, j)) => {
                used[j] = true;
                out.plans.push(compare(o, &theirs[j], rough));
            }
            // An architect's set often has no foundation plan: what stands
            // on this one is their lowest floor.
            None if storey == Some(0) && theirs.iter().any(|t| storey_of(&t.title) == Some(1)) => {
                let (j, floor) = theirs.iter().enumerate().filter(|(_, t)| storey_of(&t.title) == Some(1)).max_by(|(_, a), (_, b)| line_up(o, a, rough).1.total_cmp(&line_up(o, b, rough).1)).expect("one is there");
                under[j] = true;
                out.plans.push(compare_under(o, floor, rough));
                out.notes.push(format!("Their set has no foundation plan, so the outside walls of their {} are laid over {}.", floor.title, o.title));
            }
            // Framing is drawn over the walls that hold it up, so a roof
            // framing plan's walls are those of the floor below it, whatever
            // the titles say: here the walls alone decide.
            None => {
                let floor = (0..theirs.len()).filter(|_| o.title.to_ascii_uppercase().contains("FRAMING")).map(|j| (line_up(o, &theirs[j], rough).1, j)).max_by(|a, b| a.0.total_cmp(&b.0));
                match floor.filter(|f| f.0 >= 0.6) {
                    Some((_, j)) => {
                        used[j] = true;
                        out.plans.push(compare(o, &theirs[j], rough));
                        out.notes.push(format!("The walls under {} are those of their {}, so the two are compared.", o.title, theirs[j].title));
                    }
                    None => out.notes.push(format!("No plan in their set matches {} ({}).", o.title, o.sheet)),
                }
            }
        }
    }
    for t in theirs.iter().enumerate().filter(|(j, _)| !used[*j] && !under[*j]).map(|(_, t)| t) {
        out.notes.push(format!("Their {} ({}) was not matched to a plan of this set.", t.title, t.sheet));
    }
    for (whose, list) in [("this set's", ours), ("their", theirs)] {
        for p in list {
            let n = p.items.iter().filter(|i| family(&i.kind) == "wall" && Bar::of(&i.shape).is_none()).count();
            if n > 0 {
                out.notes.push(format!("{n} walls at an angle on {whose} {} are not compared.", p.title));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall(name: &str, a: [f64; 2], b: [f64; 2]) -> Item {
        Item { name: name.into(), kind: "wall".into(), shape: FindShape::Line { a, b, width: 0.5 }, outside: name != "W5" }
    }
    fn open(name: &str, a: [f64; 2], b: [f64; 2]) -> Item {
        Item { name: name.into(), kind: "filler/window".into(), shape: FindShape::Line { a, b, width: 0.5 }, outside: name != "W5" }
    }
    fn house() -> Plan {
        Plan {
            title: "MAIN FLOOR PLAN".into(),
            sheet: "S-2".into(),
            items: vec![
                wall("W1", [0.0, 0.25], [40.0, 0.25]),
                wall("W2", [0.0, 23.75], [40.0, 23.75]),
                wall("W3", [0.25, 0.0], [0.25, 24.0]),
                wall("W4", [39.75, 0.0], [39.75, 24.0]),
                wall("W5", [22.0, 0.0], [22.0, 24.0]),
                open("O1", [5.0, 0.25], [8.0, 0.25]),
                open("O2", [28.0, 0.25], [34.0, 0.25]),
            ],
        }
    }
    fn at(p: &Plan, d: [f64; 2]) -> Plan {
        Plan { sheet: "A-1".into(), ..moved(p, d) }
    }

    #[test]
    fn the_same_plan_drawn_elsewhere_on_its_sheet_agrees() {
        let o = overlay(&[house()], &[at(&house(), [13.0, -7.0])], false);
        assert_eq!((o.plans[0].agree, o.plans[0].mismatches.len()), (7, 0), "{:?}", o.plans[0].mismatches);
        assert!(o.notes.is_empty());
    }

    #[test]
    fn what_the_architect_changed_is_what_is_told() {
        let mut t = house();
        // An inside wall 6" east, a window 1 ft narrower, one 2 ft along,
        // and a new wall.
        t.items[4] = wall("A5", [22.5, 0.0], [22.5, 24.0]);
        t.items[5] = open("A1", [5.0, 0.25], [7.0, 0.25]);
        t.items[6] = open("A2", [30.0, 0.25], [36.0, 0.25]);
        t.items.push(wall("A6", [22.5, 12.0], [39.5, 12.0]));
        let o = overlay(&[house()], &[at(&t, [100.0, 50.0])], false);
        let said: Vec<&str> = o.plans[0].mismatches.iter().map(|m| m.what.as_str()).collect();
        assert_eq!(said.len(), 4, "{said:?}");
        for w in ["Wall W5 stands 6\" further east", "Opening O1 is 3'-0\" wide here and 2'-0\"", "Opening O2 is 2'-0\" further east", "Their plan has a wall 17'-0\" long"] {
            assert!(said.iter().any(|s| s.contains(w)), "{w}: {said:?}");
        }
        assert!(o.plans[0].svg.matches("<circle").count() == 4);
    }

    #[test]
    fn a_thicker_wall_with_one_face_in_place_has_not_moved() {
        let mut t = house();
        // Drawn with its siding: the same inside face, 1 1/2" more outside.
        t.items[0].shape = FindShape::Line { a: [0.0, 0.1875], b: [40.0, 0.1875], width: 0.625 };
        assert!(compare(&house(), &t, false).mismatches.is_empty());
    }

    #[test]
    fn a_floors_outside_walls_are_checked_against_the_foundation() {
        let stem = |mut i: Item| {
            i.kind = "support/stem-wall".into();
            i
        };
        let mut f = house();
        f.title = "FOUNDATION PLAN".into();
        f.items = f.items.into_iter().filter(|i| i.outside && i.kind == "wall").map(stem).collect();
        f.items.push(stem(wall("P1", [10.0, -8.0], [20.0, -8.0])));
        assert!(overlay(&[f.clone()], &[house()], false).plans[0].mismatches.is_empty(), "a porch's wall is no disagreement");
        // A bump-out nobody put a foundation under, and a wall 4" off.
        let mut t = house();
        t.items.push(wall("A9", [10.0, 27.75], [18.0, 27.75]));
        t.items[3] = wall("A4", [40.0833, 0.0], [40.0833, 24.0]);
        let o = overlay(&[f], &[t], false);
        let said: Vec<&str> = o.plans[0].mismatches.iter().map(|m| m.what.as_str()).collect();
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said.iter().any(|s| s.contains("outside wall 8'-0\" long (A9) with no foundation wall under it")), "{said:?}");
        assert!(said.iter().any(|s| s.contains("W4 stands 4\" further east")), "{said:?}");
    }

    #[test]
    fn a_plan_of_another_storey_is_said_and_not_compared() {
        let mut t = house();
        t.title = "SECOND FLOOR PLAN".into();
        let o = overlay(&[house()], &[t], false);
        assert!(o.plans.is_empty() && o.notes.len() == 2, "{:?}", o.notes);
    }

    #[test]
    fn roof_framing_is_laid_over_the_floor_whose_walls_it_shows() {
        let mut s = house();
        s.title = "ROOF FRAMING PLAN".into();
        let o = overlay(&[s], &[house()], false);
        assert_eq!((o.plans.len(), o.plans[0].agree, o.notes.len()), (1, 7, 1), "{:?}", o.notes);
    }

    #[test]
    fn a_picture_is_compared_loosely() {
        let mut t = house();
        // Read 2" off, a window missed, a counter taken for a wall, and one
        // wall that really moved 8".
        t.items[2] = wall("P3", [0.4167, 0.0], [0.4167, 24.0]);
        t.items.remove(6);
        t.items[4] = wall("P5", [22.6667, 0.0], [22.6667, 24.0]);
        t.items.push(wall("P6", [30.0, 8.0], [36.0, 8.0]));
        let o = overlay(&[house()], &[t], true);
        let said: Vec<&str> = o.plans[0].mismatches.iter().map(|m| m.what.as_str()).collect();
        assert_eq!(said.len(), 1, "{said:?}");
        // Lining up splits the 2" between the outside walls.
        assert!(said[0].contains("Wall W5 stands about 7\" further east"), "{said:?}");
        assert_eq!((o.plans[0].agree, o.plans[0].unsure), (4, 1));
    }
}
