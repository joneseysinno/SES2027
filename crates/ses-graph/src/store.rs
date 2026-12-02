//! Node and hyperedge read/write against ruvector-graph.

use std::collections::{BTreeMap, HashSet};

use ruvector_graph::graph::GraphDB;
use ruvector_graph::hyperedge::HyperedgeBuilder;
use ruvector_graph::node::NodeBuilder;
use ruvector_graph::types::PropertyValue;
use ses_ports::{Edge, EdgeId, Endpoint, GraphError, GraphResult, NodeRef, SpaceDecl};

use crate::ids::{edge_key, node_id, parse_edge_key, parse_node_id};
use crate::index::{index_fields, payload_from_property, payload_key, payload_property};
use crate::GraphDb;

const ROLES_KEY: &str = "ses.roles";
/// How many times the node has been stored (see `Graph::version`).
const VERSION_KEY: &str = "ses.version";
const ATTR_PREFIX: &str = "attr.";

impl GraphDb {
    pub(crate) fn check_declared(&self, space: u16) -> GraphResult<()> {
        if self.declared.read().contains_key(&space) {
            Ok(())
        } else {
            Err(GraphError::UndeclaredSpace(space))
        }
    }

    pub(crate) fn space_name(&self, space: u16) -> GraphResult<String> {
        self.declared
            .read()
            .get(&space)
            .map(|d| d.name.to_string())
            .ok_or(GraphError::UndeclaredSpace(space))
    }

    pub(crate) fn declare_spaces(&self, decls: &[SpaceDecl]) -> GraphResult<()> {
        let _guard = self.lock.lock();
        for decl in decls {
            if decl.id == 0 || decl.id > ses_ports::node::spaces::MAX_SPACE_ID {
                return Err(GraphError::Invalid(format!(
                    "space id {} for '{}' must be between 1 and {}",
                    decl.id,
                    decl.name,
                    ses_ports::node::spaces::MAX_SPACE_ID
                )));
            }
            let declared = self.declared.read();
            if let Some(existing) = declared.get(&decl.id) {
                if existing == decl {
                    continue;
                }
                return Err(GraphError::Invalid(format!(
                    "space id {} is claimed by both '{}' and '{}'",
                    decl.id, existing.name, decl.name
                )));
            }
            if let Some(existing) = declared.values().find(|d| d.name == decl.name) {
                return Err(GraphError::Invalid(format!(
                    "space name '{}' is used by ids {} and {}",
                    decl.name, existing.id, decl.id
                )));
            }
            drop(declared);
            self.declared.write().insert(decl.id, *decl);
        }
        Ok(())
    }

    pub(crate) fn alloc_free_node(&self, space: SpaceDecl) -> GraphResult<NodeRef> {
        use rand::Rng;
        use ses_ports::node::ADDR_MAX;

        self.check_declared(space.id)?;
        let mut rng = rand::thread_rng();
        for _ in 0..16 {
            let addr = rng.r#gen::<u64>() & ADDR_MAX;
            if addr == 0 {
                continue;
            }
            let node = NodeRef::new(space.id, addr);
            if self.read_node(&node)?.is_none() {
                return Ok(node);
            }
        }
        Err(GraphError::Storage(
            "could not allocate a free node address".into(),
        ))
    }

    pub(crate) fn read_node(&self, node: &NodeRef) -> GraphResult<Option<Vec<u8>>> {
        self.check_declared(node.space)?;
        let id = node_id(node);
        let Some(n) = self.db.get_node(&id) else {
            return Ok(None);
        };
        let Some(prop) = n.get_property(payload_key()) else {
            return Ok(None);
        };
        Ok(payload_from_property(prop))
    }

    /// 0 when the node is absent. Nodes stored before versions existed
    /// count as stored once.
    pub(crate) fn node_version(&self, node: &NodeRef) -> GraphResult<u64> {
        self.check_declared(node.space)?;
        let Some(n) = self.db.get_node(&node_id(node)) else {
            return Ok(0);
        };
        if n.get_property(payload_key()).is_none() {
            return Ok(0);
        }
        Ok(match n.get_property(VERSION_KEY) {
            Some(PropertyValue::Integer(v)) if *v > 0 => *v as u64,
            _ => 1,
        })
    }

    pub(crate) fn write_node(
        &self,
        node: &NodeRef,
        payload: Vec<u8>,
        version: u64,
    ) -> GraphResult<()> {
        let label = self.space_name(node.space)?;
        let id = node_id(node);
        let mut builder = NodeBuilder::new()
            .id(id.clone())
            .label(label)
            .property(payload_key(), payload_property(&payload))
            .property(VERSION_KEY, PropertyValue::Integer(version as i64));
        for (key, value) in index_fields(&payload) {
            if key == payload_key()
                || key.starts_with(ATTR_PREFIX)
                || key == ROLES_KEY
                || key == VERSION_KEY
            {
                continue;
            }
            builder = builder.property(key, value);
        }
        self.db
            .create_node(builder.build())
            .map_err(|e| GraphError::Storage(e.to_string()))?;
        Ok(())
    }

    pub(crate) fn erase_node(&self, node: &NodeRef) -> GraphResult<()> {
        self.check_declared(node.space)?;
        let id = node_id(node);
        self.db
            .delete_node(&id)
            .map_err(|e| GraphError::Storage(e.to_string()))?;
        Ok(())
    }

    pub(crate) fn list_space(&self, space: SpaceDecl) -> GraphResult<Vec<(NodeRef, Vec<u8>)>> {
        self.check_declared(space.id)?;
        let mut out = Vec::new();
        for n in self.db.get_nodes_by_label(space.name) {
            let Some(node) = parse_node_id(&n.id) else {
                continue;
            };
            if node.space != space.id {
                continue;
            }
            let Some(prop) = n.get_property(payload_key()) else {
                continue;
            };
            let Some(bytes) = payload_from_property(prop) else {
                continue;
            };
            out.push((node, bytes));
        }
        out.sort_by_key(|(n, _)| *n);
        Ok(out)
    }

    pub(crate) fn find_in_space(
        &self,
        space: SpaceDecl,
        field: &str,
        value: &str,
    ) -> GraphResult<Vec<NodeRef>> {
        self.check_declared(space.id)?;
        let mut out = Vec::new();
        // Bookkeeping properties are not payload fields.
        if field == VERSION_KEY || field == ROLES_KEY || field == payload_key() {
            return Ok(out);
        }
        let candidates = self
            .db
            .get_nodes_by_property(field, &PropertyValue::String(value.to_string()));
        for n in candidates {
            if !n.has_label(space.name) {
                continue;
            }
            let Some(node) = parse_node_id(&n.id) else {
                continue;
            };
            if node.space == space.id {
                out.push(node);
            }
        }
        // Also match integer/bool encodings of the same text.
        if let Ok(i) = value.parse::<i64>() {
            for n in self
                .db
                .get_nodes_by_property(field, &PropertyValue::Integer(i))
            {
                if n.has_label(space.name)
                    && let Some(node) = parse_node_id(&n.id)
                    && node.space == space.id
                    && !out.contains(&node)
                {
                    out.push(node);
                }
            }
        }
        if value == "true" || value == "false" {
            let b = value == "true";
            for n in self
                .db
                .get_nodes_by_property(field, &PropertyValue::Boolean(b))
            {
                if n.has_label(space.name)
                    && let Some(node) = parse_node_id(&n.id)
                    && node.space == space.id
                    && !out.contains(&node)
                {
                    out.push(node);
                }
            }
        }
        out.sort();
        Ok(out)
    }

    pub(crate) fn validate_endpoints(&self, kind: &str, endpoints: &[Endpoint]) -> GraphResult<()> {
        if kind.trim().is_empty() {
            return Err(GraphError::Invalid("edge kind is empty".into()));
        }
        if endpoints.len() < 2 {
            return Err(GraphError::Invalid(format!(
                "edge '{kind}' needs at least two endpoints"
            )));
        }
        for ep in endpoints {
            if ep.role.trim().is_empty() {
                return Err(GraphError::Invalid(format!(
                    "edge '{kind}' has an endpoint without a role"
                )));
            }
            self.check_declared(ep.node.space)?;
        }
        Ok(())
    }

    pub(crate) fn write_edge(&self, edge: &Edge) -> GraphResult<()> {
        // ruvector requires every endpoint node to exist. SES allows linking to
        // an allocated address that has not been Put yet; create a stub.
        for ep in &edge.endpoints {
            let id = node_id(&ep.node);
            if self.db.get_node(&id).is_none() {
                let label = self.space_name(ep.node.space)?;
                let stub = NodeBuilder::new()
                    .id(id)
                    .label(label)
                    .property(payload_key(), payload_property(b"{}"))
                    .build();
                self.db
                    .create_node(stub)
                    .map_err(|e| GraphError::Storage(e.to_string()))?;
            }
        }
        let nodes: Vec<String> = edge.endpoints.iter().map(|e| node_id(&e.node)).collect();
        let roles: Vec<PropertyValue> = edge
            .endpoints
            .iter()
            .map(|e| PropertyValue::String(e.role.clone()))
            .collect();
        let mut builder = HyperedgeBuilder::with_id(edge_key(edge.id.0), nodes, edge.kind.clone())
            .property(ROLES_KEY, PropertyValue::Array(roles));
        for (k, v) in &edge.attrs {
            builder = builder.property(format!("{ATTR_PREFIX}{k}"), PropertyValue::String(v.clone()));
        }
        self.db
            .create_hyperedge(builder.build())
            .map_err(|e| GraphError::Storage(e.to_string()))?;
        Ok(())
    }

    pub(crate) fn erase_edge(&self, id: EdgeId) -> GraphResult<()> {
        let key = edge_key(id.0);
        self.db
            .delete_hyperedge(&key)
            .map_err(|e| GraphError::Storage(e.to_string()))?;
        Ok(())
    }

    pub(crate) fn from_hyperedge(
        h: &ruvector_graph::hyperedge::Hyperedge,
    ) -> Option<Edge> {
        let id = parse_edge_key(&h.id)?;
        let roles = match h.get_property(ROLES_KEY) {
            Some(PropertyValue::Array(items)) => items
                .iter()
                .map(|v| match v {
                    PropertyValue::String(s) => Some(s.clone()),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()?,
            _ => return None,
        };
        if roles.len() != h.nodes.len() {
            return None;
        }
        let mut endpoints = Vec::with_capacity(h.nodes.len());
        for (node_s, role) in h.nodes.iter().zip(roles) {
            let node = parse_node_id(node_s)?;
            endpoints.push(Endpoint { role, node });
        }
        let mut attrs = BTreeMap::new();
        for key in h.property_keys() {
            if let Some(rest) = key.strip_prefix(ATTR_PREFIX)
                && let Some(PropertyValue::String(v)) = h.get_property(key)
            {
                attrs.insert(rest.to_string(), v.clone());
            }
        }
        Some(Edge {
            id: EdgeId(id),
            kind: h.edge_type.clone(),
            endpoints,
            attrs,
        })
    }

    pub(crate) fn edges_at_node(
        &self,
        node: &NodeRef,
        kind: Option<&str>,
    ) -> GraphResult<Vec<Edge>> {
        self.check_declared(node.space)?;
        let id = node_id(node);
        let mut seen = HashSet::new();
        let mut out: Vec<Edge> = self
            .db
            .get_hyperedges_by_node(&id)
            .iter()
            .filter(|h| kind.map_or(true, |k| h.edge_type == k))
            .filter_map(Self::from_hyperedge)
            .filter(|e| e.touches(node))
            .filter(|e| seen.insert(e.id))
            .collect();
        out.sort_by_key(|e| e.id);
        Ok(out)
    }

    pub(crate) fn fetch_edge(&self, id: EdgeId) -> GraphResult<Option<Edge>> {
        let key = edge_key(id.0);
        Ok(self.db.get_hyperedge(&key).as_ref().and_then(Self::from_hyperedge))
    }

    pub(crate) fn max_edge_counter(db: &GraphDB) -> u64 {
        let mut max = 0u64;
        let mut seen = HashSet::new();
        for n in db.all_nodes() {
            for h in db.get_hyperedges_by_node(&n.id) {
                if !seen.insert(h.id.clone()) {
                    continue;
                }
                if let Some(id) = parse_edge_key(&h.id) {
                    let (counter, _) = crate::ids::split_edge_id(id);
                    max = max.max(counter + 1);
                }
            }
        }
        max
    }
}
