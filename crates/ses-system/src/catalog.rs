//! Kind libraries in the graph.
//!
//! A kind's node id is a content address of its path, so two imports name
//! the same node. Parents are [`IS_A`] edges, not fields. Importing a
//! library that is already stored writes nothing. Kinds this library does
//! not mention are left in place. A parent dropped from a kind that is
//! mentioned loses its edge.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::migrate::{content_id, link_id};
use ses_ports::{
    Edge, Endpoint, Graph, GraphError, GraphExt, GraphResult, NewEdge, NodeRef, Op, spaces,
};

use crate::kind::{Kind, KindRef, Library};
use crate::kindfile::parse;
use crate::level::Level;

/// Edge kind: the child kind is the parent kind.
pub const IS_A: &str = "kind.is_a";

/// The node for `path` in [`spaces::KIND_LIBRARY`].
pub fn kind_node(path: &str) -> NodeRef {
    NodeRef::new(
        spaces::KIND_LIBRARY.id,
        content_id(&format!("ses.kind/v1/{path}")),
    )
}

/// The libraries shipped with the app, joined and checked.
pub fn builtin() -> Result<Library, String> {
    Library::join([
        parse(include_str!("../kinds/building.kind"))?,
        parse(include_str!("../kinds/lifting.kind"))?,
        parse(include_str!("../kinds/connections.kind"))?,
    ])
}

/// Which relationships make which flows, from every shipped library.
pub fn builtin_flow_rules() -> Result<Vec<crate::FlowRule>, String> {
    crate::parse_flow_rules(include_str!("../kinds/building.flows"))
}

/// The systems a building's things can be in, and the words for its levels.
pub fn builtin_systems() -> Result<crate::SystemLibrary, String> {
    crate::parse_systems(include_str!("../kinds/building.systems"))
}

/// The types shipped with the app (system-core step 6). Each starts
/// unchecked. `ses-system-store` writes them.
pub fn builtin_types() -> Result<Vec<crate::Type>, String> {
    let types = crate::parse_types(include_str!("../kinds/building.types"))?;
    let library = builtin()?;
    for t in &types {
        for r in &t.roles {
            if library.get(&r.kind).is_none() {
                return Err(format!("{}: role {} names unknown kind {}", t.id, r.name, r.kind.as_str()));
            }
        }
    }
    Ok(types)
}

/// The prototypes shipped with the app (ADR 0083), checked against the
/// shipped kinds. Each starts unchecked. `ses-system-store` writes them.
pub fn builtin_protos() -> Result<crate::Protos, String> {
    let mut list = crate::parse_protos(include_str!("../kinds/building.protos"))?;
    list.extend(crate::parse_protos(include_str!("../kinds/framing.protos"))?);
    list.extend(crate::parse_protos(include_str!("../kinds/generic.protos"))?);
    list.extend(crate::parse_protos(include_str!("../kinds/openings.protos"))?);
    list.extend(crate::parse_protos(include_str!("../kinds/roofs.protos"))?);
    let protos = crate::Protos::new(list)?;
    protos.check(&builtin()?)?;
    Ok(protos)
}

/// Import [`builtin`] into `graph`. Returns how many graph ops were written.
pub fn import_seeds(graph: &dyn Graph) -> GraphResult<usize> {
    let library = builtin().map_err(GraphError::Invalid)?;
    import(graph, &library)
}

/// Upsert `library`. Returns how many graph ops were written.
pub fn import(graph: &dyn Graph, library: &Library) -> GraphResult<usize> {
    library.check().map_err(GraphError::Invalid)?;
    graph.declare(&[spaces::KIND_LIBRARY])?;
    let mut ops = Vec::new();
    for kind in &library.kinds {
        let rec = KindRec::from_kind(kind);
        let node = kind_node(&rec.path);
        match graph.get_cbor::<KindRec>(&node)? {
            Some(old) if old == rec => {}
            _ => ops.push(Op::put_cbor(node, &rec)?),
        }
        let desired: BTreeSet<NodeRef> = kind
            .parents
            .iter()
            .map(|parent| kind_node(parent.as_str()))
            .collect();
        let existing = graph.edges_at(&node, Some(IS_A))?;
        let mut have = BTreeSet::new();
        for edge in existing {
            if edge.role("child") != Some(node) {
                continue;
            }
            let Some(parent) = edge.role("parent") else {
                continue;
            };
            if desired.contains(&parent) {
                have.insert(parent);
            } else {
                ops.push(Op::Unlink(edge.id));
            }
        }
        for parent in desired {
            if have.contains(&parent) {
                continue;
            }
            let new = NewEdge::new(
                IS_A,
                vec![
                    Endpoint::new("child", node),
                    Endpoint::new("parent", parent),
                ],
            );
            ops.push(Op::LinkAs(Edge {
                id: link_id(&new),
                kind: new.kind,
                endpoints: new.endpoints,
                attrs: new.attrs,
            }));
        }
    }
    let n = ops.len();
    if n > 0 {
        graph.apply(ops)?;
    }
    Ok(n)
}

/// Read every kind in the library space back into a [`Library`].
pub fn load(graph: &dyn Graph) -> GraphResult<Library> {
    let listed = graph.list(spaces::KIND_LIBRARY)?;
    let mut by_node: BTreeMap<NodeRef, KindRef> = BTreeMap::new();
    let mut rows = Vec::new();
    for (node, bytes) in listed {
        let rec: KindRec = ses_ports::cbor::decode(&bytes)?;
        by_node.insert(node, KindRef::new(&rec.path));
        rows.push((node, rec));
    }
    let mut kinds = Vec::new();
    for (node, rec) in rows {
        let mut parents = Vec::new();
        for edge in graph.edges_at(&node, Some(IS_A))? {
            if edge.role("child") != Some(node) {
                continue;
            }
            let Some(parent) = edge.role("parent") else {
                continue;
            };
            let Some(path) = by_node.get(&parent) else {
                return Err(GraphError::Invalid(format!(
                    "{} is-a a kind that is not in the library",
                    rec.path
                )));
            };
            parents.push(path.clone());
        }
        parents.sort();
        kinds.push(kind_from(rec, parents)?);
    }
    Ok(Library::new(kinds))
}

fn kind_from(rec: KindRec, parents: Vec<KindRef>) -> GraphResult<Kind> {
    let level = if rec.level.is_empty() {
        None
    } else {
        Some(
            Level::from_name(&rec.level)
                .ok_or_else(|| GraphError::Invalid(format!("{} has an unknown level", rec.path)))?,
        )
    };
    let mut props = BTreeMap::new();
    for prop in rec.props {
        if props.insert(prop.key.clone(), prop.value).is_some() {
            return Err(GraphError::Invalid(format!(
                "{} repeats a property",
                rec.path
            )));
        }
    }
    Ok(Kind {
        id: KindRef::new(rec.path),
        name: rec.name,
        level,
        parents,
        faces: rec.faces,
        ports: rec.ports,
        props,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, minicbor::Encode, minicbor::Decode)]
struct KindRec {
    #[n(0)]
    path: String,
    #[n(1)]
    name: String,
    #[n(2)]
    level: String,
    #[n(3)]
    faces: Vec<String>,
    #[n(4)]
    ports: Vec<String>,
    #[n(5)]
    props: Vec<Prop>,
}

#[derive(Debug, Clone, PartialEq, Eq, minicbor::Encode, minicbor::Decode)]
struct Prop {
    #[n(0)]
    key: String,
    #[n(1)]
    value: String,
}

impl KindRec {
    fn from_kind(kind: &Kind) -> Self {
        Self {
            path: kind.id.as_str().to_string(),
            name: kind.name.clone(),
            level: kind
                .level
                .map(|level| level.name().to_string())
                .unwrap_or_default(),
            faces: kind.faces.clone(),
            ports: kind.ports.clone(),
            props: kind
                .props
                .iter()
                .map(|(key, value)| Prop {
                    key: key.clone(),
                    value: value.clone(),
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kind_library_is_space_43() {
        assert_eq!(spaces::KIND_LIBRARY.id, 43);
        assert_eq!(spaces::KIND_LIBRARY.name, "kind_library");
    }

    #[test]
    fn a_path_names_one_node() {
        assert_eq!(kind_node("a/b"), kind_node("a/b"));
        assert_ne!(kind_node("a/b"), kind_node("a/c"));
        assert_eq!(kind_node("a/b").space, spaces::KIND_LIBRARY.id);
        assert_ne!(kind_node("a/b").id, 0);
    }
}
