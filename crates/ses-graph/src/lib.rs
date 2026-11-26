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

mod edge_store;
mod ids;
mod node_store;
mod tx;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicU64;

use infinite_db::infinitedb_core::address::SpaceId;
use infinite_db::infinitedb_core::space::SpaceConfig;
use infinite_db::{EngineError, InfiniteDb};
use parking_lot::{ReentrantMutex, RwLock};
use ses_ports::node::spaces;
use ses_ports::{
    Edge, EdgeId, Graph, GraphError, GraphResult, Guard, NodeRef, Op, SpaceDecl,
};

use ids::split_edge_id;
use node_store::register_ignoring_duplicates;

pub use ids::attrs;

const EDGE_SPACE: SpaceId = SpaceId(spaces::EDGE_SPACE_ID as u64);
const SLOT_COUNT: u64 = 1 << 14;

pub(crate) fn storage(e: EngineError) -> GraphError {
    GraphError::Storage(e.to_string())
}

/// The embedded store plus the bookkeeping the engine does not provide.
pub struct GraphDb {
    pub(crate) db: InfiniteDb,
    pub(crate) declared: RwLock<HashMap<u16, SpaceDecl>>,
    pub(crate) lock: ReentrantMutex<()>,
    pub(crate) next_counter: AtomicU64,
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

    fn list(&self, space: SpaceDecl) -> GraphResult<Vec<(NodeRef, Vec<u8>)>> {
        self.list_space(space)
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
