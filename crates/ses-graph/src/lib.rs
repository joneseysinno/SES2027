//! SES storage on top of ruvector-graph (embedded redb).
//!
//! This is the only crate that calls `ruvector_graph`. Suites see the
//! [`ses_ports::Graph`] trait: nodes with opaque payloads, relationships as
//! hyperedges, and `apply`, which is SES's application transaction.
//!
//! The previous InfiniteDb backend is shelved under `src/shelved/` and is not
//! built. Enable the `infinite` feature only if that path is restored.
//!
//! # Behaviour this crate provides
//!
//! * Nodes keep the public [`NodeRef`] identity; the engine stores that string
//!   as the node id and the space name as a label.
//! * JSON payloads are stored whole. Top-level and one-level-nested scalars are
//!   also indexed as properties so [`Graph::find`] can look them up.
//! * `apply` records the prior state of everything it touches and restores it
//!   if a later step fails. Each ruvector write commits on its own.

mod ids;
mod index;
mod store;
mod tx;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicU64;

use parking_lot::{ReentrantMutex, RwLock};
use ruvector_graph::graph::GraphDB;
use ses_ports::{Edge, EdgeId, Graph, GraphError, GraphResult, Guard, NodeRef, Op, SpaceDecl};

pub use ids::attrs;

pub(crate) const SLOT_COUNT: u64 = 1 << 14;

/// The embedded store plus the bookkeeping the engine does not provide.
pub struct GraphDb {
    pub(crate) db: GraphDB,
    pub(crate) declared: RwLock<HashMap<u16, SpaceDecl>>,
    pub(crate) lock: ReentrantMutex<()>,
    pub(crate) next_counter: AtomicU64,
}

impl GraphDb {
    /// Open or create `graph.redb` inside `dir`.
    pub fn open(dir: impl AsRef<Path>) -> GraphResult<Self> {
        let dir = dir.as_ref();
        std::fs::create_dir_all(dir).map_err(|e| GraphError::Storage(e.to_string()))?;
        let path = dir.join("graph.redb");
        let db = GraphDB::with_storage(&path).map_err(|e| GraphError::Storage(e.to_string()))?;
        let next = Self::max_edge_counter(&db);
        Ok(Self {
            db,
            declared: RwLock::new(HashMap::new()),
            lock: ReentrantMutex::new(()),
            next_counter: AtomicU64::new(next),
        })
    }
}

impl Graph for GraphDb {
    fn declare(&self, decls: &[SpaceDecl]) -> GraphResult<()> {
        self.declare_spaces(decls)
    }

    fn alloc_node(&self, space: SpaceDecl) -> GraphResult<NodeRef> {
        self.alloc_free_node(space)
    }

    fn get(&self, node: &NodeRef) -> GraphResult<Option<Vec<u8>>> {
        self.read_node(node)
    }

    fn version(&self, node: &NodeRef) -> GraphResult<u64> {
        self.node_version(node)
    }

    fn list(&self, space: SpaceDecl) -> GraphResult<Vec<(NodeRef, Vec<u8>)>> {
        self.list_space(space)
    }

    fn find(&self, space: SpaceDecl, field: &str, value: &str) -> GraphResult<Vec<NodeRef>> {
        self.find_in_space(space, field, value)
    }

    fn edges_at(&self, node: &NodeRef, kind: Option<&str>) -> GraphResult<Vec<Edge>> {
        self.edges_at_node(node, kind)
    }

    fn edge(&self, id: EdgeId) -> GraphResult<Option<Edge>> {
        self.fetch_edge(id)
    }

    fn apply(&self, ops: Vec<Op>) -> GraphResult<Vec<EdgeId>> {
        self.apply_ops(ops)
    }

    fn command(&self) -> Box<dyn Guard + '_> {
        Box::new(self.lock.lock())
    }
}
