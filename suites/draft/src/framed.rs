//! Buildings framed before the model was drawn in 3D (ADR 0018), read so
//! they can be drawn in it. Nothing writes one any more.
//!
//! The building's floors, walls, roofs, beams and post lines are
//! `ses_criteria::parts`. Under them hang elements (rims, joists, beams,
//! trusses). No node stores where it is: relationships between named faces
//! place it.
//!
//! * `between` two parallel faces sets its two ends (it runs between them);
//! * `along` a face, flush on one side, sets where it is across;
//! * `offset_from` a face sets where it is across, at a distance;
//! * `repeats` from a face, at a spacing, up to a face, makes it a pattern
//!   (one record, many stations);
//! * `sits_on` faces sets its bottom; `flush` sets its top or bottom to a
//!   face.
//!
//! [`Tree::solve`] works the geometry out and flags what it cannot place
//! instead of guessing. Lengths in formulas are inches; solved geometry is
//! feet, like `ses_criteria::parts`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[cfg(test)]
pub mod rickert;
pub mod solve;
#[cfg(test)]
mod tests;

pub use solve::Solved;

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

#[cfg(test)]
pub fn face(node: &str, face: Face) -> FaceRef {
    FaceRef {
        node: node.to_string(),
        face,
    }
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
    /// Covers its assembly's plan rather than running along a line.
    pub fn layer(self) -> bool {
        matches!(self, Kind::Sheathing | Kind::Finish)
    }

    /// Its height comes from the roof it belongs to (it slopes).
    pub fn sloped(self) -> bool {
        matches!(self, Kind::Truss | Kind::Rafter)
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
    #[cfg(test)]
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
    #[cfg(test)]
    pub fn size(mut self, b: &str, d: &str) -> Self {
        self.b = b.into();
        self.d = d.into();
        self
    }
    #[cfg(test)]
    pub fn mark(mut self, m: &str) -> Self {
        self.mark = m.into();
        self
    }
    #[cfg(test)]
    pub fn spec(mut self, s: &str) -> Self {
        self.spec = s.into();
        self
    }
    #[cfg(test)]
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

    /// Which of the three things it fixes: run (ends), across, vertical.
    pub fn fixes(&self) -> &'static str {
        match self {
            Rel::Between { .. } => "run",
            Rel::Along { .. } | Rel::OffsetFrom { .. } | Rel::Repeats { .. } => "across",
            Rel::SitsOn { .. } | Rel::Flush { .. } => "vertical",
        }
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
    /// Function nodes: a named value worked out from other values
    /// (`floor1.joists1.d + floor1.sheathing.d`). Others read it by id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<ValueNode>,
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

impl Tree {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    #[cfg(test)]
    pub fn add(&mut self, n: Node) -> String {
        let id = n.id.clone();
        self.nodes.push(n);
        id
    }

    #[cfg(test)]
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

    pub fn value(&self, id: &str) -> Option<&ValueNode> {
        self.values.iter().find(|v| v.id == id)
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

    /// A number set on an assembly (inches), or `default`.
    pub fn assembly_num(&self, part: &str, key: &str, default: f64) -> f64 {
        self.assembly
            .get(part)
            .and_then(|m| m.get(key))
            .and_then(|v| crate::expr::eval(v, &Default::default()).ok())
            .unwrap_or(default)
    }
}
