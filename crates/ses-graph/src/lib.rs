//! SES storage on top of infinite-db 0.4.0 (embedded).
//!
//! This is the only crate that calls `InfiniteDb`. Suites see the
//! [`ses_ports::Graph`] trait: nodes with opaque payloads, relationships as
//! hyperedges, and `apply`, which is SES's application transaction.
//!
//! # Engine constraints this crate hides
//!
//! * The endpoint reverse index keys every coordinate with 7 bits. Node
//!   addresses are therefore eight base-128 digits, space ids stay below 127,
//!   and edge ids carry a 14-bit "slot" that is unique among the edges
//!   touching any one node. A node may touch at most 16384 live edges.
//! * Writes are queued. `apply` ends with `sync()`, so success means durable
//!   and visible.
//! * There are no multi-record transactions. `apply` records the prior state
//!   of everything it touches and restores it if a later step fails.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use infinite_db::infinitedb_core::address::{DimensionVector, RevisionId, SpaceId};
use infinite_db::infinitedb_core::hyperedge::{
    Directionality, EndpointPolarity, EndpointRef, EndpointRole, Hyperedge, HyperedgeId,
    HyperedgeKind,
};
use infinite_db::infinitedb_core::space::{SpaceConfig, SpaceError};
use infinite_db::{EngineError, InfiniteDb};
use parking_lot::{ReentrantMutex, RwLock};
use rand::Rng;
use ses_ports::node::{spaces, ADDR_DIGITS, ADDR_MAX};
use ses_ports::{
    Edge, EdgeId, Endpoint, Graph, GraphError, GraphResult, Guard, NodeRef, Op, SpaceDecl,
};

const EDGE_SPACE: SpaceId = SpaceId(spaces::EDGE_SPACE_ID as u64);
const SLOT_BITS: u32 = 14;
const SLOT_COUNT: u64 = 1 << SLOT_BITS;

fn storage(e: EngineError) -> GraphError {
    GraphError::Storage(e.to_string())
}

/// Pack a monotonically increasing counter and a 14-bit slot into an edge id.
///
/// The index sees only the low 7 bits of each 32-bit half, which is where the
/// slot lives; the counter fills the remaining bits so ids stay globally
/// unique.
fn make_edge_id(counter: u64, slot: u64) -> u64 {
    let lo = ((counter & 0x1FF_FFFF) << 7) | (slot & 0x7F);
    let hi = (((counter >> 25) & 0x1FF_FFFF) << 7) | (slot >> 7);
    (hi << 32) | lo
}

fn split_edge_id(id: u64) -> (u64, u64) {
    let lo = id & 0xFFFF_FFFF;
    let hi = id >> 32;
    let counter = (lo >> 7) | ((hi >> 7) << 25);
    let slot = (lo & 0x7F) | ((hi & 0x7F) << 7);
    (counter, slot)
}

fn point(node: &NodeRef) -> DimensionVector {
    DimensionVector::new(node.digits().to_vec())
}

enum Undo {
    RestoreNode { node: NodeRef, prev: Option<Vec<u8>> },
    DeleteEdge(EdgeId),
    RestoreEdge(Edge),
}

/// The embedded store plus the bookkeeping the engine does not provide.
pub struct GraphDb {
    db: InfiniteDb,
    declared: RwLock<HashMap<u16, SpaceDecl>>,
    lock: ReentrantMutex<()>,
    next_counter: AtomicU64,
}

impl GraphDb {
    /// Open or create the database directory.
    pub fn open(dir: impl AsRef<Path>) -> GraphResult<Self> {
        let dir = dir.as_ref();
        std::fs::create_dir_all(dir).map_err(|e| GraphError::Storage(e.to_string()))?;
        let db = InfiniteDb::open(dir).map_err(storage)?;
        let edge_cfg = SpaceConfig::new(EDGE_SPACE, "ses.edges", 2)
            .with_bits_per_dim(32)
            .with_shard_bits(0)
            .without_error_space();
        register_ignoring_duplicates(&db, edge_cfg)?;

        let mut max_counter = 0u64;
        for edge in db.query_hyperedges(EDGE_SPACE, None).map_err(storage)? {
            max_counter = max_counter.max(split_edge_id(edge.id.0).0 + 1);
        }
        Ok(Self {
            db,
            declared: RwLock::new(HashMap::new()),
            lock: ReentrantMutex::new(()),
            next_counter: AtomicU64::new(max_counter),
        })
    }

    fn check_declared(&self, space: u16) -> GraphResult<()> {
        if self.declared.read().contains_key(&space) {
            Ok(())
        } else {
            Err(GraphError::UndeclaredSpace(space))
        }
    }

    fn retrying<T>(&self, mut f: impl FnMut() -> Result<T, EngineError>) -> GraphResult<T> {
        let mut attempts = 0;
        loop {
            match f() {
                Ok(v) => return Ok(v),
                Err(e) if e.is_retryable() && attempts < 8 => {
                    attempts += 1;
                    self.db.sync_derivation();
                    let wait = e.retry_hint_ms().unwrap_or(50).min(500);
                    std::thread::sleep(std::time::Duration::from_millis(wait));
                }
                Err(e) => return Err(storage(e)),
            }
        }
    }

    fn read_node(&self, node: &NodeRef) -> GraphResult<Option<Vec<u8>>> {
        self.check_declared(node.space)?;
        let p = point(node);
        let records = self
            .db
            .query_bbox(SpaceId(node.space as u64), p.clone(), p, None)
            .map_err(storage)?;
        let latest = records.into_iter().max_by_key(|r| r.revision);
        Ok(match latest {
            Some(r) if !r.tombstone => Some(r.data),
            _ => None,
        })
    }

    fn write_node(&self, node: &NodeRef, payload: Vec<u8>) -> GraphResult<()> {
        self.retrying(|| {
            self.db
                .insert(SpaceId(node.space as u64), point(node), payload.clone())
                .map(|_| ())
        })
    }

    fn erase_node(&self, node: &NodeRef) -> GraphResult<()> {
        self.retrying(|| {
            self.db
                .delete(SpaceId(node.space as u64), point(node))
                .map(|_| ())
        })
    }

    fn to_hyperedge(&self, edge: &Edge) -> Hyperedge {
        Hyperedge {
            id: HyperedgeId(edge.id.0),
            kind: HyperedgeKind::new(edge.kind.clone()),
            endpoints: edge
                .endpoints
                .iter()
                .map(|ep| {
                    EndpointRef::new(
                        EndpointRole::new(ep.role.clone()),
                        SpaceId(ep.node.space as u64),
                        point(&ep.node),
                    )
                    .with_polarity(EndpointPolarity::Neutral)
                })
                .collect(),
            weight_milli: None,
            metadata: edge.attrs.clone(),
            valid_from: RevisionId::ZERO,
            valid_to: None,
            directionality: Directionality::Undirected,
            authoring_frame: None,
            computation: None,
        }
    }

    fn from_hyperedge(h: &Hyperedge) -> Option<Edge> {
        let mut endpoints = Vec::with_capacity(h.endpoints.len());
        for ep in &h.endpoints {
            let space = u16::try_from(ep.space.0).ok()?;
            let node = NodeRef::from_digits(space, &ep.node.coords)?;
            endpoints.push(Endpoint {
                role: ep.role.0.clone(),
                node,
            });
        }
        Some(Edge {
            id: EdgeId(h.id.0),
            kind: h.kind.0.clone(),
            endpoints,
            attrs: h.metadata.clone(),
        })
    }

    fn validate_endpoints(&self, kind: &str, endpoints: &[Endpoint]) -> GraphResult<()> {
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

    fn write_edge(&self, edge: &Edge) -> GraphResult<()> {
        let hyperedge = self.to_hyperedge(edge);
        self.retrying(|| self.db.insert_hyperedge(EDGE_SPACE, hyperedge.clone()).map(|_| ()))
    }

    fn erase_edge(&self, id: EdgeId) -> GraphResult<()> {
        self.retrying(|| self.db.delete_hyperedge(EDGE_SPACE, HyperedgeId(id.0)).map(|_| ()))
    }

    fn slots_used_at(&self, node: &NodeRef) -> GraphResult<HashSet<u64>> {
        Ok(self
            .edges_at(node, None)?
            .into_iter()
            .map(|e| split_edge_id(e.id.0).1)
            .collect())
    }

    fn rollback(&self, undo: Vec<Undo>) {
        for step in undo.into_iter().rev() {
            let result = match step {
                Undo::RestoreNode { node, prev: Some(bytes) } => self.write_node(&node, bytes),
                Undo::RestoreNode { node, prev: None } => self.erase_node(&node),
                Undo::DeleteEdge(id) => self.erase_edge(id),
                Undo::RestoreEdge(edge) => self.write_edge(&edge),
            };
            if let Err(e) = result {
                tracing::error!("rollback step failed: {e}");
            }
        }
        if let Err(e) = self.db.sync() {
            tracing::error!("rollback sync failed: {e}");
        }
    }
}

fn register_ignoring_duplicates(db: &InfiniteDb, cfg: SpaceConfig) -> GraphResult<()> {
    match db.register_space(cfg) {
        Ok(()) => Ok(()),
        Err(EngineError::RegistrySpace(SpaceError::DuplicateId(_)))
        | Err(EngineError::RegistrySpace(SpaceError::DuplicateName(_))) => Ok(()),
        Err(e) => Err(storage(e)),
    }
}

impl Graph for GraphDb {
    fn declare(&self, decls: &[SpaceDecl]) -> GraphResult<()> {
        let _guard = self.lock.lock();
        for decl in decls {
            if decl.id == 0 || decl.id > spaces::MAX_SPACE_ID {
                return Err(GraphError::Invalid(format!(
                    "space id {} for '{}' must be between 1 and {}",
                    decl.id,
                    decl.name,
                    spaces::MAX_SPACE_ID
                )));
            }
            {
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
            }
            let cfg = SpaceConfig::new(SpaceId(decl.id as u64), decl.name, ADDR_DIGITS)
                .with_bits_per_dim(7)
                .with_shard_bits(0)
                .without_error_space();
            register_ignoring_duplicates(&self.db, cfg)?;
            self.declared.write().insert(decl.id, *decl);
        }
        Ok(())
    }

    fn alloc_node(&self, space: SpaceDecl) -> GraphResult<NodeRef> {
        self.check_declared(space.id)?;
        let mut rng = rand::thread_rng();
        for _ in 0..16 {
            let addr = rng.gen::<u64>() & ADDR_MAX;
            if addr == 0 {
                continue;
            }
            let node = NodeRef::new(space.id, addr);
            if self.read_node(&node)?.is_none() {
                return Ok(node);
            }
        }
        Err(GraphError::Storage("could not allocate a free node address".into()))
    }

    fn get(&self, node: &NodeRef) -> GraphResult<Option<Vec<u8>>> {
        self.read_node(node)
    }

    fn list(&self, space: SpaceDecl) -> GraphResult<Vec<(NodeRef, Vec<u8>)>> {
        self.check_declared(space.id)?;
        let records = self
            .db
            .query(SpaceId(space.id as u64), None)
            .map_err(storage)?;
        let mut out: Vec<(NodeRef, Vec<u8>)> = records
            .into_iter()
            .filter(|r| !r.tombstone)
            .filter_map(|r| {
                NodeRef::from_digits(space.id, &r.address.point.coords).map(|n| (n, r.data))
            })
            .collect();
        out.sort_by_key(|(n, _)| *n);
        Ok(out)
    }

    fn edges_at(&self, node: &NodeRef, kind: Option<&str>) -> GraphResult<Vec<Edge>> {
        self.check_declared(node.space)?;
        let probe = EndpointRef::new(
            EndpointRole::new("probe"),
            SpaceId(node.space as u64),
            point(node),
        );
        let found = self
            .db
            .query_hyperedges_for_endpoint(EDGE_SPACE, &probe, None)
            .map_err(storage)?;
        let mut seen = HashSet::new();
        let mut out: Vec<Edge> = found
            .iter()
            .filter(|h| h.valid_to.is_none())
            .filter(|h| kind.map_or(true, |k| h.kind.0 == k))
            .filter_map(Self::from_hyperedge)
            .filter(|e| e.touches(node))
            .filter(|e| seen.insert(e.id))
            .collect();
        out.sort_by_key(|e| e.id);
        Ok(out)
    }

    fn edge(&self, id: EdgeId) -> GraphResult<Option<Edge>> {
        let found = self
            .db
            .fetch_hyperedge_by_id(EDGE_SPACE, HyperedgeId(id.0), None)
            .map_err(storage)?;
        Ok(found.as_ref().and_then(Self::from_hyperedge))
    }

    fn apply(&self, ops: Vec<Op>) -> GraphResult<Vec<EdgeId>> {
        let _guard = self.lock.lock();

        // Validate everything before touching storage.
        for op in &ops {
            match op {
                Op::Put { node, payload } => {
                    self.check_declared(node.space)?;
                    if payload.is_empty() {
                        return Err(GraphError::Invalid("node payload is empty".into()));
                    }
                }
                Op::Delete { node } => self.check_declared(node.space)?,
                Op::Link(new) => self.validate_endpoints(&new.kind, &new.endpoints)?,
                Op::UpdateEdge(edge) => self.validate_endpoints(&edge.kind, &edge.endpoints)?,
                Op::Unlink(_) => {}
            }
        }

        let mut undo: Vec<Undo> = Vec::new();
        let mut created: Vec<EdgeId> = Vec::new();
        let mut touched: HashSet<NodeRef> = HashSet::new();
        let mut slots: HashMap<NodeRef, HashSet<u64>> = HashMap::new();

        let result: GraphResult<()> = (|| {
            for op in ops {
                match op {
                    Op::Put { node, payload } => {
                        if touched.insert(node) {
                            undo.push(Undo::RestoreNode {
                                node,
                                prev: self.read_node(&node)?,
                            });
                        }
                        self.write_node(&node, payload)?;
                    }
                    Op::Delete { node } => {
                        if touched.insert(node) {
                            undo.push(Undo::RestoreNode {
                                node,
                                prev: self.read_node(&node)?,
                            });
                        }
                        self.erase_node(&node)?;
                    }
                    Op::Link(new) => {
                        for ep in &new.endpoints {
                            if !slots.contains_key(&ep.node) {
                                slots.insert(ep.node, self.slots_used_at(&ep.node)?);
                            }
                        }
                        let counter = self.next_counter.fetch_add(1, Ordering::SeqCst);
                        let slot = (0..SLOT_COUNT)
                            .map(|i| (counter + i) % SLOT_COUNT)
                            .find(|s| new.endpoints.iter().all(|ep| !slots[&ep.node].contains(s)))
                            .ok_or_else(|| {
                                GraphError::Capacity(format!(
                                    "'{}' cannot be linked: a record already has the maximum {} relationships",
                                    new.kind, SLOT_COUNT
                                ))
                            })?;
                        let id = EdgeId(make_edge_id(counter, slot));
                        for ep in &new.endpoints {
                            slots.get_mut(&ep.node).map(|s| s.insert(slot));
                        }
                        let edge = Edge {
                            id,
                            kind: new.kind,
                            endpoints: new.endpoints,
                            attrs: new.attrs,
                        };
                        undo.push(Undo::DeleteEdge(id));
                        self.write_edge(&edge)?;
                        created.push(id);
                    }
                    Op::UpdateEdge(edge) => {
                        let prev = self.edge(edge.id)?.ok_or_else(|| {
                            GraphError::Invalid(format!("edge {} does not exist", edge.id.0))
                        })?;
                        if prev.endpoints != edge.endpoints || prev.kind != edge.kind {
                            return Err(GraphError::Invalid(
                                "an edge update may change attributes only".into(),
                            ));
                        }
                        undo.push(Undo::RestoreEdge(prev));
                        self.write_edge(&edge)?;
                    }
                    Op::Unlink(id) => {
                        if let Some(prev) = self.edge(id)? {
                            undo.push(Undo::RestoreEdge(prev));
                            self.erase_edge(id)?;
                        }
                    }
                }
            }
            self.db.sync().map_err(storage)
        })();

        match result {
            Ok(()) => Ok(created),
            Err(e) => {
                self.rollback(undo);
                Err(e)
            }
        }
    }

    fn command(&self) -> Box<dyn Guard + '_> {
        Box::new(self.lock.lock())
    }
}

/// Attributes helper for tests and callers building edges by hand.
pub fn attrs<const N: usize>(pairs: [(&str, &str); N]) -> BTreeMap<String, String> {
    pairs
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[cfg(test)]
mod tests;
