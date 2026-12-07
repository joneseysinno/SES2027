//! The node editor's canvas (ADR 0019): the building tree drawn the way
//! Blender draws a node tree, but over our own graph.
//!
//! * **Scopes are the bigraph's place graph.** The building scope shows the
//!   assemblies; "Tab" into one shows its children, with a *From outside*
//!   node for the faces of things outside it that the children relate to
//!   (Blender's Group Input) and an *Exposes* node for the faces and values
//!   the outside reads (Group Output). Deeper nesting (a beam's plies)
//!   shows collapsed until entered.
//! * **Three kinds of edge.** A value edge (noodle) is a formula reading a
//!   name; a relationship edge joins a face to the relationship that names
//!   it; a relationship naming two or more faces is a hub (a hyperedge).
//! * **Regions are the higraph.** A region is drawn as a box round its
//!   members; regions overlap. Structural and architectural are two
//!   orthogonal bands of an assembly.
//!
//! Positions here are the canvas's, never the building's: the layout is
//! worked out from the graph (rank by what places what), and a node the
//! drafter dragged keeps a pin in [`EditorView`], which is stored apart from
//! the tree.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use serde::{Deserialize, Serialize};
use ses_criteria::parts::{Link as PartLink, PartKind, Structure};

use super::{Face, FaceRef, Node, RegionKind, Rel, Role, Solved, Tree};
use crate::expr::ft_in;

/// Where nodes were dragged to, per scope ("building" or an id). Canvas
/// pixels. Stored on the editor's view, never on a building node.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct EditorView {
    #[serde(default)]
    pub pins: BTreeMap<String, BTreeMap<String, [f64; 2]>>,
}

impl EditorView {
    pub fn pin(&mut self, scope: &str, node: &str, at: [f64; 2]) {
        self.pins
            .entry(scope.to_string())
            .or_default()
            .insert(node.to_string(), [at[0].round(), at[1].round()]);
    }
    pub fn clear(&mut self, scope: &str) {
        self.pins.remove(scope);
    }
}

/// The building, or inside an assembly or node.
pub const BUILDING: &str = "building";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A face: relationships attach here.
    Face,
    /// A stored value, typed or linked.
    Stored,
    /// Derived from the graph, read only.
    Derived,
    /// Checked by a calc or a code clause (a hexagon).
    Check,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Length,
    Load,
    Count,
    Ratio,
    Face,
    /// Where members meet (a detail sits here).
    Joint,
    Other,
}

impl Unit {
    pub fn colour(self) -> &'static str {
        match self {
            Unit::Length => "#4fb3ff",
            Unit::Load => "#ff9f43",
            Unit::Count => "#a3a3a3",
            Unit::Ratio => "#7bd88f",
            Unit::Face => "#e8e8e8",
            Unit::Joint => "#ff6fb5",
            Unit::Other => "#c7c7c7",
        }
    }
    /// What a value's name suggests (no unit is stored on a formula).
    pub fn of_name(name: &str) -> Unit {
        let n = name.rsplit('.').next().unwrap_or(name);
        if [
            "b", "d", "t", "spacing", "length", "offset", "first", "depth", "height", "past",
        ]
        .contains(&n)
            || n.ends_with("_d")
            || n.ends_with("_t")
            || n.ends_with("_ft")
            || n.ends_with("_in")
        {
            Unit::Length
        } else if n.contains("load") || n.contains("psf") || n == "live" || n == "dead" {
            Unit::Load
        } else if n.contains("count") {
            Unit::Count
        } else if n.contains("pitch") || n.contains("ratio") {
            Unit::Ratio
        } else {
            Unit::Other
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    L,
    R,
    /// A value row: an input on the left and an output on the right.
    Both,
}

/// One row of a node, with its socket(s).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Socket {
    /// Unique within the node: `rel:3`, `face:floor1.rimS@inside`,
    /// `val:d`, `num:joist_d`, `der:count`.
    pub key: String,
    pub label: String,
    pub shape: Shape,
    pub unit: Unit,
    pub side: Side,
    /// Shown on the row (a value, or "⇄ joist_d" for a link).
    pub value: String,
    /// Its value comes from an edge.
    pub linked: bool,
    /// Row centre, canvas px (set by the layout).
    pub y: f64,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxKind {
    Assembly,
    Element,
    Layer,
    Part,
    Opening,
    /// The assembly's numbers (a bundle).
    Numbers,
    /// Faces and values from outside the scope (Group Input).
    Outside,
    /// What the outside reads (Group Output).
    Exposes,
    /// A function node.
    Function,
    /// A relationship (a verb): reads faces and numbers on the left, fills
    /// a slot of the thing it places on the right.
    Relationship,
    /// A detail: how members are joined at a joint.
    Detail,
}

impl BoxKind {
    pub fn header(self) -> &'static str {
        match self {
            BoxKind::Assembly => "#1f5f5c",
            BoxKind::Element => "#3a5578",
            BoxKind::Layer => "#3f6b78",
            BoxKind::Part => "#555555",
            BoxKind::Opening => "#5c4a3a",
            BoxKind::Numbers => "#7a4a28",
            BoxKind::Outside | BoxKind::Exposes => "#3d3d3d",
            BoxKind::Function => "#5a3a6e",
            BoxKind::Relationship => "#2d4a4a",
            BoxKind::Detail => "#6e2f45",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CNode {
    /// Canvas id: a node, assembly or function id, or `@numbers`,
    /// `@outside`, `@exposes`.
    pub id: String,
    pub title: String,
    pub sub: String,
    pub kind: BoxKind,
    pub sockets: Vec<Socket>,
    pub flag: Option<String>,
    /// A pattern (repeats): drawn in a zone.
    pub pattern: bool,
    /// Has children: Tab (or double-click) goes in.
    pub inside: usize,
    pub architectural: bool,
    pub pinned: bool,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl CNode {
    pub fn sock(&self, key: &str) -> Option<&Socket> {
        self.sockets.iter().find(|s| s.key == key)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum EdgeKind {
    /// A formula reads a value; dashed when it is worked into a formula
    /// rather than taken as is.
    Value { dashed: bool, unit: Unit },
    /// A face into a relationship, or a relationship into the slot it
    /// fills.
    Rel { label: String, locked: bool },
    /// A joint into the detail that sits on it.
    Joint,
}

/// From a socket (output side) to a socket (input side).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CEdge {
    pub from: (String, String),
    pub to: (String, String),
    pub kind: EdgeKind,
}

/// A relationship naming two or more faces: a hyperedge.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CHub {
    pub label: String,
    pub locked: bool,
    /// The faces it names.
    pub faces: Vec<(String, String)>,
    /// The relationship's row on the node it places.
    pub to: (String, String),
    pub x: f64,
    pub y: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CRegion {
    pub id: String,
    pub name: String,
    pub kind: RegionKind,
    /// Worked out from the building (a structural storey), not stored.
    pub derived: bool,
    pub members: Vec<String>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Canvas {
    pub scope: String,
    /// Breadcrumbs: (scope, label) from the building down.
    pub path: Vec<(String, String)>,
    pub nodes: Vec<CNode>,
    pub edges: Vec<CEdge>,
    pub hubs: Vec<CHub>,
    pub regions: Vec<CRegion>,
    /// The y where the architectural band starts (orthogonal region).
    pub band: Option<f64>,
    pub width: f64,
    pub height: f64,
}

impl Canvas {
    pub fn node(&self, id: &str) -> Option<&CNode> {
        self.nodes.iter().find(|n| n.id == id)
    }
    /// A socket's point: left or right edge of its node.
    pub fn point(&self, (node, key): &(String, String), out: bool) -> Option<(f64, f64)> {
        let n = self.node(node)?;
        let s = n.sock(key)?;
        let right = match s.side {
            Side::L => false,
            Side::R => true,
            Side::Both => out,
        };
        Some((if right { n.x + n.w } else { n.x }, s.y))
    }
}

const W: f64 = 230.0;
const HEAD: f64 = 28.0;
const ROW: f64 = 22.0;
const COL: f64 = 300.0;
/// Width of a relationship (verb) node.
const WV: f64 = 190.0;
const GAP: f64 = 30.0;

/// A relationship's row label, its numbers worked out as `node` sees them.
fn short(t: &Tree, node: &str, rel: &Rel) -> String {
    let num = |f: &str| t.eval_for(node, f);
    match rel {
        Rel::Between { .. } => "runs between".into(),
        Rel::Along { flush, offset, .. } => match num(offset) {
            Some(o) if o != 0.0 => format!("along ({}) +{}", flush.label(), shown(Some(o))),
            _ => format!("along ({})", flush.label()),
        },
        Rel::OffsetFrom { offset, .. } => match num(offset) {
            Some(o) => format!("offset {}", ft_in(o)),
            None => format!("offset {offset}"),
        },
        Rel::Repeats { spacing, .. } => format!("repeats @ {}", shown(num(spacing))),
        Rel::SitsOn { .. } => "sits on".into(),
        Rel::Flush { own, .. } => format!("{} flush with", own.label()),
    }
}

fn face_key(f: &FaceRef) -> String {
    format!("face:{}@{}", f.node, face_slug(f.face))
}

fn face_slug(f: Face) -> &'static str {
    match f {
        Face::Top => "top",
        Face::Bottom => "bottom",
        Face::North => "north",
        Face::East => "east",
        Face::South => "south",
        Face::West => "west",
        Face::Inside => "inside",
        Face::Outside => "outside",
        Face::Start => "start",
        Face::End => "end",
        Face::Axis => "axis",
    }
}

/// Parse a face socket key back: `face:floor1.rimS@inside`.
pub fn face_of_key(key: &str) -> Option<FaceRef> {
    let (node, f) = key.strip_prefix("face:")?.rsplit_once('@')?;
    let face = Face::ALL.into_iter().find(|x| face_slug(*x) == f)?;
    Some(FaceRef {
        node: node.into(),
        face,
    })
}

fn shown(x: Option<f64>) -> String {
    match x {
        Some(v) if (v - v.round()).abs() < 1e-9 && v.abs() < 1e6 => format!("{v:.0}"),
        Some(v) => {
            let in16 = (v * 16.0).round() / 16.0;
            if (v - in16).abs() < 1e-6 {
                let whole = in16.trunc();
                let frac = ((in16 - whole) * 16.0).round() as i64;
                if frac == 0 {
                    format!("{whole:.0}")
                } else {
                    let (mut n, mut d) = (frac, 16);
                    while n % 2 == 0 {
                        n /= 2;
                        d /= 2;
                    }
                    if whole == 0.0 {
                        format!("{n}/{d}")
                    } else {
                        format!("{whole:.0} {n}/{d}")
                    }
                }
            } else {
                format!("{v:.3}")
            }
        }
        None => "?".into(),
    }
}

fn level_kind(n: &Node) -> BoxKind {
    match n.kind {
        super::Kind::Opening => BoxKind::Opening,
        k => match k.level() {
            super::Level::Element => BoxKind::Element,
            super::Level::Layer => BoxKind::Layer,
            super::Level::Part => BoxKind::Part,
        },
    }
}

impl Tree {
    /// The id under `scope` that `id` sits in (itself when it is a direct
    /// child), or `None` when it is outside the scope.
    fn visible_in(&self, s: &Structure, scope: &str, id: &str) -> Option<String> {
        if scope == BUILDING {
            if s.part(id).is_some() {
                return Some(id.to_string());
            }
            let a = self.assembly_of(id);
            return s.part(a).map(|_| a.to_string());
        }
        let mut at = id.to_string();
        for _ in 0..64 {
            let parent = if let Some(n) = self.node(&at) {
                n.parent.clone()
            } else if let Some(v) = self.value(&at) {
                v.parent.clone()
            } else {
                return None;
            };
            if parent == scope {
                return Some(at);
            }
            at = parent;
        }
        None
    }

    /// Breadcrumbs down to `scope`.
    pub fn path_to(&self, s: &Structure, scope: &str) -> Vec<(String, String)> {
        let mut out = vec![(BUILDING.to_string(), "Building".to_string())];
        if scope == BUILDING {
            return out;
        }
        let mut chain = Vec::new();
        let mut at = scope.to_string();
        for _ in 0..64 {
            chain.push((at.clone(), self.label_of(&at, s).to_string()));
            match self.node(&at) {
                Some(n) => at = n.parent.clone(),
                None => break,
            }
        }
        chain.reverse();
        out.extend(chain);
        out
    }

    /// Lay out one scope of the tree as a canvas.
    pub fn canvas(&self, s: &Structure, r: &Solved, scope: &str, view: &EditorView) -> Canvas {
        let mut c = if scope == BUILDING {
            self.building_canvas(s, r)
        } else {
            self.scope_canvas(s, r, scope)
        };
        c.scope = scope.to_string();
        c.path = self.path_to(s, scope);
        layout(&mut c, view.pins.get(scope));
        c
    }

    fn building_canvas(&self, s: &Structure, r: &Solved) -> Canvas {
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        let hubs = Vec::new();
        // Faces other parts sit on.
        let mut used: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for l in &s.links {
            match l {
                PartLink::On { lower, .. } => {
                    for x in lower {
                        used.entry(x.clone()).or_default().insert("top".into());
                    }
                }
                PartLink::Attached { host, .. } | PartLink::Beside { host, .. } => {
                    used.entry(host.clone()).or_default().insert("side".into());
                }
                PartLink::Held { support, .. } => {
                    used.entry(support.clone())
                        .or_default()
                        .insert("holds".into());
                }
            }
        }
        for p in &s.parts {
            let mut socks = Vec::new();
            let placed_by = s.links.iter().any(|l| l.placed() == p.id);
            let mut so = sock(
                "slot:place",
                "placed by",
                Shape::Derived,
                Unit::Face,
                Side::L,
            );
            so.linked = placed_by;
            if !placed_by {
                so.value = "fixed (the base)".into();
            }
            socks.push(so);
            if let Some(nums) = self.assembly.get(&p.id) {
                for (k, f) in nums {
                    if k == "mark" {
                        continue;
                    }
                    let mut so = sock(
                        &format!("num:{k}"),
                        k,
                        Shape::Stored,
                        Unit::of_name(k),
                        Side::R,
                    );
                    so.value = shown(crate::expr::eval(f, &Default::default()).ok());
                    socks.push(so);
                }
            }
            if let Some(d) = r.depths.get(&p.id) {
                let mut so = sock("der:depth", "depth", Shape::Derived, Unit::Length, Side::R);
                so.value = ft_in(d * 12.0);
                socks.push(so);
            }
            for f in used.get(&p.id).into_iter().flatten() {
                socks.push(sock(
                    &format!("face:{}@{f}", p.id),
                    f,
                    Shape::Face,
                    Unit::Face,
                    Side::R,
                ));
            }
            let inside = self.children(&p.id).len()
                + self.values.iter().filter(|v| v.parent == p.id).count();
            let flag = r.flags_for(&p.id).first().map(|f| f.text.clone());
            nodes.push(CNode {
                id: p.id.clone(),
                title: if p.name.is_empty() {
                    p.id.clone()
                } else {
                    p.name.clone()
                },
                sub: p.kind.label().to_string(),
                kind: BoxKind::Assembly,
                sockets: socks,
                flag,
                pattern: false,
                inside,
                architectural: false,
                pinned: false,
                x: 0.0,
                y: 0.0,
                w: W,
                h: 0.0,
            });
        }
        // Each relationship between assemblies is a verb node.
        for (i, l) in s.links.iter().enumerate() {
            let id = format!("plink:{i}");
            let faces: Vec<(String, String)> = match l {
                PartLink::On { lower, .. } => lower
                    .iter()
                    .map(|x| (x.clone(), format!("face:{x}@top")))
                    .collect(),
                PartLink::Attached { host, .. } | PartLink::Beside { host, .. } => {
                    vec![(host.clone(), format!("face:{host}@side"))]
                }
                PartLink::Held { support, .. } => {
                    vec![(support.clone(), format!("face:{support}@holds"))]
                }
            };
            let mut socks = Vec::new();
            for (j, f) in faces.iter().enumerate() {
                let mut so = sock(
                    &format!("f:{j}"),
                    self.label_of(&f.0, s),
                    Shape::Face,
                    Unit::Face,
                    Side::L,
                );
                so.linked = true;
                socks.push(so);
                edges.push(CEdge {
                    from: f.clone(),
                    to: (id.clone(), format!("f:{j}")),
                    kind: EdgeKind::Rel {
                        label: String::new(),
                        locked: false,
                    },
                });
            }
            let mut out = sock("out", "places", Shape::Derived, Unit::Face, Side::R);
            out.linked = true;
            socks.push(out);
            edges.push(CEdge {
                from: (id.clone(), "out".into()),
                to: (l.placed().to_string(), "slot:place".into()),
                kind: EdgeKind::Rel {
                    label: l.label().into(),
                    locked: false,
                },
            });
            nodes.push(CNode {
                id,
                title: l.label().into(),
                sub: "between assemblies".into(),
                kind: BoxKind::Relationship,
                sockets: socks,
                flag: None,
                pattern: false,
                inside: 0,
                architectural: false,
                pinned: false,
                x: 0.0,
                y: 0.0,
                w: WV,
                h: 0.0,
            });
        }
        // Stored regions, and the structural storeys worked out from the
        // building: a floor or roof and what it sits on.
        let mut regions: Vec<CRegion> = self
            .regions
            .iter()
            .map(|g| CRegion {
                id: g.id.clone(),
                name: g.name.clone(),
                kind: g.kind,
                derived: false,
                members: g
                    .members
                    .iter()
                    .filter_map(|m| self.visible_in(s, BUILDING, m))
                    .collect(),
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            })
            .collect();
        for p in &s.parts {
            if !matches!(p.kind, PartKind::Floor { .. } | PartKind::Roof { .. }) {
                continue;
            }
            let mut m = vec![p.id.clone()];
            for l in &s.links {
                if let PartLink::On { upper, lower } = l
                    && upper == &p.id
                {
                    m.extend(lower.iter().cloned());
                }
            }
            if m.len() > 1 {
                regions.push(CRegion {
                    id: format!("@storey:{}", p.id),
                    name: format!(
                        "Structural storey: {}",
                        if p.name.is_empty() { &p.id } else { &p.name }
                    ),
                    kind: RegionKind::Storey,
                    derived: true,
                    members: m,
                    x: 0.0,
                    y: 0.0,
                    w: 0.0,
                    h: 0.0,
                });
            }
        }
        // Columns by what bears on what: the foundation at the left, the
        // roofs at the right (the load path runs right to left).
        let mut c = Canvas {
            scope: BUILDING.into(),
            path: Vec::new(),
            nodes,
            edges,
            hubs,
            regions,
            band: None,
            width: 0.0,
            height: 0.0,
        };
        rank_layout(&mut c);
        c
    }

    fn scope_canvas(&self, s: &Structure, r: &Solved, scope: &str) -> Canvas {
        let kids: Vec<&Node> = self.children(scope);
        let fns: Vec<&super::ValueNode> =
            self.values.iter().filter(|v| v.parent == scope).collect();
        let mut nodes: Vec<CNode> = Vec::new();
        let mut edges = Vec::new();
        let hubs = Vec::new();
        // Faces and values from outside, and what the outside reads.
        let mut outside: Vec<Socket> = Vec::new();
        let mut exposes: Vec<Socket> = Vec::new();
        let mut seen_out = BTreeSet::new();
        let mut seen_exp = BTreeSet::new();
        let mut used_faces: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let vis = |id: &str| self.visible_in(s, scope, id);

        // Where a face lives on the canvas.
        let mut face_end = |f: &FaceRef, outside: &mut Vec<Socket>| -> (String, String) {
            let key = face_key(f);
            match vis(&f.node) {
                Some(owner) => {
                    used_faces
                        .entry(owner.clone())
                        .or_default()
                        .insert(key.clone());
                    (owner, key)
                }
                None => {
                    if seen_out.insert(key.clone()) {
                        let mut so = sock(
                            &key,
                            &format!("{} · {}", self.label_of(&f.node, s), f.face.label()),
                            Shape::Face,
                            Unit::Face,
                            Side::R,
                        );
                        so.label = so.label.replace("  ", " ");
                        outside.push(so);
                    }
                    ("@outside".into(), key)
                }
            }
        };

        // Relationships are nodes (verbs): the faces and numbers they read
        // come in on the left; the slot they fill goes out on the right.
        let mut verbs: Vec<(usize, String)> = Vec::new();
        for n in &kids {
            for (i, l) in self.links_of(&n.id) {
                let id = format!("rel:{i}");
                let mut socks = Vec::new();
                for (j, (f, nm)) in l
                    .rel
                    .faces()
                    .into_iter()
                    .zip(l.rel.slot_names())
                    .enumerate()
                {
                    let from = face_end(f, &mut outside);
                    let mut so = sock(&format!("f:{j}"), nm, Shape::Face, Unit::Face, Side::L);
                    so.value = f.face.label().to_string();
                    so.linked = true;
                    socks.push(so);
                    edges.push(CEdge {
                        from,
                        to: (id.clone(), format!("f:{j}")),
                        kind: EdgeKind::Rel {
                            label: String::new(),
                            locked: false,
                        },
                    });
                }
                for (pname, f) in l.rel.params() {
                    if f.trim().is_empty() {
                        continue;
                    }
                    let mut so = sock(
                        &format!("p:{pname}"),
                        pname,
                        Shape::Stored,
                        Unit::Length,
                        Side::L,
                    );
                    so.value = shown(self.eval_for(&n.id, f));
                    so.linked = !Tree::names_in(f).is_empty();
                    socks.push(so);
                }
                let mut out = sock("out", l.rel.fixes(), Shape::Derived, Unit::Face, Side::R);
                out.linked = true;
                socks.push(out);
                if let Some(j) = l.rel.joint() {
                    socks.push(sock("joint", j, Shape::Stored, Unit::Joint, Side::R));
                }
                edges.push(CEdge {
                    from: (id.clone(), "out".into()),
                    to: (n.id.clone(), format!("slot:{}", l.rel.fixes())),
                    kind: EdgeKind::Rel {
                        label: l.rel.label().into(),
                        locked: l.props.locked,
                    },
                });
                let mut sub = format!("sets {}", l.rel.fixes());
                if l.props.touches_only {
                    sub.push_str(" · touches only");
                }
                nodes.push(CNode {
                    id,
                    title: short(self, &n.id, &l.rel),
                    sub,
                    kind: BoxKind::Relationship,
                    sockets: socks,
                    flag: None,
                    pattern: false,
                    inside: 0,
                    architectural: n.role == Role::Architectural,
                    pinned: false,
                    x: 0.0,
                    y: 0.0,
                    w: WV,
                    h: 0.0,
                });
                verbs.push((i, n.id.clone()));
            }
        }
        // Faces of children that relationships outside the scope name.
        for n in &kids {
            let mut ids = vec![n.id.clone()];
            ids.extend(
                self.nodes
                    .iter()
                    .filter(|x| vis(&x.id).as_deref() == Some(n.id.as_str()) && x.id != n.id)
                    .map(|x| x.id.clone()),
            );
            for id in &ids {
                for (_, l) in self.used_by(id) {
                    if vis(&l.node).is_some() {
                        continue;
                    }
                    for f in l.rel.faces() {
                        if &f.node == id {
                            let key = face_key(f);
                            used_faces
                                .entry(n.id.clone())
                                .or_default()
                                .insert(key.clone());
                            if seen_exp.insert(key.clone()) {
                                exposes.push(sock(
                                    &key,
                                    &format!("{} · {}", self.label_of(&f.node, s), f.face.label()),
                                    Shape::Face,
                                    Unit::Face,
                                    Side::L,
                                ));
                                edges.push(CEdge {
                                    from: (n.id.clone(), key.clone()),
                                    to: ("@exposes".into(), key),
                                    kind: EdgeKind::Rel {
                                        label: String::new(),
                                        locked: false,
                                    },
                                });
                            }
                        }
                    }
                }
            }
        }
        // Values: what each formula reads.
        let asm = if s.part(scope).is_some() {
            scope.to_string()
        } else {
            self.assembly_of(scope).to_string()
        };
        let nums = self.assembly.get(&asm).cloned().unwrap_or_default();
        let mut numbers: Vec<Socket> = Vec::new();
        let value_edge = |reader: &str,
                          key: &str,
                          formula: &str,
                          outside: &mut Vec<Socket>,
                          edges: &mut Vec<CEdge>,
                          own: &BTreeMap<String, String>| {
            let bare = Tree::names_in(formula);
            let single = bare.len() == 1 && formula.trim() == bare[0];
            for nm in bare {
                if own.contains_key(&nm) && nm != key {
                    continue;
                }
                let unit = Unit::of_name(&nm);
                let from = if let Some(v) = self.value(&nm) {
                    match vis(&v.id) {
                        Some(o) if o == v.id => Some((o, "val:out".to_string())),
                        _ => None,
                    }
                } else if let Some((id, k)) = nm.rsplit_once('.')
                    && self.node(id).is_some()
                {
                    match vis(id) {
                        Some(o) if o == id => Some((o, format!("val:{k}"))),
                        _ => None,
                    }
                } else if nums.contains_key(&nm) {
                    Some(("@numbers".to_string(), format!("num:{nm}")))
                } else {
                    None
                };
                let from = match from {
                    Some(f) => f,
                    None => {
                        let k = format!("ext:{nm}");
                        if !outside.iter().any(|o| o.key == k) {
                            let mut so = sock(&k, &nm, Shape::Stored, unit, Side::R);
                            so.value = shown(self.value_of(reader, &nm));
                            outside.push(so);
                        }
                        ("@outside".to_string(), k)
                    }
                };
                edges.push(CEdge {
                    from,
                    to: (reader.to_string(), format!("val:{key}")),
                    kind: EdgeKind::Value {
                        dashed: !single,
                        unit,
                    },
                });
            }
        };
        // The numbers relationships read.
        for (i, placed) in &verbs {
            let l = &self.links[*i];
            let n = self.node(placed);
            let own = n.map(|n| n.params.clone()).unwrap_or_default();
            for (pname, f) in l.rel.params() {
                if f.trim().is_empty() {
                    continue;
                }
                let before = edges.len();
                value_edge(placed, pname, f, &mut outside, &mut edges, &own);
                for e in &mut edges[before..] {
                    e.to = (format!("rel:{i}"), format!("p:{pname}"));
                }
            }
        }
        for n in &kids {
            // Slots: what places it, filled by relationships on the left.
            let fixed: BTreeSet<&str> = self
                .links_of(&n.id)
                .iter()
                .map(|(_, l)| l.rel.fixes())
                .collect();
            let mut socks: Vec<Socket> = ["run", "across", "vertical"]
                .into_iter()
                .map(|slot| {
                    let mut so = sock(
                        &format!("slot:{slot}"),
                        slot,
                        Shape::Derived,
                        Unit::Face,
                        Side::L,
                    );
                    so.linked = fixed.contains(slot);
                    if !so.linked {
                        so.value = "from its assembly".into();
                    }
                    so
                })
                .collect();
            for (k, f) in Tree::fields(n) {
                if f.trim().is_empty() {
                    continue;
                }
                let names = Tree::names_in(&f);
                let mut so = sock(
                    &format!("val:{k}"),
                    &k,
                    Shape::Stored,
                    Unit::of_name(&k),
                    Side::Both,
                );
                let v = self.eval_for(&n.id, &f);
                so.linked = !names.is_empty();
                so.value = if names.len() == 1 && f.trim() == names[0] {
                    format!("⇄ {}", shown(v))
                } else {
                    shown(v)
                };
                socks.push(so);
                value_edge(&n.id, &k, &f, &mut outside, &mut edges, &n.params);
            }
            if let Some(m) = r.members.get(&n.id) {
                if m.stations.len() > 1 {
                    let mut so = sock("der:count", "count", Shape::Derived, Unit::Count, Side::R);
                    so.value = m.stations.len().to_string();
                    socks.push(so);
                }
                if m.end > m.start {
                    let mut so = sock("der:run", "run", Shape::Derived, Unit::Length, Side::R);
                    so.value = ft_in((m.end - m.start) * 12.0);
                    socks.push(so);
                }
            }
            for key in used_faces.get(&n.id).into_iter().flatten() {
                let f = face_of_key(key);
                let label = match &f {
                    Some(f) if f.node == n.id => f.face.label().to_string(),
                    Some(f) => format!("{} · {}", self.label_of(&f.node, s), f.face.label()),
                    None => key.clone(),
                };
                socks.push(sock(key, &label, Shape::Face, Unit::Face, Side::R));
            }
            let inside = self.children(&n.id).len()
                + self.values.iter().filter(|v| v.parent == n.id).count()
                + self.details.iter().filter(|d| d.parent == n.id).count();
            nodes.push(CNode {
                id: n.id.clone(),
                title: n.label().to_string(),
                sub: [n.kind.label(), n.spec.as_str()]
                    .iter()
                    .filter(|x| !x.is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" · "),
                kind: level_kind(n),
                sockets: socks,
                flag: r.flags_for(&n.id).first().map(|f| f.text.clone()),
                pattern: self
                    .links_of(&n.id)
                    .iter()
                    .any(|(_, l)| matches!(l.rel, Rel::Repeats { .. })),
                inside,
                architectural: n.role == Role::Architectural,
                pinned: false,
                x: 0.0,
                y: 0.0,
                w: W,
                h: 0.0,
            });
        }
        for v in &fns {
            let mut socks = Vec::new();
            for nm in Tree::names_in(&v.formula) {
                let mut so = sock(
                    &format!("in:{nm}"),
                    &nm,
                    Shape::Stored,
                    Unit::of_name(&nm),
                    Side::L,
                );
                so.value = shown(self.value_of(&v.id, &nm));
                so.linked = true;
                socks.push(so);
            }
            let mut out = sock(
                "val:out",
                "=",
                Shape::Derived,
                Unit::of_name(&v.id),
                Side::R,
            );
            out.value = shown(self.eval_for(&v.id, &v.formula));
            socks.push(out);
            let before = edges.len();
            value_edge(
                &v.id,
                "out",
                &v.formula,
                &mut outside,
                &mut edges,
                &BTreeMap::new(),
            );
            for e in &mut edges[before..] {
                let nm = e
                    .from
                    .1
                    .trim_start_matches("num:")
                    .trim_start_matches("ext:")
                    .to_string();
                let nm = if e.from.1.starts_with("val:") {
                    if e.from.1 == "val:out" {
                        e.from.0.clone()
                    } else {
                        format!("{}.{}", e.from.0, &e.from.1[4..])
                    }
                } else {
                    nm
                };
                e.to.1 = format!("in:{nm}");
                if let EdgeKind::Value { dashed, .. } = &mut e.kind {
                    *dashed = false;
                }
            }
            nodes.push(CNode {
                id: v.id.clone(),
                title: v.label().to_string(),
                sub: format!("= {}", v.formula),
                kind: BoxKind::Function,
                sockets: socks,
                flag: None,
                pattern: false,
                inside: 0,
                architectural: false,
                pinned: false,
                x: 0.0,
                y: 0.0,
                w: W,
                h: 0.0,
            });
        }
        // Detail nodes: a joint in, a schedule line and a check out.
        for d in self.details.iter().filter(|d| d.parent == scope) {
            let mut socks = Vec::new();
            let joint = self.joint_of(d);
            let mut so = sock("joint", "joint", Shape::Stored, Unit::Joint, Side::L);
            so.linked = joint.is_some();
            so.value = joint
                .and_then(|i| self.links[i].rel.joint())
                .unwrap_or("not at a joint")
                .to_string();
            socks.push(so);
            for (k, m) in d.at.iter().enumerate() {
                let mut so = sock(
                    &format!("at:{k}"),
                    if k == 0 { "member" } else { "meets" },
                    Shape::Face,
                    Unit::Face,
                    Side::L,
                );
                so.value = self.label_of(m, s).to_string();
                so.linked = true;
                socks.push(so);
            }
            let mut so = sock("schedule", "schedule", Shape::Stored, Unit::Other, Side::R);
            so.value = trim(&d.fastener(), 18);
            socks.push(so);
            let mut so = sock("check", "checked by", Shape::Check, Unit::Ratio, Side::R);
            so.value = match d.library().map(|x| &x.capacity) {
                Some(ses_framing::detail::Capacity::NotSet) | None => "not set".into(),
                Some(ses_framing::detail::Capacity::None) => "n/a".into(),
                Some(ses_framing::detail::Capacity::Allowable { lb }) => format!("{lb:.0} lb"),
                Some(ses_framing::detail::Capacity::Bearing { .. }) => "bearing (NDS 3.10)".into(),
            };
            socks.push(so);
            if let Some(i) = joint
                && visible_verb(&nodes, i)
            {
                edges.push(CEdge {
                    from: (format!("rel:{i}"), "joint".into()),
                    to: (d.id.clone(), "joint".into()),
                    kind: EdgeKind::Joint,
                });
            }
            nodes.push(CNode {
                id: d.id.clone(),
                title: d.label(),
                sub: "detail".into(),
                kind: BoxKind::Detail,
                sockets: socks,
                flag: joint
                    .is_none()
                    .then(|| "Not at a joint: pick the members it joins".to_string()),
                pattern: false,
                inside: 0,
                architectural: false,
                pinned: false,
                x: 0.0,
                y: 0.0,
                w: W,
                h: 0.0,
            });
        }
        if let Some(d) = r.depths.get(scope) {
            let mut so = sock(
                "der:depth",
                "depth (from members)",
                Shape::Derived,
                Unit::Length,
                Side::L,
            );
            so.value = ft_in(d * 12.0);
            exposes.push(so);
        }
        // The numbers bundle, the outside, and what is exposed.
        for (k, f) in &nums {
            if k == "mark" {
                continue;
            }
            let mut so = sock(
                &format!("num:{k}"),
                k,
                Shape::Stored,
                Unit::of_name(k),
                Side::R,
            );
            so.value = shown(crate::expr::eval(f, &Default::default()).ok());
            numbers.push(so);
        }
        let mut extra = Vec::new();
        if !numbers.is_empty() {
            extra.push(frame(
                "@numbers",
                &format!("{} numbers", self.label_of(&asm, s)),
                "bundle on the assembly",
                BoxKind::Numbers,
                numbers,
            ));
        }
        if !outside.is_empty() {
            extra.push(frame(
                "@outside",
                "From outside",
                "faces and values of other nodes",
                BoxKind::Outside,
                outside,
            ));
        }
        if !exposes.is_empty() {
            extra.push(frame(
                "@exposes",
                &format!("{} exposes", self.label_of(scope, s)),
                "what the outside reads",
                BoxKind::Exposes,
                exposes,
            ));
        }
        nodes.extend(extra);
        let regions = self
            .regions
            .iter()
            .filter_map(|g| {
                let members: Vec<String> = g
                    .members
                    .iter()
                    .filter_map(|m| vis(m))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                (!members.is_empty()).then(|| CRegion {
                    id: g.id.clone(),
                    name: g.name.clone(),
                    kind: g.kind,
                    derived: false,
                    members,
                    x: 0.0,
                    y: 0.0,
                    w: 0.0,
                    h: 0.0,
                })
            })
            .collect();
        let mut c = Canvas {
            scope: scope.into(),
            path: Vec::new(),
            nodes,
            edges,
            hubs,
            regions,
            band: None,
            width: 0.0,
            height: 0.0,
        };
        rank_layout(&mut c);
        c
    }
}

fn visible_verb(nodes: &[CNode], i: usize) -> bool {
    let id = format!("rel:{i}");
    nodes.iter().any(|n| n.id == id)
}

fn sock(key: &str, label: &str, shape: Shape, unit: Unit, side: Side) -> Socket {
    Socket {
        key: key.into(),
        label: label.into(),
        shape,
        unit,
        side,
        value: String::new(),
        linked: false,
        y: 0.0,
    }
}

fn frame(id: &str, title: &str, sub: &str, kind: BoxKind, sockets: Vec<Socket>) -> CNode {
    CNode {
        id: id.into(),
        title: title.into(),
        sub: sub.into(),
        kind,
        sockets,
        flag: None,
        pattern: false,
        inside: 0,
        architectural: false,
        pinned: false,
        x: 0.0,
        y: 0.0,
        w: W,
        h: 0.0,
    }
}

fn height(n: &CNode) -> f64 {
    HEAD + 4.0
        + if n.sub.is_empty() { 0.0 } else { ROW }
        + n.sockets.len() as f64 * ROW
        + if n.inside > 0 { ROW } else { 0.0 }
        + 8.0
}

/// Columns by rank: a node is right of what places it or feeds it. The
/// numbers and the outside are first, what is exposed last; the
/// architectural band sits under the structural one.
fn rank_layout(c: &mut Canvas) {
    let ids: Vec<String> = c.nodes.iter().map(|n| n.id.clone()).collect();
    let mut deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for e in &c.edges {
        if e.to.0 != "@exposes" && e.from.0 != e.to.0 {
            deps.entry(e.to.0.clone())
                .or_default()
                .insert(e.from.0.clone());
        }
    }
    for h in &c.hubs {
        for f in &h.faces {
            if f.0 != h.to.0 {
                deps.entry(h.to.0.clone()).or_default().insert(f.0.clone());
            }
        }
    }
    let mut rank: BTreeMap<String, usize> = ids.iter().map(|i| (i.clone(), 0)).collect();
    for _ in 0..ids.len().min(40) {
        let mut changed = false;
        for id in &ids {
            if id.starts_with('@') {
                continue;
            }
            let r = deps
                .get(id)
                .map(|d| {
                    d.iter()
                        .filter_map(|x| rank.get(x))
                        .map(|x| x + 1)
                        .max()
                        .unwrap_or(1)
                })
                .unwrap_or(1)
                .max(1);
            if rank[id] != r {
                rank.insert(id.clone(), r.min(12));
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    // A relationship sits just left of what it places (not as far left as
    // it could go), so each verb is next to the thing it reads into.
    let mut outs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (to, from) in &deps {
        for f in from {
            outs.entry(f.clone()).or_default().insert(to.clone());
        }
    }
    for n in &c.nodes {
        if n.kind != BoxKind::Relationship {
            continue;
        }
        if let Some(t) = outs
            .get(&n.id)
            .and_then(|t| t.iter().filter_map(|x| rank.get(x)).min())
            && *t > 1
        {
            let lo = rank[&n.id];
            rank.insert(n.id.clone(), (*t - 1).max(lo));
        }
    }
    let last = rank.values().cloned().max().unwrap_or(0) + 1;
    rank.insert("@exposes".into(), last);
    let mut cols: BTreeMap<(bool, usize), Vec<usize>> = BTreeMap::new();
    for (i, n) in c.nodes.iter().enumerate() {
        cols.entry((n.architectural, rank[&n.id]))
            .or_default()
            .push(i);
    }
    // Order each column by where its neighbours sit (barycentre sweeps),
    // so wires cross less.
    let mut pos: BTreeMap<String, f64> = BTreeMap::new();
    for list in cols.values() {
        for (k, i) in list.iter().enumerate() {
            pos.insert(c.nodes[*i].id.clone(), k as f64);
        }
    }
    let keys: Vec<(bool, usize)> = cols.keys().cloned().collect();
    for sweep in 0..6 {
        let order: Vec<&(bool, usize)> = if sweep % 2 == 0 {
            keys.iter().collect()
        } else {
            keys.iter().rev().collect()
        };
        for key in order {
            let list = cols.get_mut(key).unwrap();
            let mut scored: Vec<(f64, usize)> = list
                .iter()
                .enumerate()
                .map(|(k, i)| {
                    let id = &c.nodes[*i].id;
                    let near: Vec<f64> = if sweep % 2 == 0 {
                        deps.get(id)
                            .into_iter()
                            .flatten()
                            .filter_map(|x| pos.get(x))
                            .cloned()
                            .collect()
                    } else {
                        outs.get(id)
                            .into_iter()
                            .flatten()
                            .filter_map(|x| pos.get(x))
                            .cloned()
                            .collect()
                    };
                    let b = if near.is_empty() {
                        k as f64
                    } else {
                        near.iter().sum::<f64>() / near.len() as f64
                    };
                    (b, *i)
                })
                .collect();
            scored.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            *list = scored.iter().map(|x| x.1).collect();
            for (k, i) in list.iter().enumerate() {
                pos.insert(c.nodes[*i].id.clone(), k as f64);
            }
        }
    }
    let mut bottom: f64 = 0.0;
    for arch in [false, true] {
        let top = if arch { bottom + 80.0 } else { 60.0 };
        if arch && c.nodes.iter().any(|n| n.architectural) {
            c.band = Some(top - 40.0);
        }
        for ((a, r), list) in &cols {
            if *a != arch {
                continue;
            }
            let mut y = top;
            for i in list {
                let n = &mut c.nodes[*i];
                n.h = height(n);
                n.x = 40.0 + *r as f64 * COL;
                n.y = y;
                y += n.h + GAP;
                if !arch {
                    bottom = bottom.max(y);
                }
            }
        }
    }
}

/// Finish the layout: pins, socket rows, hubs, regions, size.
fn layout(c: &mut Canvas, pins: Option<&BTreeMap<String, [f64; 2]>>) {
    for n in &mut c.nodes {
        n.h = height(n);
        if let Some(p) = pins.and_then(|p| p.get(&n.id)) {
            n.x = p[0];
            n.y = p[1];
            n.pinned = true;
        }
        let mut y = n.y + HEAD + 4.0 + if n.sub.is_empty() { 0.0 } else { ROW };
        for s in &mut n.sockets {
            s.y = y + ROW / 2.0;
            y += ROW;
        }
    }
    let mut hubs = std::mem::take(&mut c.hubs);
    for h in &mut hubs {
        let to = c.point(&h.to, false).unwrap_or((0.0, 0.0));
        let pts: Vec<(f64, f64)> = h.faces.iter().filter_map(|f| c.point(f, true)).collect();
        let (sx, sy) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
        let k = pts.len().max(1) as f64;
        h.x = ((sx / k) + to.0) / 2.0;
        h.y = ((sy / k) + to.1) / 2.0;
        if (h.x - to.0).abs() < 30.0 {
            h.x = to.0 - 40.0;
        }
    }
    c.hubs = hubs;
    let mut regions = std::mem::take(&mut c.regions);
    for (i, g) in regions.iter_mut().enumerate() {
        let boxes: Vec<&CNode> = g.members.iter().filter_map(|m| c.node(m)).collect();
        if boxes.is_empty() {
            continue;
        }
        let pad = 14.0 + (i % 3) as f64 * 10.0;
        let x0 = boxes.iter().map(|b| b.x).fold(f64::MAX, f64::min) - pad;
        let y0 = boxes.iter().map(|b| b.y).fold(f64::MAX, f64::min) - pad - 18.0;
        let x1 = boxes.iter().map(|b| b.x + b.w).fold(f64::MIN, f64::max) + pad;
        let y1 = boxes.iter().map(|b| b.y + b.h).fold(f64::MIN, f64::max) + pad;
        g.x = x0;
        g.y = y0;
        g.w = x1 - x0;
        g.h = y1 - y0;
    }
    c.regions = regions;
    c.width = c.nodes.iter().map(|n| n.x + n.w).fold(600.0, f64::max) + 80.0;
    c.height = c
        .nodes
        .iter()
        .map(|n| n.y + n.h)
        .chain(c.regions.iter().map(|g| g.y + g.h))
        .fold(400.0, f64::max)
        + 60.0;
}

pub fn region_colour(k: RegionKind) -> &'static str {
    match k {
        RegionKind::Diaphragm => "#ff6fb5",
        RegionKind::Lateral => "#ff6fb5",
        RegionKind::Storey => "#5ee0e0",
        RegionKind::LoadPath => "#7bd88f",
        RegionKind::Fire => "#ff5a4f",
        RegionKind::Other => "#c7b6ff",
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn trim(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(n.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

fn socket_svg(o: &mut String, x: f64, y: f64, s: &Socket, node: &str, out: bool) {
    let c = s.unit.colour();
    let _ = write!(
        o,
        r##"<g class="sock" data-node="{}" data-sock="{}" data-out="{}">"##,
        esc(node),
        esc(&s.key),
        if out { 1 } else { 0 }
    );
    let _ = match s.shape {
        Shape::Face => write!(
            o,
            r##"<rect x="{:.1}" y="{:.1}" width="10" height="10" fill="{c}" stroke="#121212" stroke-width="1.5"/>"##,
            x - 5.0,
            y - 5.0
        ),
        Shape::Stored => write!(
            o,
            r##"<circle cx="{x:.1}" cy="{y:.1}" r="5" fill="{}" stroke="{c}" stroke-width="2"/>"##,
            if s.linked || out { c } else { "#2f2f2f" }
        ),
        Shape::Derived => write!(
            o,
            r##"<path d="M{x:.1} {:.1}L{:.1} {y:.1}L{x:.1} {:.1}L{:.1} {y:.1}Z" fill="{c}" stroke="#121212" stroke-width="1.5"/>"##,
            y - 6.0,
            x + 6.0,
            y + 6.0,
            x - 6.0
        ),
        Shape::Check => write!(
            o,
            r##"<path d="M{:.1} {y:.1}L{:.1} {:.1}L{:.1} {:.1}L{:.1} {y:.1}L{:.1} {:.1}L{:.1} {:.1}Z" fill="{c}" stroke="#121212" stroke-width="1.5"/>"##,
            x - 6.0,
            x - 3.0,
            y - 5.0,
            x + 3.0,
            y - 5.0,
            x + 6.0,
            x + 3.0,
            y + 5.0,
            x - 3.0,
            y + 5.0
        ),
    };
    // A wider, invisible target for the pointer.
    let _ = write!(
        o,
        r##"<circle cx="{x:.1}" cy="{y:.1}" r="10" fill="transparent"/></g>"##
    );
}

fn curve(a: (f64, f64), b: (f64, f64)) -> String {
    let dx = ((b.0 - a.0).abs() * 0.5).max(40.0);
    format!(
        "M{:.1} {:.1}C{:.1} {:.1} {:.1} {:.1} {:.1} {:.1}",
        a.0,
        a.1,
        a.0 + dx,
        a.1,
        b.0 - dx,
        b.1,
        b.0,
        b.1
    )
}

fn pill(o: &mut String, x: f64, y: f64, text: &str, stroke: &str) {
    if text.is_empty() {
        return;
    }
    let w = 7.0 * text.chars().count() as f64 + 18.0;
    let _ = write!(
        o,
        r##"<rect x="{:.1}" y="{:.1}" width="{w:.1}" height="20" rx="10" fill="#3a3a3a" stroke="{stroke}" stroke-width="1.2"/><text x="{x:.1}" y="{:.1}" font-size="11.5" fill="#eaeaea" text-anchor="middle">{}</text>"##,
        x - w / 2.0,
        y - 10.0,
        y + 4.0,
        esc(text)
    );
}

/// The canvas as SVG for the editor (dark, Blender-like). `picked` is
/// outlined. Groups carry `data-node`, sockets `data-sock`, so the page
/// can pick, drag, enter and wire.
pub fn canvas_svg(c: &Canvas, picked: Option<&str>) -> String {
    let mut o = String::new();
    let _ = write!(
        o,
        r##"<svg xmlns="http://www.w3.org/2000/svg" class="ne-canvas" data-w="{:.0}" data-h="{:.0}" font-family="DejaVu Sans, Segoe UI, Arial, sans-serif"><defs><pattern id="ne-grid" width="24" height="24" patternUnits="userSpaceOnUse"><circle cx="1" cy="1" r="1" fill="#2a2a2a"/></pattern></defs><rect class="ne-bg" x="-5000" y="-5000" width="20000" height="20000" fill="#1d1d1d"/><rect x="-5000" y="-5000" width="20000" height="20000" fill="url(#ne-grid)" pointer-events="none"/><g id="ne-root">"##,
        c.width, c.height
    );
    // Orthogonal regions: structural above, architectural below.
    if let Some(y) = c.band {
        let _ = write!(
            o,
            r##"<line x1="-2000" y1="{y:.1}" x2="{:.1}" y2="{y:.1}" stroke="#8a8a8a" stroke-width="1.5" stroke-dasharray="10 7"/><text x="20" y="{:.1}" font-size="11.5" font-weight="700" fill="#8a8a8a">ARCHITECTURAL (orthogonal region: finishes, not in the building height)</text><text x="20" y="40" font-size="11.5" font-weight="700" fill="#8a8a8a">STRUCTURAL</text>"##,
            c.width + 2000.0,
            y + 20.0
        );
    }
    // Pattern zones.
    for n in c.nodes.iter().filter(|n| n.pattern) {
        let _ = write!(
            o,
            r##"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="10" fill="#6b4fa0" fill-opacity="0.22" stroke="#8f74c9" stroke-width="1.5"/><text x="{:.1}" y="{:.1}" font-size="10.5" font-weight="700" fill="#b9a4ec">PATTERN (one record)</text>"##,
            n.x - 12.0,
            n.y - 24.0,
            n.w + 24.0,
            n.h + 36.0,
            n.x - 4.0,
            n.y - 10.0
        );
    }
    // Regions (higraph blobs).
    for (i, g) in c.regions.iter().enumerate() {
        if g.w <= 0.0 {
            continue;
        }
        let col = region_colour(g.kind);
        let dash = if g.derived {
            r##" stroke-dasharray="9 6""##
        } else {
            ""
        };
        let _ = write!(
            o,
            r##"<g class="ne-region" data-region="{}"><rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="22" fill="{col}" fill-opacity="0.06" stroke="{col}" stroke-width="2"{dash}/><text x="{:.1}" y="{:.1}" font-size="12.5" font-weight="700" fill="{col}">{}</text></g>"##,
            esc(&g.id),
            g.x,
            g.y,
            g.w,
            g.h,
            g.x + 14.0,
            if g.derived {
                g.y + g.h - 8.0
            } else {
                g.y + 18.0 + (i % 2) as f64 * 15.0
            },
            esc(&g.name)
        );
    }
    // Edges under the nodes.
    let mut labels = String::new();
    for e in &c.edges {
        let (Some(a), Some(b)) = (c.point(&e.from, true), c.point(&e.to, false)) else {
            continue;
        };
        match &e.kind {
            EdgeKind::Value { dashed, unit } => {
                let _ = write!(
                    o,
                    r##"<path class="ne-edge ne-val" d="{}" fill="none" stroke="{}" stroke-width="2.4"{} opacity="0.95"/>"##,
                    curve(a, b),
                    unit.colour(),
                    if *dashed {
                        r##" stroke-dasharray="7 5""##
                    } else {
                        ""
                    }
                );
            }
            EdgeKind::Rel { label, locked } => {
                let _ = write!(
                    o,
                    r##"<path class="ne-edge ne-rel" d="{}" fill="none" stroke="#bdbdbd" stroke-width="2"/>"##,
                    curve(a, b)
                );
                let _ = label;
                if *locked {
                    labels.push_str(r##"<g class="ne-rel">"##);
                    pill(
                        &mut labels,
                        (a.0 + b.0) / 2.0,
                        (a.1 + b.1) / 2.0,
                        "🔒",
                        "#ffd23f",
                    );
                    labels.push_str("</g>");
                }
            }
            EdgeKind::Joint => {
                let _ = write!(
                    o,
                    r##"<path class="ne-edge ne-rel" d="{}" fill="none" stroke="{}" stroke-width="2.4"/>"##,
                    curve(a, b),
                    Unit::Joint.colour()
                );
            }
        }
    }
    for h in &c.hubs {
        for f in &h.faces {
            if let Some(p) = c.point(f, true) {
                let _ = write!(
                    o,
                    r##"<path class="ne-rel" d="M{:.1} {:.1}L{:.1} {:.1}" stroke="#bdbdbd" stroke-width="2" fill="none"/>"##,
                    p.0, p.1, h.x, h.y
                );
            }
        }
        if let Some(p) = c.point(&h.to, false) {
            let _ = write!(
                o,
                r##"<path class="ne-rel" d="M{:.1} {:.1}L{:.1} {:.1}" stroke="#bdbdbd" stroke-width="2" fill="none"/>"##,
                h.x, h.y, p.0, p.1
            );
        }
        labels.push_str(r##"<g class="ne-rel">"##);
        let _ = write!(
            labels,
            r##"<path d="M{:.1} {:.1}L{:.1} {:.1}L{:.1} {:.1}L{:.1} {:.1}Z" fill="#3a3a3a" stroke="#bdbdbd" stroke-width="1.6"/>"##,
            h.x,
            h.y - 9.0,
            h.x + 9.0,
            h.y,
            h.x,
            h.y + 9.0,
            h.x - 9.0,
            h.y
        );
        if h.locked {
            pill(&mut labels, h.x + 26.0, h.y, "🔒", "#ffd23f");
        }
        labels.push_str("</g>");
    }
    // Nodes.
    for n in &c.nodes {
        let pick = picked == Some(n.id.as_str());
        let outline = if pick {
            "#ffffff"
        } else if n.flag.is_some() {
            "#ff8c3a"
        } else {
            "#121212"
        };
        let dash = if matches!(n.kind, BoxKind::Outside | BoxKind::Exposes) {
            r##" stroke-dasharray="5 4""##
        } else {
            ""
        };
        let _ = write!(
            o,
            r##"<g class="ne-node" data-node="{id}" data-inside="{inside}"><rect class="ne-body" x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="7" fill="#2f2f2f" stroke="{outline}" stroke-width="{sw}"{dash}/><path class="ne-head" d="M{x:.1} {y7:.1}a7 7 0 0 1 7 -7h{wi:.1}a7 7 0 0 1 7 7v{hh:.1}h-{w:.1}z" fill="{head}"/><text x="{tx:.1}" y="{ty:.1}" font-size="13" font-weight="600" fill="#f2f2f2" pointer-events="none">{title}</text>"##,
            id = esc(&n.id),
            inside = n.inside,
            x = n.x,
            y = n.y,
            w = n.w,
            h = n.h,
            sw = if pick || n.flag.is_some() { 2.0 } else { 1.5 },
            y7 = n.y + 7.0,
            wi = n.w - 14.0,
            hh = HEAD - 7.0,
            head = n.kind.header(),
            tx = n.x + 10.0,
            ty = n.y + 18.0,
            title = esc(&trim(&n.title, 28)),
        );
        if n.pinned {
            let _ = write!(
                o,
                r##"<circle cx="{:.1}" cy="{:.1}" r="3" fill="#ffd23f"/>"##,
                n.x + n.w - 10.0,
                n.y + 14.0
            );
        }
        if let Some(f) = &n.flag {
            let _ = write!(
                o,
                r##"<g><title>{}</title><path d="M{:.1} {:.1}l8 -14l8 14z" fill="#ff8c3a"/></g>"##,
                esc(f),
                n.x + n.w - 34.0,
                n.y + 21.0
            );
        }
        let mut y = n.y + HEAD + 4.0;
        if !n.sub.is_empty() {
            let _ = write!(
                o,
                r##"<text x="{:.1}" y="{:.1}" font-size="11.5" font-style="italic" fill="#8f8f8f" pointer-events="none">{}</text>"##,
                n.x + 10.0,
                y + 15.0,
                esc(&trim(&n.sub, 34))
            );
            y += ROW;
        }
        for s in &n.sockets {
            let yy = s.y;
            match s.side {
                Side::L => {
                    socket_svg(&mut o, n.x, yy, s, &n.id, false);
                    let _ = write!(
                        o,
                        r##"<text x="{:.1}" y="{:.1}" font-size="12" fill="#d6d6d6" pointer-events="none">{}</text>"##,
                        n.x + 12.0,
                        yy + 4.5,
                        esc(&trim(&s.label, 26))
                    );
                    if !s.value.is_empty() {
                        let _ = write!(
                            o,
                            r##"<text x="{:.1}" y="{:.1}" font-size="12" fill="#9fd3ff" text-anchor="end" pointer-events="none">{}</text>"##,
                            n.x + n.w - 10.0,
                            yy + 4.5,
                            esc(&s.value)
                        );
                    }
                }
                Side::R => {
                    socket_svg(&mut o, n.x + n.w, yy, s, &n.id, true);
                    let _ = write!(
                        o,
                        r##"<text x="{:.1}" y="{:.1}" font-size="12" fill="#d6d6d6" text-anchor="end" pointer-events="none">{}</text>"##,
                        n.x + n.w - 12.0,
                        yy + 4.5,
                        esc(&trim(&s.label, 26))
                    );
                    if !s.value.is_empty() {
                        let _ = write!(
                            o,
                            r##"<text x="{:.1}" y="{:.1}" font-size="12" fill="#9fd3ff" pointer-events="none">{}</text>"##,
                            n.x + 10.0,
                            yy + 4.5,
                            esc(&s.value)
                        );
                    }
                }
                Side::Both => {
                    socket_svg(&mut o, n.x, yy, s, &n.id, false);
                    socket_svg(&mut o, n.x + n.w, yy, s, &n.id, true);
                    let _ = write!(
                        o,
                        r##"<text x="{:.1}" y="{:.1}" font-size="12" fill="#d6d6d6" pointer-events="none">{}</text>"##,
                        n.x + 12.0,
                        yy + 4.5,
                        esc(&s.label)
                    );
                    let _ = write!(
                        o,
                        r##"<text x="{:.1}" y="{:.1}" font-size="12" fill="{}" text-anchor="end" pointer-events="none">{}</text>"##,
                        n.x + n.w - 12.0,
                        yy + 4.5,
                        if s.linked { "#9fd3ff" } else { "#bdbdbd" },
                        esc(&s.value)
                    );
                }
            }
            y += ROW;
        }
        if n.inside > 0 {
            let _ = write!(
                o,
                r##"<text x="{:.1}" y="{:.1}" font-size="11.5" fill="#8f8f8f" pointer-events="none">▸ {} inside · Tab or double-click to open</text>"##,
                n.x + 10.0,
                y + 15.0,
                n.inside
            );
        }
        o.push_str("</g>");
    }
    o.push_str(&labels);
    o.push_str("</g></svg>");
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::rickert::rickert;

    #[test]
    fn building_scope_follows_the_load_path() {
        let (s, t) = rickert();
        let r = t.solve(&s);
        let c = t.canvas(&s, &r, BUILDING, &EditorView::default());
        // Columns follow the load path: what bears is left of what it carries.
        let x = |id: &str| c.node(id).unwrap().x;
        assert!(x("fdn1") < x("floor1"));
        assert!(x("floor1") < x("floor2"));
        assert!(x("floor2") < x("roof1"));
        // Storeys are derived regions.
        assert!(
            c.regions
                .iter()
                .any(|g| g.derived && g.members.contains(&"floor1".to_string()))
        );
        // floor1 sits on its walls or foundation: an edge or a hub.
        assert!(
            c.edges.iter().any(|e| e.to.0 == "floor1") || c.hubs.iter().any(|h| h.to.0 == "floor1")
        );
        assert!(c.node("floor1").unwrap().inside > 0);
    }

    #[test]
    fn inside_a_floor_shows_numbers_outside_and_links() {
        let (s, t) = rickert();
        let r = t.solve(&s);
        let c = t.canvas(&s, &r, "floor1", &EditorView::default());
        let nums = c.node("@numbers").expect("numbers bundle");
        assert!(nums.sock("num:joist_d").is_some());
        // joist_d feeds the joists (a value edge).
        assert!(
            c.edges
                .iter()
                .any(|e| e.from == ("@numbers".into(), "num:joist_d".into())
                    && e.to == ("floor1.joists1".into(), "val:d".into()))
        );
        // Rims sit on the foundation, which is outside the floor.
        assert!(c.node("@outside").is_some());
        // Joists run between two supports: a verb node reading two faces
        // on its left and filling the joists' run slot on its right, so the
        // canvas reads left to right: support, verb, joists.
        let verb = c
            .edges
            .iter()
            .find(|e| e.to == ("floor1.joists1".into(), "slot:run".into()))
            .expect("something fills the joists' run");
        let v = c.node(&verb.from.0).unwrap();
        assert_eq!(v.kind, BoxKind::Relationship);
        assert!(v.sock("f:0").is_some() && v.sock("f:1").is_some());
        assert!(c.hubs.is_empty());
        let x = |id: &str| c.node(id).unwrap().x;
        assert!(x(&v.id) < x("floor1.joists1"));
        for e in c.edges.iter().filter(|e| e.to.0 == v.id) {
            assert!(
                x(&e.from.0) < x(&v.id),
                "{} feeds {} from the left",
                e.from.0,
                v.id
            );
        }
        // The pattern shows its count.
        let j = c.node("floor1.joists1").unwrap();
        assert!(j.pattern);
        assert!(j.sock("der:count").is_some());
        // Flooring is architectural: in the lower band.
        let fl = c.node("floor1.flooring").unwrap();
        assert!(fl.architectural && c.band.is_some() && fl.y > c.band.unwrap());
        // What the walls above read is exposed.
        assert!(c.node("@exposes").is_some());
        let svg = canvas_svg(&c, Some("floor1.joists1"));
        assert!(svg.contains(r##"data-node="floor1.joists1""##));
    }

    #[test]
    fn pins_move_only_the_canvas() {
        let (s, t) = rickert();
        let r = t.solve(&s);
        let mut v = EditorView::default();
        v.pin("floor1", "floor1.sheathing", [900.0, 40.0]);
        let c = t.canvas(&s, &r, "floor1", &v);
        let n = c.node("floor1.sheathing").unwrap();
        assert_eq!((n.x, n.y), (900.0, 40.0));
        assert!(n.pinned);
        // The tree itself has no positions.
        let json = serde_json::to_string(&t).unwrap();
        assert!(!json.contains("900"));
    }

    #[test]
    fn linked_values_and_function_nodes() {
        let (s, mut t) = rickert();
        // A function node: the floor's depth from its members.
        t.values.push(crate::tree::ValueNode {
            id: "floor1.depth_fn".into(),
            name: "F1 depth".into(),
            parent: "floor1".into(),
            formula: "floor1.joists1.d + floor1.sheathing.d".into(),
        });
        // The header's depth is linked to beam1's depth.
        t.set_field("floor1.headerS", "d", "floor1.beam1.d");
        assert!((t.value_of("x", "floor1.depth_fn").unwrap() - 12.625).abs() < 1e-9);
        let r = t.solve(&s);
        assert!(r.flags.is_empty(), "{:?}", r.flags);
        let c = t.canvas(&s, &r, "floor1", &EditorView::default());
        let f = c.node("floor1.depth_fn").unwrap();
        assert_eq!(f.sock("val:out").unwrap().value, "12 5/8");
        assert!(
            c.edges
                .iter()
                .any(|e| e.from == ("floor1.joists1".into(), "val:d".into())
                    && e.to.0 == "floor1.depth_fn")
        );
        assert!(
            c.edges
                .iter()
                .any(|e| e.from == ("floor1.beam1".into(), "val:d".into())
                    && e.to == ("floor1.headerS".into(), "val:d".into()))
        );
        // Change the joist depth: the function follows.
        t.assembly
            .get_mut("floor1")
            .unwrap()
            .insert("joist_d".into(), "14".into());
        assert!((t.value_of("x", "floor1.depth_fn").unwrap() - 14.75).abs() < 1e-9);
    }

    #[test]
    fn regions_overlap_and_draw() {
        let (s, mut t) = rickert();
        t.regions.push(crate::tree::Region {
            id: "d1".into(),
            name: "Diaphragm D1".into(),
            kind: RegionKind::Diaphragm,
            members: vec![
                "floor1.sheathing".into(),
                "floor1.rimS".into(),
                "floor1.rimN".into(),
            ],
            parent: String::new(),
        });
        t.regions.push(crate::tree::Region {
            id: "lat".into(),
            name: "Lateral system".into(),
            kind: RegionKind::Lateral,
            members: vec!["floor1".into(), "wall1".into(), "floor1.rimS".into()],
            parent: String::new(),
        });
        assert_eq!(t.regions_of("floor1.rimS").len(), 2);
        let r = t.solve(&s);
        let c = t.canvas(&s, &r, "floor1", &EditorView::default());
        let d1 = c.regions.iter().find(|g| g.id == "d1").unwrap();
        assert!(d1.w > 0.0 && d1.members.len() == 3);
        let b = t.canvas(&s, &r, BUILDING, &EditorView::default());
        let lat = b.regions.iter().find(|g| g.id == "lat").unwrap();
        assert!(
            lat.members.contains(&"floor1".to_string())
                && lat.members.contains(&"wall1".to_string())
        );
        t.remove("floor1.rimS");
        assert_eq!(t.regions_of("floor1.rimS").len(), 0);
    }
}
