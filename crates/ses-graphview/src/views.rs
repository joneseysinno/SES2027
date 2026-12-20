//! Saved views (ADR 0038, G3): a node editor window's axes, cut, scope,
//! pins, open cards and hidden suites, kept on the graph per project so a
//! person can come back to "the schedule across the three suites" by name.
//!
//! A view is view state, not engineering data: anyone who can read the
//! project may save one. Saves check the version they were made from.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_ports::{
    Endpoint, Graph, GraphExt, NewEdge, NodeRef, Op, SesError, SesResult, spaces,
};

use crate::axis::{AxisMap, AxisValue};
use crate::draw::Cut;
use crate::hub::SceneRequest;

/// Edge: view (role `view`) to project (role `project`).
pub const VIEW_OF: &str = "graph_view.of";

/// The change-feed key for a project's saved views.
pub fn key(project: impl std::fmt::Display) -> String {
    format!("graph/views/{project}")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedView {
    /// None until saved.
    #[serde(default)]
    pub id: Option<NodeRef>,
    pub name: String,
    pub request: SceneRequest,
    pub cut: Cut,
    /// The version this copy was read at (0: new). A save from an older
    /// one is refused.
    #[serde(default)]
    pub version: u64,
    /// How the 3D graph editor stood when saved: drags, folds, camera
    /// (ADR 0117). Absent in views saved before it.
    #[serde(default)]
    pub look: Option<Look3d>,
}

/// The 3D graph editor's view data: never the graph itself.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Look3d {
    /// Dragged nodes by graph key, mm.
    #[serde(default)]
    pub pins: BTreeMap<String, [f64; 3]>,
    /// Containers folded by hand, by graph key.
    #[serde(default)]
    pub folded: Vec<String>,
    /// Camera eye and target, mm.
    pub eye: [f64; 3],
    pub target: [f64; 3],
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct Rec {
    #[n(0)]
    name: String,
    #[n(1)]
    x: String,
    #[n(2)]
    y: String,
    #[n(3)]
    plane: String,
    #[n(4)]
    slice: Vec<Slice>,
    #[n(5)]
    scope: String,
    #[n(6)]
    pins: Vec<Pin>,
    #[n(7)]
    open: Vec<String>,
    #[n(8)]
    hide: Vec<String>,
    /// "flat" or "stacked".
    #[n(9)]
    cut: String,
    /// The flat plane, or the stacked tilt.
    #[n(10)]
    cut_value: f64,
    /// Cards moved in the 3D editor (absent in views saved before it).
    #[n(11)]
    moves: Option<Vec<Move>>,
    /// The 3D editor's look (ADR 0117).
    #[n(12)]
    look: Option<LookRec>,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct LookRec {
    #[n(0)]
    pins: Vec<Move>,
    #[n(1)]
    folded: Vec<String>,
    #[n(2)]
    eye: [f64; 3],
    #[n(3)]
    target: [f64; 3],
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct Move {
    #[n(0)]
    node: String,
    #[n(1)]
    by: [f64; 3],
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct Slice {
    #[n(0)]
    axis: String,
    #[n(1)]
    rank: i64,
    #[n(2)]
    label: String,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct Pin {
    #[n(0)]
    node: String,
    #[n(1)]
    x: f64,
    #[n(2)]
    y: f64,
}

fn opt(s: &Option<String>) -> String {
    s.clone().unwrap_or_default()
}

fn some(s: String) -> Option<String> {
    (!s.is_empty()).then_some(s)
}

fn node(s: &str) -> SesResult<NodeRef> {
    s.parse()
        .map_err(|_| SesError::Internal(format!("a saved view names {s}, not a node")))
}

impl Rec {
    fn from(v: &SavedView) -> Rec {
        let r = &v.request;
        let (cut, cut_value) = match v.cut {
            Cut::Flat { plane } => ("flat", plane as f64),
            Cut::Stacked { tilt } => ("stacked", tilt),
        };
        Rec {
            name: v.name.trim().to_string(),
            x: opt(&r.axes.x),
            y: opt(&r.axes.y),
            plane: opt(&r.axes.plane),
            slice: r
                .axes
                .slice
                .iter()
                .map(|(axis, at)| Slice {
                    axis: axis.clone(),
                    rank: at.rank,
                    label: at.label.clone(),
                })
                .collect(),
            scope: r.scope.map(|n| n.to_string()).unwrap_or_default(),
            pins: r
                .pins
                .iter()
                .map(|(n, p)| Pin {
                    node: n.to_string(),
                    x: p[0],
                    y: p[1],
                })
                .collect(),
            open: r.open.iter().map(|n| n.to_string()).collect(),
            hide: r.hide.iter().cloned().collect(),
            cut: cut.into(),
            cut_value,
            moves: (!r.moves.is_empty()).then(|| {
                r.moves.iter().map(|(n, by)| Move { node: n.to_string(), by: *by }).collect()
            }),
            look: v.look.as_ref().map(|l| LookRec {
                pins: l
                    .pins
                    .iter()
                    .map(|(k, at)| Move { node: k.clone(), by: *at })
                    .collect(),
                folded: l.folded.clone(),
                eye: l.eye,
                target: l.target,
            }),
        }
    }

    fn into_view(self, id: NodeRef, version: u64) -> SesResult<SavedView> {
        let mut pins = BTreeMap::new();
        for p in &self.pins {
            pins.insert(node(&p.node)?, [p.x, p.y]);
        }
        let request = SceneRequest {
            axes: AxisMap {
                x: some(self.x),
                y: some(self.y),
                plane: some(self.plane),
                slice: self
                    .slice
                    .into_iter()
                    .map(|s| (s.axis, AxisValue::rank(s.rank, s.label)))
                    .collect(),
            },
            scope: if self.scope.is_empty() {
                None
            } else {
                Some(node(&self.scope)?)
            },
            pins,
            open: self
                .open
                .iter()
                .map(|s| node(s))
                .collect::<SesResult<_>>()?,
            hide: self.hide.into_iter().collect(),
            moves: self
                .moves
                .unwrap_or_default()
                .iter()
                .map(|m| Ok((node(&m.node)?, m.by)))
                .collect::<SesResult<_>>()?,
        };
        let cut = if self.cut == "flat" {
            Cut::Flat {
                plane: self.cut_value.max(0.0) as usize,
            }
        } else {
            Cut::Stacked {
                tilt: self.cut_value,
            }
        };
        Ok(SavedView {
            id: Some(id),
            name: self.name,
            request,
            cut,
            version,
            look: self.look.map(|l| Look3d {
                pins: l.pins.into_iter().map(|m| (m.node, m.by)).collect(),
                folded: l.folded,
                eye: l.eye,
                target: l.target,
            }),
        })
    }
}

/// A project's saved views, by name.
pub fn list(graph: &dyn Graph, project: NodeRef) -> SesResult<Vec<SavedView>> {
    let mut out = Vec::new();
    for edge in graph.edges_at(&project, Some(VIEW_OF))? {
        let Some(id) = edge.role("view") else {
            continue;
        };
        if edge.role("project") != Some(project) {
            continue;
        }
        if let Some(rec) = graph.get_cbor::<Rec>(&id)? {
            out.push(rec.into_view(id, graph.version(&id)?)?);
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

fn ours(graph: &dyn Graph, project: NodeRef, id: NodeRef) -> SesResult<bool> {
    Ok(graph
        .edges_at(&id, Some(VIEW_OF))?
        .iter()
        .any(|e| e.role("view") == Some(id) && e.role("project") == Some(project)))
}

/// Save `view` (new when it has no id). Answers it as stored.
pub fn save(
    graph: &dyn Graph,
    project: NodeRef,
    view: &SavedView,
) -> SesResult<SavedView> {
    let rec = Rec::from(view);
    if rec.name.is_empty() {
        return Err(SesError::Invalid("A view needs a name".into()));
    }
    let _lock = graph.command();
    let clash = list(graph, project)?
        .into_iter()
        .any(|v| v.id != view.id && v.name.eq_ignore_ascii_case(&rec.name));
    if clash {
        return Err(SesError::Invalid(format!(
            "This project already has a view named {}",
            rec.name
        )));
    }
    let mut ops = Vec::new();
    let id = match view.id {
        Some(id) => {
            if !ours(graph, project, id)? {
                return Err(SesError::NotFound(
                    "That view is not in this project".into(),
                ));
            }
            ops.push(Op::Expect {
                node: id,
                version: view.version,
            });
            id
        }
        None => {
            let id = graph.alloc_node(spaces::GRAPH_VIEW)?;
            ops.push(Op::Link(NewEdge::new(
                VIEW_OF,
                vec![Endpoint::new("view", id), Endpoint::new("project", project)],
            )));
            id
        }
    };
    ops.insert(0, Op::put_cbor(id, &rec)?);
    graph.apply(ops)?;
    let version = graph.version(&id)?;
    rec.into_view(id, version)
}

/// Delete one of `project`'s views.
pub fn delete(
    graph: &dyn Graph,
    project: NodeRef,
    id: NodeRef,
) -> SesResult<()> {
    let _lock = graph.command();
    if !ours(graph, project, id)? {
        return Err(SesError::NotFound(
            "That view is not in this project".into(),
        ));
    }
    let mut ops: Vec<Op> = graph
        .edges_at(&id, Some(VIEW_OF))?
        .into_iter()
        .map(|e| Op::Unlink(e.id))
        .collect();
    ops.push(Op::Delete { node: id });
    graph.apply(ops)?;
    Ok(())
}

/// A project's saved views are one document (ADR 0120), at the commit time.
/// A removed view has no edge left to name its project; no screen follows
/// the views list yet, so that is not announced.
pub fn register_documents(docs: &ses_ports::Documents) {
    docs.register(spaces::GRAPH_VIEW, |g, node, at| {
        Ok(g.follow(node, VIEW_OF, "project")?
            .map(|p| ses_ports::Doc::project(p, key(p), at))
            .into_iter()
            .collect())
    });
}
