//! Shared value nodes: one number, one node, many readers.
//!
//! A project's f′c, its ground snow load, the snow load on its roof surface:
//! each is a node (compact CBOR: key, label, number, unit, where it came
//! from) with two edges, never fields:
//!
//! * `value.of` (owner → value): whose value it is.
//! * `code.denotes` (value → quantity): what it *is*, a quantity concept in
//!   the code library. That is the value's type. A calculator input can be
//!   linked to it only if the input expects the same concept.
//! * `value.from` (value → evidence), optional: the observation the number
//!   was accepted from (a USGS elevation, a terrain grid). Kept only while
//!   the number still equals what the evidence proposed.
//! * `value.on` (value → parts), optional: one hyperedge to every building
//!   part the value acts on (a wall pressure on its walls, a roof uplift on
//!   the roof). Drawn by the owner once the parts have nodes
//!   ([`on_ops`]); read back with [`on_of`] and [`values_on`].
//!
//! The node id is stable for its key, and [`sync_values`] rewrites a value
//! only when its number (or label, unit, source) changed. So the graph
//! version of a value node moves exactly when that value moves, and a calc
//! that read it at version 3 is stale at version 4, while calcs that read
//! other values are untouched. That is the precision a single criteria
//! document could never give: one wind-speed edit used to mark every calc
//! that read the criteria stale, footing and all.

use std::collections::HashMap;

use minicbor::{Decode, Encode};
use ses_ports::{Endpoint, Graph, GraphError, GraphExt, GraphResult, NewEdge, NodeRef, Op, SpaceDecl};

use crate::registry::kinds;
use crate::store::{LibraryIndex, quantity_id};

/// Stored payload of a value node.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ValueRec {
    /// Stable within the owner (`material/fc`, `surface/roof/snow`).
    #[n(0)]
    pub key: String,
    #[n(1)]
    pub label: String,
    #[n(2)]
    pub value: f64,
    #[n(3)]
    pub unit: String,
    /// Where the number came from ("entered", "ASCE 7-22 §7.3").
    #[n(4)]
    pub source: String,
    /// What the value belongs to, as a list of values heads it ("Great
    /// room: main wind force resisting system", "Left end").
    #[n(5)]
    pub group: Option<String>,
}

impl ValueRec {
    /// Nothing a reader works with differs. A group alone is no reason to
    /// rewrite a value: that would mark every sheet that read it stale.
    fn same(&self, new: &ValueRec) -> bool {
        self.key == new.key
            && self.label == new.label
            && self.value == new.value
            && self.unit == new.unit
            && self.source == new.source
    }
}

/// What an owner wants its values to be.
#[derive(Debug, Clone, PartialEq)]
pub struct WantedValue {
    pub key: String,
    pub label: String,
    /// What the value belongs to, for lists of values.
    pub group: String,
    /// Quantity concept id (`concrete.fc`). Empty: the value denotes no
    /// quantity of the library, so it is used by name only.
    pub concept: String,
    pub value: f64,
    pub unit: String,
    pub source: String,
    /// Provision nodes the value cites (`value.cites` edges).
    pub cites: Vec<NodeRef>,
    /// Evidence the number was taken from (`value.from` edges): an
    /// observation fetched for the site, a terrain grid. Empty when the
    /// engineer entered it.
    pub from: Vec<NodeRef>,
}

/// A value as readers see it.
#[derive(Debug, Clone, PartialEq)]
pub struct SharedValue {
    pub node: NodeRef,
    pub key: String,
    pub label: String,
    /// What the value belongs to; empty for one written before groups.
    pub group: String,
    pub concept: Option<String>,
    pub value: f64,
    pub unit: String,
    pub source: String,
    /// Provisions it cites.
    pub cites: Vec<NodeRef>,
    /// Graph version: moves when the value is rewritten.
    pub version: u64,
}

/// One value node, with its concept (through `code.denotes`).
pub fn read_value(graph: &dyn Graph, node: &NodeRef) -> GraphResult<Option<SharedValue>> {
    let Some(rec) = graph.get_cbor::<ValueRec>(node)? else {
        return Ok(None);
    };
    let concept = match graph.follow(node, kinds::DENOTES, "quantity")? {
        Some(q) => quantity_id(graph, &q)?,
        None => None,
    };
    Ok(Some(SharedValue {
        node: *node,
        key: rec.key,
        label: rec.label,
        group: rec.group.unwrap_or_default(),
        concept,
        value: rec.value,
        unit: rec.unit,
        source: rec.source,
        cites: cites_of(graph, node)?,
        version: graph.version(node)?,
    }))
}

/// The provisions a value cites.
pub fn cites_of(graph: &dyn Graph, value: &NodeRef) -> GraphResult<Vec<NodeRef>> {
    let mut out: Vec<NodeRef> = graph
        .edges_at(value, Some(kinds::CITES))?
        .into_iter()
        .filter(|e| e.role("value") == Some(*value))
        .filter_map(|e| e.role("provision"))
        .collect();
    out.sort_by_key(|n| (n.space, n.id));
    Ok(out)
}

/// The evidence a value was taken from (`value.from`).
pub fn from_of(graph: &dyn Graph, value: &NodeRef) -> GraphResult<Vec<NodeRef>> {
    let mut out: Vec<NodeRef> = graph
        .edges_at(value, Some(kinds::FROM))?
        .into_iter()
        .filter(|e| e.role("value") == Some(*value))
        .filter_map(|e| e.role("evidence"))
        .collect();
    out.sort_by_key(|n| (n.space, n.id));
    Ok(out)
}

/// Ops that make `project` adopt `bundle` (one `project.adopts` edge).
/// None when it already does, or when the bundle is not in the graph.
pub fn adopt_ops(graph: &dyn Graph, project: NodeRef, bundle: &str) -> GraphResult<Vec<Op>> {
    let node = crate::ids::bundle(bundle);
    if graph.get(&node)?.is_none() {
        return Ok(Vec::new());
    }
    let have = graph.edges_at(&project, Some(kinds::PROJECT_ADOPTS))?;
    if have.len() == 1 && have[0].role("bundle") == Some(node) {
        return Ok(Vec::new());
    }
    let mut ops: Vec<Op> = have.into_iter().map(|e| Op::Unlink(e.id)).collect();
    ops.push(Op::Link(NewEdge::new(
        kinds::PROJECT_ADOPTS,
        vec![Endpoint::new("project", project), Endpoint::new("bundle", node)],
    )));
    Ok(ops)
}

/// The adoption bundle a project is designed under, if recorded.
pub fn adoption_of(graph: &dyn Graph, project: &NodeRef) -> GraphResult<Option<NodeRef>> {
    graph.follow(project, kinds::PROJECT_ADOPTS, "bundle")
}

/// The owner of a value node, if it has one.
pub fn owner_of(graph: &dyn Graph, value: &NodeRef) -> GraphResult<Option<NodeRef>> {
    graph.follow(value, kinds::VALUE_OF, "owner")
}

/// Every value an owner has, by key order.
pub fn values_of(graph: &dyn Graph, owner: &NodeRef) -> GraphResult<Vec<SharedValue>> {
    let mut out = Vec::new();
    for edge in graph.edges_at(owner, Some(kinds::VALUE_OF))? {
        let Some(v) = edge.role("value") else { continue };
        if let Some(value) = read_value(graph, &v)? {
            out.push(value);
        }
    }
    out.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(out)
}

/// Ops that make `owner`'s value nodes in `space` equal `wanted`: create
/// what is new, rewrite what changed, delete what is gone (with its edges).
/// Unchanged values get no op, so their versions hold still.
pub fn sync_values(
    graph: &dyn Graph,
    owner: NodeRef,
    space: SpaceDecl,
    index: &LibraryIndex,
    wanted: &[WantedValue],
) -> GraphResult<Vec<Op>> {
    Ok(sync_values_keyed(graph, owner, space, index, wanted)?.0)
}

/// [`sync_values`], also answering the node each wanted key will have
/// (new ones are allocated here), so the owner can link them further.
pub fn sync_values_keyed(
    graph: &dyn Graph,
    owner: NodeRef,
    space: SpaceDecl,
    index: &LibraryIndex,
    wanted: &[WantedValue],
) -> GraphResult<(Vec<Op>, HashMap<String, NodeRef>)> {
    let mut nodes = HashMap::new();
    let mut have: HashMap<String, (NodeRef, ValueRec)> = HashMap::new();
    for edge in graph.edges_at(&owner, Some(kinds::VALUE_OF))? {
        let Some(v) = edge.role("value") else { continue };
        if let Some(rec) = graph.get_cbor::<ValueRec>(&v)? {
            have.insert(rec.key.clone(), (v, rec));
        }
    }
    let mut ops = Vec::new();
    let mut kept = std::collections::HashSet::new();
    for w in wanted {
        let quantity = match w.concept.as_str() {
            "" => None,
            c => Some(index.quantity(c).ok_or_else(|| {
                GraphError::Invalid(format!("'{}' names unknown quantity '{c}'", w.key))
            })?),
        };
        let rec = ValueRec {
            key: w.key.clone(),
            label: w.label.clone(),
            value: w.value,
            unit: w.unit.clone(),
            source: w.source.clone(),
            group: (!w.group.is_empty()).then(|| w.group.clone()),
        };
        // Cite only provisions the graph holds (a library not seeded yet,
        // or a locator the database copy dropped, is skipped).
        let mut cites: Vec<NodeRef> = Vec::new();
        for c in &w.cites {
            if !cites.contains(c) && graph.get(c)?.is_some() {
                cites.push(*c);
            }
        }
        cites.sort_by_key(|n| (n.space, n.id));
        let mut from: Vec<NodeRef> = Vec::new();
        for f in &w.from {
            if !from.contains(f) && graph.get(f)?.is_some() {
                from.push(*f);
            }
        }
        from.sort_by_key(|n| (n.space, n.id));
        match have.get(&w.key) {
            Some((node, old)) => {
                kept.insert(*node);
                nodes.insert(w.key.clone(), *node);
                if !old.same(&rec) {
                    ops.push(Op::put_cbor(*node, &rec)?);
                }
                if cites_of(graph, node)? != cites {
                    for e in graph.edges_at(node, Some(kinds::CITES))? {
                        if e.role("value") == Some(*node) {
                            ops.push(Op::Unlink(e.id));
                        }
                    }
                    ops.extend(cites.iter().map(|p| Op::Link(cites_edge(*node, *p))));
                }
                if from_of(graph, node)? != from {
                    for e in graph.edges_at(node, Some(kinds::FROM))? {
                        if e.role("value") == Some(*node) {
                            ops.push(Op::Unlink(e.id));
                        }
                    }
                    ops.extend(from.iter().map(|f| Op::Link(from_edge(*node, *f))));
                }
                let denotes = graph.edges_at(node, Some(kinds::DENOTES))?;
                let have: Vec<_> = denotes.iter().map(|e| e.role("quantity")).collect();
                if have != quantity.map(Some).into_iter().collect::<Vec<_>>() {
                    for e in denotes {
                        ops.push(Op::Unlink(e.id));
                    }
                    ops.extend(quantity.map(|q| Op::Link(denotes_edge(*node, q))));
                }
            }
            None => {
                let node = graph.alloc_node(space)?;
                nodes.insert(w.key.clone(), node);
                ops.push(Op::put_cbor(node, &rec)?);
                ops.push(Op::Link(NewEdge::new(
                    kinds::VALUE_OF,
                    vec![Endpoint::new("owner", owner), Endpoint::new("value", node)],
                )));
                ops.extend(quantity.map(|q| Op::Link(denotes_edge(node, q))));
                ops.extend(cites.iter().map(|p| Op::Link(cites_edge(node, *p))));
                ops.extend(from.iter().map(|f| Op::Link(from_edge(node, *f))));
            }
        }
    }
    for (node, _) in have.values() {
        if kept.contains(node) {
            continue;
        }
        // Every edge at the node goes with it: value.of, denotes, and any
        // calc link or input edge (those calcs then show the link as gone).
        for e in graph.edges_at(node, None)? {
            ops.push(Op::Unlink(e.id));
        }
        ops.push(Op::Delete { node: *node });
    }
    Ok((ops, nodes))
}

/// The parts a value acts on (`value.on`), sorted.
pub fn on_of(graph: &dyn Graph, value: &NodeRef) -> GraphResult<Vec<NodeRef>> {
    let mut out: Vec<NodeRef> = Vec::new();
    for e in graph.edges_at(value, Some(kinds::ON))? {
        if e.role("value") != Some(*value) {
            continue;
        }
        out.extend(e.endpoints.iter().filter(|p| p.role == "part").map(|p| p.node));
    }
    out.sort_by_key(|n| (n.space, n.id));
    out.dedup();
    Ok(out)
}

/// Every shared value that acts on `part`: what a member check on that
/// part reads (a stud's wall pressure, a truss's roof uplift).
pub fn values_on(graph: &dyn Graph, part: &NodeRef) -> GraphResult<Vec<SharedValue>> {
    let mut out = Vec::new();
    for e in graph.edges_at(part, Some(kinds::ON))? {
        let Some(v) = e.role("value") else { continue };
        if let Some(value) = read_value(graph, &v)? {
            out.push(value);
        }
    }
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out.dedup_by(|a, b| a.node == b.node);
    Ok(out)
}

/// The one `value.on` hyperedge from `value` to `parts` (empty: none).
pub fn on_edge(value: NodeRef, parts: &[NodeRef]) -> Option<ses_ports::Edge> {
    if parts.is_empty() {
        return None;
    }
    let mut parts = parts.to_vec();
    parts.sort_by_key(|n| (n.space, n.id));
    parts.dedup();
    let mut ends = vec![Endpoint::new("value", value)];
    ends.extend(parts.into_iter().map(|p| Endpoint::new("part", p)));
    let e = NewEdge::new(kinds::ON, ends);
    let id = ses_ports::migrate::link_id(&e);
    Some(ses_ports::Edge { id, kind: e.kind, endpoints: e.endpoints, attrs: e.attrs })
}

/// Ops that make `value` act on exactly `parts`: unlink any other
/// `value.on` edge at it (except those `gone` already, which another write
/// unlinks), link the wanted one when it is missing.
pub fn on_ops(
    graph: &dyn Graph,
    value: NodeRef,
    parts: &[NodeRef],
    gone: &dyn Fn(&ses_ports::Edge) -> bool,
) -> GraphResult<Vec<Op>> {
    let want = on_edge(value, parts);
    let mut ops = Vec::new();
    let mut have = false;
    for e in graph.edges_at(&value, Some(kinds::ON))? {
        if e.role("value") != Some(value) {
            continue;
        }
        if want.as_ref().is_some_and(|w| w.id == e.id) {
            have = true;
        } else if !gone(&e) {
            ops.push(Op::Unlink(e.id));
        }
    }
    if let (Some(w), false) = (want, have) {
        ops.push(Op::LinkAs(w));
    }
    Ok(ops)
}

fn cites_edge(value: NodeRef, provision: NodeRef) -> NewEdge {
    NewEdge::new(
        kinds::CITES,
        vec![Endpoint::new("value", value), Endpoint::new("provision", provision)],
    )
}

fn from_edge(value: NodeRef, evidence: NodeRef) -> NewEdge {
    NewEdge::new(
        kinds::FROM,
        vec![Endpoint::new("value", value), Endpoint::new("evidence", evidence)],
    )
}

fn denotes_edge(value: NodeRef, quantity: NodeRef) -> NewEdge {
    NewEdge::new(
        kinds::DENOTES,
        vec![Endpoint::new("by", value), Endpoint::new("quantity", quantity)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CODE_LIBRARY, LIBRARY, seed};
    use ses_graph::GraphDb;

    const OWNER: SpaceDecl = SpaceDecl::new(4, "project");
    const VALUES: SpaceDecl = SpaceDecl::new(22, "criteria_value");

    fn w(key: &str, concept: &str, value: f64) -> WantedValue {
        WantedValue {
            key: key.into(),
            label: key.into(),
            group: String::new(),
            concept: concept.into(),
            value,
            unit: "psi".into(),
            source: "entered".into(),
            cites: Vec::new(),
            from: Vec::new(),
        }
    }

    #[test]
    fn only_changed_values_move() {
        let dir = tempfile::tempdir().unwrap();
        let g = GraphDb::open(dir.path()).unwrap();
        g.declare(&[CODE_LIBRARY, OWNER, VALUES]).unwrap();
        let (_, index) = seed(&g, &LIBRARY).unwrap();
        let project = g.alloc_node(OWNER).unwrap();
        g.apply(vec![Op::Put { node: project, payload: vec![0], tags: vec![] }]).unwrap();

        let sync = |wanted: &[WantedValue]| {
            let ops = sync_values(&g, project, VALUES, &index, wanted).unwrap();
            let n = ops.len();
            if n > 0 {
                g.apply(ops).unwrap();
            }
            n
        };
        assert!(sync(&[w("material/fc", "concrete.fc", 2500.0), w("material/fy", "rebar.fy", 60000.0)]) > 0);
        let before = values_of(&g, &project).unwrap();
        assert_eq!(before.len(), 2);
        assert_eq!(before[0].concept.as_deref(), Some("concrete.fc"));

        // Same numbers: nothing written.
        assert_eq!(sync(&[w("material/fc", "concrete.fc", 2500.0), w("material/fy", "rebar.fy", 60000.0)]), 0);

        // Only f'c changes: only its version moves, and its id holds.
        sync(&[w("material/fc", "concrete.fc", 4000.0), w("material/fy", "rebar.fy", 60000.0)]);
        let after = values_of(&g, &project).unwrap();
        assert_eq!(after[0].node, before[0].node);
        assert_eq!(after[0].version, before[0].version + 1);
        assert_eq!(after[1].version, before[1].version);
        assert_eq!(after[0].value, 4000.0);

        // A value that is no longer wanted goes, edges and all.
        sync(&[w("material/fc", "concrete.fc", 4000.0)]);
        assert_eq!(values_of(&g, &project).unwrap().len(), 1);
        assert!(g.get(&before[1].node).unwrap().is_none());
        assert_eq!(owner_of(&g, &after[0].node).unwrap(), Some(project));
    }

    #[test]
    fn an_unknown_concept_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let g = GraphDb::open(dir.path()).unwrap();
        g.declare(&[CODE_LIBRARY, OWNER, VALUES]).unwrap();
        let (_, index) = seed(&g, &LIBRARY).unwrap();
        let project = g.alloc_node(OWNER).unwrap();
        assert!(sync_values(&g, project, VALUES, &index, &[w("x", "made.up", 1.0)]).is_err());
    }

    #[test]
    fn a_value_may_denote_nothing_and_a_group_alone_moves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let g = GraphDb::open(dir.path()).unwrap();
        g.declare(&[CODE_LIBRARY, OWNER, VALUES]).unwrap();
        let (_, index) = seed(&g, &LIBRARY).unwrap();
        let project = g.alloc_node(OWNER).unwrap();
        g.apply(vec![Op::Put { node: project, payload: vec![0], tags: vec![] }]).unwrap();
        let mut v = w("block/b1/eave", "", 12.0);
        g.apply(sync_values(&g, project, VALUES, &index, &[v.clone()]).unwrap()).unwrap();
        assert_eq!(values_of(&g, &project).unwrap()[0].concept, None);
        v.group = "Garage".into();
        assert!(sync_values(&g, project, VALUES, &index, &[v.clone()]).unwrap().is_empty());
        v.value = 13.0;
        g.apply(sync_values(&g, project, VALUES, &index, &[v]).unwrap()).unwrap();
        assert_eq!(values_of(&g, &project).unwrap()[0].group, "Garage");
    }

    #[test]
    fn a_value_acts_on_parts_through_one_hyperedge() {
        let dir = tempfile::tempdir().unwrap();
        let g = GraphDb::open(dir.path()).unwrap();
        g.declare(&[CODE_LIBRARY, OWNER, VALUES]).unwrap();
        let (_, index) = seed(&g, &LIBRARY).unwrap();
        let project = g.alloc_node(OWNER).unwrap();
        let wall_n = g.alloc_node(OWNER).unwrap();
        let wall_s = g.alloc_node(OWNER).unwrap();
        for n in [project, wall_n, wall_s] {
            g.apply(vec![Op::Put { node: n, payload: vec![0], tags: vec![] }]).unwrap();
        }
        let mut p = w("wind/p", "concrete.fc", -30.0);
        p.unit = "psf".into();
        let (ops, nodes) = sync_values_keyed(&g, project, VALUES, &index, &[p]).unwrap();
        g.apply(ops).unwrap();
        let v = nodes["wind/p"];
        let none = |_: &ses_ports::Edge| false;
        g.apply(on_ops(&g, v, &[wall_s, wall_n], &none).unwrap()).unwrap();
        assert_eq!(on_of(&g, &v).unwrap().len(), 2);
        assert_eq!(values_on(&g, &wall_n).unwrap()[0].node, v);
        // Same parts in any order: nothing to do.
        assert!(on_ops(&g, v, &[wall_n, wall_s], &none).unwrap().is_empty());
        // One wall only: the edge is replaced.
        g.apply(on_ops(&g, v, &[wall_n], &none).unwrap()).unwrap();
        assert_eq!(on_of(&g, &v).unwrap(), vec![wall_n]);
        assert!(values_on(&g, &wall_s).unwrap().is_empty());
        // No parts: no edge.
        g.apply(on_ops(&g, v, &[], &none).unwrap()).unwrap();
        assert!(on_of(&g, &v).unwrap().is_empty());
    }
}
