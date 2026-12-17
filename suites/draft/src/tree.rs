//! The building as one node tree, placed by relationships (ADR 0018).
//!
//! The top of the tree is the building's systems (ADR 0013, ADR 0034):
//! foundations, floors, walls, roofs, beams and post lines, placed by `on`,
//! `attached`, `held` and `beside`. They are still stored as
//! `ses_criteria::parts` until those nodes are split from the criteria
//! document. What a node is in the one catalog is [`Kind::thing`]. Under a
//! system hang its elements (rims, joists, headers, studs, plates, trusses,
//! rafters, openings) and parts (one piece: a ply). Sheathing and finish
//! are covering elements; the solver still places them as a layer.
//!
//! No node stores where it is. A node has a parent (what it belongs to) and
//! sizes; **relationships** between named faces place it:
//!
//! * `between` two parallel faces sets its two ends (it runs between them);
//! * `along` a face, flush on one side, sets where it is across;
//! * `offset_from` a face sets where it is across, at a distance;
//! * `repeats` from a face, at a spacing, up to a face, makes it a pattern
//!   (one record, many stations);
//! * `sits_on` faces sets its bottom; `flush` sets its top or bottom to a
//!   face; `in` hosts an opening.
//!
//! [`Tree::solve`] works the geometry out (in memory, never stored) and
//! flags what it cannot place instead of guessing. Lengths in formulas are
//! inches; solved geometry is feet, like `ses_criteria::parts`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_criteria::parts::Structure;

pub mod canvas;
pub mod draw;
pub mod library;
pub mod rickert;
pub mod sheet;
pub mod solve;
pub mod svg;
#[cfg(test)]
mod tests;

pub use library::{AppliesTo, Template, builtins, frame_building};
pub use solve::{Flag, Member, Plane, Solved};

/// A named face of a node. Relationships attach to faces, never to points.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Face {
    Top,
    Bottom,
    North,
    East,
    South,
    West,
    /// The side toward the middle of the assembly it belongs to.
    Inside,
    /// The side away from the middle of its assembly (a wall's outside).
    Outside,
    /// The end where it starts along its run (west or south).
    Start,
    /// The end where it finishes along its run (east or north).
    End,
    /// Its centre line.
    Axis,
}

impl Face {
    pub const ALL: [Face; 11] = [
        Face::Top,
        Face::Bottom,
        Face::North,
        Face::East,
        Face::South,
        Face::West,
        Face::Inside,
        Face::Outside,
        Face::Start,
        Face::End,
        Face::Axis,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Face::Top => "top",
            Face::Bottom => "bottom",
            Face::North => "north face",
            Face::East => "east face",
            Face::South => "south face",
            Face::West => "west face",
            Face::Inside => "inside",
            Face::Outside => "outside",
            Face::Start => "start end",
            Face::End => "finish end",
            Face::Axis => "centre line",
        }
    }
}

/// A face of a node: `node` is an element id or an assembly (part) id.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FaceRef {
    pub node: String,
    pub face: Face,
}

pub fn face(node: &str, face: Face) -> FaceRef {
    FaceRef {
        node: node.to_string(),
        face,
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// A joist, rim, stud, plate, beam, truss, rafter, header, blocking.
    #[default]
    Element,
    /// A layer laid over its assembly: sheathing, flooring, ceiling.
    Layer,
    /// One piece of an element: a ply, a flange.
    Part,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Rim,
    Joist,
    Beam,
    Header,
    Blocking,
    Plate,
    Stud,
    Truss,
    Rafter,
    Post,
    Sheathing,
    Finish,
    Ply,
    /// A hole in its assembly (a stair): patterns of the same assembly stop
    /// at it.
    Opening,
}

impl Kind {
    pub const ALL: [Kind; 14] = [
        Kind::Rim,
        Kind::Joist,
        Kind::Beam,
        Kind::Header,
        Kind::Blocking,
        Kind::Plate,
        Kind::Stud,
        Kind::Truss,
        Kind::Rafter,
        Kind::Post,
        Kind::Sheathing,
        Kind::Finish,
        Kind::Ply,
        Kind::Opening,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Rim => "Rim",
            Kind::Joist => "Joists",
            Kind::Beam => "Beam",
            Kind::Header => "Header",
            Kind::Blocking => "Blocking",
            Kind::Plate => "Plate",
            Kind::Stud => "Studs",
            Kind::Truss => "Trusses",
            Kind::Rafter => "Rafters",
            Kind::Post => "Post",
            Kind::Sheathing => "Sheathing",
            Kind::Finish => "Finish",
            Kind::Ply => "Ply",
            Kind::Opening => "Opening",
        }
    }

    /// Covers its assembly's plan rather than running along a line.
    pub fn layer(self) -> bool {
        matches!(self, Kind::Sheathing | Kind::Finish)
    }

    /// Its height comes from the roof it belongs to (it slopes).
    pub fn sloped(self) -> bool {
        matches!(self, Kind::Truss | Kind::Rafter)
    }

    pub fn level(self) -> Level {
        match self {
            Kind::Sheathing | Kind::Finish => Level::Layer,
            Kind::Ply => Level::Part,
            _ => Level::Element,
        }
    }

    /// The one catalog entry. A beam here is the beam system. A header is
    /// an element of the wall or floor it belongs to. Sheathing is an
    /// element even though [`Kind::level`] places it as a layer.
    pub fn thing(self) -> ses_building::Thing {
        match self {
            Kind::Rim => ses_building::Thing::Rim,
            Kind::Joist => ses_building::Thing::Joist,
            Kind::Beam => ses_building::Thing::Beam,
            Kind::Header => ses_building::Thing::Header,
            Kind::Blocking => ses_building::Thing::Blocking,
            Kind::Plate => ses_building::Thing::Plate,
            Kind::Stud => ses_building::Thing::Stud,
            Kind::Truss => ses_building::Thing::Truss,
            Kind::Rafter => ses_building::Thing::Rafter,
            Kind::Post => ses_building::Thing::Post,
            Kind::Sheathing => ses_building::Thing::Sheathing,
            Kind::Finish => ses_building::Thing::Finish,
            Kind::Ply => ses_building::Thing::Ply,
            Kind::Opening => ses_building::Thing::Opening,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// In the structure: sets heights, carries load, drawn on S sheets.
    #[default]
    Structural,
    /// Flooring, ceilings: drawn on A sheets, never in the building height.
    Architectural,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// What it belongs to: an assembly (part) id or another node id.
    pub parent: String,
    pub kind: Kind,
    /// Tag drawn on the sheets ("B2-1").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mark: String,
    /// What it is, as called out ("11 7/8\" TJI 210").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spec: String,
    /// Width across its run, inches (a formula).
    #[serde(default)]
    pub b: String,
    /// Depth, inches (a formula).
    #[serde(default)]
    pub d: String,
    /// More numbers its formulas may use (`spacing`, `bottom_pitch`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
    #[serde(default)]
    pub role: Role,
}

impl Node {
    pub fn new(id: &str, name: &str, parent: &str, kind: Kind) -> Self {
        Node {
            id: id.into(),
            name: name.into(),
            parent: parent.into(),
            kind,
            mark: String::new(),
            spec: String::new(),
            b: String::new(),
            d: String::new(),
            params: BTreeMap::new(),
            role: Role::Structural,
        }
    }
    pub fn size(mut self, b: &str, d: &str) -> Self {
        self.b = b.into();
        self.d = d.into();
        self
    }
    pub fn mark(mut self, m: &str) -> Self {
        self.mark = m.into();
        self
    }
    pub fn spec(mut self, s: &str) -> Self {
        self.spec = s.into();
        self
    }
    pub fn param(mut self, k: &str, v: &str) -> Self {
        self.params.insert(k.into(), v.into());
        self
    }
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            &self.id
        } else {
            &self.name
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Drafter,
    Template,
    Engineer,
    /// Read from a drawing set (ADR 0016).
    Pdf,
    Ai,
}

impl Source {
    pub const ALL: [Source; 5] = [
        Source::Drafter,
        Source::Template,
        Source::Engineer,
        Source::Pdf,
        Source::Ai,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Source::Drafter => "drafter",
            Source::Template => "template",
            Source::Engineer => "engineer",
            Source::Pdf => "read from PDF",
            Source::Ai => "AI",
        }
    }
}

/// What every relationship carries besides its own numbers.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct Props {
    /// AI may not change it.
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub source: Source,
    /// Touches only: not on the load path (a reference wall).
    #[serde(default)]
    pub touches_only: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "rel", rename_all = "snake_case")]
pub enum Rel {
    /// Runs between two parallel faces; `past_a`/`past_b` run on past them
    /// (an overhang), inches.
    Between {
        a: FaceRef,
        b: FaceRef,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        past_a: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        past_b: String,
    },
    /// Runs along a face; its `flush` side (inside, outside or axis) lies on
    /// the face, moved `offset` inches toward the middle of its assembly.
    Along {
        face: FaceRef,
        #[serde(default = "outside")]
        flush: Face,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        offset: String,
    },
    /// Its `own` face (centre line by default) is `offset` inches from a
    /// face: into the assembly from an assembly's face, away from an
    /// element's face.
    OffsetFrom {
        face: FaceRef,
        offset: String,
        #[serde(default = "axis")]
        own: Face,
    },
    /// A pattern: the first one `first` inches (default one spacing) from
    /// `from`, then every `spacing` inches, short of `up_to`.
    Repeats {
        from: FaceRef,
        spacing: String,
        up_to: FaceRef,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        first: String,
        /// Spacing allowed, inches (a flag when outside).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        range: Option<[f64; 2]>,
    },
    /// Its bottom bears on the highest of these faces.
    SitsOn { on: Vec<FaceRef> },
    /// Its `own` top or bottom is level with a face (plus `offset` inches).
    Flush {
        own: Face,
        with: FaceRef,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        offset: String,
    },
}

fn outside() -> Face {
    Face::Outside
}
fn axis() -> Face {
    Face::Axis
}

impl Rel {
    pub fn label(&self) -> &'static str {
        match self {
            Rel::Between { .. } => "runs between",
            Rel::Along { .. } => "runs along",
            Rel::OffsetFrom { .. } => "is offset from",
            Rel::Repeats { .. } => "repeats",
            Rel::SitsOn { .. } => "sits on",
            Rel::Flush { .. } => "is flush with",
        }
    }

    /// The one core meaning this relationship is.
    pub fn core(&self) -> ses_system::Meaning {
        match self {
            Rel::Between { .. } => ses_system::Meaning::Between,
            Rel::Along { .. } => ses_system::Meaning::Along,
            Rel::OffsetFrom { .. } => ses_system::Meaning::Offset,
            Rel::Repeats { .. } => ses_system::Meaning::Pattern,
            Rel::SitsOn { .. } => ses_system::Meaning::BearsOn,
            Rel::Flush { .. } => ses_system::Meaning::Flush,
        }
    }

    /// Key in [`ses_system::LEGACY`].
    pub fn legacy_source(&self) -> &'static str {
        match self {
            Rel::Between { .. } => "tree.between",
            Rel::Along { .. } => "tree.along",
            Rel::OffsetFrom { .. } => "tree.offset_from",
            Rel::Repeats { .. } => "tree.repeats",
            Rel::SitsOn { .. } => "tree.sits_on",
            Rel::Flush { .. } => "tree.flush",
        }
    }

    /// Every face it names.
    pub fn faces(&self) -> Vec<&FaceRef> {
        match self {
            Rel::Between { a, b, .. } => vec![a, b],
            Rel::Along { face, .. } | Rel::OffsetFrom { face, .. } => vec![face],
            Rel::Repeats { from, up_to, .. } => vec![from, up_to],
            Rel::SitsOn { on } => on.iter().collect(),
            Rel::Flush { with, .. } => vec![with],
        }
    }

    pub fn faces_mut(&mut self) -> Vec<&mut FaceRef> {
        match self {
            Rel::Between { a, b, .. } => vec![a, b],
            Rel::Along { face, .. } | Rel::OffsetFrom { face, .. } => vec![face],
            Rel::Repeats { from, up_to, .. } => vec![from, up_to],
            Rel::SitsOn { on } => on.iter_mut().collect(),
            Rel::Flush { with, .. } => vec![with],
        }
    }

    /// Which of the three things it fixes: run (ends), across, vertical.
    pub fn fixes(&self) -> &'static str {
        match self {
            Rel::Between { .. } => "run",
            Rel::Along { .. } | Rel::OffsetFrom { .. } | Rel::Repeats { .. } => "across",
            Rel::SitsOn { .. } | Rel::Flush { .. } => "vertical",
        }
    }

    /// What each face it names is called on its node, in `faces()` order.
    pub fn slot_names(&self) -> Vec<&'static str> {
        match self {
            Rel::Between { .. } => vec!["from", "to"],
            Rel::Along { .. } | Rel::OffsetFrom { .. } => vec!["face"],
            Rel::Repeats { .. } => vec!["from", "up to"],
            Rel::SitsOn { on } => on.iter().map(|_| "on").collect(),
            Rel::Flush { .. } => vec!["level with"],
        }
    }

    /// Its numbers (inch formulas) as (name, formula).
    pub fn params(&self) -> Vec<(&'static str, &str)> {
        match self {
            Rel::Between { past_a, past_b, .. } => {
                vec![("past from", past_a.as_str()), ("past to", past_b.as_str())]
            }
            Rel::Along { offset, .. } => vec![("moved in", offset.as_str())],
            Rel::OffsetFrom { offset, .. } => vec![("by", offset.as_str())],
            Rel::Repeats { spacing, first, .. } => {
                vec![("@", spacing.as_str()), ("first at", first.as_str())]
            }
            Rel::SitsOn { .. } => vec![],
            Rel::Flush { offset, .. } => vec![("plus", offset.as_str())],
        }
    }

    /// Set one of its numbers by the name `params` gives it.
    pub fn set_param(&mut self, name: &str, formula: &str) {
        let f = formula.to_string();
        match (self, name) {
            (Rel::Between { past_a, .. }, "past from") => *past_a = f,
            (Rel::Between { past_b, .. }, "past to") => *past_b = f,
            (Rel::Along { offset, .. }, "moved in") => *offset = f,
            (Rel::OffsetFrom { offset, .. }, "by") => *offset = f,
            (Rel::Repeats { spacing, .. }, "@") => *spacing = f,
            (Rel::Repeats { first, .. }, "first at") => *first = f,
            (Rel::Flush { offset, .. }, "plus") => *offset = f,
            _ => {}
        }
    }

    /// Where members meet, so a detail can sit there: a run's ends, a
    /// bearing. `None` for relationships that only set a line.
    pub fn joint(&self) -> Option<&'static str> {
        match self {
            Rel::Between { .. } => Some("ends"),
            Rel::SitsOn { .. } => Some("bearing"),
            Rel::Flush { .. } => Some("flush joint"),
            _ => None,
        }
    }

    /// The relationships a drafter can add, in the editor's words.
    pub const KINDS: [(&'static str, &'static str); 6] = [
        ("between", "runs between"),
        ("along", "runs along"),
        ("offset_from", "is offset from"),
        ("repeats", "repeats"),
        ("sits_on", "sits on"),
        ("flush", "is flush with"),
    ];

    /// A fresh relationship of a kind, aimed at `target`.
    pub fn blank(kind: &str, target: &str) -> Option<Rel> {
        let f = |x| face(target, x);
        Some(match kind {
            "between" => Rel::Between {
                a: f(Face::Inside),
                b: f(Face::Inside),
                past_a: String::new(),
                past_b: String::new(),
            },
            "along" => Rel::Along {
                face: f(Face::Outside),
                flush: Face::Outside,
                offset: String::new(),
            },
            "offset_from" => Rel::OffsetFrom {
                face: f(Face::West),
                offset: "0".into(),
                own: Face::Axis,
            },
            "repeats" => Rel::Repeats {
                from: f(Face::Inside),
                spacing: "16".into(),
                up_to: f(Face::Inside),
                first: String::new(),
                range: None,
            },
            "sits_on" => Rel::SitsOn {
                on: vec![f(Face::Top)],
            },
            "flush" => Rel::Flush {
                own: Face::Top,
                with: f(Face::Top),
                offset: String::new(),
            },
            _ => return None,
        })
    }
}

/// One relationship as stored: the node it places, what it says, and its
/// properties. Stored as an edge from the node to the faces' nodes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Link {
    pub node: String,
    #[serde(flatten)]
    pub rel: Rel,
    #[serde(default)]
    pub props: Props,
}

/// The elements, layers and parts under a building's assemblies, and the
/// relationships that place them. Together with the `Structure` they are
/// the whole building.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Tree {
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub links: Vec<Link>,
    /// Numbers on assemblies the parts do not hold yet: a wall's or a
    /// foundation wall's thickness `t` (inches).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub assembly: BTreeMap<String, BTreeMap<String, String>>,
    /// Higraph regions: named sets of assemblies and nodes that mean
    /// something (a diaphragm, the lateral system). A node may be in many.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<Region>,
    /// Function nodes: a named value worked out from other values
    /// (`floor1.joists1.d + floor1.sheathing.d`). Others read it by id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<ValueNode>,
    /// Detail nodes: a connection where members meet (a hanger, a post
    /// base, nailing), from the office detail library.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<DetailNode>,
}

/// A detail node: how two or more members are joined where they meet.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct DetailNode {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// The assembly or node it sits in.
    pub parent: String,
    /// Its key in the office detail library (`ses_framing::detail`).
    #[serde(default)]
    pub key: String,
    /// The members it joins (node or assembly ids), placed member first.
    #[serde(default)]
    pub at: Vec<String>,
    /// The fastener as called out, when it differs from the library's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fastener: String,
}

impl DetailNode {
    pub fn label(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        match self.library() {
            Some(d) => d.name.to_string(),
            None => self.id.clone(),
        }
    }
    /// Its entry in the office detail library.
    pub fn library(&self) -> Option<&'static ses_framing::detail::Detail> {
        ses_framing::detail::DETAILS
            .iter()
            .find(|d| d.key == self.key)
    }
    /// The fastener as it reads in the schedule.
    pub fn fastener(&self) -> String {
        if !self.fastener.is_empty() {
            return self.fastener.clone();
        }
        self.library()
            .map(|d| d.fastener.to_string())
            .unwrap_or_default()
    }
}

/// What a region stands for (its colour, and what may later check it).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RegionKind {
    Diaphragm,
    Lateral,
    /// A structural storey: a floor or roof and what it bears on.
    Storey,
    LoadPath,
    Fire,
    #[default]
    Other,
}

impl RegionKind {
    pub const ALL: [RegionKind; 6] = [
        RegionKind::Diaphragm,
        RegionKind::Lateral,
        RegionKind::Storey,
        RegionKind::LoadPath,
        RegionKind::Fire,
        RegionKind::Other,
    ];
    pub fn label(self) -> &'static str {
        match self {
            RegionKind::Diaphragm => "Diaphragm",
            RegionKind::Lateral => "Lateral system",
            RegionKind::Storey => "Structural storey",
            RegionKind::LoadPath => "Load path",
            RegionKind::Fire => "Fire separation",
            RegionKind::Other => "Region",
        }
    }
}

/// A higraph region (blob): a set, not a container. Members are node ids or
/// assembly (part) ids; `parent` nests it in another region.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Region {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: RegionKind,
    #[serde(default)]
    pub members: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub parent: String,
}

/// A function node: one value, worked out by a formula from other values.
/// It lives in a scope (an assembly or a node) like any other node.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ValueNode {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// The assembly or node it sits in.
    pub parent: String,
    pub formula: String,
}

impl ValueNode {
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            &self.id
        } else {
            &self.name
        }
    }
}

impl Tree {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    pub fn add(&mut self, n: Node) -> String {
        let id = n.id.clone();
        self.nodes.push(n);
        id
    }

    pub fn link(&mut self, node: &str, rel: Rel) {
        self.links.push(Link {
            node: node.into(),
            rel,
            props: Props::default(),
        });
    }

    /// The relationships that place `node`, with their index.
    pub fn links_of(&self, node: &str) -> Vec<(usize, &Link)> {
        self.links
            .iter()
            .enumerate()
            .filter(|(_, l)| l.node == node)
            .collect()
    }

    /// The relationships that name a face of `node` ("used by").
    pub fn used_by(&self, node: &str) -> Vec<(usize, &Link)> {
        self.links
            .iter()
            .enumerate()
            .filter(|(_, l)| l.node != node && l.rel.faces().iter().any(|f| f.node == node))
            .collect()
    }

    pub fn children(&self, parent: &str) -> Vec<&Node> {
        self.nodes.iter().filter(|n| n.parent == parent).collect()
    }

    /// The assembly (part id) a node belongs to.
    pub fn assembly_of<'a>(&'a self, id: &'a str) -> &'a str {
        let mut at = id;
        for _ in 0..64 {
            match self.node(at) {
                Some(n) => at = &n.parent,
                None => return at,
            }
        }
        at
    }

    /// A fresh node id `{prefix}{n}`.
    pub fn next_id(&self, prefix: &str, s: &Structure) -> String {
        (1..)
            .map(|n| format!("{prefix}{n}"))
            .find(|id| {
                self.node(id).is_none()
                    && s.part(id).is_none()
                    && self.value(id).is_none()
                    && self.detail(id).is_none()
                    && self.region(id).is_none()
            })
            .unwrap_or_default()
    }

    /// Remove a node, its children and every relationship that names them.
    pub fn remove(&mut self, id: &str) {
        let mut gone = vec![id.to_string()];
        let mut i = 0;
        while i < gone.len() {
            let kids: Vec<String> = self
                .nodes
                .iter()
                .filter(|n| n.parent == gone[i])
                .map(|n| n.id.clone())
                .collect();
            gone.extend(kids);
            i += 1;
        }
        self.nodes.retain(|n| !gone.contains(&n.id));
        self.values
            .retain(|v| !gone.contains(&v.id) && !gone.contains(&v.parent));
        self.details.retain(|d| {
            !gone.contains(&d.id)
                && !gone.contains(&d.parent)
                && !d.at.iter().any(|m| gone.contains(m))
        });
        for r in &mut self.regions {
            r.members.retain(|m| !gone.contains(m));
        }
        self.links.retain(|l| {
            !gone.contains(&l.node) && !l.rel.faces().iter().any(|f| gone.contains(&f.node))
        });
    }

    /// Copy a node (and its children) with its own relationships; faces it
    /// names stay the same. Returns the new id.
    pub fn duplicate(&mut self, id: &str, s: &Structure) -> Option<String> {
        let n = self.node(id)?.clone();
        let new = self.next_id(
            &id.trim_end_matches(|c: char| c.is_ascii_digit())
                .to_string(),
            s,
        );
        let mut copy = n.clone();
        copy.id = new.clone();
        copy.name = format!("{} copy", n.label());
        self.nodes.push(copy);
        let rels: Vec<Link> = self
            .links
            .iter()
            .filter(|l| l.node == id)
            .cloned()
            .collect();
        for mut l in rels {
            l.node = new.clone();
            self.links.push(l);
        }
        Some(new)
    }

    pub fn value(&self, id: &str) -> Option<&ValueNode> {
        self.values.iter().find(|v| v.id == id)
    }

    pub fn detail(&self, id: &str) -> Option<&DetailNode> {
        self.details.iter().find(|d| d.id == id)
    }

    /// The relationship (by index) at the joint a detail sits on: the one
    /// that places a member it joins and names another.
    pub fn joint_of(&self, d: &DetailNode) -> Option<usize> {
        let first = d.at.first()?;
        self.links.iter().position(|l| {
            l.rel.joint().is_some()
                && &l.node == first
                && l.rel.faces().iter().any(|f| d.at[1..].contains(&f.node))
        })
    }

    pub fn region(&self, id: &str) -> Option<&Region> {
        self.regions.iter().find(|r| r.id == id)
    }

    /// The regions `id` is a member of.
    pub fn regions_of(&self, id: &str) -> Vec<&Region> {
        self.regions
            .iter()
            .filter(|r| r.members.iter().any(|m| m == id))
            .collect()
    }

    /// A node's value fields as (key, formula): `b`, `d`, then its params.
    pub fn fields(n: &Node) -> Vec<(String, String)> {
        let mut v = vec![
            ("b".to_string(), n.b.clone()),
            ("d".to_string(), n.d.clone()),
        ];
        v.extend(n.params.iter().map(|(k, f)| (k.clone(), f.clone())));
        v
    }

    /// Set a node's value field (`b`, `d` or a param).
    pub fn set_field(&mut self, id: &str, key: &str, formula: &str) {
        if let Some(n) = self.node_mut(id) {
            match key {
                "b" => n.b = formula.into(),
                "d" => n.d = formula.into(),
                _ => {
                    n.params.insert(key.into(), formula.into());
                }
            }
        }
    }

    /// The names a formula reads.
    pub fn names_in(formula: &str) -> Vec<String> {
        let mut out = Vec::new();
        if let Ok(e) = crate::expr::Expr::parse(formula) {
            e.names_into(&mut out);
        }
        out
    }

    /// The value a name stands for when `reader` reads it: an assembly
    /// number, a param, a function node, or `node.key` of another node.
    /// `None` when nothing by that name exists.
    pub fn value_of(&self, reader: &str, name: &str) -> Option<f64> {
        self.value_at(reader, name, 0)
    }

    fn value_at(&self, reader: &str, name: &str, depth: u8) -> Option<f64> {
        if depth > 12 {
            return None;
        }
        // A function node, by id.
        if let Some(v) = self.value(name) {
            return self.eval_at(&v.id, &v.formula, depth + 1);
        }
        // `node.key` of another node.
        if let Some((id, key)) = name.rsplit_once('.')
            && let Some(n) = self.node(id)
        {
            let f = Self::fields(n).into_iter().find(|(k, _)| k == key)?.1;
            return self.eval_at(&n.id, &f, depth + 1);
        }
        // The reader's own params, then its assembly's numbers.
        if let Some(n) = self.node(reader)
            && let Some(f) = n.params.get(name)
        {
            return self.eval_at(reader, f, depth + 1);
        }
        let asm = self.assembly_of(reader);
        let f = self.assembly.get(asm)?.get(name)?;
        crate::expr::eval(f, &Default::default()).ok()
    }

    /// Evaluate a formula as `reader` sees it.
    fn eval_at(&self, reader: &str, formula: &str, depth: u8) -> Option<f64> {
        let mut env = crate::expr::Env::new();
        for nm in Self::names_in(formula) {
            if let Some(x) = self.value_at(reader, &nm, depth) {
                env.insert(nm, x);
            }
        }
        crate::expr::eval(formula, &env).ok()
    }

    /// A formula's value as `reader` sees it (for the editor).
    pub fn eval_for(&self, reader: &str, formula: &str) -> Option<f64> {
        self.eval_at(reader, formula, 0)
    }

    /// A number set on an assembly (inches), or `default`.
    pub fn assembly_num(&self, part: &str, key: &str, default: f64) -> f64 {
        self.assembly
            .get(part)
            .and_then(|m| m.get(key))
            .and_then(|v| crate::expr::eval(v, &Default::default()).ok())
            .unwrap_or(default)
    }
}
