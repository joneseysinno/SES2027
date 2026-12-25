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
//!   every claim, asserts them on the open write session and commits once.
//!   Nothing asserted is visible before the commit, and a crash before the
//!   commit leaves nothing behind (tested). There is no undo log.
//! * **Durable.** `commit` syncs the session log before it returns.
//! * **Visible to the next read.** `commit` returns only when `fetch`,
//!   `incident`, and the other reads see the intent.
//! * **Versions** are counted from the ledger: the number of stored revisions
//!   since the node was last deleted. No counter is kept anywhere.
//! * **list / find / find_tag** are engine reads: `live_ids`, `fetch_latest`,
//!   and `find_by_tag`. `find_tag` reads claim tags only.
//!
//! Engine behaviour that shaped this crate, and what would make it simpler or
//! faster, is logged in `docs/infinite-db/feedback.md`.

mod claims;
mod feed;
pub mod backup;
pub mod keys;
mod lens;
pub mod migrate;
pub mod rewrite;
mod pinned;
mod tx;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use infinite_db::{Claim, InfiniteDb, ReadView, WriteSession};
use parking_lot::{Mutex, ReentrantMutex, RwLock};
use ses_ports::node::spaces::{MAX_SPACE_ID, RESERVED_SPACE_MIN};
use ses_ports::{
    Edge, EdgeId, Graph, GraphError, GraphResult, Guard, HistoryClaim, NodeRef, Op, SpaceDecl,
};

/// Folder inside the data directory that holds the ledger.
pub const LEDGER_DIR: &str = "ledger";
/// How long a sealed read waits for a repeatable cut.
pub(crate) const SEAL_DEADLINE: Duration = Duration::from_secs(5);
/// Last-copy fallback: same-session claims this close still belong to one
/// save when `commits.bin` cannot name the commit (ADR 0122). Session 1
/// of the live ledger stalled 505 ms between claims of one save.
const LAST_COPY_GAP_MS: u64 = 750;

/// The stamp just before `revision` in HLC order.
fn hlc_predecessor(revision: infinite_db::RevisionId) -> infinite_db::RevisionId {
    let mut stamp = revision.stamp();
    if stamp.sequence > 0 {
        stamp.sequence -= 1;
    } else if stamp.session > 0 {
        stamp.session -= 1;
        stamp.sequence = u32::MAX;
    } else if stamp.logical > 0 {
        stamp.logical -= 1;
        stamp.session = u32::MAX;
        stamp.sequence = u32::MAX;
    } else if stamp.physical_ms > 0 {
        stamp.physical_ms -= 1;
        stamp.logical = u16::MAX;
        stamp.session = u32::MAX;
        stamp.sequence = u32::MAX;
    }
    infinite_db::RevisionId::from_stamp(stamp)
}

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
    pub(crate) declared: RwLock<HashMap<u16, SpaceDecl>>,
    pub(crate) lock: ReentrantMutex<()>,
    pub(crate) session: Mutex<WriteSession>,
    opened_in: Duration,
    counters: Counters,
    /// `Graph::stamp`: this handle's id, a commit counter, and the counter
    /// value at each space's last change. In memory only: a reopened ledger
    /// is a new handle, so nothing derived before survives it.
    instance: u64,
    seq: AtomicU64,
    stamps: RwLock<HashMap<u16, u64>>,
    /// Woken after every commit (`Graph::on_commit`).
    pub(crate) on_commit: RwLock<Vec<std::sync::Arc<dyn Fn() + Send + Sync>>>,
    /// Session, revision and physical ms of every claim, filled when
    /// `as_of` has to rebuild a cut because `commits.bin` lost the record.
    claim_stamps: Mutex<Option<Vec<(u32, infinite_db::RevisionId, u64)>>>,
}

impl GraphDb {
    /// Open or create the ledger in `<dir>/ledger`. An older `graph.redb` in
    /// `dir` is ignored (aj, 2026-12-04: that data was concept testing).
    pub fn open(dir: impl AsRef<Path>) -> GraphResult<Self> {
        Self::open_with(dir, None)
    }

    /// [`Self::open`], with the key of an encrypted ledger (ADR 0181). A new
    /// ledger is made encrypted; a plain one that exists is refused.
    pub fn open_with(dir: impl AsRef<Path>, key: Option<&keys::LedgerKey>) -> GraphResult<Self> {
        let started = Instant::now();
        keys::check_no_swap_under_way(dir.as_ref())?;
        let path = dir.as_ref().join(LEDGER_DIR);
        std::fs::create_dir_all(&path).map_err(storage)?;
        let options = infinite_db::OpenOptions {
            encryption: key.map(|key| key.encryption().clone()),
            ..infinite_db::OpenOptions::default()
        };
        let db = InfiniteDb::open_with(&path, options).map_err(keys::explain)?;
        let session = db.open_session().map_err(storage)?;
        Ok(Self {
            db,
            declared: RwLock::new(HashMap::new()),
            lock: ReentrantMutex::new(()),
            session: Mutex::new(session),
            opened_in: started.elapsed(),
            counters: Counters::default(),
            instance: rand::random(),
            seq: AtomicU64::new(0),
            stamps: RwLock::new(HashMap::new()),
            on_commit: RwLock::new(Vec::new()),
            claim_stamps: Mutex::new(None),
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
        *self.claim_stamps.lock() = None;
        self.counters.commits.fetch_add(1, Ordering::Relaxed);
        self.counters
            .commit_ns
            .fetch_add(took.as_nanos() as u64, Ordering::Relaxed);
        self.counters
            .claims
            .fetch_add(claims as u64, Ordering::Relaxed);
    }

    pub(crate) fn bump_stamps(&self, spaces: &std::collections::HashSet<u16>) {
        if spaces.is_empty() {
            return;
        }
        let seq = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        let mut stamps = self.stamps.write();
        for space in spaces {
            stamps.insert(*space, seq);
        }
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
        self.payload_at(node, ReadView::Live)
    }

    pub(crate) fn payload_at(&self, node: &NodeRef, view: ReadView<'_>) -> Option<Vec<u8>> {
        let last = self.db.fetch_latest(claims::node_id(node), view)?;
        (last.scope().0 == node.space as u64).then(|| last.payload().to_vec())
    }

    /// Payloads since the last delete, oldest first (see [`Graph::history`]).
    pub(crate) fn payload_history(&self, node: &NodeRef) -> Vec<Vec<u8>> {
        self.history_claims(node)
            .into_iter()
            .map(|claim| claim.payload)
            .collect()
    }

    pub(crate) fn history_claims(&self, node: &NodeRef) -> Vec<HistoryClaim> {
        self.history_claims_at(node, ReadView::Live)
    }

    pub(crate) fn history_claims_at(&self, node: &NodeRef, view: ReadView<'_>) -> Vec<HistoryClaim> {
        self.db
            .history(claims::node_id(node), view)
            .into_iter()
            .filter(|claim| claim.scope().0 == node.space as u64)
            .map(|claim| HistoryClaim {
                node: *node,
                session: claim.session().0,
                revision: claim.revision().stamp().pack(),
                payload: claim.payload().to_vec(),
            })
            .collect()
    }

    /// Does any stored revision of this id belong to another space (or to a
    /// relationship)? `apply` refuses such a Put, so for every id it wrote
    /// itself the latest revision tells the whole story: a live latest in
    /// this space means every earlier revision is in this space too. Only an
    /// id whose latest revision is a delete (or is not visible) needs its
    /// history read, and that is rare.
    pub(crate) fn owned_elsewhere(&self, node: &NodeRef) -> bool {
        let id = claims::node_id(node);
        if let Some(latest) = self.db.fetch_latest(id, ReadView::Live) {
            return latest.scope().0 != node.space as u64;
        }
        if self.db.revision_count(id, ReadView::Live, false) == 0 {
            return false;
        }
        self.revisions(node)
            .iter()
            .any(|c| c.scope().0 != node.space as u64)
    }

    pub(crate) fn count_version(&self, node: &NodeRef) -> u64 {
        if self.owned_elsewhere(node) {
            return 0;
        }
        self.db
            .revision_count(claims::node_id(node), ReadView::Live, true)
    }

    pub(crate) fn edges_at_view(
        &self,
        node: &NodeRef,
        kind: Option<&str>,
        view: ReadView<'_>,
    ) -> GraphResult<Vec<Edge>> {
        // The engine filters by kind (0.6.0, feedback F-12), so a hub's
        // edges of one kind cost that kind, not every edge it has.
        let wanted = kind.map(|k| infinite_db::Kind::new(format!("{}{k}", claims::LINK_KIND_PREFIX)));
        let rows = match self.db.incident(claims::node_id(node), None, wanted.as_ref(), view) {
            // Only possible once an index recipe leaves this kind out:
            // read every edge and filter here, as before.
            Err(infinite_db::EngineError::KindNotIndexed { .. }) => self
                .db
                .incident(claims::node_id(node), None, None, view)
                .map_err(storage)?,
            other => other.map_err(storage)?,
        };
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (id, _polarity) in rows {
            if !seen.insert(id) {
                continue;
            }
            let edge = self.edge_at(EdgeId(id.raw()), view);
            let Some(edge) = edge else {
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

    pub(crate) fn edge_at(&self, id: EdgeId, view: ReadView<'_>) -> Option<Edge> {
        self.db
            .fetch_latest(infinite_db::NodeId::from_raw(id.0), view)
            .as_ref()
            .and_then(claims::edge_from_claim)
    }

    pub(crate) fn list_at(
        &self,
        space: SpaceDecl,
        view: ReadView<'_>,
    ) -> GraphResult<Vec<(NodeRef, Vec<u8>)>> {
        self.check_declared(space.id)?;
        let ids = self
            .db
            .live_ids(infinite_db::SpaceId(space.id as u64), None, view);
        Ok(ids
            .into_iter()
            .filter_map(|id| {
                let node = NodeRef::new(space.id, id.raw());
                self.payload_at(&node, view).map(|p| (node, p))
            })
            .collect())
    }

    pub(crate) fn find_tag_at(
        &self,
        space: SpaceDecl,
        tag: ses_ports::Tag,
        view: ReadView<'_>,
    ) -> GraphResult<Vec<NodeRef>> {
        self.check_declared(space.id)?;
        let ids = self.db.find_by_tag(
            infinite_db::SpaceId(space.id as u64),
            None,
            infinite_db::TagId(tag.key),
            tag.value,
            view,
        );
        Ok(ids
            .into_iter()
            .map(|id| NodeRef::new(space.id, id.raw()))
            .collect())
    }

    fn cut_of(&self, at: &HistoryClaim) -> GraphResult<infinite_db::SealedCut> {
        let revision = infinite_db::RevisionId::from_stamp(infinite_db::HlcStamp::unpack(at.revision));
        match self
            .db
            .cut_for_revision(infinite_db::SessionId(at.session), revision)
        {
            Ok(cut) => Ok(cut),
            // The log has no record of the commit: a ledger from before the
            // commit log, not backfilled yet. Approximate the commit from
            // later claims of the same session; see ADR 0122.
            Err(infinite_db::EngineError::CommitNotRecorded { .. }) => Ok(
                infinite_db::SealedCut::at_ceiling(self.ceiling_without_commit(at, revision)),
            ),
            Err(e) => Err(storage(e)),
        }
    }

    /// Last revision to admit for the save that wrote `revision`.
    ///
    /// A later copy of the same node is the reliable bound: a criteria save
    /// writes the criteria node first and its surfaces after, and the next
    /// save of that node is the next copy. The last copy has no later copy,
    /// so later claims of the same session stay in the save while each is
    /// at most [`LAST_COPY_GAP_MS`] after the one before. Session 1 of the
    /// live ledger stalled up to 505 ms between claims of one save.
    fn ceiling_without_commit(
        &self,
        at: &HistoryClaim,
        revision: infinite_db::RevisionId,
    ) -> infinite_db::RevisionId {
        if at.node.id != 0 {
            let copies = self.history_claims(&at.node);
            if let Some(next) = copies.iter().find(|copy| copy.revision > at.revision) {
                let next = infinite_db::RevisionId::from_stamp(infinite_db::HlcStamp::unpack(
                    next.revision,
                ));
                return hlc_predecessor(next);
            }
        }
        let stamps = self.claim_stamp_index();
        let mut ceiling = revision;
        let mut prev_ms = revision.stamp().physical_ms;
        for (sid, rev, ms) in stamps.iter() {
            if *sid != at.session || *rev <= revision {
                continue;
            }
            if ms.saturating_sub(prev_ms) > LAST_COPY_GAP_MS {
                break;
            }
            ceiling = *rev;
            prev_ms = *ms;
        }
        ceiling
    }

    fn claim_stamp_index(&self) -> Vec<(u32, infinite_db::RevisionId, u64)> {
        let mut cache = self.claim_stamps.lock();
        if let Some(stamps) = cache.as_ref() {
            return stamps.clone();
        }
        let mut stamps: Vec<_> = self
            .db
            .inner()
            .export_claims()
            .into_iter()
            .map(|claim| {
                (
                    claim.session().0,
                    claim.revision(),
                    claim.revision().stamp().physical_ms,
                )
            })
            .collect();
        stamps.sort_by_key(|(_, rev, _)| *rev);
        *cache = Some(stamps.clone());
        stamps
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
            if self
                .db
                .revision_count(claims::node_id(&node), ReadView::Live, false)
                == 0
            {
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

    fn history_claims(&self, node: &NodeRef) -> GraphResult<Vec<HistoryClaim>> {
        self.check_declared(node.space)?;
        Ok(GraphDb::history_claims(self, node))
    }

    fn pinned(&self) -> GraphResult<Box<dyn Graph + '_>> {
        Ok(Box::new(self.pin_now()?))
    }

    fn as_of(&self, at: &HistoryClaim) -> GraphResult<Box<dyn Graph + '_>> {
        let cut = self.cut_of(at)?;
        Ok(Box::new(pinned::Pinned { g: self, cut }))
    }

    fn commits_after(&self, cursor: Option<&str>) -> GraphResult<ses_ports::Commits> {
        self.commits_after_cursor(cursor)
    }

    fn on_commit(&self, wake: std::sync::Arc<dyn Fn() + Send + Sync>) {
        self.on_commit.write().push(wake);
    }

    fn stamp(&self, space: u16) -> Option<ses_ports::Stamp> {
        Some(ses_ports::Stamp {
            graph: self.instance,
            seq: self.stamps.read().get(&space).copied().unwrap_or(0),
        })
    }

    fn get_many(&self, nodes: &[NodeRef]) -> GraphResult<Vec<Option<Vec<u8>>>> {
        nodes
            .iter()
            .map(|node| {
                self.check_declared(node.space)?;
                Ok(self.latest_payload(node))
            })
            .collect()
    }

    fn list(&self, space: SpaceDecl) -> GraphResult<Vec<(NodeRef, Vec<u8>)>> {
        self.list_at(space, ReadView::Live)
    }

    fn find_tag(&self, space: SpaceDecl, tag: ses_ports::Tag) -> GraphResult<Vec<NodeRef>> {
        self.find_tag_at(space, tag, ReadView::Live)
    }

    fn edges_at(&self, node: &NodeRef, kind: Option<&str>) -> GraphResult<Vec<Edge>> {
        self.check_declared(node.space)?;
        self.edges_at_view(node, kind, ReadView::Live)
    }

    fn edge(&self, id: EdgeId) -> GraphResult<Option<Edge>> {
        Ok(self.edge_at(id, ReadView::Live))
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
