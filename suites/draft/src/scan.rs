//! Drawings read from a PDF (ADR 0049): the review a person does, and the
//! things made from what they confirmed.
//!
//! A scan is one uploaded set. The reader (`ses-plan-read`) proposes
//! **finds** on each plan view: the floor (diaphragm), walls, openings,
//! foundation walls, footings, pads, stairs. Each find starts unchecked. A
//! person ticks it (the reader was right), changes its kind (it is a
//! foundation wall, not a wall) or marks it not structural. Only checked
//! finds are built.
//!
//! **Building** makes one `takeoff` thing in the project's system, with a
//! diaphragm per storey and everything else inside it. Nothing stores a
//! coordinate: a wall is placed on its floor's top face at its distance
//! from the floor's corner (the dimension a drafter would write), an
//! opening on its wall's face at its distance from the wall's end, a
//! footing under its floor and the stem wall on the footing. Storeys stack
//! by the height of the storey below. Heights the plans do not give
//! (walls, sills, footing depth) are typical values, marked
//! `assumed = true` so a person sees they were not read.
//!
//! A find keeps the thing it made (`scan.made`), so building again keeps
//! each thing's id and the links other suites hold to it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_ports::NodeRef;
use ses_system::{Body, Level, Place, Thing, ThingId};
use ses_units::Length;

/// The kind of the thing that holds a built takeoff.
pub const TAKEOFF_KIND: &str = "takeoff";

/// What a person said about a find.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Nobody has looked yet. Not built.
    #[default]
    Unchecked,
    /// Right (as proposed, or with the kind a person chose). Built.
    Confirmed,
    /// Not structural, or not there at all. Not built.
    Rejected,
}

impl Status {
    pub fn code(self) -> u8 {
        match self {
            Status::Unchecked => 0,
            Status::Confirmed => 1,
            Status::Rejected => 2,
        }
    }
    pub fn from_code(c: u8) -> Self {
        match c {
            1 => Status::Confirmed,
            2 => Status::Rejected,
            _ => Status::Unchecked,
        }
    }
}

/// A find's shape, ft from its view's south-west corner, north up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum FindShape {
    Line { a: [f64; 2], b: [f64; 2], width: f64 },
    Rect { x0: f64, y0: f64, x1: f64, y1: f64 },
}

impl FindShape {
    /// Box in plan: x0, y0, x1, y1.
    pub fn bounds(&self) -> [f64; 4] {
        match self {
            FindShape::Line { a, b, width } => {
                let horizontal = (a[1] - b[1]).abs() <= (a[0] - b[0]).abs();
                let h = width / 2.0;
                if horizontal {
                    [a[0].min(b[0]), a[1].min(b[1]) - h, a[0].max(b[0]), a[1].max(b[1]) + h]
                } else {
                    [a[0].min(b[0]) - h, a[1].min(b[1]), a[0].max(b[0]) + h, a[1].max(b[1])]
                }
            }
            FindShape::Rect { x0, y0, x1, y1 } => [x0.min(*x1), y0.min(*y1), x0.max(*x1), y0.max(*y1)],
        }
    }

    /// A line running east-west (`Some(true)`), north-south (`Some(false)`)
    /// or neither.
    pub fn runs_x(&self) -> Option<bool> {
        match self {
            FindShape::Line { a, b, .. } => {
                let (dx, dy) = ((a[0] - b[0]).abs(), (a[1] - b[1]).abs());
                if dy <= 0.02 * dx {
                    Some(true)
                } else if dx <= 0.02 * dy {
                    Some(false)
                } else {
                    None
                }
            }
            FindShape::Rect { .. } => None,
        }
    }
}

// --- the review document (saved through ses_ui::Doc) ------------------------

/// What a person decided about each find. This is the document the review
/// screen edits; the server keeps the kind as a `scan.is` edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ScanReview {
    pub finds: Vec<FindPick>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FindPick {
    pub id: NodeRef,
    pub status: Status,
    /// A library kind path.
    pub kind: String,
}

/// The review and the revision it was read at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewDto {
    pub revision: u64,
    pub review: ScanReview,
}

// --- what the screen shows (read only) --------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanSummary {
    pub id: NodeRef,
    pub name: String,
    /// Unix seconds.
    pub at: i64,
    pub views: usize,
    pub finds: usize,
    pub confirmed: usize,
    pub unchecked: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanDto {
    pub summary: ScanSummary,
    pub views: Vec<ScanViewDto>,
    /// The takeoff thing, once built.
    pub built: Option<String>,
    pub can_edit: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanViewDto {
    pub id: NodeRef,
    pub sheet: String,
    pub page: u32,
    pub title: String,
    pub scale_text: String,
    /// `cad` or `scan`.
    pub source: String,
    pub size: [f64; 2],
    pub notes: Vec<String>,
    /// The drawing's lines near the view, ft: `[ax, ay, bx, by]`.
    pub lines: Vec<[f32; 4]>,
    pub finds: Vec<FindDto>,
}

impl ScanViewDto {
    /// Which storey, from the title (see `ses_plan_read::takeoff::storey_of`).
    pub fn storey(&self) -> Option<u8> {
        storey_of(&self.title)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FindDto {
    pub id: NodeRef,
    pub key: String,
    /// The kind the reader proposed.
    pub proposed: String,
    pub confidence: f64,
    pub why: String,
    pub shape: FindShape,
    /// The find it sits in or on.
    pub host: Option<NodeRef>,
    pub props: Vec<(String, String)>,
    /// The thing it made, once built.
    pub made: Option<String>,
}

impl FindDto {
    pub fn prop(&self, key: &str) -> Option<&str> {
        self.props.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// What building answered: the review at its new revision and notes on
/// what was and was not built.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildDto {
    pub review: ReviewDto,
    pub notes: Vec<String>,
}

/// A kind a find may be changed to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KindChoice {
    pub path: String,
    pub name: String,
}

/// Library kinds offered on the review screen, in the order a person
/// looks for them. Any library kind is valid; these are the usual ones.
pub const USUAL_KINDS: &[&str] = &[
    "floor",
    "roof",
    "foundation",
    "wall",
    "support/stem-wall",
    "support/footing",
    "void/opening",
    "filler/door",
    "filler/window",
    "member/column/post",
    "member/beam",
    "system/beam",
];

pub fn storey_of(title: &str) -> Option<u8> {
    let t = title.to_ascii_uppercase();
    if t.contains("ROOF") {
        Some(3)
    } else if t.contains("FOUNDATION") || t.contains("BASEMENT") || t.contains("LOWER") {
        Some(0)
    } else if t.contains("SECOND") || t.contains("UPPER") || t.contains("2ND") {
        Some(2)
    } else if t.contains("MAIN") || t.contains("FIRST") || t.contains("1ST") || t.contains("GROUND") {
        Some(1)
    } else {
        None
    }
}

// --- building ---------------------------------------------------------------

/// Typical values for what plans do not give, ft.
pub const WALL_HEIGHT: f64 = 9.0;
pub const STEM_WALL_HEIGHT: f64 = 8.0;
pub const FLOOR_DEPTH: f64 = 1.0;
pub const SLAB_DEPTH: f64 = 4.0 / 12.0;
pub const FOOTING_DEPTH: f64 = 10.0 / 12.0;
pub const PAD_DEPTH: f64 = 12.0 / 12.0;
pub const DOOR_HEIGHT: f64 = 80.0 / 12.0;
pub const WINDOW_HEAD: f64 = 80.0 / 12.0;
pub const WINDOW_HEIGHT: f64 = 4.0;

/// One confirmed find, with the kind a person settled on.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildFind {
    pub id: NodeRef,
    pub key: String,
    pub kind: String,
    pub shape: FindShape,
    pub host: Option<NodeRef>,
    pub props: Vec<(String, String)>,
    /// The thing it made last time, when that thing still exists.
    pub made: Option<ThingId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BuildView {
    pub title: String,
    pub sheet: String,
    pub size: [f64; 2],
    pub finds: Vec<BuildFind>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Built {
    /// The takeoff first, then everything in it (parents before children).
    pub things: Vec<Thing>,
    /// Which thing each built find is.
    pub made: Vec<(NodeRef, ThingId)>,
    pub notes: Vec<String>,
}

fn len(ft: f64) -> Length {
    Length::from_ft_f64(ft).round_to(Length::from_quanta(ses_units::length::Q_PER_IN / 16))
}

fn level_of(kind: &str) -> Level {
    match kind.split('/').next().unwrap_or("") {
        "floor" | "roof" | "foundation" | "wall" | "takeoff" | "system" => Level::System,
        "support" if kind == "support/footing" => Level::System,
        _ => Level::Element,
    }
}

fn family(kind: &str) -> &str {
    kind.split('/').next().unwrap_or(kind)
}

fn is_diaphragm(kind: &str) -> bool {
    matches!(kind, "floor" | "roof" | "foundation")
}

fn is_wall(kind: &str) -> bool {
    kind == "wall" || kind == "support/stem-wall"
}

fn is_opening(kind: &str) -> bool {
    matches!(family(kind), "void" | "filler")
}

fn place(on: &ThingId, face: &str, at: [f64; 2], gap: f64, flip: bool) -> Place {
    Place { on: on.clone(), face: face.into(), at: [len(at[0]), len(at[1])], gap: len(gap), turn: 0, flip, locked: false }
}

fn thing(id: ThingId, kind: &str, name: String, parent: &ThingId, size: [f64; 3], place: Option<Place>, props: BTreeMap<String, String>) -> Thing {
    let mut t = Thing::new(id, kind, level_of(kind));
    t.name = name;
    t.parent = Some(parent.clone());
    t.body = Body::new_box(len(size[0]).max(Length::inches(1)), len(size[1]).max(Length::inches(1)), len(size[2]).max(Length::inches(1)));
    t.place = place;
    t.props = props;
    t
}

fn read_props(f: &BuildFind, view: &BuildView) -> BTreeMap<String, String> {
    let mut p: BTreeMap<String, String> = f.props.iter().cloned().collect();
    p.insert("scan.key".into(), f.key.clone());
    p.insert("scan.sheet".into(), format!("{} {}", view.sheet, view.title).trim().to_string());
    p
}

/// Make things from the confirmed finds. `views` holds only confirmed
/// finds. `takeoff` is the takeoff thing's id (kept from the last build).
pub fn build(name: &str, takeoff: ThingId, root: &ThingId, views: &[BuildView]) -> Built {
    let mut notes = Vec::new();
    let mut things = Vec::new();
    let mut made = Vec::new();
    let mut top = Thing::new(takeoff.clone(), TAKEOFF_KIND, Level::System);
    top.name = name.to_string();
    top.parent = Some(root.clone());
    top.props.insert("units".into(), "ft".into());
    things.push(top);

    // Storeys: by title, then the untitled views in reading order.
    let mut order: Vec<(u32, usize)> = views
        .iter()
        .enumerate()
        .map(|(i, v)| (storey_of(&v.title).map(u32::from).unwrap_or(10 + i as u32), i))
        .collect();
    order.sort();
    let mut storeys: Vec<(u32, Vec<usize>)> = Vec::new();
    for (s, i) in order {
        match storeys.last_mut() {
            Some((ls, list)) if *ls == s => list.push(i),
            _ => storeys.push((s, vec![i])),
        }
    }
    let id_for = |f: &BuildFind| f.made.clone().unwrap_or_else(|| ThingId::new(format!("new:scan:{}", f.id)));
    let mut below: Option<(ThingId, f64)> = None;
    for (s, list) in &storeys {
        if list.iter().all(|i| views[*i].finds.is_empty()) {
            continue;
        }
        // The diaphragm: the first confirmed outline of this storey.
        let first = &views[list[0]];
        let d = list.iter().flat_map(|i| views[*i].finds.iter().map(move |f| (*i, f))).find(|(_, f)| is_diaphragm(&f.kind));
        let (dview, dkind, did, dprops, dsize) = match d {
            Some((i, f)) => {
                let b = f.shape.bounds();
                made.push((f.id, id_for(f)));
                (i, f.kind.clone(), id_for(f), read_props(f, &views[i]), [b[2] - b[0], b[3] - b[1]])
            }
            None => {
                notes.push(format!("{} has no checked outline; its walls stand on an outline the size of the view.", if first.title.is_empty() { &first.sheet } else { &first.title }));
                let mut p = BTreeMap::new();
                p.insert("assumed".into(), "true".into());
                (list[0], if *s == 0 { "foundation".to_string() } else { "floor".to_string() }, ThingId::new(format!("new:scan:storey:{s}")), p, first.size)
            }
        };
        let depth = if dkind == "foundation" { SLAB_DEPTH } else { FLOOR_DEPTH };
        let mut dp = dprops;
        dp.insert("depth.assumed".into(), "true".into());
        let dplace = below.as_ref().map(|(on, h)| {
            dp.insert("height.assumed".into(), "true".into());
            place(on, "top", [0.0, 0.0], *h, false)
        });
        let dname = if views[dview].title.is_empty() { format!("Storey {}", storeys.iter().position(|x| x.0 == *s).unwrap_or(0) + 1) } else { title_case(&views[dview].title) };
        things.push(thing(did.clone(), &dkind, dname, &takeoff, [dsize[0], dsize[1], depth], dplace, dp));
        let mut storey_height = if dkind == "foundation" { STEM_WALL_HEIGHT } else { WALL_HEIGHT };

        // Walls, footings, openings, pads, stairs of every view of this
        // storey; a wall drawn on two sheets is built once.
        let mut walls: Vec<(FindShape, ThingId, NodeRef)> = Vec::new();
        let mut wall_of: BTreeMap<NodeRef, (ThingId, FindShape)> = BTreeMap::new();
        let all: Vec<(&BuildView, &BuildFind)> = list.iter().flat_map(|i| views[*i].finds.iter().map(move |f| (&views[*i], f))).collect();
        // Footings first, so stem walls can sit on them.
        let mut footing_of_wall: BTreeMap<NodeRef, (ThingId, [f64; 4])> = BTreeMap::new();
        for (v, f) in all.iter().filter(|(_, f)| f.kind == "support/footing") {
            let b = f.shape.bounds();
            let spread = matches!(f.shape, FindShape::Rect { .. }) || f.props.iter().any(|(k, v)| k == "form" && v == "spread");
            let depth = if spread { PAD_DEPTH } else { FOOTING_DEPTH };
            let mut p = read_props(f, v);
            p.insert("depth.assumed".into(), "true".into());
            p.entry("form".into()).or_insert_with(|| if spread { "spread".into() } else { "continuous".into() });
            let id = id_for(f);
            made.push((f.id, id.clone()));
            things.push(thing(id.clone(), &f.kind, format!("Footing {}", f.key), &did, [b[2] - b[0], b[3] - b[1], depth], Some(place(&did, "bottom", [b[0], b[1]], depth, true)), p));
            if let Some(h) = f.host {
                footing_of_wall.insert(h, (id, b));
            }
        }
        for (v, f) in all.iter().filter(|(_, f)| is_wall(&f.kind)) {
            let Some(runs_x) = f.shape.runs_x() else {
                notes.push(format!("{} runs at an angle; only square walls are built so far.", f.key));
                continue;
            };
            if walls.iter().any(|(s, _, _)| same_wall(s, &f.shape)) {
                if let Some((_, t, _)) = walls.iter().find(|(s, _, _)| same_wall(s, &f.shape)) {
                    made.push((f.id, t.clone()));
                    wall_of.insert(f.id, (t.clone(), f.shape.clone()));
                }
                continue;
            }
            let b = f.shape.bounds();
            let (l, t) = if runs_x { (b[2] - b[0], b[3] - b[1]) } else { (b[3] - b[1], b[2] - b[0]) };
            let stem = f.kind == "support/stem-wall";
            let h = if stem { STEM_WALL_HEIGHT } else { WALL_HEIGHT };
            storey_height = storey_height.max(h);
            let size = if runs_x { [l, t, h] } else { [t, l, h] };
            let mut p = read_props(f, v);
            p.insert("height.assumed".into(), "true".into());
            p.insert("run".into(), if runs_x { "x".into() } else { "y".into() });
            let pl = match footing_of_wall.get(&f.id) {
                Some((fid, fb)) if stem => place(fid, "top", [b[0] - fb[0], b[1] - fb[1]], 0.0, false),
                _ => place(&did, "top", [b[0], b[1]], 0.0, false),
            };
            let id = id_for(f);
            made.push((f.id, id.clone()));
            things.push(thing(id.clone(), &f.kind, format!("Wall {}", f.key), &did, size, Some(pl), p));
            walls.push((f.shape.clone(), id.clone(), f.id));
            wall_of.insert(f.id, (id, f.shape.clone()));
        }
        for (v, f) in all.iter().filter(|(_, f)| is_opening(&f.kind) && f.host.is_some_and(|h| wall_of.contains_key(&h))) {
            let (wid, wshape) = &wall_of[&f.host.unwrap()];
            let wb = wshape.bounds();
            let b = f.shape.bounds();
            let runs_x = wshape.runs_x().unwrap_or(true);
            let width = if runs_x { b[2] - b[0] } else { b[3] - b[1] };
            let thk = if runs_x { wb[3] - wb[1] } else { wb[2] - wb[0] };
            let (head, height) = match f.kind.as_str() {
                "filler/window" => (WINDOW_HEAD, WINDOW_HEIGHT),
                _ => (DOOR_HEIGHT, DOOR_HEIGHT),
            };
            // A box width x height x depth, hung from its head on the wall's
            // face (the face's second direction runs down into the wall).
            let (face, along) = if runs_x { ("front", b[0] - wb[0]) } else { ("right", b[1] - wb[1]) };
            let mut p = read_props(f, v);
            p.insert("height.assumed".into(), "true".into());
            let id = id_for(f);
            made.push((f.id, id.clone()));
            things.push(thing(id, &f.kind, format!("Opening {}", f.key), wid, [width, height, thk], Some(place(wid, face, [along, head], 0.0, true)), p));
        }
        for (v, f) in all.iter().filter(|(_, f)| is_opening(&f.kind) && f.host.is_none_or(|h| !wall_of.contains_key(&h))) {
            // A hole in the floor (a stair).
            let b = f.shape.bounds();
            let mut p = read_props(f, v);
            p.insert("depth.assumed".into(), "true".into());
            let id = id_for(f);
            made.push((f.id, id.clone()));
            things.push(thing(id, &f.kind, format!("Opening {}", f.key), &did, [b[2] - b[0], b[3] - b[1], depth], Some(place(&did, "top", [b[0], b[3]], 0.0, true)), p));
        }
        for (v, f) in all.iter().filter(|(_, f)| f.kind.starts_with("member/")) {
            let b = f.shape.bounds();
            let mut p = read_props(f, v);
            p.insert("height.assumed".into(), "true".into());
            let id = id_for(f);
            made.push((f.id, id.clone()));
            things.push(thing(id, &f.kind, format!("{} {}", kind_word(&f.kind), f.key), &did, [b[2] - b[0], b[3] - b[1], WALL_HEIGHT], Some(place(&did, "top", [b[0], b[1]], 0.0, false)), p));
        }
        for (_, f) in all.iter().filter(|(_, f)| !(is_diaphragm(&f.kind) || is_wall(&f.kind) || is_opening(&f.kind) || f.kind == "support/footing" || f.kind.starts_with("member/"))) {
            notes.push(format!("{} ({}) is not built yet: SES places floors, walls, openings, footings and posts from a scan.", f.key, f.kind));
        }
        below = Some((did, storey_height));
    }
    Built { things, made, notes }
}

fn kind_word(kind: &str) -> String {
    let w = kind.rsplit('/').next().unwrap_or(kind);
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn title_case(t: &str) -> String {
    t.split_whitespace().map(|w| kind_word(&w.to_ascii_lowercase())).collect::<Vec<_>>().join(" ")
}

/// Two reads of the same wall (from two sheets of one storey).
fn same_wall(a: &FindShape, b: &FindShape) -> bool {
    let (x, y) = (a.bounds(), b.bounds());
    let tol = 0.25;
    if a.runs_x() != b.runs_x() {
        return false;
    }
    let (ca, cb) = if a.runs_x() == Some(true) { ((x[1] + x[3]) / 2.0, (y[1] + y[3]) / 2.0) } else { ((x[0] + x[2]) / 2.0, (y[0] + y[2]) / 2.0) };
    let (s0, s1, t0, t1) = if a.runs_x() == Some(true) { (x[0], x[2], y[0], y[2]) } else { (x[1], x[3], y[1], y[3]) };
    let overlap = s1.min(t1) - s0.max(t0);
    (ca - cb).abs() < tol && overlap > 0.8 * (s1 - s0).min(t1 - t0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_system::{Model, builtin, solve};

    fn n(i: u128) -> NodeRef {
        NodeRef::new(53, i)
    }

    fn f(i: u128, key: &str, kind: &str, shape: FindShape, host: Option<u128>) -> BuildFind {
        BuildFind { id: n(i), key: key.into(), kind: kind.into(), shape, host: host.map(n), props: vec![], made: None }
    }

    fn line(a: [f64; 2], b: [f64; 2], w: f64) -> FindShape {
        FindShape::Line { a, b, width: w }
    }

    /// A 30 x 20 basement on footings, a main floor with a door and a
    /// window, all placed by relationships; the solver puts each where the
    /// plan drew it.
    #[test]
    fn confirmed_finds_become_things_placed_by_dimensions() {
        let t = 8.0 / 12.0;
        let basement = BuildView {
            title: "FOUNDATION PLAN".into(),
            sheet: "S-1".into(),
            size: [30.0, 20.0],
            finds: vec![
                f(1, "D", "foundation", FindShape::Rect { x0: 0.0, y0: 0.0, x1: 30.0, y1: 20.0 }, None),
                f(2, "W1", "support/stem-wall", line([0.0, t / 2.0], [30.0, t / 2.0], t), None),
                f(3, "F1", "support/footing", line([0.0, t / 2.0], [30.0, t / 2.0], 2.0), Some(2)),
                f(4, "P1", "support/footing", FindShape::Rect { x0: 10.0, y0: 10.0, x1: 12.0, y1: 12.0 }, None),
            ],
        };
        let main = BuildView {
            title: "MAIN FLOOR PLAN".into(),
            sheet: "A-1".into(),
            size: [30.0, 20.0],
            finds: vec![
                f(10, "D", "floor", FindShape::Rect { x0: 0.0, y0: 0.0, x1: 30.0, y1: 20.0 }, None),
                f(11, "W1", "wall", line([0.0, 0.25], [30.0, 0.25], 0.5), None),
                f(12, "W1.O1", "filler/door", line([5.0, 0.25], [8.0, 0.25], 0.5), Some(11)),
                f(13, "W2", "wall", line([29.75, 0.0], [29.75, 20.0], 0.5), None),
                f(14, "W2.O1", "filler/window", line([29.75, 4.0], [29.75, 8.0], 0.5), Some(13)),
            ],
        };
        let root = ThingId::new("root");
        let built = build("Rickert set", ThingId::new("new:takeoff"), &root, &[main, basement]);
        assert!(built.notes.is_empty(), "{:?}", built.notes);
        assert_eq!(built.things.len(), 1 + 4 + 5, "{:#?}", built.things.iter().map(|t| &t.name).collect::<Vec<_>>());
        assert_eq!(built.made.len(), 9);
        let mut lib = builtin().unwrap();
        lib.kinds.push(ses_system::Kind { id: "root".into(), name: String::new(), level: Some(Level::System), parents: vec![], faces: vec![], ports: vec![], props: Default::default() });
        let mut model = Model { things: built.things.clone() };
        let mut r = Thing::new(root.clone(), "root", Level::System);
        r.name = "root".into();
        model.things.insert(0, r);
        // The takeoff and the basement slab start where the system starts.
        let solved = solve(&model, &lib);
        let real: Vec<_> = solved.flags.iter().filter(|fl| !fl.message.contains("not related to any thing")).collect();
        assert!(real.is_empty(), "{real:?}");
        let at = |key: &str| {
            let i = model.things.iter().position(|t| t.props.get("scan.key").map(String::as_str) == Some(key)).unwrap();
            let p = solved.poses[i];
            let b = solved.bodies[i].sizes();
            // The box's corners in the system's frame, ft.
            let c0 = p.apply([0, 0, 0]);
            let c1 = p.apply([b[0].quanta(), b[1].quanta(), b[2].quanta()]);
            let ft = |q: i64| q as f64 / ses_units::length::Q_PER_FT as f64;
            [ft(c0[0].min(c1[0])), ft(c0[1].min(c1[1])), ft(c0[2].min(c1[2])), ft(c0[0].max(c1[0])), ft(c0[1].max(c1[1])), ft(c0[2].max(c1[2]))]
        };
        let near = |a: [f64; 6], b: [f64; 6]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01);
        // The footing hangs under the slab, the stem wall stands on it.
        let footing = at("F1");
        assert!(near(footing, [0.0, t / 2.0 - 1.0, -FOOTING_DEPTH, 30.0, t / 2.0 + 1.0, 0.0]), "{footing:?}");
        let stem = model.things.iter().position(|t| t.kind.as_str() == "support/stem-wall").unwrap();
        let p = solved.poses[stem].apply([0, 0, 0]);
        assert!((p[2] as f64 / ses_units::length::Q_PER_FT as f64).abs() < 0.01, "stem wall bottom {p:?}");
        // The main floor sits a stem wall's height up; its door hangs from
        // 6'-8" in the south wall, its window in the east wall.
        let walls: Vec<usize> = model.things.iter().enumerate().filter(|(_, t)| t.kind.as_str() == "wall").map(|(i, _)| i).collect();
        let z0 = solved.poses[walls[0]].apply([0, 0, 0])[2] as f64 / ses_units::length::Q_PER_FT as f64;
        assert!((z0 - (SLAB_DEPTH + STEM_WALL_HEIGHT + FLOOR_DEPTH)).abs() < 0.01, "{z0}");
        let door = model.things.iter().position(|t| t.kind.as_str() == "filler/door").unwrap();
        let b = solved.bodies[door].sizes();
        let (c0, c1) = (solved.poses[door].apply([0, 0, 0]), solved.poses[door].apply([b[0].quanta(), b[1].quanta(), b[2].quanta()]));
        let ft = |q: i64| q as f64 / ses_units::length::Q_PER_FT as f64;
        assert!((ft(c0[0].min(c1[0])) - 5.0).abs() < 0.01 && (ft(c0[0].max(c1[0])) - 8.0).abs() < 0.01, "{c0:?} {c1:?}");
        assert!((ft(c0[1].min(c1[1])) - 0.0).abs() < 0.01 && (ft(c0[1].max(c1[1])) - 0.5).abs() < 0.01, "door in the wall's thickness {c0:?} {c1:?}");
        assert!((ft(c0[2].min(c1[2])) - z0).abs() < 0.01 && (ft(c0[2].max(c1[2])) - (z0 + DOOR_HEIGHT)).abs() < 0.01, "door from the floor up {c0:?} {c1:?}");
        let win = model.things.iter().position(|t| t.kind.as_str() == "filler/window").unwrap();
        let b = solved.bodies[win].sizes();
        let (c0, c1) = (solved.poses[win].apply([0, 0, 0]), solved.poses[win].apply([b[0].quanta(), b[1].quanta(), b[2].quanta()]));
        assert!((ft(c0[1].min(c1[1])) - 4.0).abs() < 0.01 && (ft(c0[1].max(c1[1])) - 8.0).abs() < 0.01, "{c0:?} {c1:?}");
        assert!((ft(c0[0].min(c1[0])) - 29.5).abs() < 0.01 && (ft(c0[0].max(c1[0])) - 30.0).abs() < 0.01, "{c0:?} {c1:?}");
        assert!((ft(c0[2].max(c1[2])) - (z0 + WINDOW_HEAD)).abs() < 0.01, "window head {c0:?} {c1:?}");
        // The pad sits under the slab at its plan corner.
        let pad = at("P1");
        assert!(near(pad, [10.0, 10.0, -PAD_DEPTH, 12.0, 12.0, 0.0]), "{pad:?}");
    }

    #[test]
    fn a_wall_drawn_on_two_sheets_is_built_once() {
        let a = BuildView { title: "MAIN FLOOR PLAN".into(), sheet: "A-1".into(), size: [10.0, 10.0], finds: vec![f(1, "W1", "wall", line([0.0, 0.25], [10.0, 0.25], 0.5), None)] };
        let b = BuildView { title: "MAIN FLOOR FRAMING PLAN".into(), sheet: "S-1".into(), size: [10.0, 10.0], finds: vec![f(2, "W4", "wall", line([0.02, 0.27], [10.0, 0.27], 0.5), None)] };
        let built = build("x", ThingId::new("t"), &ThingId::new("r"), &[a, b]);
        assert_eq!(built.things.iter().filter(|t| t.kind.as_str() == "wall").count(), 1);
        let walls: Vec<&ThingId> = built.made.iter().filter(|(f, _)| *f == n(1) || *f == n(2)).map(|(_, t)| t).collect();
        assert_eq!(walls.len(), 2, "{:?}", built.made);
        assert_eq!(walls[0], walls[1]);
    }

    #[test]
    fn a_rebuild_keeps_each_things_id() {
        let mut w = f(1, "W1", "wall", line([0.0, 0.25], [10.0, 0.25], 0.5), None);
        w.made = Some(ThingId::new("44.abc"));
        let v = BuildView { title: "MAIN FLOOR PLAN".into(), sheet: "A-1".into(), size: [10.0, 10.0], finds: vec![w] };
        let built = build("x", ThingId::new("t"), &ThingId::new("r"), &[v]);
        assert!(built.things.iter().any(|t| t.id.as_str() == "44.abc"));
    }
}
