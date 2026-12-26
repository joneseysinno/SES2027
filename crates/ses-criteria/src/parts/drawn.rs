//! The building's sizes read from what is drawn in the 3D model.
//!
//! The drawing suite says what is there ([`DrawnShape`]: roofs, walls and
//! floors, in the model's own frame). [`propose`] makes the building the load
//! sheets read from it: one block per roof, with the walls and floors that
//! are really under it. What a drawing does not say (the slope of a roof
//! drawn only as an area, where the ground is) is asked for ([`Ask`]), never
//! filled in without saying so. Nothing is saved here: a person takes it.

use serde::{Deserialize, Serialize};

use super::{FoundationForm, Link, Overhangs, Part, PartKind, Structure, r6};
use crate::geometry::{Axis, Block, BuildingGeometry, RoofForm, Side};

/// West, south, east, north, ft.
pub type Plan = [f64; 4];

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DrawnShape {
    #[serde(default)]
    pub roofs: Vec<DrawnRoof>,
    #[serde(default)]
    pub walls: Vec<DrawnWall>,
    #[serde(default)]
    pub floors: Vec<DrawnFloor>,
    /// Pieces read from a drawing set that nobody has checked yet.
    #[serde(default)]
    pub unchecked: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrawnRoof {
    pub id: String,
    pub name: String,
    /// To the outside of its walls.
    pub plan: Plan,
    /// The top of what it sits on.
    pub bottom: f64,
    /// `None`: drawn as an area only.
    #[serde(default)]
    pub slope: Option<Slope>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Slope {
    pub form: RoofForm,
    /// Rise in 12.
    pub pitch: f64,
    pub ridge: Axis,
    #[serde(default)]
    pub reversed: bool,
    #[serde(default)]
    pub heel: f64,
    #[serde(default)]
    pub eave: f64,
    #[serde(default)]
    pub rake: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DrawnWall {
    pub plan: Plan,
    pub bottom: f64,
    pub top: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DrawnFloor {
    pub plan: Plan,
    pub bottom: f64,
    pub top: f64,
}

/// What a person says that the drawing does not.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Said {
    /// Where the ground is in the model's frame, ft.
    pub ground: Option<f64>,
    /// The shape and pitch of every roof drawn as an area only.
    pub form: Option<RoofForm>,
    pub pitch: Option<f64>,
}

/// Something the drawing does not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// The shape of the roofs drawn as areas.
    Roof,
    /// Their pitch.
    Pitch,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Proposal {
    pub building: BuildingGeometry,
    /// The ground it was worked out with, ft in the model's frame.
    pub ground: f64,
    pub asks: Vec<Ask>,
    /// What a person should know before taking it.
    pub notes: Vec<String>,
}

/// Edges this near are one line: a wall's thickness, a truss set in, ft.
const SAME_FT: f64 = 1.0;
/// Two heights this near are one storey's, ft.
const LEVEL_FT: f64 = 1.5;
/// A leftover of a roof area smaller than this share is let go.
const SMALL: f64 = 0.03;
/// Ground this far under the first floor is still the ground of a crawl
/// space or a stem wall, ft.
const STEP_UP_FT: f64 = 6.0;

fn area(p: &Plan) -> f64 {
    (p[2] - p[0]).max(0.0) * (p[3] - p[1]).max(0.0)
}

fn lap(a: &Plan, b: &Plan) -> f64 {
    area(&[a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])])
}

/// One roof of the building to be.
struct Piece {
    id: String,
    name: String,
    plan: Plan,
    bottom: f64,
    slope: Option<Slope>,
}

/// The first storey's walls stand here, in the model's frame.
fn first_floor(shape: &DrawnShape) -> Option<f64> {
    shape.walls.iter().map(|w| w.bottom).reduce(f64::min)
}

/// Where the ground is, when nobody has said: as the sizes there now have
/// it, else at the model's zero when the first floor is a step or a stem
/// wall above it, else at the first floor.
fn guess_ground(shape: &DrawnShape, old: &BuildingGeometry) -> f64 {
    let Some(first) = first_floor(shape) else { return 0.0 };
    let placed = old.parts.resolve().placed;
    let sits = |id: &str| old.parts.links.iter().any(|l| matches!(l, Link::On { upper, lower } if lower.iter().any(|x| x == id) && matches!(old.parts.part(upper).map(|p| &p.kind), Some(PartKind::Wall { .. }))));
    let was = old.parts.parts.iter().filter(|p| matches!(p.kind, PartKind::Floor { .. }) && sits(&p.id)).filter_map(|p| placed.get(&p.id)).map(|p| p.top).reduce(f64::min);
    match was {
        Some(up) => r6(first - up),
        None if (0.0..=STEP_UP_FT).contains(&first) => 0.0,
        None => first,
    }
}

/// The building's sizes as the model has them. `building`: what is there now, whose
/// ids, load surfaces and roof shapes are kept where the roof is the same one.
pub fn propose(shape: &DrawnShape, said: &Said, building: &BuildingGeometry) -> Proposal {
    let mut out = Proposal { ground: said.ground.unwrap_or_else(|| guess_ground(shape, building)), ..Default::default() };
    let mut pieces: Vec<Piece> = shape.roofs.iter().filter_map(|r| r.slope.map(|s| Piece { id: r.id.clone(), name: r.name.clone(), plan: r.plan, bottom: r.bottom, slope: Some(s) })).collect();
    pieces.extend(areas(shape, &mut out.notes));
    pieces.retain(|p| area(&p.plan) > 0.0);
    if pieces.is_empty() {
        if !shape.walls.is_empty() {
            out.notes.push("No roof is drawn yet, and each roof makes one part of the building.".into());
        }
        return out;
    }
    line_up(&mut pieces);
    // The south-west corner is where the plan starts.
    let zero = [0, 1].map(|k| pieces.iter().map(|p| p.plan[k]).fold(f64::MAX, f64::min));
    let was = matched(&pieces, zero, building);
    let mut s = Structure::default();
    let mut names = std::collections::BTreeMap::<String, usize>::new();
    for (i, p) in pieces.iter().enumerate() {
        let old = was[i];
        let id = old.map_or_else(|| p.id.clone(), |b| b.id.clone());
        let n = names.entry(p.name.clone()).or_default();
        *n += 1;
        let name = if *n > 1 { format!("{} {n}", p.name) } else { p.name.clone() };
        let slope = p.slope.or_else(|| slope_of(p, old, heel_of(building, old), said, &mut out.asks));
        let bare = free_side(&pieces, i, &shape.walls) < 0.5;
        let open = bare && !walled(&p.plan, p.bottom, &shape.walls);
        if bare && !open {
            out.notes.push(format!("{name} is taken as walled, but less than half of its outside edge has a wall under it. If part of it is a porch, give the porch a roof of its own."));
        }
        stack(&mut s, shape, p, (id, name), zero, out.ground, slope, open, old, &mut out.notes);
    }
    let flat: Vec<_> = pieces.iter().zip(&was).filter(|(p, old)| p.slope.is_none() && old.is_none()).collect();
    if !flat.is_empty() {
        out.notes.push("Roofs drawn without a slope say nothing of overhangs, so theirs are none. Type them on the roof afterwards.".into());
    }
    overlaps(&pieces, &mut out.notes);
    let top = pieces.iter().map(|p| p.bottom).fold(f64::MIN, f64::max);
    let over = shape.walls.iter().filter(|w| w.top > top + LEVEL_FT).count();
    if over > 0 {
        out.notes.push(format!("{over} {} higher than every roof, so a roof may be missing over {}, and the building may be taller than this.", if over == 1 { "wall goes" } else { "walls go" }, if over == 1 { "it" } else { "them" }));
    }
    if shape.unchecked > 0 {
        out.notes.push(format!("{} drawn {} read from a PDF and not checked yet.", shape.unchecked, if shape.unchecked == 1 { "piece was" } else { "pieces were" }));
    }
    out.building = BuildingGeometry::from_parts(s);
    out
}

/// The heel typed on the roof there now.
fn heel_of(g: &BuildingGeometry, old: Option<&Block>) -> f64 {
    match old.and_then(|b| g.parts.part(&b.id)).map(|p| &p.kind) {
        Some(PartKind::Roof { heel_ft, .. }) => *heel_ft,
        _ => 0.0,
    }
}

/// The shape of a roof drawn as an area: said now, else as it is there now.
fn slope_of(p: &Piece, old: Option<&Block>, heel: f64, said: &Said, asks: &mut Vec<Ask>) -> Option<Slope> {
    let form = said.form.or(old.map(|b| b.roof));
    let Some(form) = form else {
        if !asks.contains(&Ask::Roof) {
            asks.push(Ask::Roof);
        }
        return None;
    };
    let pitch = if form == RoofForm::Flat { 0.0 } else { said.pitch.or(old.filter(|b| b.roof == form).map(|b| b.pitch)).unwrap_or(0.0) };
    if form != RoofForm::Flat && pitch <= 0.0 && !asks.contains(&Ask::Pitch) {
        asks.push(Ask::Pitch);
    }
    let long = if p.plan[2] - p.plan[0] >= p.plan[3] - p.plan[1] { Axis::X } else { Axis::Y };
    let o = old.map(|b| b.overhang).unwrap_or_default();
    let ridge = old.filter(|b| b.roof == form).map_or(long, |b| b.ridge);
    let (eave, rake) = if ridge == Axis::X { (o.north.max(o.south), o.east.max(o.west)) } else { (o.east.max(o.west), o.north.max(o.south)) };
    Some(Slope { form, pitch, ridge, reversed: old.is_some_and(|b| b.reversed), heel, eave, rake })
}

/// The roofs drawn as areas only, such as a PDF set's groups of trusses: the
/// ones at one height are one roof, cut into as few rectangles as cover it.
fn areas(shape: &DrawnShape, notes: &mut Vec<String>) -> Vec<Piece> {
    let mut left: Vec<&DrawnRoof> = shape.roofs.iter().filter(|r| r.slope.is_none() && area(&r.plan) > 0.0).collect();
    left.sort_by(|a, b| a.id.cmp(&b.id));
    let mut out = Vec::new();
    while let Some(first) = left.first().map(|r| r.bottom) {
        let (here, rest): (Vec<_>, Vec<_>) = left.into_iter().partition(|r| (r.bottom - first).abs() < 0.5);
        left = rest;
        if let [one] = here.as_slice() {
            out.push(Piece { id: one.id.clone(), name: one.name.clone(), plan: one.plan, bottom: one.bottom, slope: None });
            continue;
        }
        let made = cover(&here.iter().map(|r| r.plan).collect::<Vec<_>>());
        notes.push(format!("{} roof areas drawn without a slope were joined into {}.", here.len(), if made.len() == 1 { "one part".to_string() } else { format!("{} parts", made.len()) }));
        for plan in made {
            // Named by the area that covers the most of it.
            let by = here.iter().max_by(|a, b| lap(&a.plan, &plan).total_cmp(&lap(&b.plan, &plan))).expect("there are some");
            let twin = out.iter().filter(|p: &&Piece| p.id.starts_with(&by.id)).count();
            let id = if twin == 0 { by.id.clone() } else { format!("{}-{}", by.id, twin + 1) };
            out.push(Piece { id, name: format!("Roof part {}", out.len() + 1), plan, bottom: first, slope: None });
        }
    }
    out
}

/// Lines nearer than [`SAME_FT`] become one, the outermost of the first and
/// the last group and the middle of any other.
fn lines(mut at: Vec<f64>) -> Vec<(f64, f64)> {
    at.sort_by(f64::total_cmp);
    let mut groups: Vec<Vec<f64>> = Vec::new();
    for v in at {
        match groups.last_mut() {
            Some(g) if v - g[0] <= SAME_FT => g.push(v),
            _ => groups.push(vec![v]),
        }
    }
    let last = groups.len().saturating_sub(1);
    let mut out = Vec::new();
    for (i, g) in groups.iter().enumerate() {
        let (lo, hi) = (g[0], g[g.len() - 1]);
        let to = if i == 0 { lo } else if i == last { hi } else { (lo + hi) / 2.0 };
        out.extend(g.iter().map(|v| (*v, r6(to))));
    }
    out
}

fn snap(plans: &mut [&mut Plan]) {
    for k in 0..2 {
        let to = lines(plans.iter().flat_map(|p| [p[k], p[k + 2]]).collect());
        let at = |v: f64| to.iter().find(|(a, _)| *a == v).map_or(v, |t| t.1);
        for p in plans.iter_mut() {
            (p[k], p[k + 2]) = (at(p[k]), at(p[k + 2]));
        }
    }
}

fn line_up(pieces: &mut [Piece]) {
    snap(&mut pieces.iter_mut().map(|p| &mut p.plan).collect::<Vec<_>>());
}

/// The largest rectangles that cover `plans` together, the biggest first,
/// none over another.
fn cover(plans: &[Plan]) -> Vec<Plan> {
    let mut plans = plans.to_vec();
    snap(&mut plans.iter_mut().collect::<Vec<_>>());
    let cuts = |k: usize| {
        let mut v: Vec<f64> = plans.iter().flat_map(|p| [p[k], p[k + 2]]).collect();
        v.sort_by(f64::total_cmp);
        v.dedup();
        v
    };
    let (xs, ys) = (cuts(0), cuts(1));
    let (nx, ny) = (xs.len().saturating_sub(1), ys.len().saturating_sub(1));
    let mut full: Vec<Vec<bool>> = (0..nx)
        .map(|i| (0..ny).map(|j| { let (x, y) = ((xs[i] + xs[i + 1]) / 2.0, (ys[j] + ys[j + 1]) / 2.0); plans.iter().any(|p| p[0] < x && x < p[2] && p[1] < y && y < p[3]) }).collect())
        .collect();
    let all: f64 = (0..nx).flat_map(|i| (0..ny).map(move |j| (i, j))).filter(|(i, j)| full[*i][*j]).map(|(i, j)| (xs[i + 1] - xs[i]) * (ys[j + 1] - ys[j])).sum();
    let mut out = Vec::new();
    loop {
        let mut best: Option<(f64, [usize; 4])> = None;
        for i in 0..nx {
            let mut open = vec![true; ny];
            for i1 in i..nx {
                for (j, o) in open.iter_mut().enumerate() {
                    *o &= full[i1][j];
                }
                let mut j = 0;
                while j < ny {
                    let j0 = j;
                    while j < ny && open[j] {
                        j += 1;
                    }
                    if j > j0 {
                        let a = (xs[i1 + 1] - xs[i]) * (ys[j] - ys[j0]);
                        if best.is_none_or(|b| a > b.0 + 1e-6) {
                            best = Some((a, [i, j0, i1 + 1, j]));
                        }
                    }
                    j += 1;
                }
            }
        }
        let Some((_, [i0, j0, i1, j1])) = best.filter(|b| b.0 > all * SMALL) else { return out };
        full[i0..i1].iter_mut().for_each(|c| c[j0..j1].fill(false));
        out.push([xs[i0], ys[j0], xs[i1], ys[j1]]);
    }
}

/// The block of `old` that is the same roof as each piece: the one that
/// covers most of it and is mostly covered by it.
fn matched<'a>(pieces: &[Piece], zero: [f64; 2], old: &'a BuildingGeometry) -> Vec<Option<&'a Block>> {
    let mut free: Vec<&Block> = old.blocks.iter().collect();
    // The sizes there now may start from another corner.
    let start = [old.blocks.iter().map(|b| b.x).fold(f64::MAX, f64::min), old.blocks.iter().map(|b| b.y).fold(f64::MAX, f64::min)];
    // The same roof by its own id first, however much it changed.
    let same: Vec<Option<&Block>> = pieces.iter().map(|p| free.iter().position(|b| b.id == p.id).map(|k| free.remove(k))).collect();
    pieces
        .iter()
        .zip(same)
        .map(|(p, same)| {
            if same.is_some() {
                return same;
            }
            let at = [p.plan[0] - zero[0], p.plan[1] - zero[1], p.plan[2] - zero[0], p.plan[3] - zero[1]];
            let share = |b: &Block| {
                let q = [b.x - start[0], b.y - start[1], b.x1() - start[0], b.y1() - start[1]];
                lap(&at, &q) / area(&at).max(area(&q))
            };
            let k = (0..free.len()).max_by(|a, b| share(free[*a]).total_cmp(&share(free[*b])))?;
            (share(free[k]) > 0.5).then(|| free.remove(k))
        })
        .collect()
}

/// Whether the walls under a roof stand around most of it: a porch has only
/// the one it leans on.
fn walled(plan: &Plan, bottom: f64, walls: &[DrawnWall]) -> bool {
    let mut around: Option<Plan> = None;
    for w in walls.iter().filter(|w| w.bottom < bottom - 1.0) {
        let q = [w.plan[0].max(plan[0]), w.plan[1].max(plan[1]), w.plan[2].min(plan[2]), w.plan[3].min(plan[3])];
        if q[0] < q[2] && q[1] < q[3] {
            around = Some(around.map_or(q, |a| [a[0].min(q[0]), a[1].min(q[1]), a[2].max(q[2]), a[3].max(q[3])]));
        }
    }
    around.is_some_and(|a| area(&a) > area(plan) * 0.5)
}

/// How much of the edge of roof `i` that no other roof goes on from has a
/// wall under it.
fn free_side(pieces: &[Piece], i: usize, walls: &[DrawnWall]) -> f64 {
    let p = &pieces[i];
    let (mut free, mut held) = (0.0, 0.0);
    for (k, at) in [(0, p.plan[0]), (0, p.plan[2]), (1, p.plan[1]), (1, p.plan[3])] {
        let o = 1 - k;
        let n = ((p.plan[o + 2] - p.plan[o]).ceil() as usize).max(1);
        let step = (p.plan[o + 2] - p.plan[o]) / n as f64;
        for j in 0..n {
            let on = p.plan[o] + (j as f64 + 0.5) * step;
            let beyond = |q: &Piece| q.plan[k] <= at + 0.1 && at - 0.1 <= q.plan[k + 2] && q.plan[o] < on && on < q.plan[o + 2];
            if pieces.iter().enumerate().any(|(x, q)| x != i && beyond(q)) {
                continue;
            }
            free += step;
            let under = |w: &DrawnWall| w.plan[k] - SAME_FT <= at && at <= w.plan[k + 2] + SAME_FT && w.plan[o] <= on && on <= w.plan[o + 2] && w.bottom < p.bottom - 1.0;
            held += if walls.iter().any(under) { step } else { 0.0 };
        }
    }
    // Shut in on all sides: its walls are the others' too.
    if free == 0.0 { 1.0 } else { held / free }
}

/// The storeys of wall under `plan`, from the lowest: bottom and top.
fn storeys(shape: &DrawnShape, plan: &Plan, bottom: f64) -> Vec<(f64, f64)> {
    let near = [plan[0] - SAME_FT, plan[1] - SAME_FT, plan[2] + SAME_FT, plan[3] + SAME_FT];
    let mut l: Vec<(f64, f64)> = shape
        .walls
        .iter()
        // More than its end reaches in, and it is under the roof.
        .filter(|w| lap(&w.plan, &near) > area(&w.plan) * 0.25 && w.bottom < bottom - 1.0)
        .map(|w| (w.bottom, w.top.min(bottom)))
        .collect();
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for w in l {
        match out.last_mut() {
            Some(s) if w.0 - s.0 < LEVEL_FT => s.1 = s.1.max(w.1),
            _ => out.push(w),
        }
    }
    out
}

/// One roof and all that is under it, as parts.
#[allow(clippy::too_many_arguments)]
fn stack(s: &mut Structure, shape: &DrawnShape, p: &Piece, (me, name): (String, String), zero: [f64; 2], ground: f64, slope: Option<Slope>, open: bool, old: Option<&Block>, notes: &mut Vec<String>) {
    let id = |tail: &str| format!("{me}/{tail}");
    let mut levels = storeys(shape, &p.plan, p.bottom);
    let below = levels.len();
    levels.retain(|l| l.0 >= ground - LEVEL_FT);
    if below > levels.len() {
        notes.push(format!("{name}: walls below the ground were left out."));
    }
    if levels.is_empty() {
        levels.push((ground.min(p.bottom), p.bottom));
    }
    // The floor the walls stand on, when one is drawn there.
    let deck = |at: f64| shape.floors.iter().filter(|f| (f.top - at).abs() < 0.25 && lap(&f.plan, &p.plan) > 0.0).map(|f| f.top - f.bottom).reduce(f64::max).unwrap_or(0.0);
    let first = levels[0].0;
    let thick = deck(first).min((first - ground).max(0.0));
    s.parts.push(Part {
        id: id("fdn"),
        name: format!("{name} foundation"),
        kind: PartKind::Foundation {
            form: FoundationForm::default(),
            length: r6(p.plan[2] - p.plan[0]),
            width: r6(p.plan[3] - p.plan[1]),
            top_ft: r6((first - thick - ground).max(0.0)),
            at: Some([r6(p.plan[0] - zero[0]), r6(p.plan[1] - zero[1])]),
        },
    });
    let mut under = vec![id("fdn")];
    for (i, l) in levels.iter().enumerate() {
        let n = i + 1;
        let next = levels.get(n).map(|x| x.0);
        // A storey ends at its walls' top, and the floor fills the rest.
        let top = next.map_or(p.bottom, |z| l.1.min(z));
        let floor = id(&format!("f{n}"));
        let depth = if i == 0 { thick } else { l.0 - levels[i - 1].1.min(l.0) };
        s.parts.push(Part { id: floor.clone(), name: format!("{name} floor {n}"), kind: PartKind::Floor { thickness_ft: r6(depth) } });
        s.links.push(Link::On { upper: floor.clone(), lower: std::mem::take(&mut under) });
        for side in [Side::South, Side::East, Side::North, Side::West] {
            let wall = id(&format!("w{n}{}", &side.label()[..1]));
            s.parts.push(Part { id: wall.clone(), name: format!("{name} {} wall {n}", side.label()), kind: PartKind::Wall { side, height_ft: r6(top - l.0), parapet_ft: if next.is_none() { old.map_or(0.0, |b| b.parapet_ft) } else { 0.0 } } });
            s.links.push(Link::On { upper: wall.clone(), lower: vec![floor.clone()] });
            under.push(wall);
        }
    }
    let sl = slope.unwrap_or(Slope { form: RoofForm::Flat, pitch: 0.0, ridge: Axis::X, reversed: false, heel: 0.0, eave: 0.0, rake: 0.0 });
    let overhang = if sl.form == RoofForm::Hip { Overhangs::all(r6(sl.eave)) } else { Overhangs::eave_rake(sl.ridge, r6(sl.eave), r6(sl.rake)) };
    s.parts.push(Part {
        id: me.clone(),
        name,
        kind: PartKind::Roof {
            form: sl.form,
            pitch: r6(sl.pitch),
            ridge: sl.ridge,
            reversed: sl.reversed,
            heel_ft: r6(sl.heel),
            overhang,
            surface: old.map_or(Some("roof".into()), |b| b.roof_surface.clone()),
            open,
        },
    });
    s.links.push(Link::On { upper: me, lower: under });
}

fn overlaps(pieces: &[Piece], notes: &mut Vec<String>) {
    for (i, a) in pieces.iter().enumerate() {
        for b in &pieces[i + 1..] {
            if lap(&a.plan, &b.plan) > 1.0 {
                notes.push(format!("{} and {} cover the same ground in plan, so that part is counted twice. Check them.", a.name, b.name));
            }
        }
    }
}

/// What is different between the sizes there now and `new`, in words, for a
/// person to decide on. Heights and sizes under a half inch apart are the
/// same.
pub fn differences(old: &BuildingGeometry, new: &BuildingGeometry) -> Vec<String> {
    let ft = |v: f64| {
        let q = (v * 24.0).round() / 2.0;
        let (f, i) = ((q / 12.0).floor(), q - (q / 12.0).floor() * 12.0);
        if i == 0.0 { format!("{f}'") } else { format!("{f}'-{i}\"") }
    };
    let far = |a: f64, b: f64| (a - b).abs() > 0.5 / 12.0;
    let start = |g: &BuildingGeometry| [g.blocks.iter().map(|b| b.x).fold(f64::MAX, f64::min), g.blocks.iter().map(|b| b.y).fold(f64::MAX, f64::min)];
    let (so, sn) = (start(old), start(new));
    let mut out = Vec::new();
    for b in &new.blocks {
        let Some(a) = old.blocks.iter().find(|a| a.id == b.id) else {
            let new = if old.blocks.is_empty() { "" } else { " is new" };
            let open = if b.porch { ", open below" } else { "" };
            out.push(format!("{}{new}: {} by {}, eave at {}{open}", b.name, ft(b.length), ft(b.width), ft(b.eave_ft)));
            continue;
        };
        let mut said = Vec::new();
        if far(a.length, b.length) || far(a.width, b.width) {
            said.push(format!("{} by {}, was {} by {}", ft(b.length), ft(b.width), ft(a.length), ft(a.width)));
        }
        if far(a.x - so[0], b.x - sn[0]) || far(a.y - so[1], b.y - sn[1]) {
            said.push("moved in plan".into());
        }
        if far(a.eave_ft, b.eave_ft) {
            said.push(format!("eave at {}, was {}", ft(b.eave_ft), ft(a.eave_ft)));
        }
        if a.roof != b.roof || a.roof != RoofForm::Flat && (a.ridge != b.ridge || a.reversed != b.reversed) {
            said.push(format!("{} roof{}, was {}", b.roof.label().to_lowercase(), if a.roof == b.roof { " turned the other way" } else { "" }, a.roof.label().to_lowercase()));
        }
        if a.roof != RoofForm::Flat && b.roof != RoofForm::Flat && (a.pitch - b.pitch).abs() > 0.01 {
            said.push(format!("{:.4} in 12, was {:.4}", b.pitch, a.pitch).replace(".0000", ""));
        }
        if a.stories != b.stories {
            said.push(format!("{} {}, was {}", b.stories, if b.stories == 1 { "story" } else { "stories" }, a.stories));
        }
        let sides = [Side::North, Side::South, Side::East, Side::West];
        if sides.iter().any(|s| far(a.overhang.get(*s), b.overhang.get(*s))) {
            said.push("another overhang".into());
        }
        if a.porch != b.porch {
            said.push(if b.porch { "open below, was walled" } else { "walled, was open below" }.into());
        }
        if !said.is_empty() {
            out.push(format!("{}: {}", b.name, said.join("; ")));
        }
    }
    out.extend(old.blocks.iter().filter(|a| !new.blocks.iter().any(|b| b.id == a.id)).map(|a| format!("{} is not in the model", a.name)));
    let framing = |g: &BuildingGeometry| g.parts.parts.iter().filter(|p| matches!(p.kind, PartKind::Beam { .. } | PartKind::Posts { .. } | PartKind::Footing { .. })).count();
    if framing(old) > 0 && framing(new) == 0 {
        out.push(format!("{} typed beams, posts and footings go: the model has the real ones", framing(old)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall(plan: Plan, bottom: f64, top: f64) -> DrawnWall {
        DrawnWall { plan, bottom, top }
    }

    /// Four walls half a foot thick, to the outside.
    fn ring([w, s, e, n]: Plan, z: f64, top: f64) -> Vec<DrawnWall> {
        [[w, s, e, s + 0.5], [w, n - 0.5, e, n], [w, s, w + 0.5, n], [e - 0.5, s, e, n]].map(|p| wall(p, z, top)).to_vec()
    }

    fn gable(id: &str, plan: Plan, bottom: f64, ridge: Axis) -> DrawnRoof {
        DrawnRoof { id: id.into(), name: id.into(), plan, bottom, slope: Some(Slope { form: RoofForm::Gable, pitch: 6.0, ridge, reversed: false, heel: 0.75, eave: 1.5, rake: 1.0 }) }
    }

    /// Two storeys over a crawl space, a one-storey wing beside it and a
    /// porch on posts, drawn away from the model's corner.
    fn house() -> DrawnShape {
        let main = [100.0, 50.0, 140.0, 80.0];
        let wing = [140.2, 50.0, 160.0, 70.0];
        let porch = [110.0, 42.0, 130.0, 50.1];
        let mut walls = ring(main, 2.0, 11.0);
        walls.extend(ring(main, 12.0, 20.0));
        walls.extend(ring(wing, 2.0, 11.0));
        walls.push(wall([100.0, 65.0, 140.0, 65.4], 2.0, 11.0));
        let floors = vec![DrawnFloor { plan: main, bottom: 1.0, top: 2.0 }, DrawnFloor { plan: main, bottom: 11.0, top: 12.0 }];
        let shed = Slope { form: RoofForm::Mono, pitch: 3.0, ridge: Axis::X, reversed: false, heel: 0.5, eave: 0.0, rake: 0.5 };
        let roofs = vec![gable("Main", main, 20.0, Axis::X), gable("Wing", wing, 11.0, Axis::Y), DrawnRoof { id: "Porch".into(), name: "Porch".into(), plan: porch, bottom: 9.0, slope: Some(shed) }];
        DrawnShape { roofs, walls, floors, unchecked: 0 }
    }

    #[test]
    fn a_drawn_house_is_the_building_the_sheets_read() {
        let got = propose(&house(), &Said::default(), &BuildingGeometry::default());
        assert_eq!((got.ground, got.asks.as_slice(), got.notes.as_slice()), (0.0, &[][..], &[][..]));
        let b = |id: &str| got.building.blocks.iter().find(|b| b.id == id).unwrap().clone();
        let main = b("Main");
        assert_eq!((main.x, main.y, main.length, main.width), (0.0, 8.05, 40.1, 29.95));
        assert_eq!((main.eave_ft, main.stories, main.pitch, main.ridge, main.porch), (20.75, 2, 6.0, Axis::X, false));
        assert_eq!((main.overhang.north, main.overhang.east), (1.5, 1.0));
        let wing = b("Wing");
        assert_eq!((wing.eave_ft, wing.stories, wing.porch), (11.75, 1, false));
        let porch = b("Porch");
        assert_eq!((porch.eave_ft, porch.porch, porch.roof), (9.5, true, RoofForm::Mono));
        // The wing is against the house now, so the step and its drift are found.
        assert!(crate::building_steps(&got.building).iter().any(|s| [&s.upper, &s.lower].iter().any(|x| x.as_str() == "Wing")));
        assert!(crate::geometry::problems(&got.building).is_empty(), "{:?}", crate::geometry::problems(&got.building));
        // Each storey is as high as its walls, and the floor fills the rest.
        let part = |id: &str| got.building.parts.part(id).unwrap().kind.clone();
        assert!(matches!(part("Main/w1s"), PartKind::Wall { height_ft, .. } if height_ft == 9.0));
        assert!(matches!(part("Main/f2"), PartKind::Floor { thickness_ft } if thickness_ft == 1.0));
        assert!(matches!(part("Main/w2s"), PartKind::Wall { height_ft, .. } if height_ft == 8.0));
        assert!(matches!(part("Main/fdn"), PartKind::Foundation { top_ft, .. } if top_ft == 1.0));
    }

    #[test]
    fn taking_it_again_changes_nothing_and_a_change_is_said() {
        let first = propose(&house(), &Said::default(), &BuildingGeometry::default()).building;
        let again = propose(&house(), &Said::default(), &first);
        assert_eq!(again.building, first);
        assert!(differences(&first, &again.building).is_empty());
        let mut taller = house();
        for w in taller.walls.iter_mut().filter(|w| w.bottom == 12.0) {
            w.top += 1.0;
        }
        taller.roofs[0].bottom += 1.0;
        let now = propose(&taller, &Said::default(), &first);
        assert_eq!(now.ground, 0.0, "the ground stays when a wall grows");
        assert_eq!(differences(&first, &now.building), ["Main: eave at 21'-9\", was 20'-9\""]);
        // Somewhere else in the model is the same building.
        let mut moved = house();
        let shift = |p: &mut Plan| p.iter_mut().for_each(|v| *v += 25.0);
        moved.roofs.iter_mut().for_each(|r| shift(&mut r.plan));
        moved.walls.iter_mut().for_each(|r| shift(&mut r.plan));
        moved.floors.iter_mut().for_each(|r| shift(&mut r.plan));
        assert!(differences(&first, &propose(&moved, &Said::default(), &first).building).is_empty());
    }

    #[test]
    fn a_typed_building_keeps_its_ids_and_surfaces() {
        let mut typed = vec![Block::new("b1", "House")];
        (typed[0].length, typed[0].width, typed[0].x, typed[0].y) = (41.0, 29.0, 0.0, 8.0);
        typed[0].roof_surface = Some("tile".into());
        let porch = Block { x: 10.0, y: 0.0, length: 20.0, width: 8.0, porch: true, ..Block::new("b2", "Porch") };
        typed.push(porch);
        let old = BuildingGeometry::from_parts(Structure::from_blocks(&typed));
        let got = propose(&house(), &Said { ground: Some(0.0), ..Default::default() }, &old).building;
        let main = got.blocks.iter().find(|b| b.id == "b1").unwrap();
        assert_eq!((main.name.as_str(), main.roof_surface.as_deref()), ("Main", Some("tile")));
        assert!(got.blocks.iter().any(|b| b.id == "b2" && b.porch) && got.blocks.iter().any(|b| b.id == "Wing"));
        assert!(differences(&old, &got).iter().any(|d| d.starts_with("Wing is new")));
    }

    #[test]
    fn a_roof_drawn_as_areas_asks_for_its_slope() {
        // Trusses in four groups that make an L, a few inches apart.
        let plans = [[0.0, 0.0, 20.0, 15.0], [20.2, 0.1, 50.0, 15.0], [0.0, 15.3, 20.0, 40.0], [0.1, 0.0, 6.0, 40.0]];
        let roofs = plans.iter().enumerate().map(|(i, p)| DrawnRoof { id: format!("t{i}"), name: format!("T{i}"), plan: *p, bottom: 20.0, slope: None }).collect();
        let mut walls = ring([0.0, 0.0, 50.0, 15.0], 11.0, 20.0);
        walls.extend(ring([0.0, 15.0, 20.0, 40.0], 11.0, 20.0));
        let shape = DrawnShape { roofs, walls, floors: vec![], unchecked: 3 };
        let got = propose(&shape, &Said::default(), &BuildingGeometry::default());
        assert_eq!((got.asks.as_slice(), got.ground), (&[Ask::Roof][..], 11.0));
        let mut loft = shape.clone();
        loft.walls.push(wall([5.0, 5.0, 5.5, 12.0], 21.0, 29.0));
        assert!(propose(&loft, &Said::default(), &BuildingGeometry::default()).notes.iter().any(|n| n.starts_with("1 wall goes higher")));
        assert!(got.notes.iter().any(|n| n.contains("4 roof areas")) && got.notes.iter().any(|n| n.starts_with("3 drawn pieces")), "{:?}", got.notes);
        assert_eq!(propose(&shape, &Said { form: Some(RoofForm::Gable), ..Default::default() }, &BuildingGeometry::default()).asks, [Ask::Pitch]);
        let said = Said { form: Some(RoofForm::Gable), pitch: Some(8.0), ground: None };
        let got = propose(&shape, &said, &BuildingGeometry::default());
        assert!(got.asks.is_empty());
        let plan: Vec<_> = got.building.blocks.iter().map(|b| (b.x, b.y, b.length, b.width, b.porch, b.eave_ft)).collect();
        assert_eq!(plan.len(), 2, "{plan:?}");
        assert!(plan.iter().all(|p| !p.4 && p.5 == 9.0), "{plan:?}");
        assert!((plan.iter().map(|p| p.2 * p.3).sum::<f64>() - 1250.0).abs() < 25.0, "{plan:?}");
        // Taken once, the next time it is not asked again.
        assert!(propose(&shape, &Said::default(), &got.building).asks.is_empty());
    }

    #[test]
    fn a_roof_past_its_walls_is_not_a_porch() {
        // One roof over a house and the porches at both of its ends.
        let mut shape = house();
        shape.roofs.truncate(1);
        shape.roofs[0].plan = [100.0, 42.0, 140.0, 88.0];
        shape.walls.retain(|w| w.plan[0] <= 139.6 && w.plan[2] <= 140.0 && w.plan[2] - w.plan[0] > 1.0);
        let got = propose(&shape, &Said::default(), &BuildingGeometry::default());
        assert!(!got.building.blocks[0].porch);
        assert!(got.notes.iter().any(|n| n.contains("taken as walled")), "{:?}", got.notes);
    }

    #[test]
    fn a_basement_is_below_the_ground() {
        let mut shape = house();
        for w in &mut shape.walls {
            (w.bottom, w.top) = (w.bottom + 8.0, w.top + 8.0);
        }
        shape.roofs.iter_mut().for_each(|r| r.bottom += 8.0);
        shape.walls.extend(ring([100.0, 50.0, 140.0, 80.0], 0.0, 9.0));
        let got = propose(&shape, &Said { ground: Some(8.0), ..Default::default() }, &BuildingGeometry::default());
        let main = got.building.blocks.iter().find(|b| b.id == "Main").unwrap();
        assert_eq!((main.eave_ft, main.stories), (20.75, 2));
        assert!(got.notes.iter().any(|n| n.contains("below the ground")));
    }

    #[test]
    fn nothing_drawn_proposes_nothing() {
        let got = propose(&DrawnShape::default(), &Said::default(), &BuildingGeometry::default());
        assert!(got.building.blocks.is_empty() && got.notes.is_empty());
        let walls = DrawnShape { walls: ring([0.0, 0.0, 10.0, 10.0], 0.0, 9.0), ..Default::default() };
        assert!(propose(&walls, &Said::default(), &BuildingGeometry::default()).notes[0].contains("No roof"));
    }
}
