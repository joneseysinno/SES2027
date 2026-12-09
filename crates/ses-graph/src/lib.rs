//! SES storage on infinite-db 0.5, the claim ledger.
//!
//! This is the only crate that calls `infinite_db`. Suites see the
//! [`ses_ports::Graph`] trait: nodes with payloads, relationships as
//! hyperedges with roles, and `apply`, SES's application transaction.
//! How each of those is written as a claim is in [`claims`].
//!
//! # How the Graph promises are kept
//!
//! * **One command, all or nothing.** `apply` checks every step first, builds
//!   every claim, asserts them in one write session and commits once.
//!   Nothing asserted is visible before the commit, and a crash before the
//!   commit leaves nothing behind (tested). There is no undo log.
//! * **Durable.** `commit` syncs the session log before it returns.
//! * **Visible to the next read.** `fetch` sees a commit at once. The
//!   relationship index (`incident`) can lag a commit, so `apply` seals
//!   after any command that changes relationships (about 0.1 ms).
//! * **Versions** are counted from the ledger: the number of stored revisions
//!   since the node was last deleted. No counter is kept anywhere.
//! * **list / find / find_tag** come from [`catalog`], SES's in-memory view
//!   rebuilt from the ledger at open. `find_tag` reads claim tags only.
//!
//! Engine behaviour that shaped this crate, and what would make it simpler or
//! faster, is logged in `docs/infinite-db/feedback.md`.

mod catalog;
mod claims;
mod lens;
pub mod migrate;
mod tx;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use infinite_db::{Claim, InfiniteDb, ReadView, RevisionId, WriteSession};
use parking_lot::{Mutex, ReentrantMutex, RwLock};
use ses_ports::node::spaces::{MAX_SPACE_ID, RESERVED_SPACE_MIN};
use ses_ports::{Edge, EdgeId, Graph, GraphError, GraphResult, Guard, NodeRef, Op, SpaceDecl};

use crate::catalog::Catalog;

/// Folder inside the data directory that holds the ledger.
pub const LEDGER_DIR: &str = "ledger";
/// How long `apply` waits for the relationship index to catch up.
pub(crate) const SEAL_DEADLINE: Duration = Duration::from_secs(5);
/// Commits per write session before its log is retired and a new one opened.
#[cfg(not(test))]
const SESSION_COMMITS: u32 = 1024;
#[cfg(test)]
const SESSION_COMMITS: u32 = 8;

/// Attributes helper for tests and callers building edges by hand.
pub fn attrs<const N: usize>(pairs: [(&str, &str); N]) -> BTreeMap<String, String> {
    pairs
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Timings for the speed notes in `docs/infinite-db/feedback.md`.
#[derive(Debug, Clone, Copy, Default)]
pub struct GraphStats {
    pub open: Duration,
    pub commits: u64,
    pub commit_total: Duration,
    pub seals: u64,
    pub seal_total: Duration,
    pub claims_written: u64,
}

pub(crate) struct Writer {
    pub(crate) session: WriteSession,
    pub(crate) commits: u32,
    pub(crate) last: Option<RevisionId>,
}

#[derive(Default)]
struct Counters {
    commits: AtomicU64,
    commit_ns: AtomicU64,
    seals: AtomicU64,
    seal_ns: AtomicU64,
    claims: AtomicU64,
}

/// The ledger plus what SES keeps beside it.
pub struct GraphDb {
    pub(crate) db: InfiniteDb,
    pub(crate) writer: Mutex<Writer>,
    pub(crate) declared: RwLock<HashMap<u16, SpaceDecl>>,
    pub(crate) lock: ReentrantMutex<()>,
    pub(crate) catalog: RwLock<Catalog>,
    opened_in: Duration,
    counters: Counters,
}

impl GraphDb {
    /// Open or create the ledger in `<dir>/ledger`. An older `graph.redb` in
    /// `dir` is ignored (aj, 2026-12-04: that data was concept testing).
    pub fn open(dir: impl AsRef<Path>) -> GraphResult<Self> {
        let started = Instant::now();
        let path = dir.as_ref().join(LEDGER_DIR);
        std::fs::create_dir_all(&path).map_err(storage)?;
        let db = InfiniteDb::open(&path).map_err(storage)?;
        let cut = db.seal(SEAL_DEADLINE).map_err(storage)?;
        let (claims, _feed) = db.bootstrap(&cut).map_err(storage)?;
        let catalog = Catalog::from_claims(&claims);
        let session = db.open_session().map_err(storage)?;
        Ok(Self {
            db,
            writer: Mutex::new(Writer {
                session,
                commits: 0,
                last: None,
            }),
            declared: RwLock::new(HashMap::new()),
            lock: ReentrantMutex::new(()),
            catalog: RwLock::new(catalog),
            opened_in: started.elapsed(),
            counters: Counters::default(),
        })
    }

    pub fn stats(&self) -> GraphStats {
        let c = &self.counters;
        GraphStats {
            open: self.opened_in,
            commits: c.commits.load(Ordering::Relaxed),
            commit_total: Duration::from_nanos(c.commit_ns.load(Ordering::Relaxed)),
            seals: c.seals.load(Ordering::Relaxed),
            seal_total: Duration::from_nanos(c.seal_ns.load(Ordering::Relaxed)),
            claims_written: c.claims.load(Ordering::Relaxed),
        }
    }

    pub(crate) fn note_commit(&self, took: Duration, claims: usize) {
        self.counters.commits.fetch_add(1, Ordering::Relaxed);
        self.counters
            .commit_ns
            .fetch_add(took.as_nanos() as u64, Ordering::Relaxed);
        self.counters
            .claims
            .fetch_add(claims as u64, Ordering::Relaxed);
    }

    pub(crate) fn note_seal(&self, took: Duration) {
        self.counters.seals.fetch_add(1, Ordering::Relaxed);
        self.counters
            .seal_ns
            .fetch_add(took.as_nanos() as u64, Ordering::Relaxed);
    }

    pub(crate) fn seal_now(&self) {
        let started = Instant::now();
        if let Err(e) = self.db.seal(SEAL_DEADLINE) {
            tracing::warn!("seal after commit failed; relationship reads may lag: {e}");
        }
        self.note_seal(started.elapsed());
    }

    pub(crate) fn space_name(&self, space: u16) -> GraphResult<&'static str> {
        self.declared
            .read()
            .get(&space)
            .map(|d| d.name)
            .ok_or(GraphError::UndeclaredSpace(space))
    }

    pub(crate) fn check_declared(&self, space: u16) -> GraphResult<()> {
        self.space_name(space).map(|_| ())
    }

    /// Every stored revision of the node's id, oldest first.
    pub(crate) fn revisions(&self, node: &NodeRef) -> Vec<Claim> {
        self.db.fetch(claims::node_id(node), ReadView::Live)
    }

    /// The live payload, if the latest revision of this id is a node in
    /// `node.space`.
    pub(crate) fn latest_payload(&self, node: &NodeRef) -> Option<Vec<u8>> {
        let revs = self.revisions(node);
        let last = revs.last()?;
        (!last.tombstone() && last.scope().0 == node.space as u64).then(|| last.payload().to_vec())
    }

    /// Payloads since the last delete, oldest first (see [`Graph::history`]).
    pub(crate) fn payload_history(&self, node: &NodeRef) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for claim in self.revisions(node) {
            if claim.scope().0 != node.space as u64 {
                continue;
            }
            if claim.tombstone() {
                out.clear();
            } else {
                out.push(claim.payload().to_vec());
            }
        }
        out
    }

    pub(crate) fn count_version(&self, node: &NodeRef) -> u64 {
        let mut version = 0;
        for claim in self.revisions(node) {
            if claim.scope().0 != node.space as u64 {
                continue;
            }
            version = if claim.tombstone() { 0 } else { version + 1 };
        }
        version
    }

    fn declare_spaces(&self, decls: &[SpaceDecl]) -> GraphResult<()> {
        let _guard = self.lock.lock();
        for decl in decls {
            if decl.id == 0 || decl.id > MAX_SPACE_ID {
                return Err(GraphError::Invalid(format!(
                    "space id {} for '{}' must be between 1 and {MAX_SPACE_ID}",
                    decl.id, decl.name
                )));
            }
            let mut declared = self.declared.write();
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
            declared.insert(decl.id, *decl);
        }
        Ok(())
    }

    fn find_field(&self, space: SpaceDecl, field: &str, value: &str) -> GraphResult<Vec<NodeRef>> {
        self.check_declared(space.id)?;
        if let Some(index) = self.catalog.read().field(space.id, field) {
            return Ok(index.lookup(value));
        }
        // First search on this field: build its index under the command lock
        // so no apply slips in between the scan and the insert.
        let _guard = self.lock.lock();
        if let Some(index) = self.catalog.read().field(space.id, field) {
            return Ok(index.lookup(value));
        }
        let nodes = self.catalog.read().live(space.id);
        let rows = nodes
            .into_iter()
            .map(|node| {
                let value = self
                    .latest_payload(&node)
                    .and_then(|p| catalog::parse(&p))
                    .and_then(|v| catalog::field_value(&v, field));
                (node, value)
            })
            .collect();
        let mut catalog = self.catalog.write();
        catalog.add_field(space.id, field, rows);
        Ok(catalog
            .field(space.id, field)
            .map(|i| i.lookup(value))
            .unwrap_or_default())
    }
}

pub(crate) fn storage(e: impl std::fmt::Display) -> GraphError {
    GraphError::Storage(e.to_string())
}

impl Graph for GraphDb {
    fn declare(&self, decls: &[SpaceDecl]) -> GraphResult<()> {
        self.declare_spaces(decls)
    }

    fn alloc_node(&self, space: SpaceDecl) -> GraphResult<NodeRef> {
        use rand::Rng;
        self.check_declared(space.id)?;
        let mut rng = rand::thread_rng();
        for _ in 0..16 {
            let id: u128 = rng.r#gen();
            if id == 0 {
                continue;
            }
            let node = NodeRef::new(space.id, id);
            if self.revisions(&node).is_empty() {
                return Ok(node);
            }
        }
        Err(GraphError::Storage(
            "could not allocate a free node id".into(),
        ))
    }

    fn get(&self, node: &NodeRef) -> GraphResult<Option<Vec<u8>>> {
        self.check_declared(node.space)?;
        Ok(self.latest_payload(node))
    }

    fn version(&self, node: &NodeRef) -> GraphResult<u64> {
        self.check_declared(node.space)?;
        Ok(self.count_version(node))
    }

    fn history(&self, node: &NodeRef) -> GraphResult<Vec<Vec<u8>>> {
        self.check_declared(node.space)?;
        Ok(self.payload_history(node))
    }

    fn list(&self, space: SpaceDecl) -> GraphResult<Vec<(NodeRef, Vec<u8>)>> {
        self.check_declared(space.id)?;
        let nodes = self.catalog.read().live(space.id);
        Ok(nodes
            .into_iter()
            .filter_map(|n| self.latest_payload(&n).map(|p| (n, p)))
            .collect())
    }

    fn find(&self, space: SpaceDecl, field: &str, value: &str) -> GraphResult<Vec<NodeRef>> {
        self.find_field(space, field, value)
    }

    fn find_tag(&self, space: SpaceDecl, tag: ses_ports::Tag) -> GraphResult<Vec<NodeRef>> {
        self.check_declared(space.id)?;
        Ok(self.catalog.read().tagged(space.id, tag))
    }

    fn edges_at(&self, node: &NodeRef, kind: Option<&str>) -> GraphResult<Vec<Edge>> {
        self.check_declared(node.space)?;
        let rows = self
            .db
            .incident(claims::node_id(node), None, ReadView::Live)
            .map_err(storage)?;
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (id, _polarity) in rows {
            if !seen.insert(id) {
                continue;
            }
            let Some(edge) = self.edge(EdgeId(id.raw()))? else {
                continue;
            };
            if kind.is_some_and(|k| edge.kind != k) || !edge.touches(node) {
                continue;
            }
            out.push(edge);
        }
        out.sort_by_key(|e| e.id);
        Ok(out)
    }

    fn edge(&self, id: EdgeId) -> GraphResult<Option<Edge>> {
        let revs = self
            .db
            .fetch(infinite_db::NodeId::from_raw(id.0), ReadView::Live);
        Ok(revs.last().and_then(claims::edge_from_claim))
    }

    fn apply(&self, ops: Vec<Op>) -> GraphResult<Vec<EdgeId>> {
        self.apply_ops(ops)
    }

    fn command(&self) -> Box<dyn Guard + '_> {
        Box::new(self.lock.lock())
    }

    fn higraph(
        &self,
        spec: &ses_ports::lens::HigraphSpec,
    ) -> GraphResult<ses_ports::lens::HigraphView> {
        lens::read(self, spec)
    }
}

/// Space ids at or above this are the graph's own (see `ses_ports::spaces`).
pub const RESERVED_SPACES: u16 = RESERVED_SPACE_MIN;
