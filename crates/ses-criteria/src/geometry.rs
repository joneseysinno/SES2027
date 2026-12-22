//! A projection of the roof systems for the load sheets.
//!
//! A block is a rectangle in plan with an eave height and a roof form,
//! made from the roof systems (`Structure::blocks`). Roof snow, wind, and
//! seismic read this projection so they share one picture. They do not
//! declare a wall, a roof, or an opening of their own. Where two blocks
//! touch at different heights there is a [`Step`]: the server stores it as
//! a `part.adjoins` hyperedge, and it is what produces drifts and sliding
//! snow. Nobody enters a drift by hand.
//!
//! Plan axes: x east, y north, feet. Drawings are [`ses_calc::sketch`]
//! data, computed from the same blocks the sheets read, so a picture can
//! never disagree with the numbers.

use serde::{Deserialize, Serialize};
use ses_calc::sketch::{Fill, Item, Sketch, Stroke, View};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoofForm {
    #[default]
    Flat,
    Gable,
    Hip,
    /// Single slope rising toward +x (ridge along y) or +y (ridge along x);
    /// toward -x or -y when the block is `reversed`.
    Mono,
}

impl RoofForm {
    pub const ALL: [RoofForm; 4] = [RoofForm::Flat, RoofForm::Gable, RoofForm::Hip, RoofForm::Mono];

    pub fn id(self) -> &'static str {
        match self {
            Self::Flat => "flat",
            Self::Gable => "gable",
            Self::Hip => "hip",
            Self::Mono => "mono",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "gable" => Self::Gable,
            "hip" => Self::Hip,
            "mono" => Self::Mono,
            _ => Self::Flat,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat",
            Self::Gable => "Gable",
            Self::Hip => "Hip",
            Self::Mono => "Mono-slope",
        }
    }
}

/// Plan axis a ridge runs along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    #[default]
    X,
    Y,
}

impl Axis {
    /// The other plan axis.
    pub fn other(self) -> Axis {
        match self {
            Self::X => Self::Y,
            Self::Y => Self::X,
        }
    }
}

/// Plan side of a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    North,
    South,
    East,
    West,
}

impl Side {
    pub fn label(self) -> &'static str {
        match self {
            Self::North => "north",
            Self::South => "south",
            Self::East => "east",
            Self::West => "west",
        }
    }

    /// The side's normal: north and south face along y.
    pub fn axis(self) -> Axis {
        match self {
            Self::North | Self::South => Axis::Y,
            Self::East | Self::West => Axis::X,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    /// Stable id (`b1`); values and steps are keyed by it.
    pub id: String,
    pub name: String,
    /// South-west corner, ft.
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    /// Plan size along x (east-west), ft.
    pub length: f64,
    /// Plan size along y (north-south), ft.
    pub width: f64,
    /// Eave height above grade, ft.
    pub eave_ft: f64,
    #[serde(default)]
    pub roof: RoofForm,
    /// Roof pitch, rise in 12.
    #[serde(default)]
    pub pitch: f64,
    #[serde(default)]
    pub ridge: Axis,
    #[serde(default)]
    pub parapet_ft: f64,
    #[serde(default = "one")]
    pub stories: u32,
    /// The building surface (criteria `surfaces`) this roof carries.
    #[serde(default)]
    pub roof_surface: Option<String>,
    /// A mono roof that rises toward -x or -y (a porch on the north or
    /// east side of its house).
    #[serde(default, skip_serializing_if = "is_false")]
    pub reversed: bool,
    /// Roof overhang beyond the walls on each side, horizontal, ft.
    #[serde(default, skip_serializing_if = "crate::parts::Overhangs::is_zero")]
    pub overhang: crate::parts::Overhangs,
    /// An attached (porch) roof: no walls of its own; its high edge is on
    /// the wall of its house.
    #[serde(default, skip_serializing_if = "is_false")]
    pub porch: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn one() -> u32 {
    1
}

impl Block {
    pub fn new(id: &str, name: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            x: 0.0,
            y: 0.0,
            length: 40.0,
            width: 30.0,
            eave_ft: 10.0,
            roof: RoofForm::Gable,
            pitch: 6.0,
            ridge: Axis::X,
            parapet_ft: 0.0,
            stories: 1,
            roof_surface: Some("roof".into()),
            reversed: false,
            overhang: Default::default(),
            porch: false,
        }
    }

    /// True when `side` is an eave (snow and water leave the roof over it):
    /// across the ridge of a gable, every side of a hip, the low side of a
    /// mono, any side of a flat roof.
    pub fn is_eave(&self, side: Side) -> bool {
        match self.roof {
            RoofForm::Flat | RoofForm::Hip => true,
            RoofForm::Gable => side.axis() != self.ridge,
            RoofForm::Mono => side != self.mono_high_side() && side.axis() != self.ridge,
        }
    }

    /// The largest overhang on an eave side, ft.
    pub fn eave_overhang(&self) -> f64 {
        [Side::North, Side::South, Side::East, Side::West]
            .into_iter()
            .filter(|s| self.is_eave(*s))
            .map(|s| self.overhang.get(s))
            .fold(0.0, f64::max)
    }

    /// The high edge of a mono roof.
    pub fn mono_high_side(&self) -> Side {
        match (self.ridge, self.reversed) {
            (Axis::Y, false) => Side::East,
            (Axis::Y, true) => Side::West,
            (Axis::X, false) => Side::North,
            (Axis::X, true) => Side::South,
        }
    }

    pub(crate) fn x1(&self) -> f64 {
        self.x + self.length
    }

    pub(crate) fn y1(&self) -> f64 {
        self.y + self.width
    }

    /// Horizontal run from eave to ridge (half the span across the ridge
    /// for gable and hip, the whole span for mono).
    pub fn run_ft(&self) -> f64 {
        let across = match self.ridge {
            Axis::X => self.width,
            Axis::Y => self.length,
        };
        match self.roof {
            RoofForm::Flat => 0.0,
            RoofForm::Gable | RoofForm::Hip => across / 2.0,
            RoofForm::Mono => across,
        }
    }

    /// Rise from eave to ridge, ft.
    pub fn rise_ft(&self) -> f64 {
        if self.roof == RoofForm::Flat {
            0.0
        } else {
            self.pitch.max(0.0) / 12.0 * self.run_ft()
        }
    }

    pub fn ridge_ft(&self) -> f64 {
        self.eave_ft + self.rise_ft()
    }

    /// Mean roof height h (eave plus half the rise), ft.
    pub fn mean_roof_ft(&self) -> f64 {
        self.eave_ft + self.rise_ft() / 2.0
    }

    /// Roof slope in degrees.
    pub fn slope_deg(&self) -> f64 {
        if self.roof == RoofForm::Flat {
            0.0
        } else {
            (self.pitch.max(0.0) / 12.0).atan().to_degrees()
        }
    }

    /// Size of the block perpendicular to `side`'s edge, ft (an upwind
    /// fetch across the block for wind blowing toward that side).
    fn depth_toward(&self, side: Side) -> f64 {
        match side.axis() {
            Axis::Y => self.width,
            Axis::X => self.length,
        }
    }

    /// Height of the roof edge on `side` (the top of the wall the lower
    /// roof sees), ft: the eave on an eave side, the ridge on a gable end
    /// (conservative for a step), plus any parapet.
    fn edge_height(&self, side: Side) -> f64 {
        // `side.axis()` is the side's normal: a gable end faces along the
        // ridge.
        let gable_end = matches!(self.roof, RoofForm::Gable)
            && side.axis() == self.ridge;
        let high_mono_side = self.roof == RoofForm::Mono && side == self.mono_high_side();
        let roof = if gable_end || high_mono_side { self.ridge_ft() } else { self.eave_ft };
        roof + self.parapet_ft.max(0.0)
    }
}

/// The building: its parts and relationships (the source, ADR 0013) and
/// the blocks the load sheets read, one per roof, made from the parts.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BuildingGeometry {
    #[serde(default)]
    pub blocks: Vec<Block>,
    #[serde(default, skip_serializing_if = "crate::parts::Structure::is_empty")]
    pub parts: crate::parts::Structure,
}

impl BuildingGeometry {
    /// The building made from `parts`, with its blocks.
    pub fn from_parts(parts: crate::parts::Structure) -> Self {
        let (blocks, _) = parts.blocks();
        Self { blocks, parts }
    }

    /// True when the parts are exactly what the blocks make (no attached
    /// roof, overhang or heel), so the blocks can be edited without losing
    /// anything.
    pub fn block_editable(&self) -> bool {
        self.parts.is_empty() || crate::parts::Structure::from_blocks(&self.parts.blocks().0) == self.parts
    }

    /// Make parts and blocks agree when either may have been edited (a
    /// save). A building that blocks describe fully follows its blocks, so
    /// a client that edits only blocks still works; any other building
    /// follows its parts.
    pub fn sync(&mut self) {
        if self.block_editable() {
            self.blocks_edited();
        } else {
            self.parts_edited();
        }
    }

    /// The parts were edited: remake the blocks from them.
    pub fn parts_edited(&mut self) {
        self.blocks = self.parts.blocks().0;
    }

    /// The block list was edited directly (the block editor): rebuild the
    /// parts from it.
    pub fn blocks_edited(&mut self) {
        self.parts = crate::parts::Structure::from_blocks(&self.blocks);
    }
}

/// Where a taller block meets a lower roof.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// `b1-b2`: stable for the pair.
    pub id: String,
    pub upper: String,
    pub lower: String,
    /// Side of the upper block the lower roof is on.
    pub side: Side,
    /// Shared edge length, ft.
    pub length: f64,
    /// Along-edge start and end of the shared part (x for north/south
    /// edges, y for east/west), ft.
    pub from: f64,
    pub to: f64,
    /// Height of the upper wall above the lower roof's edge, ft.
    pub height: f64,
    /// Upper roof length upwind of the step (leeward drift), ft.
    pub lu_upper: f64,
    /// Lower roof length upwind of the step (windward drift), ft.
    pub lu_lower: f64,
}

const TOL: f64 = 0.01;

/// Every step in the building: pairs of blocks that share an edge, the
/// taller one being the upper. Blocks that only touch at a corner, or that
/// overlap, give no step.
pub fn steps(g: &BuildingGeometry) -> Vec<Step> {
    let mut out = Vec::new();
    for (i, a) in g.blocks.iter().enumerate() {
        for b in g.blocks.iter().skip(i + 1) {
            let Some((side_of_a, from, to)) = shared_edge(a, b) else {
                continue;
            };
            let opposite = match side_of_a {
                Side::North => Side::South,
                Side::South => Side::North,
                Side::East => Side::West,
                Side::West => Side::East,
            };
            // Compare the lower block's roof edge with the upper's wall top.
            let (upper, lower, side) = if a.edge_height(side_of_a) >= b.edge_height(opposite) {
                (a, b, side_of_a)
            } else {
                (b, a, opposite)
            };
            let lower_side = match side {
                Side::North => Side::South,
                Side::South => Side::North,
                Side::East => Side::West,
                Side::West => Side::East,
            };
            let height = upper.edge_height(side) - lower.edge_height(lower_side);
            if height <= TOL {
                continue;
            }
            out.push(Step {
                id: format!("{}-{}", upper.id, lower.id),
                upper: upper.id.clone(),
                lower: lower.id.clone(),
                side,
                length: to - from,
                from,
                to,
                height,
                lu_upper: upper.depth_toward(side),
                lu_lower: lower.depth_toward(side),
            });
        }
    }
    out
}

/// The side of `a` that `b` sits against and the shared span, if any.
pub(crate) fn shared_edge(a: &Block, b: &Block) -> Option<(Side, f64, f64)> {
    let span = |a0: f64, a1: f64, b0: f64, b1: f64| {
        let (from, to) = (a0.max(b0), a1.min(b1));
        (to - from > TOL).then_some((from, to))
    };
    if (a.x1() - b.x).abs() < TOL {
        return span(a.y, a.y1(), b.y, b.y1()).map(|(f, t)| (Side::East, f, t));
    }
    if (b.x1() - a.x).abs() < TOL {
        return span(a.y, a.y1(), b.y, b.y1()).map(|(f, t)| (Side::West, f, t));
    }
    if (a.y1() - b.y).abs() < TOL {
        return span(a.x, a.x1(), b.x, b.x1()).map(|(f, t)| (Side::North, f, t));
    }
    if (b.y1() - a.y).abs() < TOL {
        return span(a.x, a.x1(), b.x, b.x1()).map(|(f, t)| (Side::South, f, t));
    }
    None
}

/// Problems that make the geometry unusable for loads (shown on the sheet).
pub fn problems(g: &BuildingGeometry) -> Vec<String> {
    let mut out = if g.parts.is_empty() { Vec::new() } else { g.parts.resolve().flags };
    let mut ids = std::collections::HashSet::new();
    for b in &g.blocks {
        if !ids.insert(b.id.as_str()) {
            out.push(format!("Block id {} is used twice.", b.id));
        }
        for (label, v) in [("length", b.length), ("width", b.width), ("eave height", b.eave_ft)] {
            if !(v.is_finite() && v > 0.0) {
                out.push(format!("{}: {label} must be greater than zero.", b.name));
            }
        }
        if b.roof != RoofForm::Flat && !(b.pitch.is_finite() && b.pitch > 0.0) {
            out.push(format!("{}: a sloped roof needs a pitch.", b.name));
        }
    }
    for (i, a) in g.blocks.iter().enumerate() {
        for b in g.blocks.iter().skip(i + 1) {
            let ox = a.x1().min(b.x1()) - a.x.max(b.x);
            let oy = a.y1().min(b.y1()) - a.y.max(b.y);
            if ox > TOL && oy > TOL {
                out.push(format!("{} and {} overlap in plan.", a.name, b.name));
            }
        }
    }
    out
}

/// The input path a drawing item shows (`/building/blocks/0/length`).
fn path(i: usize, field: &str) -> Option<String> {
    Some(format!("/building/blocks/{i}/{field}"))
}

/// Plan view: blocks, names, sizes, and a heavy line at each step.
pub fn plan_view(g: &BuildingGeometry) -> View {
    let mut items = Vec::new();
    for (i, b) in g.blocks.iter().enumerate() {
        let pts = vec![[b.x, b.y], [b.x1(), b.y], [b.x1(), b.y1()], [b.x, b.y1()]];
        items.push(Item::Region { id: format!("block-{}", b.id), points: pts, fill: Fill::Structure });
        if !b.overhang.is_zero() {
            // Roof edge past the walls, dashed.
            let o = &b.overhang;
            let (x0, y0, x1, y1) = (b.x - o.west, b.y - o.south, b.x1() + o.east, b.y1() + o.north);
            for (a, c) in [([x0, y0], [x1, y0]), ([x1, y0], [x1, y1]), ([x1, y1], [x0, y1]), ([x0, y1], [x0, y0])] {
                items.push(Item::Line { a, b: c, stroke: Stroke::Hidden });
            }
        }
        if b.roof != RoofForm::Flat {
            let (a, c) = match (b.roof, b.ridge) {
                (RoofForm::Mono, _) => (None, None),
                (_, Axis::X) => (Some([b.x, b.y + b.width / 2.0]), Some([b.x1(), b.y + b.width / 2.0])),
                (_, Axis::Y) => (Some([b.x + b.length / 2.0, b.y]), Some([b.x + b.length / 2.0, b.y1()])),
            };
            if let (Some(mut a), Some(mut c)) = (a, c) {
                if b.roof == RoofForm::Hip {
                    // Hip ridge stops a half-span in from each end.
                    let inset = b.run_ft();
                    match b.ridge {
                        Axis::X => {
                            a[0] += inset.min(b.length / 2.0);
                            c[0] -= inset.min(b.length / 2.0);
                        }
                        Axis::Y => {
                            a[1] += inset.min(b.width / 2.0);
                            c[1] -= inset.min(b.width / 2.0);
                        }
                    }
                }
                items.push(Item::Line { a, b: c, stroke: Stroke::Hidden });
            }
        }
        items.push(Item::Label {
            id: format!("name-{}", b.id),
            at: [b.x + b.length / 2.0, b.y + b.width / 2.0],
            text: format!("{} · {} {}", b.name, b.roof.label(), if b.roof == RoofForm::Flat { String::new() } else { format!("{}:12", fmt(b.pitch)) }),
            input: path(i, "name"),
        });
        items.push(Item::Dim {
            id: format!("len-{}", b.id),
            a: [b.x, b.y],
            b: [b.x1(), b.y],
            offset: -3.0,
            text: format!("{} ft", fmt(b.length)),
            input: path(i, "length"),
        });
        items.push(Item::Dim {
            id: format!("wid-{}", b.id),
            a: [b.x1(), b.y],
            b: [b.x1(), b.y1()],
            offset: -3.0,
            text: format!("{} ft", fmt(b.width)),
            input: path(i, "width"),
        });
    }
    for s in steps(g) {
        let Some(u) = g.blocks.iter().find(|b| b.id == s.upper) else { continue };
        let (a, b) = match s.side {
            Side::East => ([u.x1(), s.from], [u.x1(), s.to]),
            Side::West => ([u.x, s.from], [u.x, s.to]),
            Side::North => ([s.from, u.y1()], [s.to, u.y1()]),
            Side::South => ([s.from, u.y], [s.to, u.y]),
        };
        items.push(Item::Line { a, b, stroke: Stroke::Ground });
    }
    let mut warnings = problems(g);
    if !steps(g).is_empty() {
        warnings.push("Heavy lines are roof steps (drift and sliding snow locations).".into());
    }
    View { id: "plan".into(), title: "Plan".into(), sketch: Sketch { items, warnings, ..Default::default() } }
}

/// Elevation looking north (`Axis::X` across the page) or looking west
/// (`Axis::Y` across the page): walls, roof outline, eave and ridge heights.
pub fn elevation_view(g: &BuildingGeometry, across: Axis) -> View {
    let mut items = Vec::new();
    let (lo, hi) = g.blocks.iter().fold((f64::MAX, f64::MIN), |(lo, hi), b| {
        let (a, c) = match across {
            Axis::X => (b.x, b.x1()),
            Axis::Y => (b.y, b.y1()),
        };
        (lo.min(a), hi.max(c))
    });
    if lo < hi {
        items.push(Item::Line { a: [lo - 4.0, 0.0], b: [hi + 4.0, 0.0], stroke: Stroke::Ground });
    }
    for (i, b) in g.blocks.iter().enumerate() {
        let (s0, s1) = match across {
            Axis::X => (b.x, b.x1()),
            Axis::Y => (b.y, b.y1()),
        };
        let e = b.eave_ft;
        let r = b.ridge_ft();
        let mid = (s0 + s1) / 2.0;
        // Ridge seen end-on (gable end, hip end) or along its length.
        let ridge_across_page = b.ridge == across;
        // Overhangs past the walls at the page ends: the roof runs on past
        // the wall at its own slope on an eave side, level at a gable end.
        let (left, right) = match across {
            Axis::X => (Side::West, Side::East),
            Axis::Y => (Side::South, Side::North),
        };
        let (ol, or) = (b.overhang.get(left), b.overhang.get(right));
        let p = if b.roof == RoofForm::Flat { 0.0 } else { b.pitch / 12.0 };
        let band = |pts: &mut Vec<[f64; 2]>, lo: f64, hi: f64| {
            pts.extend([[s1 + or, lo], [s1 + or, hi], [s0 - ol, hi], [s0 - ol, lo]]);
        };
        // Wall tops at the right and left of the page, then the roof line
        // from right to left.
        let (hr, hl) = match b.roof {
            RoofForm::Mono if !ridge_across_page && !b.reversed => (r, e),
            RoofForm::Mono if !ridge_across_page => (e, r),
            _ => (e, e),
        };
        let mut pts = vec![[s0, 0.0], [s1, 0.0], [s1, hr]];
        match b.roof {
            RoofForm::Flat if ol > 0.0 || or > 0.0 => band(&mut pts, e, e + 0.5),
            RoofForm::Flat => {}
            RoofForm::Mono | RoofForm::Gable if ridge_across_page => band(&mut pts, e, r),
            RoofForm::Mono if b.reversed => {
                pts.push([s1 + or, e - or * p]);
                pts.push([s0 - ol, r + ol * p]);
            }
            RoofForm::Mono => {
                pts.push([s1 + or, r + or * p]);
                pts.push([s0 - ol, e - ol * p]);
            }
            RoofForm::Gable => {
                pts.push([s1 + or, e - or * p]);
                pts.push([mid, r]);
                pts.push([s0 - ol, e - ol * p]);
            }
            RoofForm::Hip => {
                let inset = if ridge_across_page { b.run_ft().min((s1 - s0) / 2.0) } else { (s1 - s0) / 2.0 };
                pts.push([s1 + or, e - or * p]);
                pts.push([s1 - inset, r]);
                if inset < (s1 - s0) / 2.0 {
                    pts.push([s0 + inset, r]);
                }
                pts.push([s0 - ol, e - ol * p]);
            }
        }
        pts.push([s0, hl]);
        pts.dedup();
        items.push(Item::Region { id: format!("elev-{}", b.id), points: pts, fill: Fill::Structure });
        if b.parapet_ft > 0.0 {
            items.push(Item::Line { a: [s0, e], b: [s0, e + b.parapet_ft], stroke: Stroke::Outline });
            items.push(Item::Line { a: [s1, e], b: [s1, e + b.parapet_ft], stroke: Stroke::Outline });
        }
        items.push(Item::Dim {
            id: format!("eave-{}-{}", b.id, across_id(across)),
            a: [s0, 0.0],
            b: [s0, e],
            offset: 2.5,
            text: format!("eave {} ft", fmt(e)),
            input: path(i, "eave_ft"),
        });
        if b.roof != RoofForm::Flat {
            items.push(Item::Label {
                id: format!("ridge-{}-{}", b.id, across_id(across)),
                at: [mid, r + 1.5],
                text: format!("ridge {} ft", fmt(r)),
                input: path(i, "pitch"),
            });
        }
        items.push(Item::Label {
            id: format!("ename-{}-{}", b.id, across_id(across)),
            at: [mid, e / 2.0],
            text: b.name.clone(),
            input: None,
        });
    }
    let (id, title) = match across {
        Axis::X => ("elev-south", "South elevation"),
        Axis::Y => ("elev-east", "East elevation"),
    };
    View { id: id.into(), title: title.into(), sketch: Sketch { items, warnings: vec!["Blocks behind one another are drawn as overlapping outlines.".into()], ..Default::default() } }
}

fn across_id(a: Axis) -> &'static str {
    match a {
        Axis::X => "x",
        Axis::Y => "y",
    }
}

/// A section through one step: upper block, lower roof, step height and
/// the roof lengths that drive drifts.
pub fn step_view(g: &BuildingGeometry, s: &Step) -> Option<View> {
    let u = g.blocks.iter().find(|b| b.id == s.upper)?;
    let l = g.blocks.iter().find(|b| b.id == s.lower)?;
    let lower_side = match s.side {
        Side::North => Side::South,
        Side::South => Side::North,
        Side::East => Side::West,
        Side::West => Side::East,
    };
    // Lay the section out with the upper block on the left, step at x = 0.
    let hu = u.edge_height(s.side);
    let hl = l.edge_height(lower_side);
    let (lu, ll) = (s.lu_upper, s.lu_lower);
    let items = vec![
        Item::Line { a: [-lu - 4.0, 0.0], b: [ll + 4.0, 0.0], stroke: Stroke::Ground },
        Item::Region { id: format!("up-{}", s.id), points: vec![[-lu, 0.0], [0.0, 0.0], [0.0, hu], [-lu, hu]], fill: Fill::Structure },
        Item::Region { id: format!("lo-{}", s.id), points: vec![[0.0, 0.0], [ll, 0.0], [ll, hl], [0.0, hl]], fill: Fill::Structure },
        Item::Dim { id: format!("hr-{}", s.id), a: [0.0, hl], b: [0.0, hu], offset: -2.5, text: format!("step {} ft", fmt(s.height)), input: None },
        Item::Dim { id: format!("lu-{}", s.id), a: [-lu, hu], b: [0.0, hu], offset: 2.0, text: format!("upper roof {} ft", fmt(lu)), input: None },
        Item::Dim { id: format!("ll-{}", s.id), a: [0.0, hl], b: [ll, hl], offset: 2.0, text: format!("lower roof {} ft", fmt(ll)), input: None },
        Item::Label { id: format!("un-{}", s.id), at: [-lu / 2.0, hu / 2.0], text: u.name.clone(), input: None },
        Item::Label { id: format!("ln-{}", s.id), at: [ll / 2.0, hl / 2.0], text: l.name.clone(), input: None },
    ];
    Some(View {
        id: format!("step-{}", s.id),
        title: format!("Step {} over {} ({} side, {} ft long)", u.name, l.name, s.side.label(), fmt(s.length)),
        sketch: Sketch { items, warnings: vec!["Section through the step; roofs shown flat at their edge heights.".into()], ..Default::default() },
    })
}

/// Every view of the building: plan, two elevations, one section per step.
pub fn views(g: &BuildingGeometry) -> Vec<View> {
    if g.blocks.is_empty() {
        return Vec::new();
    }
    let mut out = vec![plan_view(g), elevation_view(g, Axis::X), elevation_view(g, Axis::Y)];
    out.extend(steps(g).iter().filter_map(|s| step_view(g, s)));
    out
}

fn fmt(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 { format!("{v:.0}") } else { format!("{v:.1}") }
}

/// The building geometry sheet: one pod per block, one for the steps,
/// and the drawings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeometrySheet {
    pub pods: Vec<crate::sheet::SheetPod>,
    pub views: Vec<View>,
    pub problems: Vec<String>,
    pub assumptions: Vec<String>,
}

/// Lines (and value nodes) for the blocks and steps.
pub fn geometry_lines(g: &BuildingGeometry) -> Vec<crate::sheet::SheetPod> {
    use crate::sheet::{SheetLine, SheetPod};
    let mut pods = Vec::new();
    for b in &g.blocks {
        let k = |f: &str| format!("block/{}/{f}", b.id);
        let mut lines = vec![
            SheetLine::text(&k("plan"), "Plan size", format!("{} × {} ft at ({}, {})", fmt(b.length), fmt(b.width), fmt(b.x), fmt(b.y)), "entered"),
            SheetLine::text(&k("roof"), "Roof", if b.roof == RoofForm::Flat { "Flat".to_string() } else { format!("{}, {}:12, ridge along {}", b.roof.label(), fmt(b.pitch), if b.ridge == Axis::X { "x (east-west)" } else { "y (north-south)" }) }, "entered"),
            SheetLine::num(&k("eave"), "", "Eave height", b.eave_ft, "ft", "entered"),
        ];
        if b.roof != RoofForm::Flat {
            lines.push(SheetLine::num(&k("ridge"), "", "Ridge height", b.ridge_ft(), "ft", "eave + pitch × run"));
        }
        lines.push(SheetLine::num(&k("h"), "h", "Mean roof height", b.mean_roof_ft(), "ft", "eave + half the rise").value_of("building.mean_roof_height"));
        lines.push(SheetLine::num(&k("slope"), "θ", "Roof slope", b.slope_deg(), "deg", "from pitch").value_of("building.roof_slope"));
        if b.parapet_ft > 0.0 {
            lines.push(SheetLine::num(&k("parapet"), "", "Parapet height", b.parapet_ft, "ft", "entered"));
        }
        lines.push(SheetLine::text(&k("stories"), "Stories", b.stories.to_string(), "entered"));
        if let Some(sf) = &b.roof_surface {
            lines.push(SheetLine::text(&k("surface"), "Roof surface", sf.clone(), "Building loads surface"));
        }
        pods.push(SheetPod { id: format!("block-{}", b.id), title: b.name.clone(), lines, notes: vec![] });
    }
    let name = |id: &str| g.blocks.iter().find(|b| b.id == id).map(|b| b.name.clone()).unwrap_or_else(|| id.to_string());
    let steps = steps(g);
    let mut lines = Vec::new();
    for s in &steps {
        let k = |f: &str| format!("step/{}/{f}", s.id);
        let what = format!("{} over {} ({} side)", name(&s.upper), name(&s.lower), s.side.label());
        lines.push(SheetLine::num(&k("height"), "", &format!("Step height, {what}"), s.height, "ft", "upper edge − lower edge").value_of("building.step_height"));
        lines.push(SheetLine::num(&k("length"), "", "Shared edge length", s.length, "ft", "plan"));
        lines.push(SheetLine::num(&k("lu_upper"), "lu", "Upper roof length upwind (leeward drift)", s.lu_upper, "ft", "plan"));
        lines.push(SheetLine::num(&k("lu_lower"), "lu", "Lower roof length upwind (windward drift)", s.lu_lower, "ft", "plan"));
    }
    let notes = if steps.is_empty() { vec!["No steps: no block sits against a taller one.".into()] } else { vec![] };
    pods.push(SheetPod { id: "steps".into(), title: "Roof steps".into(), lines, notes });
    pods
}

pub fn geometry_sheet(g: &BuildingGeometry) -> GeometrySheet {
    GeometrySheet {
        pods: geometry_lines(g),
        views: views(g),
        problems: problems(g),
        assumptions: vec![
            "Blocks are rectangles in plan; x is east, y is north.".into(),
            "A step's height is from the lower roof's edge to the top of the upper wall at that edge (ridge on a gable end, plus any parapet).".into(),
            "Drift, sliding and unbalanced snow at the steps come on the roof snow sheet.".into(),
        ],
    }
}

/// The geometry sheet of the criteria.
pub fn evaluate_geometry(c: &crate::site::DesignCriteria) -> Result<GeometrySheet, ses_check::CalcError> {
    Ok(geometry_sheet(&c.building))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(id: &str, x: f64, y: f64, l: f64, w: f64, eave: f64) -> Block {
        Block { roof: RoofForm::Flat, pitch: 0.0, x, y, length: l, width: w, eave_ft: eave, ..Block::new(id, id) }
    }

    #[test]
    fn a_two_story_block_beside_a_one_story_block_makes_one_step() {
        let g = BuildingGeometry { blocks: vec![flat("b1", 0.0, 0.0, 40.0, 30.0, 20.0), flat("b2", 40.0, 5.0, 60.0, 20.0, 10.0)], ..Default::default() };
        let s = steps(&g);
        assert_eq!(s.len(), 1);
        let s = &s[0];
        assert_eq!((s.upper.as_str(), s.lower.as_str(), s.side), ("b1", "b2", Side::East));
        assert_eq!((s.from, s.to, s.length), (5.0, 25.0, 20.0));
        assert_eq!(s.height, 10.0);
        assert_eq!((s.lu_upper, s.lu_lower), (40.0, 60.0));
        // The same pair the other way round gives the same step.
        let g2 = BuildingGeometry { blocks: vec![g.blocks[1].clone(), g.blocks[0].clone()], ..Default::default() };
        assert_eq!(steps(&g2)[0].id, "b1-b2");
    }

    #[test]
    fn a_parapet_counts_and_equal_heights_make_no_step() {
        let mut g = BuildingGeometry { blocks: vec![flat("b1", 0.0, 0.0, 40.0, 30.0, 12.0), flat("b2", 0.0, 30.0, 40.0, 20.0, 12.0)], ..Default::default() };
        assert!(steps(&g).is_empty());
        g.blocks[0].parapet_ft = 3.0;
        let s = steps(&g);
        assert_eq!((s[0].side, s[0].height), (Side::North, 3.0));
    }

    #[test]
    fn gable_heights_and_mean_roof() {
        let b = Block { length: 40.0, width: 30.0, eave_ft: 10.0, pitch: 6.0, ..Block::new("b", "b") };
        assert_eq!(b.rise_ft(), 7.5);
        assert_eq!(b.ridge_ft(), 17.5);
        assert_eq!(b.mean_roof_ft(), 13.75);
        assert!((b.slope_deg() - 26.565).abs() < 1e-3);
    }

    #[test]
    fn a_gable_end_faces_along_the_ridge() {
        let b = Block { length: 40.0, width: 30.0, eave_ft: 10.0, pitch: 6.0, ridge: Axis::X, ..Block::new("b", "b") };
        assert_eq!(b.edge_height(Side::North), 10.0, "eave side");
        assert_eq!(b.edge_height(Side::East), 17.5, "gable end");
    }

    #[test]
    fn overlaps_and_corner_touches_are_not_steps() {
        let g = BuildingGeometry { blocks: vec![flat("b1", 0.0, 0.0, 10.0, 10.0, 20.0), flat("b2", 10.0, 10.0, 10.0, 10.0, 10.0), flat("b3", 5.0, 5.0, 10.0, 10.0, 10.0)], ..Default::default() };
        assert!(steps(&g).iter().all(|s| s.lower != "b2" || s.upper != "b1"));
        assert!(problems(&g).iter().any(|p| p.contains("overlap")));
    }

    #[test]
    fn overhangs_show_in_the_plan_and_elevations() {
        let b = Block {
            length: 40.0,
            width: 28.0,
            eave_ft: 18.0,
            pitch: 8.0,
            ridge: Axis::X,
            roof: RoofForm::Gable,
            overhang: crate::parts::Overhangs::eave_rake(Axis::X, 2.0, 1.0),
            ..Block::new("b1", "House")
        };
        let g = BuildingGeometry { blocks: vec![b], ..Default::default() };
        let plan = plan_view(&g);
        assert!(plan.sketch.items.iter().any(|i| matches!(i, Item::Line { a, stroke: Stroke::Hidden, .. } if a == &[-1.0, -2.0])), "dashed roof edge");
        // Looking west the eaves are at the page ends: the roof runs 2 ft
        // past each wall and drops 2 x 8/12 below the eave.
        let east = elevation_view(&g, Axis::Y);
        let Some(Item::Region { points, .. }) = east.sketch.items.iter().find(|i| matches!(i, Item::Region { .. })) else { panic!() };
        assert!(points.iter().any(|p| (p[0] - 30.0).abs() < 1e-9 && (p[1] - (18.0 - 16.0 / 12.0)).abs() < 1e-9), "{points:?}");
        assert!(points.iter().any(|p| (p[0] + 2.0).abs() < 1e-9));
        // Looking north the gable ends run 1 ft past the walls.
        let south = elevation_view(&g, Axis::X);
        let Some(Item::Region { points, .. }) = south.sketch.items.iter().find(|i| matches!(i, Item::Region { .. })) else { panic!() };
        assert!(points.iter().any(|p| p[0] == -1.0) && points.iter().any(|p| p[0] == 41.0), "{points:?}");
        assert!(south.sketch.bounds().unwrap()[0] < 0.0);
    }

    #[test]
    fn views_cover_plan_elevations_and_each_step() {
        let g = BuildingGeometry { blocks: vec![flat("b1", 0.0, 0.0, 40.0, 30.0, 20.0), flat("b2", 40.0, 0.0, 30.0, 30.0, 10.0)], ..Default::default() };
        let v = views(&g);
        let ids: Vec<_> = v.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, ["plan", "elev-south", "elev-east", "step-b1-b2"]);
        assert!(v.iter().all(|v| v.sketch.bounds().is_some()));
        // Plan dims point at the block inputs, so clicking one focuses the field.
        assert!(v[0].sketch.item_for_input("/building/blocks/1/length").is_some());
    }
}
