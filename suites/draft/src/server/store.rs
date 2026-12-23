//! How drafting records are stored (ADR 0036).
//!
//! Drafting records are big serde shapes from the drafting model
//! (assemblies, templates, tree nodes, regions, details, designs) that keep
//! growing, so each is one keyed CBOR value ([`ses_ports::cbor::Keyed`]).
//! What a record points at is never in that value: the reference fields of
//! the record views (`project`, `tree`, `design`, `created_by`,
//! `updated_by`) are taken out on write and read back from edges.
//!
//! | Record            | Field        | Edge (this record's role, other role)  |
//! |-------------------|--------------|-----------------------------------------|
//! | assembly          | project      | `draft.assembly_of` (assembly, project) |
//! | assembly, library | created_by   | `draft.created_by` (node, person)       |
//! | library, tree, design | updated_by | `draft.updated_by` (node, person)    |
//! | tree              | project      | `draft.tree_of` (tree, project)         |
//! | tree node, function node | tree  | `draft.node_in` (node, tree)          |
//! | region, detail, view | tree      | `draft.in_tree` (node, tree)            |
//! | design            | project      | `draft.design_of` (design, project)     |
//! | design part, group | design      | `draft.in_design` (node, design)        |
//! | drawing           | project      | `draft.pulled_for` (drawing, project)   |
//! | drawing's piece   | drawing      | `draft.piece_of` (piece, drawing)       |
//! | drawing's detail  | drawing      | `draft.detail_of` (detail, drawing)     |

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use ses_ports::cbor::Keyed;
use ses_ports::migrate::{Converted, Converter};
use ses_ports::{
    Endpoint, Graph, NewEdge, NodeRef, Op, Record, SesError, SesResult, SpaceDecl,
};

/// Edge kinds that replace reference fields (the others are in
/// `crate::kinds`).
pub(super) mod refs {
    /// node (role `node`) - person who made it (role `person`).
    pub const CREATED_BY: &str = "draft.created_by";
    /// node (role `node`) - person who last saved it (role `person`).
    pub const UPDATED_BY: &str = "draft.updated_by";
    /// region, detail or editor view (role `node`) - its tree (role `tree`).
    pub const IN_TREE: &str = "draft.in_tree";
}

/// One reference field and the edge that holds it.
#[derive(Clone, Copy)]
pub(super) struct Ref {
    pub field: &'static str,
    pub kind: &'static str,
    /// The record's role on the edge.
    pub this: &'static str,
    /// The referenced node's role.
    pub other: &'static str,
    /// Written by the migration (the edge did not exist before ADR 0036).
    pub derived: bool,
}

pub(super) const fn r(
    field: &'static str,
    kind: &'static str,
    this: &'static str,
    other: &'static str,
    derived: bool,
) -> Ref {
    Ref { field, kind, this, other, derived }
}

pub(super) const CREATED_BY: Ref = r("created_by", refs::CREATED_BY, "node", "person", true);
pub(super) const UPDATED_BY: Ref = r("updated_by", refs::UPDATED_BY, "node", "person", true);

/// A record view stored as keyed CBOR plus relationships.
pub(super) trait Stored: Serialize + DeserializeOwned {
    const SPACE: SpaceDecl;
    const REFS: &'static [Ref];
}

/// The stored body: the record without its reference fields.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
pub(super) struct Body {
    #[n(0)]
    rec: Keyed<Value>,
}

impl Record for Body {}

fn strip<T: Stored>(rec: &T) -> SesResult<Body> {
    let mut v = serde_json::to_value(rec)
        .map_err(|e| SesError::Internal(format!("record did not serialize: {e}")))?;
    if let Some(o) = v.as_object_mut() {
        for r in T::REFS {
            o.remove(r.field);
        }
    }
    Ok(Body { rec: Keyed(v) })
}

fn fill<T: Stored>(body: Body, refs: &[(&str, Option<NodeRef>)]) -> Result<T, String> {
    let mut v = body.rec.0;
    if let Some(o) = v.as_object_mut() {
        for (field, n) in refs {
            o.insert((*field).to_string(), serde_json::to_value(n).map_err(|e| e.to_string())?);
        }
    }
    serde_json::from_value(v).map_err(|e| e.to_string())
}

/// The `Put` of a record's body. Its references are written by the caller
/// as edges.
pub(super) fn put<T: Stored>(id: NodeRef, rec: &T) -> SesResult<Op> {
    Ok(Op::put_record(id, &strip(rec)?)?)
}

/// The node at `r.other` on the `r.kind` edge where `id` is `r.this`.
fn follow(graph: &dyn Graph, id: NodeRef, r: &Ref) -> SesResult<Option<NodeRef>> {
    Ok(graph
        .edges_at(&id, Some(r.kind))?
        .into_iter()
        .filter(|e| e.role(r.this) == Some(id))
        .find_map(|e| e.role(r.other)))
}

pub(super) fn read<T: Stored>(graph: &dyn Graph, id: NodeRef) -> SesResult<Option<T>> {
    if id.space != T::SPACE.id {
        return Ok(None);
    }
    let Some(bytes) = graph.get(&id)? else {
        return Ok(None);
    };
    let body: Body = ses_ports::cbor::decode(&bytes)
        .map_err(|e| SesError::Internal(format!("{id} could not be read: {e}")))?;
    let mut refs = Vec::new();
    for r in T::REFS {
        refs.push((r.field, follow(graph, id, r)?));
    }
    fill(body, &refs)
        .map(Some)
        .map_err(|e| SesError::Internal(format!("{id} could not be read: {e}")))
}

/// Every record of `T` whose `by` edge ends at `owner` (a project's trees,
/// a tree's nodes, a design's parts).
pub(super) fn under<T: Stored>(
    graph: &dyn Graph,
    owner: NodeRef,
    by: &Ref,
) -> SesResult<Vec<(NodeRef, T)>> {
    let mut out = Vec::new();
    for e in graph.edges_at(&owner, Some(by.kind))? {
        if e.role(by.other) != Some(owner) {
            continue;
        }
        let Some(n) = e.role(by.this).filter(|n| n.space == T::SPACE.id) else {
            continue;
        };
        if out.iter().any(|(m, _)| *m == n) {
            continue;
        }
        if let Some(rec) = read::<T>(graph, n)? {
            out.push((n, rec));
        }
    }
    // Edge order is insertion order; list by id as the old scan did, so
    // ties in later sorts (same name, same order) come out the same.
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// Every record of `T` (the whole space).
pub(super) fn all<T: Stored>(graph: &dyn Graph) -> SesResult<Vec<(NodeRef, T)>> {
    let mut out = Vec::new();
    for (n, _) in graph.list(T::SPACE)? {
        if let Some(rec) = read::<T>(graph, n)? {
            out.push((n, rec));
        }
    }
    Ok(out)
}

pub(super) fn edge(r: &Ref, id: NodeRef, other: NodeRef) -> NewEdge {
    NewEdge::new(r.kind, vec![Endpoint::new(r.this, id), Endpoint::new(r.other, other)])
}

/// Point `r` of `id` at `other`: unlink what it pointed at, link the new.
pub(super) fn set(
    graph: &dyn Graph,
    r: &Ref,
    id: NodeRef,
    other: Option<NodeRef>,
    ops: &mut Vec<Op>,
) -> SesResult<()> {
    let mut same = false;
    for e in graph.edges_at(&id, Some(r.kind))? {
        if e.role(r.this) != Some(id) {
            continue;
        }
        if !same && other.is_some() && e.role(r.other) == other {
            same = true;
            continue;
        }
        ops.push(Op::Unlink(e.id));
    }
    if let (false, Some(o)) = (same, other) {
        ops.push(Op::Link(edge(r, id, o)));
    }
    Ok(())
}

/// Convert one old JSON revision of `T`: the body without the reference
/// fields, and the edges the migration owes for the ones that had none.
pub(super) fn convert<T: Stored + Clone>(node: NodeRef, bytes: &[u8]) -> Result<Converted, String> {
    let old: T = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let old_v = serde_json::to_value(&old).map_err(|e| e.to_string())?;
    let refs: Vec<(&str, Option<NodeRef>)> = T::REFS
        .iter()
        .map(|r| {
            let n = old_v.get(r.field).cloned().unwrap_or(Value::Null);
            (r.field, serde_json::from_value::<Option<NodeRef>>(n).ok().flatten())
        })
        .collect();
    let mut out = Converter::check::<T, Body>(
        bytes,
        |j| strip(&j).expect("serializes"),
        |b| fill::<T>(b.clone(), &refs).expect("fits"),
    )?;
    for (r, (_, n)) in T::REFS.iter().zip(&refs) {
        if let (true, Some(n)) = (r.derived, n) {
            out.links.push(edge(r, node, *n));
        }
    }
    Ok(out)
}

/// A stored body as a plain value (tests look inside records).
#[cfg(test)]
pub(super) fn raw(bytes: &[u8]) -> Option<Value> {
    ses_ports::cbor::decode::<Body>(bytes).ok().map(|b| b.rec.0)
}
