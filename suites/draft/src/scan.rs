//! Drawings read from a PDF (ADR 0051): the review a person does, and the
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

pub mod add;
pub mod assembly;
pub mod chips;
pub mod combine;
pub mod fields;
pub mod notes;
pub mod frame;
pub mod holds;
pub mod model;
pub mod overlay;
pub mod pieces;
pub mod place;
pub mod plan;
pub mod propose;
pub mod sheets;
pub mod split;
pub mod takedown;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_ports::NodeRef;
use ses_system::{Body, Constraint, Flow, Level, Meaning, Place, Port, Quantity, Share, Thing, ThingId};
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

// --- what the set says about heights and framing ----------------------------

/// A level mark read off the elevations and sections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LevelDto {
    /// "FINISH FLOOR", "T.O. FOOTING", "T.O. ICF", "B.O. BEAM".
    pub name: String,
    pub elev_ft: f64,
    pub seen: u32,
}

/// A roof slope drawn on an elevation (ADR 0058): where its edge sits
/// across that face, as fractions of the building's width seen from
/// outside (0 at the left), and on a face at right angles how far it runs
/// the other way, when walls there rise to its eave.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoofSeenDto {
    /// `N`, `S`, `E`, `W`.
    pub face: char,
    pub seen_on: String,
    pub from: f64,
    pub to: f64,
    pub pitch: f64,
    pub low: f64,
    pub high: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along: Option<(char, f64, f64)>,
}

/// A framing note, from the drawing or a reviewer's markup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoteDto {
    pub text: String,
    pub sheet: String,
    /// "joist", "truss", "rafter", "beam", "footing", "wall".
    pub about: String,
    pub markup: bool,
    pub elev_ft: Option<f64>,
}

/// Everything the set's elevations, sections and notes say (ADR 0052).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SetFactsDto {
    pub levels: Vec<LevelDto>,
    /// Rise per 12 and how often each is drawn.
    pub pitches: Vec<(f64, u32)>,
    pub notes: Vec<NoteDto>,
    /// Which way north points on the plans, degrees clockwise from up.
    #[serde(default)]
    pub north_deg: u16,
    /// Every roof slope the elevations show.
    #[serde(default)]
    pub roofs: Vec<RoofSeenDto>,
}

impl SetFactsDto {
    /// What both say: levels, pitches, notes and roofs from either, each
    /// once; north from `self` unless it has none.
    pub fn merged(&self, more: &SetFactsDto) -> SetFactsDto {
        let mut out = self.clone();
        for l in &more.levels {
            match out.levels.iter_mut().find(|o| o.name == l.name && (o.elev_ft - l.elev_ft).abs() < 0.01) {
                Some(o) => o.seen = o.seen.max(l.seen),
                None => out.levels.push(l.clone()),
            }
        }
        out.levels.sort_by(|a, b| a.elev_ft.total_cmp(&b.elev_ft));
        for p in &more.pitches {
            match out.pitches.iter_mut().find(|o| (o.0 - p.0).abs() < 1e-6) {
                Some(o) => o.1 = o.1.max(p.1),
                None => out.pitches.push(*p),
            }
        }
        for n in &more.notes {
            if !out.notes.iter().any(|o| o.text == n.text && o.sheet == n.sheet) {
                out.notes.push(n.clone());
            }
        }
        for r in &more.roofs {
            if !out.roofs.contains(r) {
                out.roofs.push(r.clone());
            }
        }
        if out.north_deg == 0 {
            out.north_deg = more.north_deg;
        }
        out
    }

    /// The compass words for a direction on the plan: along x (`true`) or
    /// along y.
    pub fn compass(&self, along_x: bool) -> &'static str {
        let ns = (self.north_deg / 90) % 2 == 1;
        if along_x != ns { "east-west" } else { "north-south" }
    }
    /// Elevations of any level named like `names`, lowest first.
    pub fn named(&self, names: &[&str]) -> Vec<(f64, u32)> {
        let mut v: Vec<(f64, u32)> = self.levels.iter().filter(|l| names.iter().any(|n| l.name.contains(n))).map(|l| (l.elev_ft, l.seen)).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    }

    /// The most often seen mark among `names` strictly between `lo` and
    /// `hi`.
    pub fn usual(&self, names: &[&str], lo: f64, hi: f64) -> Option<f64> {
        self.named(names).into_iter().filter(|(e, _)| *e > lo + 0.01 && *e < hi - 0.01).max_by(|a, b| a.1.cmp(&b.1).then(b.0.total_cmp(&a.0))).map(|p| p.0)
    }

    /// The finish floors, lowest first (each elevation once).
    pub fn floors(&self) -> Vec<f64> {
        let mut f: Vec<f64> = self.named(&["FINISH FLOOR"]).into_iter().map(|p| p.0).collect();
        f.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        f
    }

    pub fn main_pitch(&self) -> Option<f64> {
        self.pitches.iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.total_cmp(&a.0))).map(|p| p.0)
    }
}

#[cfg(feature = "server")]
impl From<&ses_plan_read::SetFacts> for SetFactsDto {
    fn from(f: &ses_plan_read::SetFacts) -> Self {
        SetFactsDto {
            levels: f.levels.iter().map(|l| LevelDto { name: l.name.clone(), elev_ft: l.elev_ft, seen: l.seen }).collect(),
            pitches: f.pitches.clone(),
            notes: f.notes.iter().map(|n| NoteDto { text: n.text.clone(), sheet: n.sheet.clone(), about: n.about.clone(), markup: n.markup, elev_ft: n.elev_ft }).collect(),
            north_deg: f.north_deg,
            roofs: f.roofs.iter().map(|r| RoofSeenDto { face: r.face, seen_on: r.seen_on.clone(), from: r.from, to: r.to, pitch: r.pitch, low: r.low, high: r.high, along: r.along }).collect(),
        }
    }
}

/// A find a person adds (ADR 0060): an opening the reader missed, in a
/// wall (`host`) or in a floor. Added finds count as checked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AddFind {
    pub view: NodeRef,
    /// A library kind path ("filler/window", "filler/door", "void/opening").
    pub kind: String,
    #[serde(default)]
    pub host: Option<NodeRef>,
    pub shape: FindShape,
    /// Framing a person draws (ADR 0066): the plan it belongs to (`roof`,
    /// `floor:<title>`, `walls:<title>`). It goes in the structural layout,
    /// moved from the plan's frame by that plan's offset.
    #[serde(default)]
    pub plan: Option<String>,
    /// What a person said of it: its mark, a post's size, a hold-down's
    /// product (ADR 0173).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub props: Vec<(String, String)>,
}

/// Split a find in two (ADR 0173): at the point of a wall or a beam nearest
/// `at`, or across a floor, roof or framing bay there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplitFind {
    pub find: NodeRef,
    /// In the view's frame, ft.
    pub at: [f64; 2],
    /// For a box: the cut runs north-south.
    #[serde(default)]
    pub across_x: bool,
}

/// What a person says about a picture of a plan before it is read (ADR
/// 0178).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PictureAbout {
    /// How wide the building is across the picture and up it, outside to
    /// outside, ft.
    pub size_ft: [Option<f64>; 2],
    /// The box round the building on the squared picture: left, top, right,
    /// bottom, 0 to 1.
    pub frame: Option<[f64; 4]>,
    /// Drawn by hand.
    pub sketch: bool,
    /// Quarter turns clockwise that put it the right way up.
    pub turns: u8,
    /// Which plan it is, an index into [`PICTURE_PLANS`]. Not said, the
    /// file's name may say.
    pub plan: Option<u8>,
}

/// The plans a picture can be of, by storey ([`storey_of`]).
pub const PICTURE_PLANS: [&str; 4] = ["FOUNDATION PLAN", "MAIN FLOOR PLAN", "SECOND FLOOR PLAN", "ROOF PLAN"];

/// Is `file` a picture, by its name?
pub fn is_picture_name(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, e)| ["jpg", "jpeg", "png"].contains(&e.to_ascii_lowercase().as_str()))
}

/// The original sheet behind a view (ADR 0173).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetPicture {
    /// "S-2 ROOF FRAMING PLAN".
    pub name: String,
    /// Where it goes in the view's frame: x0, y0, x1, y1, ft.
    pub at: [f64; 4],
    /// A `data:` address of the picture.
    pub src: String,
}

/// What a person typed over the reading wins for whatever reads the finds
/// (the sheets, the member checks): its kind, its mark, its size. A mark put
/// right brings the size its schedule gives that mark (ADR 0173).
pub fn settle(views: &mut [ScanViewDto], review: &ScanReview) {
    let picks: BTreeMap<NodeRef, &FindPick> = review.finds.iter().map(|p| (p.id, p)).collect();
    let rows = scheduled(views.iter().flat_map(|v| &v.finds).filter_map(|f| Some((f.prop("mark")?, f.props.as_slice()))));
    for f in views.iter_mut().flat_map(|v| &mut v.finds) {
        let Some(p) = picks.get(&f.id) else { continue };
        f.proposed = p.kind.clone();
        settle_props(&mut f.props, &p.set, &rows);
    }
}

/// What a schedule says of a mark: carried by every find with that mark.
const SCHEDULED: [&str; 4] = ["size", "size.from", "reinforcement", "depth_in"];

/// What each mark's schedule gives it.
pub fn scheduled<'a>(finds: impl Iterator<Item = (&'a str, &'a [(String, String)])>) -> BTreeMap<String, Vec<(String, String)>> {
    let mut out: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for (mark, props) in finds.filter(|(_, p)| p.iter().any(|(k, _)| k == "size.from")) {
        out.entry(mark.to_string()).or_insert_with(|| props.iter().filter(|(k, _)| SCHEDULED.contains(&k.as_str())).cloned().collect());
    }
    out
}

/// `props` as read, with what a person `set` over them.
pub fn settle_props(props: &mut Vec<(String, String)>, set: &[(String, String)], rows: &BTreeMap<String, Vec<(String, String)>>) {
    let read = props.iter().find(|(k, _)| k == "mark").map(|(_, v)| v.clone());
    if let Some((_, mark)) = set.iter().find(|(k, m)| k == "mark" && read.as_ref() != Some(m)) {
        // The old mark's schedule says nothing of it now.
        if props.iter().any(|(k, _)| k == "size.from") {
            props.retain(|(k, _)| !SCHEDULED.contains(&k.as_str()));
        }
        for (k, v) in rows.get(mark).into_iter().flatten() {
            props.retain(|(x, _)| x != k);
            props.push((k.clone(), v.clone()));
        }
    }
    props.retain(|(k, _)| !set.iter().any(|(x, _)| x == k));
    props.extend(set.iter().filter(|(_, v)| !v.trim().is_empty()).cloned());
}

/// The title of the view that holds the proposed structure.
pub const LAYOUT_TITLE: &str = "STRUCTURAL LAYOUT (PROPOSED)";

/// The view of proposed structure, not a plan read off the set.
pub fn is_layout(title: &str) -> bool {
    title == LAYOUT_TITLE
}

// --- the review document (saved through ses_ui::Doc) ------------------------

/// What a person decided about each find. This is the document the review
/// screen edits; the server keeps the kind as a `scan.is` edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ScanReview {
    pub finds: Vec<FindPick>,
    /// What a person said of each note read as an assembly (ADR 0082).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<notes::NotePick>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FindPick {
    pub id: NodeRef,
    pub status: Status,
    /// A library kind path.
    pub kind: String,
    /// What a wall does, once a person said so (else the reader's guess).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roles: Option<Roles>,
    /// Where a person moved it to (a wall end dragged to its corner), set
    /// frame of its view, ft. The read shape stays on the find.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved: Option<FindShape>,
    /// Values a person typed over the proposal's (`eave_ft`, `rake_ft`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set: Vec<(String, String)>,
}

impl FindPick {
    pub fn new(id: NodeRef, status: Status, kind: impl Into<String>) -> Self {
        Self { id, status, kind: kind.into(), roles: None, moved: None, set: Vec::new() }
    }
    pub fn value(&self, key: &str) -> Option<&str> {
        self.set.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// What a wall does: carries gravity load down (bearing), resists wind and
/// earthquake along its length (shear), or neither (a partition). A wall
/// with neither ticked is not structural.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Roles {
    pub bearing: bool,
    pub shear: bool,
}

impl Roles {
    pub const NONE: Roles = Roles { bearing: false, shear: false };
    pub fn structural(self) -> bool {
        self.bearing || self.shear
    }
    pub fn code(self) -> u8 {
        u8::from(self.bearing) | (u8::from(self.shear) << 1)
    }
    pub fn from_code(c: u8) -> Self {
        Roles { bearing: c & 1 != 0, shear: c & 2 != 0 }
    }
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
    /// An earlier version's copy of it is still beside the 3D model, and
    /// its sheets are drawn from that (ADR 0192).
    #[serde(default)]
    pub built: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanDto {
    pub summary: ScanSummary,
    pub views: Vec<ScanViewDto>,
    /// Levels, pitches and notes read off the set.
    #[serde(default)]
    pub facts: SetFactsDto,
    /// The copy an earlier version built, while it is there.
    pub built: Option<String>,
    pub can_edit: bool,
    /// The PDFs the set was read from, in order (ADR 0064).
    #[serde(default)]
    pub files: Vec<ScanFileDto>,
    /// Notes and plan labels read as assemblies (ADR 0082).
    #[serde(default)]
    pub notes: Vec<notes::NoteDto>,
    /// How many numbered general notes the set has in all.
    #[serde(default)]
    pub notes_read: usize,
}

/// One PDF a set was read from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanFileDto {
    pub name: String,
    pub pages: u32,
    /// The project's files keep it (tagged "drawing set" and the project's
    /// code); the library's document id.
    pub doc: Option<NodeRef>,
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
    /// Where the view's corner sits in the set's frame, ft (plans line up
    /// over each other once shifted by this).
    #[serde(default)]
    pub offset: [f64; 2],
    /// The PDF the view is on, when the set was read from several.
    #[serde(default)]
    pub file: String,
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

/// One structural sheet, drawn (ADR 0052).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetSvg {
    pub number: String,
    pub title: String,
    pub svg: String,
    /// What a person's picks on it are kept under; empty on a sheet that
    /// follows no rule (stairs, schedules).
    #[serde(default)]
    pub key: String,
    /// What is on it and why, then what a person hid from it (ADR 0171).
    #[serde(default)]
    pub pieces: Vec<SheetPiece>,
    /// How many of the set's finds are not in the 3D model, so are on no
    /// sheet: not drawn there yet, or deleted there.
    #[serde(default)]
    pub missing: usize,
}

/// One thing on a sheet, by the name its drawing carries (`data-node`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetPiece {
    pub id: String,
    pub name: String,
    pub why: String,
    /// Its check in analysis: its size, and whether it works.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub check: String,
    pub on: OnSheet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnSheet {
    /// The rule shows it.
    Rule,
    /// A person showed it.
    Shown,
    /// A person hid it.
    Hidden,
}

/// Show or hide one thing, or one piece of the architect's linework, on one
/// sheet; `None` puts it back to what the rule says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetPick {
    pub sheet: String,
    pub piece: String,
    pub show: Option<bool>,
}

/// The sizes a piece can be, from the analysis sheet that sizes it
/// (ADR 0175).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PieceSizes {
    /// The analysis sheet's title.
    pub sheet: String,
    /// How many pieces of this set the sheet sizes: all of them change.
    pub pieces: usize,
    pub now: String,
    /// `Some(true)`: it follows the lightest that works; `None`: it holds
    /// the size it was given.
    pub follows: Option<bool>,
    /// The drawing moved since the sheet ran, so the ratios are old.
    pub stale: bool,
    pub sizes: Vec<PieceSize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PieceSize {
    pub size: String,
    pub ratio: f64,
    pub governs: String,
    pub works: bool,
}

/// Give a piece a size; `None` follows the lightest that works again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PieceResize {
    pub piece: String,
    pub size: Option<String>,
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
    "floor/deck",
    "wall",
    "support/stem-wall",
    "support/footing",
    "void/opening",
    "filler/door",
    "filler/window",
    "member/column/post",
    "member/beam",
    "member/beam/header",
    "member/truss",
    "member/beam/joist",
    "member/beam/rafter",
    "hardware/hold-down",
    "system/beam",
];

/// Which storey a view's walls are, from its title; the same rule as
/// `ses_plan_read::takeoff::storey_of` (kept in step by a test there): a
/// structural framing plan's walls are the storey under the framing.
pub fn storey_of(title: &str) -> Option<u8> {
    let t = title.to_ascii_uppercase();
    let has = |w: &[&str]| w.iter().any(|x| t.contains(x));
    if t.contains("FRAMING") && !t.contains("FOUNDATION") {
        return if has(&["ROOF", "LOFT", "CEILING"]) {
            Some(2)
        } else if has(&["SECOND", "UPPER", "2ND"]) {
            Some(1)
        } else if has(&["MAIN", "FIRST", "1ST", "GROUND", "FLOOR"]) {
            Some(0)
        } else {
            None
        };
    }
    if t.contains("ROOF") {
        Some(3)
    } else if has(&["FOUNDATION", "BASEMENT", "LOWER"]) {
        Some(0)
    } else if has(&["SECOND", "UPPER", "2ND", "LOFT"]) {
        Some(2)
    } else if has(&["MAIN", "FIRST", "1ST", "GROUND"]) {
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
pub const ROOF_DEPTH: f64 = 1.0;
pub const FOOTING_DEPTH: f64 = 10.0 / 12.0;
pub const PAD_DEPTH: f64 = 1.0;
/// How tall a hold-down strap is drawn above the concrete, ft.
pub const HOLD_DOWN_HEIGHT: f64 = 2.0;
pub const DOOR_HEIGHT: f64 = 80.0 / 12.0;
pub const WINDOW_HEAD: f64 = 80.0 / 12.0;
pub const WINDOW_HEIGHT: f64 = 4.0;
/// A header's starting depth (a 2x12, 11 1/4") and its bearing past each
/// side of the opening (a jack stud and a half), ft.
pub const HEADER_DEPTH: f64 = 11.25 / 12.0;
pub const HEADER_BEARING: f64 = 3.0 / 12.0;
/// A concrete lintel's starting depth (16", two ICF courses) and bearing
/// past each side (8"), ft.
pub const LINTEL_DEPTH: f64 = 16.0 / 12.0;
pub const LINTEL_BEARING: f64 = 8.0 / 12.0;

/// On a floor or roof thing: the main piece of the storey it is part of,
/// where a person split it at a step in elevation (ADR 0173). It is never
/// the storey above.
pub const PIECE_OF: &str = "piece_of";
/// The main floor's elevation when no sheet gives one, ft: what a set
/// usually calls it.
pub const FINISH_FLOOR: f64 = 100.0;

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
    /// A wall's roles (a person's, else the reader's guess).
    pub roles: Option<Roles>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BuildView {
    pub title: String,
    pub sheet: String,
    pub size: [f64; 2],
    pub finds: Vec<BuildFind>,
    /// The view's corner in the set's frame, ft.
    pub offset: [f64; 2],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Built {
    /// The takeoff first, then everything in it (parents before children).
    pub things: Vec<Thing>,
    /// Which thing each built find is.
    pub made: Vec<(NodeRef, ThingId)>,
    /// What passes its load on: each post to the pad under it.
    pub flows: Vec<Flow>,
    pub notes: Vec<String>,
}

fn len(ft: f64) -> Length {
    Length::from_ft_f64(ft).round_to(Length::from_quanta(ses_units::length::Q_PER_IN / 16))
}

fn level_of(kind: &str) -> Level {
    match kind.split('/').next().unwrap_or("") {
        "takeoff" => Level::System,
        "floor" | "roof" | "foundation" | "wall" => Level::Assembly,
        "system" if kind == "system/post-line" => Level::Assembly,
        _ => Level::Element,
    }
}

fn family(kind: &str) -> &str {
    kind.split('/').next().unwrap_or(kind)
}

/// A number prop of a find (what a person set comes last, so it wins).
fn prop_ft(f: &BuildFind, key: &str) -> Option<f64> {
    f.props.iter().rev().find(|(k, _)| k == key).and_then(|(_, v)| v.trim().parse::<f64>().ok())
}

pub fn is_diaphragm(kind: &str) -> bool {
    matches!(kind, "floor" | "roof" | "foundation")
}

/// A floor or a roof, or one piece of it at its own elevation.
#[derive(Debug, Clone)]
struct Deck {
    id: ThingId,
    /// What it covers, set frame, ft.
    rects: Vec<[f64; 4]>,
    /// Its south-west corner, set frame, ft.
    corner: [f64; 2],
    /// Its top above the storey's main floor, ft.
    up: f64,
}

/// The top of a wall above its storey's main floor.
#[derive(Debug, Clone, Copy)]
struct Top {
    runs_x: bool,
    /// Set frame, ft.
    at: [f64; 4],
    up: f64,
    bears: bool,
}

#[derive(Debug, Clone)]
struct Storey {
    titles: Vec<String>,
    /// The main piece of its floor, and that piece's corner, set frame.
    floor: ThingId,
    corner: [f64; 2],
    /// Its usual top of wall.
    top: f64,
    tops: Vec<Top>,
}

/// A shear wall: its place in the things, the way it runs, its line and its
/// box (set frame, ft).
struct Shear {
    thing: usize,
    runs_x: bool,
    at: f64,
    bx: [f64; 4],
    /// Its grid label, given by [`lines`].
    line: String,
}

fn shared(a: [f64; 4], b: [f64; 4]) -> f64 {
    (a[2].min(b[2]) - a[0].max(b[0])).max(0.0) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.0)
}

/// The outline a storey's heights are measured from: the first confirmed,
/// a floor before a roof. Where some pieces were given an elevation of their
/// own (a garage slab, a sunken room), the largest of the rest.
fn main_floor<'a>(views: &'a [BuildView], list: &[usize]) -> Option<(usize, &'a BuildFind)> {
    let all: Vec<(usize, &BuildFind)> = list.iter().flat_map(|i| views[*i].finds.iter().map(move |f| (*i, f))).filter(|(_, f)| is_diaphragm(&f.kind)).collect();
    let at = |(i, f): &(usize, &BuildFind)| {
        let (b, o) = (f.shape.bounds(), views[*i].offset);
        [b[0] + o[0], b[1] + o[1], b[2] + o[0], b[3] + o[1]]
    };
    let size = |b: [f64; 4]| (b[2] - b[0]) * (b[3] - b[1]);
    let typed: Vec<[f64; 4]> = all.iter().filter(|x| x.1.kind != "roof" && prop_ft(x.1, "elev_ft").is_some()).map(at).collect();
    // Another sheet's outline of a floor with an elevation is that floor.
    let rest = all.iter().filter(|x| x.1.kind != "roof" && prop_ft(x.1, "elev_ft").is_none() && !typed.iter().any(|t| shared(*t, at(x)) > 0.2 * size(*t).min(size(at(x)))));
    let largest = rest.filter(|_| !typed.is_empty()).max_by(|a, b| size(at(a)).total_cmp(&size(at(b))));
    largest.or_else(|| all.iter().min_by_key(|x| x.1.kind == "roof")).copied()
}

/// The piece of floor `b` stands on: the one under most of it; on the joint
/// of two, the lower.
fn deck_under(decks: &[Deck], b: [f64; 4]) -> &Deck {
    let area = ((b[2] - b[0]) * (b[3] - b[1])).max(1e-6);
    let on = |d: &Deck| d.rects.iter().map(|r| shared(*r, b)).sum::<f64>() / area;
    let most = decks.iter().map(on).fold(0.0, f64::max);
    decks.iter().filter(|d| most > 0.0 && on(d) > most - 0.05).min_by(|x, y| x.up.total_cmp(&y.up)).unwrap_or(&decks[0])
}

/// The height most of the length stands at; of two as long, the lower.
fn usual(of: impl Iterator<Item = (f64, f64)>) -> Option<f64> {
    let mut by: BTreeMap<i64, f64> = BTreeMap::new();
    for (h, l) in of {
        *by.entry((h * 96.0).round() as i64).or_default() += l;
    }
    by.into_iter().fold(None, |best: Option<(i64, f64)>, (h, l)| if best.is_none_or(|b| l > b.1 + 0.01) { Some((h, l)) } else { best }).map(|(h, _)| h as f64 / 96.0)
}

/// The plate heights that hold up what covers `b`, with the length of wall
/// at each: bearing walls where there are any, and only those across its
/// span when that is known.
fn plates_under(tops: &[Top], b: [f64; 4], span_x: Option<bool>) -> Vec<(f64, f64)> {
    let g = [b[0] - 0.3, b[1] - 0.3, b[2] + 0.3, b[3] + 0.3];
    let hit: Vec<(&Top, f64)> = tops
        .iter()
        .filter(|t| span_x.is_none_or(|x| t.runs_x != x))
        .filter_map(|t| {
            let (w, h) = (t.at[2].min(g[2]) - t.at[0].max(g[0]), t.at[3].min(g[3]) - t.at[1].max(g[1]));
            (w > 0.0 && h > 0.0).then_some((t, if t.runs_x { w } else { h }))
        })
        .collect();
    let bears = hit.iter().any(|(t, _)| t.bears);
    hit.into_iter().filter(|(t, _)| t.bears || !bears).map(|(t, l)| (t.up, l)).collect()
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
pub fn build(name: &str, takeoff: ThingId, root: &ThingId, views: &[BuildView], heights: &frame::Heights) -> Built {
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
        .filter(|(_, v)| !is_layout(&v.title))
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
    // Storey heights from the set's levels where it has them: finish floors
    // go to the storeys that are floors, lowest first.
    let mut floor_elev: BTreeMap<u32, f64> = BTreeMap::new();
    {
        let mut fl = heights.floors.iter();
        for (s, list) in &storeys {
            if *s != 0 && list.iter().any(|i| !views[*i].finds.is_empty()) {
                if let Some(e) = fl.next() {
                    floor_elev.insert(*s, *e);
                }
                // What a person typed on the floor itself wins.
                if let Some(e) = list.iter().flat_map(|i| &views[*i].finds).find(|f| main_floor(views, list).is_some_and(|m| m.1.id == f.id) && f.kind == "floor").and_then(|f| prop_ft(f, "elev_ft")) {
                    floor_elev.insert(*s, e);
                }
            }
        }
    }
    let live: Vec<u32> = storeys.iter().filter(|(_, l)| l.iter().any(|i| !views[*i].finds.is_empty())).map(|(s, _)| *s).collect();
    // (thing, its top's height above the storey's floor, its offset)
    let mut below: Option<(ThingId, f64, [f64; 2])> = None;
    let mut lowest: Option<(ThingId, [f64; 2])> = None;
    let mut bracing: Option<Vec<Shear>> = None;
    // The top storey's floor pieces and wall tops, for the roof over it.
    let mut top_outline: Option<(Vec<Deck>, f64, Vec<Top>)> = None;
    // Each built opening: (its wall, the face, along it, head, width, the
    // wall's thickness), so a header or lintel can sit over it.
    let mut opening_at: BTreeMap<NodeRef, (ThingId, &'static str, f64, f64, f64, f64)> = BTreeMap::new();
    // Each built storey, lowest first, so framing finds the walls it sits on.
    let mut built_storeys: Vec<Storey> = Vec::new();
    for (s, list) in &storeys {
        if list.iter().all(|i| views[*i].finds.is_empty()) {
            continue;
        }
        // The diaphragm: this storey's main outline.
        let first = &views[list[0]];
        let d = main_floor(views, list);
        let (dview, dkind, did, dprops, dbox) = match d {
            Some((i, f)) => {
                let b = f.shape.bounds();
                made.push((f.id, id_for(f)));
                (i, f.kind.clone(), id_for(f), read_props(f, &views[i]), b)
            }
            None => {
                notes.push(format!("{} has no checked outline; its walls stand on an outline the size of the view.", if first.title.is_empty() { &first.sheet } else { &first.title }));
                let mut p = BTreeMap::new();
                p.insert("assumed".into(), "true".into());
                (list[0], if *s == 0 { "foundation".to_string() } else { "floor".to_string() }, ThingId::new(format!("new:scan:storey:{s}")), p, [0.0, 0.0, first.size[0], first.size[1]])
            }
        };
        let depth = if dkind == "foundation" { SLAB_DEPTH } else { FLOOR_DEPTH };
        let mut dp = dprops;
        dp.insert("depth.assumed".into(), "true".into());
        let voff = views[dview].offset;
        let dsize = [dbox[2] - dbox[0], dbox[3] - dbox[1]];
        // Its corner in the set's frame: everything on it is placed from there.
        let off = [dbox[0] + voff[0], dbox[1] + voff[1]];
        if let Some(e) = floor_elev.get(s) {
            dp.insert("elev_ft".into(), format!("{e}"));
        }
        let dplace = below.as_ref().map(|(on, h, boff)| {
            if !floor_elev.contains_key(s) {
                dp.insert("height.assumed".into(), "true".into());
            }
            place(on, "top", [off[0] - boff[0], off[1] - boff[1]], *h, false)
        });
        let dname = if views[dview].title.is_empty() { format!("Storey {}", storeys.iter().position(|x| x.0 == *s).unwrap_or(0) + 1) } else { title_case(&views[dview].title) };
        things.push(thing(did.clone(), &dkind, dname, &takeoff, [dsize[0], dsize[1], depth], dplace, dp));
        // The floor's other pieces, each at its own elevation (ADR 0173),
        // placed as the main one is; the lowest storey's on the main one. A
        // second sheet's outline of the same floor is that floor.
        let own = |f: &BuildFind, o: [f64; 2]| -> Vec<[f64; 4]> {
            let pieces = f.props.iter().rev().find(|(k, _)| k == "pieces").map(|(_, v)| pieces::parse(v)).filter(|p| !p.is_empty()).unwrap_or_else(|| vec![f.shape.bounds()]);
            pieces.into_iter().map(|r| [r[0] + o[0], r[1] + o[1], r[2] + o[0], r[3] + o[1]]).collect()
        };
        let mut decks = vec![Deck { id: did.clone(), rects: d.map(|(i, f)| own(f, views[i].offset)).unwrap_or_else(|| vec![[off[0], off[1], off[0] + dsize[0], off[1] + dsize[1]]]), corner: off, up: 0.0 }];
        let main_elev = floor_elev.get(s).copied();
        let mut roofs: Vec<(&BuildView, &BuildFind)> = Vec::new();
        for (v, f) in list.iter().flat_map(|i| views[*i].finds.iter().map(move |f| (&views[*i], f))).filter(|(_, f)| is_diaphragm(&f.kind) && d.is_none_or(|m| m.1.id != f.id)) {
            if f.kind == "roof" && dkind != "roof" {
                roofs.push((v, f));
                continue;
            }
            let rects = own(f, v.offset);
            let area = pieces::area(&rects).max(1e-6);
            if let Some(same) = decks.iter().find(|k| k.rects.iter().flat_map(|a| rects.iter().map(|b| shared(*a, *b))).sum::<f64>() > 0.2 * area.min(pieces::area(&k.rects))) {
                made.push((f.id, same.id.clone()));
                continue;
            }
            let elev = prop_ft(f, "elev_ft");
            if elev.is_some() && main_elev.is_none() {
                notes.push(format!("No sheet gives this floor's elevation, so {} is set from a main floor at {}. Type the main piece's elevation if it is something else.", f.key, crate::expr::ft_in(FINISH_FLOOR * 12.0)));
            }
            let up = elev.map(|e| e - main_elev.unwrap_or(FINISH_FLOOR)).unwrap_or(0.0);
            let b = pieces::bounds(&rects);
            let corner = [b[0], b[1]];
            let mut p = read_props(f, v);
            p.insert("depth.assumed".into(), "true".into());
            p.insert(PIECE_OF.into(), did.to_string());
            let at = match &below {
                Some((on, h, boff)) => place(on, "top", [corner[0] - boff[0], corner[1] - boff[1]], *h + up, false),
                None => place(&did, "top", [corner[0] - off[0], corner[1] - off[1]], up - depth, false),
            };
            let id = id_for(f);
            made.push((f.id, id.clone()));
            let name = if views[dview].title.is_empty() { format!("Floor {}", f.key) } else { format!("{} {}", title_case(&views[dview].title), f.key) };
            things.push(thing(id.clone(), &f.kind, name, &takeoff, [b[2] - b[0], b[3] - b[1], depth], Some(at), p));
            decks.push(Deck { id, rects, corner, up });
        }
        // A box of a view in the set's frame, and the piece of floor it is on
        // with where it goes there.
        let shift = |v: &BuildView, b: [f64; 4]| [b[0] + v.offset[0], b[1] + v.offset[1], b[2] + v.offset[0], b[3] + v.offset[1]];
        let stand = |v: &BuildView, b: [f64; 4]| -> (Deck, [f64; 4]) {
            let g = shift(v, b);
            let k = deck_under(&decks, g).clone();
            let c = k.corner;
            (k, [g[0] - c[0], g[1] - c[1], g[2] - c[0], g[3] - c[1]])
        };
        // Walls stand from this floor's top to the next floor's bottom (or
        // to the top-of-wall level on the top storey).
        let next = live.iter().position(|x| x == s).and_then(|i| live.get(i + 1)).and_then(|n| floor_elev.get(n));
        let read_height = match (floor_elev.get(s), next) {
            (Some(e), Some(n)) => Some(n - e - FLOOR_DEPTH),
            (Some(e), None) => heights.wall_top.map(|t| t - e),
            _ => None,
        }
        .filter(|h| *h > 1.0);
        let mut storey_height = read_height.unwrap_or(if dkind == "foundation" { STEM_WALL_HEIGHT } else { WALL_HEIGHT });
        let mut shear: Vec<Shear> = Vec::new();
        let mut tops: Vec<Top> = Vec::new();

        // Walls, footings, openings, pads, stairs of every view of this
        // storey; a wall drawn on two sheets is built once.
        let mut walls: Vec<(FindShape, ThingId, NodeRef)> = Vec::new();
        let mut wall_of: BTreeMap<NodeRef, (ThingId, FindShape)> = BTreeMap::new();
        let all: Vec<(&BuildView, &BuildFind)> = list.iter().flat_map(|i| views[*i].finds.iter().map(move |f| (&views[*i], f))).collect();
        // Footings first, so stem walls can sit on them.
        let mut footing_of_wall: BTreeMap<NodeRef, (ThingId, [f64; 4])> = BTreeMap::new();
        let mut strips: Vec<(ThingId, [f64; 4])> = Vec::new();
        for (v, f) in all.iter().filter(|(_, f)| f.kind == "support/footing") {
            let b = f.shape.bounds();
            let spread = matches!(f.shape, FindShape::Rect { .. }) || f.props.iter().any(|(k, v)| k == "form" && v == "spread");
            let typed = prop_ft(f, "depth_in").map(|d| d / 12.0).filter(|d| *d > 0.1);
            let depth = typed.unwrap_or(if spread { PAD_DEPTH } else { FOOTING_DEPTH });
            let mut p = read_props(f, v);
            if typed.is_none() {
                p.insert("depth.assumed".into(), "true".into());
            }
            p.entry("form".into()).or_insert_with(|| if spread { "spread".into() } else { "continuous".into() });
            let id = id_for(f);
            made.push((f.id, id.clone()));
            let (on, c) = stand(v, b);
            things.push(thing(id.clone(), &f.kind, format!("Footing {}", f.key), &on.id, [b[2] - b[0], b[3] - b[1], depth], Some(place(&on.id, "bottom", [c[0], c[1]], depth, true)), p));
            if let Some(h) = f.host {
                footing_of_wall.insert(h, (id.clone(), b));
            }
            if !spread {
                strips.push((id, shift(v, b)));
            }
        }
        // A split wall before another sheet's unsplit reading of it, which
        // is then the same wall.
        let mut wall_finds: Vec<&(&BuildView, &BuildFind)> = all.iter().filter(|(_, f)| is_wall(&f.kind)).collect();
        wall_finds.sort_by_key(|(_, f)| !f.props.iter().any(|(k, _)| k == split::SPLIT));
        for (v, f) in wall_finds {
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
            // A plate height a person typed (or a note gave) wins over the
            // levels; then the levels; then the office default (ADR 0081).
            let plate = prop_ft(f, "plate_ft").filter(|h| *h > 1.0);
            let (on, c) = stand(v, b);
            let read_here = read_height.map(|h| h - on.up).filter(|h| *h > 1.0);
            let h = plate.or(read_here).unwrap_or(if stem { STEM_WALL_HEIGHT } else { WALL_HEIGHT });
            let g = shift(v, b);
            // Along a joint a wall is on one piece; across it, on two.
            let on_it = |k: &Deck| k.rects.iter().filter(|r| shared(**r, g) > 0.0).map(|r| if runs_x { r[2].min(g[2]) - r[0].max(g[0]) } else { r[3].min(g[3]) - r[1].max(g[1]) }).sum::<f64>();
            if on_it(&on) < l - 1.0
                && let Some(o) = decks.iter().find(|k| (k.up - on.up).abs() > 0.01 && on_it(k) >= 1.0)
            {
                notes.push(format!("{} stands on two floor heights, {} apart: it is built on the one under most of it. Split it at the step.", f.key, crate::expr::ft_in((o.up - on.up).abs() * 12.0)));
            }
            tops.push(Top { runs_x, at: g, up: on.up + h, bears: f.roles.is_some_and(|r| r.bearing) });
            let size = if runs_x { [l, t, h] } else { [t, l, h] };
            let mut p = read_props(f, v);
            if plate.is_none() && read_here.is_none() {
                p.insert("height.assumed".into(), "true".into());
            }
            p.insert("run".into(), if runs_x { "x".into() } else { "y".into() });
            if let Some(r) = f.roles {
                p.insert("bearing".into(), r.bearing.to_string());
                p.insert("shear".into(), r.shear.to_string());
                if r.shear && !stem {
                    let at = if runs_x { (g[1] + g[3]) / 2.0 } else { (g[0] + g[2]) / 2.0 };
                    shear.push(Shear { thing: things.len(), runs_x, at, bx: g, line: String::new() });
                }
            }
            // A split stem wall's other pieces stand on the footing under
            // them, whichever piece it was read with.
            let under = strips.iter().find(|(_, s)| shared(*s, g) > 0.9 * l * t);
            let pl = match (footing_of_wall.get(&f.id), under) {
                (Some((fid, fb)), _) if stem => place(fid, "top", [b[0] - fb[0], b[1] - fb[1]], 0.0, false),
                (None, Some((fid, fb))) if stem && f.props.iter().any(|(k, _)| k == split::SPLIT) => place(fid, "top", [g[0] - fb[0], g[1] - fb[1]], 0.0, false),
                _ => place(&on.id, "top", [c[0], c[1]], 0.0, false),
            };
            let id = id_for(f);
            made.push((f.id, id.clone()));
            things.push(thing(id.clone(), &f.kind, format!("Wall {}", f.key), &on.id, size, Some(pl), p));
            walls.push((f.shape.clone(), id.clone(), f.id));
            wall_of.insert(f.id, (id, f.shape.clone()));
        }
        // What stands on this storey stands at its levels, else at the
        // height most of its wall is.
        if let Some(h) = usual(tops.iter().map(|t| (t.up, if t.runs_x { t.at[2] - t.at[0] } else { t.at[3] - t.at[1] }))).filter(|_| read_height.is_none()) {
            storey_height = h;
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
            // The elevations' head and height where they were read.
            let read = |k: &str| f.props.iter().rev().find(|(x, _)| x == k).and_then(|(_, v)| v.parse::<f64>().ok()).filter(|v| *v > 0.5);
            let (head, height, read_ok) = match (read("head_ft"), read("height_ft")) {
                (Some(h), Some(t)) => (h, t.min(h), true),
                (Some(h), None) => (h, height.min(h), true),
                _ => (head, height, false),
            };
            // A box width x height x depth, hung from its head on the wall's
            // face (the face's second direction runs down into the wall).
            let (face, along) = if runs_x { ("front", b[0] - wb[0]) } else { ("right", b[1] - wb[1]) };
            let mut p = read_props(f, v);
            if !read_ok {
                p.insert("height.assumed".into(), "true".into());
            }
            let id = id_for(f);
            made.push((f.id, id.clone()));
            opening_at.insert(f.id, (wid.clone(), face, along, head, width, thk));
            things.push(thing(id, &f.kind, format!("Opening {}", f.key), wid, [width, height, thk], Some(place(wid, face, [along, head], 0.0, true)), p));
        }
        for (v, f) in all.iter().filter(|(_, f)| is_opening(&f.kind) && f.host.is_none_or(|h| !wall_of.contains_key(&h))) {
            // A hole in the floor (a stair).
            let b = f.shape.bounds();
            let (on, c) = stand(v, b);
            let mut p = read_props(f, v);
            p.insert("depth.assumed".into(), "true".into());
            let id = id_for(f);
            made.push((f.id, id.clone()));
            things.push(thing(id, &f.kind, format!("Opening {}", f.key), &on.id, [b[2] - b[0], b[3] - b[1], depth], Some(place(&on.id, "top", [c[0], c[3]], 0.0, true)), p));
        }
        // Posts stand on this floor; the framing read on the plan sits on
        // its walls, after every storey is built.
        for (v, f) in all.iter().filter(|(_, f)| f.kind.starts_with("member/column")) {
            let b = f.shape.bounds();
            let (on, c) = stand(v, b);
            let typed = prop_ft(f, "height_ft").filter(|h| *h > 0.5);
            let mut p = read_props(f, v);
            if typed.is_none() {
                p.insert("height.assumed".into(), "true".into());
            }
            let h = typed.unwrap_or_else(|| if storey_height - on.up > 1.0 { storey_height - on.up } else { WALL_HEIGHT });
            let id = id_for(f);
            made.push((f.id, id.clone()));
            things.push(thing(id, &f.kind, called(f), &on.id, [b[2] - b[0], b[3] - b[1], h], Some(place(&on.id, "top", [c[0], c[1]], 0.0, false)), p));
        }
        // Decks (ADR 0081): an outline beside this storey's floor, carrying
        // its elevation and framing as values; set level with the floor.
        for (v, f) in all.iter().filter(|(_, f)| f.kind == "floor/deck") {
            let b = f.shape.bounds();
            let typed = prop_ft(f, "depth_in").map(|d| d / 12.0).filter(|d| *d > 0.1);
            let mut p = read_props(f, v);
            if typed.is_none() {
                p.insert("depth.assumed".into(), "true".into());
            }
            if prop_ft(f, "elev_ft").is_none() {
                p.insert("elev.assumed".into(), "true".into());
            }
            let id = id_for(f);
            made.push((f.id, id.clone()));
            let (on, c) = stand(v, b);
            things.push(thing(id, &f.kind, format!("Deck {}", f.key), &on.id, [b[2] - b[0], b[3] - b[1], typed.unwrap_or(FLOOR_DEPTH)], Some(place(&on.id, "top", [c[0], c[1]], 0.0, false)), p));
        }
        // Hold-downs, at the top of the walls that hold their anchors.
        for (v, f) in all.iter().filter(|(_, f)| f.kind == "hardware/hold-down") {
            let b = f.shape.bounds();
            let id = id_for(f);
            made.push((f.id, id.clone()));
            let name = format!("Hold-down {} {}", f.props.iter().rev().find(|(k, _)| k == "product").map(|(_, v)| v.as_str()).unwrap_or(""), f.key);
            let (on, c) = stand(v, b);
            let top = plates_under(&tops, shift(v, b), None).into_iter().map(|t| t.0).reduce(f64::min).unwrap_or(storey_height);
            things.push(thing(id, &f.kind, name, &on.id, [b[2] - b[0], b[3] - b[1], HOLD_DOWN_HEIGHT], Some(place(&on.id, "top", [c[0], c[1]], top - on.up, false)), read_props(f, v)));
        }
        for (_, f) in all.iter().filter(|(_, f)| !(f.kind == "hardware/hold-down" || is_diaphragm(&f.kind) || is_wall(&f.kind) || is_opening(&f.kind) || f.kind == "support/footing" || f.kind == "floor/deck" || f.kind.starts_with("member/"))) {
            notes.push(format!("{} ({}) is not built yet: SES places floors, walls, openings, footings and posts from a scan.", f.key, f.kind));
        }
        if lowest.is_none() {
            lowest = Some((did.clone(), off));
        }
        // These walls brace whatever sits on them: the next storey's floor,
        // or the roof (tied up after the loop).
        if let Some(prev) = bracing.take() {
            brace(&mut things, prev, &decks);
        }
        if !shear.is_empty() {
            lines(&mut things, &mut shear);
            bracing = Some(shear);
        }
        // Roofs a person drew over this storey, each a diaphragm at the top
        // of the walls under it or at the elevation they typed.
        let roof_decks: Vec<Deck> = roofs
            .iter()
            .map(|(v, f)| {
                let rects = own(f, v.offset);
                let b = pieces::bounds(&rects);
                let up = prop_ft(f, "elev_ft").map(|e| e - main_elev.unwrap_or(FINISH_FLOOR)).or_else(|| usual(plates_under(&tops, b, None).into_iter())).unwrap_or(storey_height);
                let mut p = read_props(f, v);
                p.insert("depth.assumed".into(), "true".into());
                let id = id_for(f);
                made.push((f.id, id.clone()));
                things.push(thing(id.clone(), "roof", format!("Roof {}", f.key), &takeoff, [b[2] - b[0], b[3] - b[1], ROOF_DEPTH], Some(place(&did, "top", [b[0] - off[0], b[1] - off[1]], up, false)), p));
                Deck { id, rects, corner: [b[0], b[1]], up }
            })
            .collect();
        if !roof_decks.is_empty() {
            // The walls under a roof brace it; the rest brace what is above.
            let (under, rest): (Vec<Shear>, Vec<Shear>) = bracing.take().unwrap_or_default().into_iter().partition(|w| roof_decks.iter().any(|d| d.rects.iter().any(|r| shared(*r, w.bx) > 0.0)));
            brace(&mut things, under, &roof_decks);
            bracing = Some(rest).filter(|r| !r.is_empty());
        }
        let titles = list.iter().map(|i| views[*i].title.clone()).collect();
        built_storeys.push(Storey { titles, floor: did.clone(), corner: off, top: storey_height, tops: tops.clone() });
        top_outline = Some((decks, storey_height, tops)).filter(|_| roof_decks.is_empty());
        below = Some((did, storey_height, off));
    }
    // The top storey's shear walls brace the roof: a roof diaphragm over
    // the top floor, as wide as its outline (overhangs are the roof's own).
    // Where the floor steps the roof does: one diaphragm over each piece.
    let last = bracing.take();
    if top_outline.is_none()
        && let Some(bare) = &last
    {
        // Roofs were drawn, and not over these.
        let names: Vec<&str> = bare.iter().filter_map(|w| things[w.thing].props.get("scan.key").map(String::as_str)).collect();
        notes.push(format!("No roof is drawn over {}, so {} nothing at the top. Add the rest of the roof.", names.join(", "), if names.len() == 1 { "it braces" } else { "they brace" }));
    }
    if let Some(prev) = last
        && let Some((decks, h, tops)) = &top_outline
    {
        let mut roofs: Vec<Deck> = Vec::new();
        for (k, d) in decks.iter().enumerate() {
            let b = pieces::bounds(&d.rects);
            let up = if k == 0 && decks.len() == 1 { *h } else { usual(d.rects.iter().flat_map(|r| plates_under(tops, *r, None))).unwrap_or(d.up + WALL_HEIGHT) };
            let rid = ThingId::new(if k == 0 { format!("new:scan:roof:{takeoff}") } else { format!("new:scan:roof:{takeoff}#{}", k + 1) });
            let mut p = BTreeMap::new();
            p.insert("depth.assumed".into(), "true".into());
            p.insert("scan.key".into(), if k == 0 { "ROOF".into() } else { format!("ROOF{}", k + 1) });
            if let Some(main) = roofs.first() {
                p.insert(PIECE_OF.into(), main.id.to_string());
            }
            let main = &decks[0];
            things.push(thing(rid.clone(), "roof", if k == 0 { "Roof diaphragm".into() } else { format!("Roof diaphragm {}", k + 1) }, &takeoff, [b[2] - b[0], b[3] - b[1], ROOF_DEPTH], Some(place(&main.id, "top", [b[0] - main.corner[0], b[1] - main.corner[1]], up, false)), p));
            roofs.push(Deck { id: rid, rects: d.rects.clone(), corner: d.corner, up });
        }
        brace(&mut things, prev, &roofs);
        notes.push(match roofs.len() {
            1 => "The top storey's shear walls brace a roof diaphragm the size of its floor (the roof's slope and overhangs are on the roof framing sheet).".into(),
            n => format!("The top storey's shear walls brace {n} roof diaphragms, one over each piece of its floor (the roof's slope and overhangs are on the roof framing sheet)."),
        });
    }

    // The proposed structure: footings and pads go under the lowest
    // storey; framing members are drawn on the sheets for now.
    let mut framing = 0;
    let mut framing_built = 0;
    let mut members_built = 0;
    // The framing an engineer's plan shows (ADR 0158) sits like the proposed
    // framing does, on the walls of the storey it is drawn over.
    let read: Vec<(&BuildView, BuildFind)> = views
        .iter()
        .filter(|v| !is_layout(&v.title))
        .flat_map(|v| v.finds.iter().filter(|f| f.kind.starts_with("member/") && !f.kind.starts_with("member/column")).map(move |f| (v, f)))
        .map(|(v, f)| {
            let mut f = f.clone();
            f.shape = combine::shifted(&f.shape, v.offset);
            f.props.push(("plan".into(), format!("walls:{}", v.title)));
            (v, f)
        })
        .collect();
    let proposed = views.iter().filter(|v| is_layout(&v.title)).flat_map(|v| v.finds.iter().map(move |f| (v, f)));
    for (v, f) in proposed.chain(read.iter().map(|(v, f)| (*v, f))) {
        {
            if f.kind == "support/footing" {
                let Some((low, loff)) = &lowest else {
                    notes.push(format!("{} is not built: footings hang under the lowest floor, so check that plan's outline first.", f.key));
                    continue;
                };
                let b = f.shape.bounds();
                let b = [b[0] - loff[0], b[1] - loff[1], b[2] - loff[0], b[3] - loff[1]];
                let spread = f.props.iter().any(|(k, v)| k == "form" && v == "spread");
                let depth = f.props.iter().find(|(k, _)| k == "depth_in").and_then(|(_, v)| v.parse::<f64>().ok()).map(|d| d / 12.0).unwrap_or(if spread { PAD_DEPTH } else { FOOTING_DEPTH });
                let id = id_for(f);
                made.push((f.id, id.clone()));
                things.push(thing(id, &f.kind, format!("Footing {}", f.key), low, [b[2] - b[0], b[3] - b[1], depth], Some(place(low, "bottom", [b[0], b[1]], depth, true)), read_props(f, v)));
            } else if (f.kind.contains("header") || f.kind.contains("lintel")) && f.host.is_some_and(|h| opening_at.contains_key(&h)) {
                // Over its opening, inside the wall, bearing past each side.
                let (wid, face, along, head, width, thk) = opening_at[&f.host.unwrap()].clone();
                let lintel = f.kind.contains("lintel");
                let num = |k: &str| f.props.iter().find(|(x, _)| x == k).and_then(|(_, v)| v.parse::<f64>().ok());
                let bearing = if lintel { LINTEL_BEARING } else { HEADER_BEARING };
                let want = if lintel { LINTEL_DEPTH } else { HEADER_DEPTH };
                // No deeper than the room over the head, where it was read.
                let depth = num("room_in").filter(|r| *r >= 4.0).map(|r| (r / 12.0).min(want)).unwrap_or(want);
                // A lintel is the concrete core of an ICF wall (2 1/2" of
                // foam each face); a header is the wall's full width.
                let core = if lintel && thk > 8.0 / 12.0 { thk - 5.0 / 12.0 } else { thk };
                let mut p = read_props(f, v);
                p.insert("depth.assumed".into(), "true".into());
                p.insert("depth_in".into(), format!("{:.2}", depth * 12.0));
                p.insert("bearing_in".into(), format!("{:.0}", bearing * 12.0));
                let id = id_for(f);
                made.push((f.id, id.clone()));
                things.push(thing(id, &f.kind, called(f), &wid, [width + 2.0 * bearing, depth, core], Some(place(&wid, face, [along - bearing, head + depth], -(thk - core) / 2.0, true)), p));
                framing_built += 1;
            } else if f.kind.starts_with("member/") || f.kind == "system/beam" {
                // Joists, trusses, rafters and beams sit on the walls that
                // carry them (ADR 0060): on top of that storey's walls.
                let plan = f.props.iter().rev().find(|(k, _)| k == "plan").map(|(_, v)| v.as_str()).unwrap_or("");
                let Some(st) = carrier(&built_storeys, plan) else {
                    framing += 1;
                    continue;
                };
                let (sid, soff) = (&st.floor, st.corner);
                let prop = |k: &str| f.props.iter().rev().find(|(x, _)| x == k).map(|(_, v)| v.clone());
                let depth = prop("depth_in").and_then(|v| v.parse::<f64>().ok()).map(|d| d / 12.0).unwrap_or(FLOOR_DEPTH);
                let rects: Vec<[f64; 4]> = match prop("pieces") {
                    Some(v) => v.split(';').filter_map(|p| {
                        let n: Vec<f64> = p.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                        (n.len() == 4).then(|| [n[0].min(n[2]), n[1].min(n[3]), n[0].max(n[2]), n[1].max(n[3])])
                    }).collect(),
                    None => vec![f.shape.bounds()],
                };
                let pitches: Vec<Option<f64>> = prop("pitches").map(|v| v.split(';').map(|x| x.trim().parse().ok()).collect()).unwrap_or_default();
                let many = rects.len() > 1;
                for (k, r) in rects.iter().enumerate() {
                    let mut p = read_props(f, v);
                    p.remove("pieces");
                    p.remove("pitches");
                    if let Some(Some(pt)) = pitches.get(k) {
                        p.insert("pitch".into(), format!("{pt}"));
                    }
                    let b = if matches!(f.shape, FindShape::Line { .. }) && !many {
                        // A beam: a line as wide as it is drawn.
                        let w = match &f.shape { FindShape::Line { width, .. } => width.max(0.25), _ => 0.25 };
                        let lb = f.shape.bounds();
                        if f.shape.runs_x().unwrap_or(true) { [lb[0], (lb[1] + lb[3] - w) / 2.0, lb[2], (lb[1] + lb[3] + w) / 2.0] } else { [(lb[0] + lb[2] - w) / 2.0, lb[1], (lb[0] + lb[2] + w) / 2.0, lb[3]] }
                    } else {
                        *r
                    };
                    // It sits on the walls under it, not on the storey's
                    // tallest: a bay where most of its bearing is, a beam on
                    // the lower of its ends' (ADR 0173).
                    let bay = matches!(f.shape, FindShape::Rect { .. });
                    let span_x = prop("span").filter(|_| bay).map(|v| v == "x");
                    let plates = plates_under(&st.tops, b, span_x);
                    let own_top = prop("bears_ft").and_then(|v| v.parse::<f64>().ok()).filter(|h| *h > 0.5);
                    let sh = own_top.or_else(|| if bay { usual(plates.iter().copied()) } else { plates.iter().map(|p| p.0).reduce(f64::min) }).unwrap_or(st.top);
                    if bay && own_top.is_none() {
                        let mut hs: BTreeMap<i64, f64> = BTreeMap::new();
                        for (h, l) in &plates {
                            *hs.entry((h * 12.0).round() as i64).or_default() += l;
                        }
                        let hs: Vec<String> = hs.into_iter().filter(|(_, l)| *l > 2.0).map(|(h, _)| crate::expr::ft_in(h as f64)).collect();
                        if hs.len() > 1 {
                            notes.push(format!("{} sits over plates at {}: it is drawn at {}. Split it at the step, or type its bearing height.", f.key, hs.join(" and "), crate::expr::ft_in(sh * 12.0)));
                        }
                    }
                    let b = [b[0] - soff[0], b[1] - soff[1], b[2] - soff[0], b[3] - soff[1]];
                    // A split bay's first piece keeps the find's thing; the
                    // rest are new things of their own.
                    let id = if k == 0 { id_for(f) } else { ThingId::new(format!("{}#{}", id_for(f).as_str(), k + 1)) };
                    if k == 0 {
                        made.push((f.id, id.clone()));
                    }
                    let name = if many { format!("{} {}{}", kind_word(&f.kind), f.key, (b'a' + k as u8) as char) } else { called(f) };
                    things.push(thing(id, &f.kind, name, sid, [b[2] - b[0], b[3] - b[1], depth], Some(place(sid, "top", [b[0], b[1]], sh, false)), p));
                    members_built += 1;
                }
            } else {
                framing += 1;
            }
        }
    }
    if framing_built > 0 {
        notes.push(format!("{framing_built} checked headers and lintels are built inside their walls, over their openings."));
    }
    if members_built > 0 {
        notes.push(format!("{members_built} checked joist, truss, rafter and beam bays are built on the walls that carry them; a split roof is one roof per piece, at its own pitch."));
    }
    if framing > 0 {
        notes.push(format!("{framing} checked framing finds have no storey to sit on (check the plan under them first); they are on the structural sheets."));
    }
    let flows = post_flows(views, &made);
    Built { things, made, flows, notes }
}

/// Each post stands on the pad its middle is over, in the set's frame, and
/// passes it its whole load (ADR 0164).
fn post_flows(views: &[BuildView], made: &[(NodeRef, ThingId)]) -> Vec<Flow> {
    let at = |post: bool| -> Vec<(ThingId, [f64; 4])> {
        views
            .iter()
            .flat_map(|v| v.finds.iter().map(move |f| (v, f)))
            .filter(|(_, f)| if post { f.kind.starts_with("member/column") } else { f.kind == "support/footing" && matches!(f.shape, FindShape::Rect { .. }) })
            .filter_map(|(v, f)| Some((made.iter().find(|m| m.0 == f.id)?.1.clone(), combine::shifted(&f.shape, v.offset).bounds())))
            .collect()
    };
    let pads = at(false);
    let mut out: Vec<Flow> = Vec::new();
    for (post, b) in at(true) {
        let (x, y) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
        let under = pads.iter().find(|(_, p)| p[0] <= x && x <= p[2] && p[1] <= y && y <= p[3]);
        if let Some((pad, _)) = under.filter(|_| !out.iter().any(|f| f.from.thing == post)) {
            out.push(Flow { quantity: Quantity::new("force"), from: Port::new(post, "base"), to: vec![Port::new(pad.clone(), "in")], share: Share::Each });
        }
    }
    out
}

/// The storey whose walls carry a proposal, by its `plan` (ADR 0060):
/// `roof` the top one, `walls:<title>` the one with that plan, and
/// `floor:<title>` the one under the storey with that plan.
fn carrier<'a>(st: &'a [Storey], plan: &str) -> Option<&'a Storey> {
    if plan == "roof" {
        return st.last();
    }
    let has = |t: &str| st.iter().position(|s| s.titles.iter().any(|x| x == t));
    if let Some(t) = plan.strip_prefix("walls:") {
        return has(t).and_then(|k| st.get(k));
    }
    plan.strip_prefix("floor:").and_then(has).and_then(|k| k.checked_sub(1)).and_then(|k| st.get(k))
}

/// Shear walls on one line (within 2 ft of each other, the usual
/// tolerance for a line of lateral resistance) take one grid label: lines
/// along x are lettered south to north, lines along y numbered west to
/// east. A wall split at a step in its plate is still on one line.
fn lines(things: &mut [Thing], walls: &mut [Shear]) {
    for runs_x in [true, false] {
        let mut ws: Vec<&mut Shear> = walls.iter_mut().filter(|w| w.runs_x == runs_x).collect();
        ws.sort_by(|a, b| a.at.total_cmp(&b.at));
        let mut line = 0usize;
        let mut last: Option<f64> = None;
        for w in ws {
            if last.is_some_and(|l| w.at - l > 2.0) {
                line += 1;
            }
            last = Some(w.at);
            w.line = if runs_x { grid_letter(line) } else { (line + 1).to_string() };
            if let Some(t) = things.get_mut(w.thing) {
                t.props.insert("line".into(), w.line.clone());
            }
        }
    }
}

/// Each wall braces the piece of `to` over it, at its line.
fn brace(things: &mut [Thing], walls: Vec<Shear>, to: &[Deck]) {
    for w in walls {
        let to = deck_under(to, w.bx).id.clone();
        if let Some(t) = things.get_mut(w.thing) {
            t.rels.push(Constraint { meaning: Meaning::Braces, own_face: String::new(), to, face: w.line, offset: Length::ZERO, locked: false, said: Default::default() });
        }
    }
}

/// A, B ... Z, AA, AB ...
fn grid_letter(i: usize) -> String {
    let a = (b'A' + (i % 26) as u8) as char;
    if i < 26 { a.to_string() } else { format!("{}{a}", grid_letter(i / 26 - 1)) }
}

fn kind_word(kind: &str) -> String {
    let w = kind.rsplit('/').next().unwrap_or(kind);
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// What a built member is called: its mark first, where it has one.
fn called(f: &BuildFind) -> String {
    match f.props.iter().rev().find(|(k, _)| k == "mark") {
        Some((_, m)) => format!("{} {m} ({})", kind_word(&f.kind), f.key),
        None => format!("{} {}", kind_word(&f.kind), f.key),
    }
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
        BuildFind { id: n(i), key: key.into(), kind: kind.into(), shape, host: host.map(n), props: vec![], made: None, roles: None }
    }

    fn line(a: [f64; 2], b: [f64; 2], w: f64) -> FindShape {
        FindShape::Line { a, b, width: w }
    }

    /// Values from the properties panel reach the things (ADR 0081): a
    /// typed plate height stands the wall that tall, a typed footing depth
    /// makes the footing that deep, and a deck is built with its values.
    #[test]
    fn typed_values_set_heights_and_a_deck_is_built() {
        let mut wall = f(2, "W1", "wall", line([0.0, 0.25], [30.0, 0.25], 0.5), None);
        // Read first, typed after: the typed one wins.
        wall.props = vec![("plate_ft".into(), "9".into()), ("plate_ft".into(), "10.5".into())];
        let plain = f(3, "W2", "wall", line([29.75, 0.0], [29.75, 20.0], 0.5), None);
        let mut ftg = f(4, "F1", "support/footing", line([0.0, 0.25], [30.0, 0.25], 2.0), None);
        ftg.props = vec![("depth_in".into(), "12".into())];
        let mut deck = f(5, "K1", "floor/deck", FindShape::Rect { x0: 30.0, y0: 0.0, x1: 40.0, y1: 12.0 }, None);
        deck.props = vec![("elev_ft".into(), "99.5".into())];
        let v = BuildView {
            title: "MAIN FLOOR PLAN".into(),
            sheet: "A-1".into(),
            size: [40.0, 20.0],
            finds: vec![f(1, "D", "floor", FindShape::Rect { x0: 0.0, y0: 0.0, x1: 30.0, y1: 20.0 }, None), wall, plain, ftg, deck],
            offset: [0.0, 0.0],
        };
        let built = build("Set", ThingId::new("new:takeoff"), &ThingId::new("root"), &[v], &Default::default());
        assert!(built.notes.is_empty(), "{:?}", built.notes);
        let by = |key: &str| built.things.iter().find(|t| t.props.get("scan.key").map(String::as_str) == Some(key)).unwrap();
        let h = |key: &str| by(key).body.sizes()[2].quanta() as f64 / ses_units::length::Q_PER_FT as f64;
        assert!((h("W1") - 10.5).abs() < 0.01, "{}", h("W1"));
        assert!(!by("W1").props.contains_key("height.assumed"));
        assert!((h("W2") - WALL_HEIGHT).abs() < 0.01);
        assert!(by("W2").props.contains_key("height.assumed"));
        assert!((h("F1") - 1.0).abs() < 0.01, "{}", h("F1"));
        assert!(!by("F1").props.contains_key("depth.assumed"));
        let k = by("K1");
        assert_eq!(k.kind.as_str(), "floor/deck");
        assert_eq!(k.props.get("elev_ft").map(String::as_str), Some("99.5"));
        assert!(k.props.contains_key("depth.assumed"));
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
            offset: [0.0, 0.0],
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
            offset: [0.0, 0.0],
        };
        let root = ThingId::new("root");
        let built = build("Rickert set", ThingId::new("new:takeoff"), &root, &[main, basement], &Default::default());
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

    fn top_of(built: &Built, key: &str) -> (f64, f64) {
        over(built, "D", key)
    }

    fn over(built: &Built, main: &str, key: &str) -> (f64, f64) {
        // Bottom over the main floor's top, and the top, following places.
        let t = built.things.iter().find(|t| t.props.get("scan.key").map(String::as_str) == Some(key)).unwrap_or_else(|| panic!("{key}"));
        let main = built.things.iter().find(|t| t.props.get("scan.key").map(String::as_str) == Some(main)).unwrap();
        let mut z = 0.0;
        let mut at = t;
        while at.id != main.id {
            let p = at.place.as_ref().unwrap();
            let on = built.things.iter().find(|x| x.id == p.on).unwrap();
            z += p.gap.to_ft_f64() + if on.id == main.id { 0.0 } else { on.body.sizes()[2].to_ft_f64() };
            at = on;
        }
        (z, z + t.body.sizes()[2].to_ft_f64())
    }

    /// ADR 0173, as on a real framing plan: the family room's plates step up
    /// from 9 to 14 ft in the same wall lines, and its floor steps down 1 ft.
    /// Each truss bay sits on the plates under it, the pieces stay on one
    /// shear line, and the roof diaphragm is in two like the floor.
    #[test]
    fn plates_and_floors_step_and_what_is_on_them_follows() {
        let rect = |r: [f64; 4]| FindShape::Rect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] };
        let set = |mut f: BuildFind, props: &[(&str, &str)]| {
            f.props = props.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
            f.roles = is_wall(&f.kind).then_some(Roles { bearing: true, shear: true });
            f
        };
        let bay = [("span", "y"), ("spacing_in", "24"), ("depth_in", "3.5"), ("what", "truss")];
        let v = BuildView {
            title: "MAIN FLOOR PLAN".into(),
            sheet: "A-1".into(),
            size: [50.0, 20.0],
            finds: vec![
                set(f(1, "D", "floor", rect([0.0, 0.0, 30.0, 20.0]), None), &[("split", "true")]),
                set(f(2, "DN1", "floor", rect([30.0, 0.0, 50.0, 20.0]), None), &[("split", "54.1"), ("elev_ft", "99")]),
                set(f(3, "W1", "wall", line([0.0, 0.25], [30.0, 0.25], 0.5), None), &[("split", "true")]),
                set(f(4, "W1b", "wall", line([30.0, 0.25], [50.0, 0.25], 0.5), None), &[("split", "54.3"), ("plate_ft", "14")]),
                set(f(5, "W2", "wall", line([0.0, 19.75], [30.0, 19.75], 0.5), None), &[("split", "true")]),
                set(f(6, "W2b", "wall", line([30.0, 19.75], [50.0, 19.75], 0.5), None), &[("split", "54.5"), ("plate_ft", "14")]),
                set(f(7, "T1", "member/truss", rect([0.0, 0.0, 30.0, 20.0]), None), &bay),
                set(f(8, "T2", "member/truss", rect([30.5, 0.0, 50.0, 20.0]), None), &bay),
                set(f(9, "T3", "member/truss", rect([10.0, 0.0, 50.0, 20.0]), None), &bay),
                set(f(10, "P1", "member/column/post", rect([40.0, 10.0, 40.5, 10.5]), None), &[]),
            ],
            offset: [3.0, 2.0],
        };
        // A second sheet draws the same floor whole, and the wall unsplit.
        let again = BuildView { title: "ROOF FRAMING".into(), sheet: "S-2".into(), size: [50.0, 20.0], finds: vec![], offset: [3.0, 2.0] };
        let mut both = v.clone();
        both.finds.insert(0, f(20, "W9", "wall", line([0.0, 0.25], [50.0, 0.25], 0.5), None));
        both.finds.push(f(21, "D2", "floor", rect([0.0, 0.0, 50.0, 20.0]), None));
        // Typed on the piece that comes first (a garage slab): the rest of
        // the floor stays where it was and the slab goes down.
        let mut slab = v.clone();
        slab.finds[0].props.push(("elev_ft".into(), "99.5".into()));
        slab.finds[1].props.retain(|(k, _)| k != "elev_ft");
        slab.finds.push(set(f(32, "W3", "wall", line([0.0, 0.25], [0.0, 40.0], 0.5), None), &[]));
        slab.finds.push(set(f(33, "W4", "wall", line([30.0, 0.5], [30.0, 19.5], 0.5), None), &[]));
        slab.finds.push(set(f(31, "DN2", "floor", rect([0.0, 20.0, 50.0, 60.0]), None), &[("split", "54.1")]));
        let built = build("Set", ThingId::new("new:takeoff"), &ThingId::new("root"), &[slab], &Default::default());
        assert_eq!(["D", "DN1"].map(|k| over(&built, "DN2", k).1), [-0.5, 0.0]);
        assert_eq!(["W1", "W1b"].map(|k| over(&built, "DN2", k).0), [-0.5, 0.0], "its walls go down with it");
        assert_eq!(built.notes.iter().filter(|n| n.contains("two floor heights")).map(|n| n.split(' ').next().unwrap()).collect::<Vec<_>>(), ["W3"], "not W4, which runs along the step");
        // A roof drawn over the low part only: every wall keeps its line, and
        // SES says which have nothing over them.
        let mut part = v.clone();
        part.finds.push(f(30, "RDN1", "roof", rect([0.0, 0.0, 30.0, 20.0]), None));
        let built = build("Set", ThingId::new("new:takeoff"), &ThingId::new("root"), &[part], &Default::default());
        let wall = |key: &str| built.things.iter().find(|t| t.props.get("scan.key").map(String::as_str) == Some(key)).unwrap();
        assert_eq!(["W1", "W1b", "W2", "W2b"].map(|k| wall(k).props.get("line").unwrap().as_str()), ["A", "A", "B", "B"]);
        assert_eq!(["W1", "W1b"].map(|k| wall(k).rels.len()), [1, 0]);
        assert!(built.notes.iter().any(|n| n.starts_with("No roof is drawn over W1b, W2b")), "{:?}", built.notes);
        for v in [v, both] {
            let built = build("Set", ThingId::new("new:takeoff"), &ThingId::new("root"), &[v, again.clone()], &Default::default());
            let thing = |key: &str| built.things.iter().find(|t| t.props.get("scan.key").map(String::as_str) == Some(key)).unwrap();
            let near = |a: (f64, f64), b: (f64, f64)| assert!((a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01, "{a:?} {b:?}");
            near(top_of(&built, "DN1"), (-2.0, -1.0));
            near(top_of(&built, "W1"), (0.0, 9.0));
            near(top_of(&built, "W1b"), (-1.0, 13.0));
            assert_eq!(thing("W1b").parent.as_ref(), Some(&thing("DN1").id));
            assert_eq!(thing("DN1").props.get(PIECE_OF), Some(&thing("D").id.to_string()));
            assert_eq!((thing("W1").props.get("line"), thing("W1b").props.get("line")), (Some(&"A".to_string()), Some(&"A".to_string())), "one shear line");
            assert_eq!(thing("W1b").place.as_ref().unwrap().at[0], Length::ZERO, "at its own piece's corner");
            near((top_of(&built, "T1").0, 0.0), (9.0, 0.0));
            near((top_of(&built, "T2").0, 0.0), (13.0, 0.0));
            assert!(built.notes.iter().any(|n| n.starts_with("T3 sits over plates at") && n.contains("Split it at the step")), "{:?}", built.notes);
            assert!(!built.notes.iter().any(|n| n.starts_with("T1") || n.starts_with("T2")), "{:?}", built.notes);
            near(top_of(&built, "P1"), (-1.0, 9.0));
            assert_eq!(built.things.iter().filter(|t| t.kind.as_str() == "wall").count(), 4);
            assert_eq!(built.things.iter().filter(|t| t.kind.as_str() == "floor").count(), 2);
            let roofs: Vec<&Thing> = built.things.iter().filter(|t| t.kind.as_str() == "roof").collect();
            assert_eq!(roofs.iter().map(|r| r.place.as_ref().unwrap().gap.to_ft_f64()).collect::<Vec<_>>(), [9.0, 13.0]);
            assert_eq!(thing("W1b").rels[0].to, roofs[1].id);
            assert_eq!(thing("W1").rels[0].to, roofs[0].id);
            assert!(built.notes.iter().any(|n| n.contains("main floor at 100")), "{:?}", built.notes);
        }
    }

    /// ADR 0164: the framing plan's posts stand on the foundation plan's
    /// pads, wherever each plan's own corner is.
    #[test]
    fn a_post_passes_its_load_to_the_pad_under_it() {
        let square = |x: f64, y: f64, half: f64| FindShape::Rect { x0: x - half, y0: y - half, x1: x + half, y1: y + half };
        let ground = BuildView {
            title: "FOUNDATION PLAN".into(),
            sheet: "S-1".into(),
            size: [30.0, 20.0],
            finds: vec![
                f(1, "D", "foundation", FindShape::Rect { x0: 0.0, y0: 0.0, x1: 30.0, y1: 20.0 }, None),
                f(2, "P1", "support/footing", square(5.0, 5.0, 1.0), None),
                f(3, "P2", "support/footing", square(20.0, 5.0, 1.0), None),
            ],
            offset: [0.0, 0.0],
        };
        let main = BuildView {
            title: "MAIN FLOOR PLAN".into(),
            sheet: "S-2".into(),
            size: [30.0, 20.0],
            finds: vec![
                f(10, "D", "floor", FindShape::Rect { x0: 0.0, y0: 0.0, x1: 28.0, y1: 20.0 }, None),
                f(11, "C1", "member/column/post", square(3.2, 5.0, 0.23), None),
                f(12, "C2", "member/column/post", square(10.0, 5.0, 0.23), None),
            ],
            offset: [2.0, 0.0],
        };
        let built = build("Set", ThingId::new("new:takeoff"), &ThingId::new("root"), &[ground, main], &Default::default());
        let id = |key: &str| built.things.iter().find(|t| t.props.get("scan.key").map(String::as_str) == Some(key)).unwrap().id.clone();
        assert_eq!(built.flows.len(), 1, "the other post stands on no pad: {:?}", built.flows);
        let flow = &built.flows[0];
        assert_eq!((flow.quantity.as_str(), &flow.from.thing, &flow.to[0].thing), ("force", &id("C1"), &id("P1")));
    }

    #[test]
    // The second floor framing plan draws the main floor's walls (ADR 0065).
    fn a_wall_drawn_on_two_sheets_is_built_once() {
        let a = BuildView { title: "MAIN FLOOR PLAN".into(), sheet: "A-1".into(), size: [10.0, 10.0], finds: vec![f(1, "W1", "wall", line([0.0, 0.25], [10.0, 0.25], 0.5), None)], offset: [0.0, 0.0] };
        let b = BuildView { title: "SECOND FLOOR FRAMING PLAN".into(), sheet: "S-2".into(), size: [10.0, 10.0], finds: vec![f(2, "W4", "wall", line([0.02, 0.27], [10.0, 0.27], 0.5), None)], offset: [0.0, 0.0] };
        let built = build("x", ThingId::new("t"), &ThingId::new("r"), &[a, b], &Default::default());
        assert_eq!(built.things.iter().filter(|t| t.kind.as_str() == "wall").count(), 1);
        let walls: Vec<&ThingId> = built.made.iter().filter(|(f, _)| *f == n(1) || *f == n(2)).map(|(_, t)| t).collect();
        assert_eq!(walls.len(), 2, "{:?}", built.made);
        assert_eq!(walls[0], walls[1]);
    }

    /// ADR 0065: checked joist and rafter bays are built on the walls that
    /// carry them, and a rafter bay split in two is two roofs, each at its
    /// own pitch; the drafting window draws each bay member by member,
    /// the rafters tilted up to the ridge.
    #[test]
    fn framing_bays_are_built_and_a_split_roof_is_two_roofs() {
        let rect = |r: [f64; 4]| FindShape::Rect { x0: r[0], y0: r[1], x1: r[2], y1: r[3] };
        let main = BuildView { title: "MAIN FLOOR PLAN".into(), sheet: "A-1".into(), size: [30.0, 20.0], finds: vec![f(1, "D1", "floor", rect([0.0, 0.0, 30.0, 20.0]), None), f(2, "W1", "wall", line([0.0, 0.25], [30.0, 0.25], 0.5), None)], offset: [0.0, 0.0] };
        let second = BuildView { title: "SECOND FLOOR PLAN".into(), sheet: "A-2".into(), size: [30.0, 20.0], finds: vec![f(3, "D2", "floor", rect([0.0, 0.0, 30.0, 20.0]), None), f(4, "W2", "wall", line([0.0, 0.25], [30.0, 0.25], 0.5), None)], offset: [0.0, 0.0] };
        let mut joists = f(5, "J1.1", "member/truss", rect([0.0, 0.0, 30.0, 20.0]), None);
        joists.props = vec![("plan".into(), "floor:SECOND FLOOR PLAN".into()), ("span".into(), "y".into()), ("spacing_in".into(), "19.2".into()), ("depth_in".into(), "18".into())];
        let mut rafters = f(6, "R1", "member/beam/rafter", rect([0.0, -1.5, 30.0, 10.0]), None);
        rafters.props = vec![
            ("plan".into(), "roof".into()),
            ("span".into(), "y".into()),
            ("spacing_in".into(), "24".into()),
            ("depth_in".into(), "11.875".into()),
            ("pitch".into(), "10".into()),
            ("rise".into(), "+".into()),
            ("pieces".into(), "0 -1.5 12 10; 12 -1.5 30 10".into()),
            ("pitches".into(), "6;10".into()),
        ];
        let layout = BuildView { title: LAYOUT_TITLE.into(), sheet: "Proposed".into(), size: [30.0, 20.0], finds: vec![joists, rafters], offset: [0.0, 0.0] };
        let built = build("x", ThingId::new("t"), &ThingId::new("r"), &[main, second, layout], &Default::default());
        let of = |k: &str| built.things.iter().filter(|t| t.kind.as_str() == k).collect::<Vec<_>>();
        let trusses = of("member/truss");
        assert_eq!(trusses.len(), 1);
        let floors = of("floor");
        assert_eq!(trusses[0].parent.as_ref(), Some(&floors[0].id), "the floor trusses sit on the main floor's walls");
        let roofs = of("member/beam/rafter");
        assert_eq!(roofs.len(), 2, "a split rafter bay is two roofs");
        assert_eq!(roofs[0].props.get("pitch").map(String::as_str), Some("6"));
        assert_eq!(roofs[1].props.get("pitch").map(String::as_str), Some("10"));
        assert!(roofs.iter().all(|r| r.parent.as_ref() == Some(&floors[1].id)), "the roof sits on the top storey's walls");
        assert!(!built.notes.iter().any(|n| n.contains("comes next")), "{:?}", built.notes);
        // The drafting window: one piece per member, rafters tilted.
        let mut model = ses_system::Model::default();
        let mut top = Thing::new("r", "project", Level::System);
        top.body = ses_system::Body::new_box(Length::ZERO, Length::ZERO, Length::ZERO);
        model.things.push(top);
        model.things.extend(built.things.iter().cloned());
        let scene = crate::scene::from_things("x", &model, &ThingId::new("r"), &ses_system::builtin().unwrap());
        let node = |name: &str| scene.nodes.iter().find(|n| n.label == name).unwrap_or_else(|| panic!("{name}: {:?}", scene.nodes.iter().map(|n| &n.label).collect::<Vec<_>>()));
        assert_eq!(node("Truss J1.1").pieces.len(), 20, "30 ft at 19.2 in: 19 spaces and the last on the edge");
        let r1a = node("Rafter R1a");
        assert_eq!(r1a.pieces.len(), 7);
        assert!(r1a.pieces.iter().all(|p| p.at.rot != glam::DQuat::IDENTITY), "rafters climb to the ridge");
    }

    #[test]
    fn a_rebuild_keeps_each_things_id() {
        let mut w = f(1, "W1", "wall", line([0.0, 0.25], [10.0, 0.25], 0.5), None);
        w.made = Some(ThingId::new("44.abc"));
        let v = BuildView { title: "MAIN FLOOR PLAN".into(), sheet: "A-1".into(), size: [10.0, 10.0], finds: vec![w], offset: [0.0, 0.0] };
        let built = build("x", ThingId::new("t"), &ThingId::new("r"), &[v], &Default::default());
        assert!(built.things.iter().any(|t| t.id.as_str() == "44.abc"));
    }

    /// ADR 0052: storeys stack at the set's levels, and a plan drawn apart
    /// on its sheet is placed by its offset.
    #[test]
    fn storeys_stand_at_the_read_levels() {
        let main = BuildView {
            title: "MAIN FLOOR PLAN".into(),
            sheet: "A1".into(),
            size: [30.0, 20.0],
            finds: vec![f(1, "D", "floor", FindShape::Rect { x0: 0.0, y0: 0.0, x1: 30.0, y1: 20.0 }, None), f(2, "W1", "wall", line([0.0, 0.5], [30.0, 0.5], 1.0), None)],
            offset: [0.0, 0.0],
        };
        let second = BuildView {
            title: "SECOND FLOOR PLAN".into(),
            sheet: "A2".into(),
            size: [30.0, 20.0],
            finds: vec![f(3, "D", "floor", FindShape::Rect { x0: 0.0, y0: 0.0, x1: 30.0, y1: 20.0 }, None), f(4, "W1", "wall", line([0.0, 0.5], [30.0, 0.5], 1.0), None)],
            offset: [-4.5, 0.0],
        };
        let h = frame::Heights { footing_top: Some(98.0), floors: vec![100.0, 111.0], wall_top: Some(116.0), ridge_beam_bottom: None, pitch: Some(10.0) };
        let built = build("x", ThingId::new("t"), &ThingId::new("r"), &[main, second], &h);
        let by = |key: &str, kind: &str| built.things.iter().find(|t| t.props.get("scan.key").map(String::as_str) == Some(key) && t.kind.as_str() == kind).unwrap().clone();
        let upper = built.things.iter().find(|t| t.name.starts_with("Second")).unwrap();
        let pl = upper.place.as_ref().unwrap();
        assert!((pl.gap.to_ft_f64() - 10.0).abs() < 1e-6, "111 - 1 ft floor - 100");
        assert!((pl.at[0].to_ft_f64() + 4.5).abs() < 1e-6);
        assert!(!upper.props.contains_key("height.assumed"));
        let main_wall = by("W1", "wall");
        assert!((main_wall.body.sizes()[2].to_ft_f64() - 10.0).abs() < 1e-6, "{:?}", main_wall.body);
        let top_wall = built.things.iter().filter(|t| t.kind.as_str() == "wall").last().unwrap();
        assert!((top_wall.body.sizes()[2].to_ft_f64() - 5.0).abs() < 1e-6, "116 - 111");
    }
}
