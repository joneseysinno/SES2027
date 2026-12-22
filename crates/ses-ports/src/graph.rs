use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::node::{NodeRef, SpaceDecl};

pub type GraphResult<T> = Result<T, GraphError>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GraphError {
    #[error("space {0} is not declared")]
    UndeclaredSpace(u16),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Capacity(String),
    #[error("payload could not be encoded or decoded: {0}")]
    Codec(String),
    #[error("storage error: {0}")]
    Storage(String),
    /// An [`Op::Expect`] did not hold: someone changed the node first.
    #[error("{0}")]
    Stale(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct EdgeId(pub u128);

/// One stored copy of a node, with the engine stamp that names its commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryClaim {
    /// The node this copy belongs to. `as_of` uses it when the commit log
    /// has lost the record and the next copy of the same node bounds the save.
    pub node: NodeRef,
    pub session: u32,
    /// Packed HLC revision (`HlcStamp::pack`).
    pub revision: u128,
    pub payload: Vec<u8>,
}

/// One participant in a relationship, with the role it plays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoint {
    pub role: String,
    pub node: NodeRef,
}

impl Endpoint {
    pub fn new(role: impl Into<String>, node: NodeRef) -> Self {
        Self {
            role: role.into(),
            node,
        }
    }
}

/// A stored relationship. The first endpoint is the subject (tail); the rest
/// are what it points at (heads).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub id: EdgeId,
    pub kind: String,
    pub endpoints: Vec<Endpoint>,
    pub attrs: BTreeMap<String, String>,
}

impl Edge {
    pub fn subject(&self) -> Option<NodeRef> {
        self.endpoints.first().map(|e| e.node)
    }

    /// The node playing `role`, if any.
    pub fn role(&self, role: &str) -> Option<NodeRef> {
        self.endpoints
            .iter()
            .find(|e| e.role == role)
            .map(|e| e.node)
    }

    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.get(key).map(String::as_str)
    }

    pub fn touches(&self, node: &NodeRef) -> bool {
        self.endpoints.iter().any(|e| &e.node == node)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEdge {
    pub kind: String,
    pub endpoints: Vec<Endpoint>,
    pub attrs: BTreeMap<String, String>,
}

impl NewEdge {
    pub fn new(kind: impl Into<String>, endpoints: Vec<Endpoint>) -> Self {
        Self {
            kind: kind.into(),
            endpoints,
            attrs: BTreeMap::new(),
        }
    }

    pub fn attr(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.attrs.insert(key.into(), value.into());
        self
    }
}

/// One step of an application transaction.
#[derive(Debug, Clone)]
pub enum Op {
    /// Refuse the whole command unless `node` is still at `version`
    /// (see [`Graph::version`]). Checked before anything is written.
    /// `version: 0` means "must not exist yet".
    Expect { node: NodeRef, version: u64 },
    /// Store `payload` as the node's new revision. `tags` are small values
    /// written on the claim itself, so [`Graph::find_tag`] finds the node
    /// without reading any payload.
    Put {
        node: NodeRef,
        payload: Vec<u8>,
        tags: Vec<Tag>,
    },
    Delete { node: NodeRef },
    Link(NewEdge),
    /// Link with a caller-chosen id (a content address, so every install
    /// names the relationship the same way). Creates the edge, or rewrites
    /// its attributes when the id is already live with the same kind and
    /// endpoints; different endpoints are refused.
    LinkAs(Edge),
    UpdateEdge(Edge),
    Unlink(EdgeId),
}

impl Op {
    /// Store `value` as compact CBOR (see [`crate::cbor`]), with no tags.
    pub fn put_cbor<T: minicbor::Encode<()>>(node: NodeRef, value: &T) -> GraphResult<Op> {
        Ok(Op::Put {
            node,
            payload: crate::cbor::encode(value)?,
            tags: Vec::new(),
        })
    }

    /// Store a [`Record`]: its CBOR body plus its [`Record::tags`].
    pub fn put_record<T: Record>(node: NodeRef, value: &T) -> GraphResult<Op> {
        Ok(Op::Put {
            node,
            payload: crate::cbor::encode(value)?,
            tags: value.tags(),
        })
    }
}

/// A small value written on a node's claim (infinite-db tag: `u32 → u64`),
/// so the node can be found by it without reading payloads.
///
/// `key` numbers belong to one space and are forever, like CBOR field
/// numbers: add new ones, never reuse. Keys below [`Tag::FIRST_KEY`] are the
/// graph's own. Text is stored as a 64-bit hash of its trimmed, lower-cased
/// form, so `find_tag` answers candidates: a caller that must be exact
/// compares the decoded record (a collision needs ~4 billion values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Tag {
    pub key: u32,
    pub value: u64,
}

impl Tag {
    /// The first key a space may use.
    pub const FIRST_KEY: u32 = 16;

    pub fn number(key: u32, value: u64) -> Self {
        Self { key, value }
    }

    pub fn flag(key: u32, on: bool) -> Self {
        Self::number(key, on as u64)
    }

    /// Text compared without case or surrounding spaces.
    pub fn text(key: u32, value: &str) -> Self {
        Self::number(key, fnv1a64(value.trim().to_lowercase().as_bytes()))
    }

    /// A day as days since 1970-01-01 (or any other `i64` time, offset so
    /// that ordering by the tag orders by time).
    pub fn time(key: u32, value: i64) -> Self {
        Self::number(key, (value as u64) ^ (1 << 63))
    }
}

/// FNV-1a, 64 bit. Stable across Rust versions and platforms (unlike
/// `std`'s hasher), which matters because the hash is stored.
fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// What a graph-native node stores (ADR 0036): a numbered-field CBOR body
/// and the tags it can be found by. References to other nodes are never
/// fields: they are edges, written beside the `put_record` in the same
/// `apply`.
pub trait Record: minicbor::Encode<()> + for<'b> minicbor::Decode<'b, ()> {
    /// Values to find this record by. Default: none.
    fn tags(&self) -> Vec<Tag> {
        Vec::new()
    }
}

/// Marker for a held command lock; dropping it releases the lock.
pub trait Guard {}
impl<T> Guard for T {}

/// The one door to storage. Only `ses-graph` implements it.
///
/// Everything is synchronous and may block on disk; async callers run it on a
/// blocking thread. Every successful [`Graph::apply`] is durable and visible
/// to the next read.
pub trait Graph: Send + Sync {
    /// Register spaces. Idempotent across restarts; rejects id clashes.
    fn declare(&self, spaces: &[SpaceDecl]) -> GraphResult<()>;

    /// Reserve an unused address in `space`. Nothing is stored until a `Put`.
    fn alloc_node(&self, space: SpaceDecl) -> GraphResult<NodeRef>;

    fn get(&self, node: &NodeRef) -> GraphResult<Option<Vec<u8>>>;

    /// How many times `node` has been stored: 0 when it does not exist, and
    /// one more after every `Put`. This is the revision a client sends back
    /// so a save can be refused when someone else saved first
    /// ([`Op::Expect`]). Suites need no revision field of their own.
    fn version(&self, node: &NodeRef) -> GraphResult<u64>;

    /// Every payload `node` has been stored with since it was last deleted,
    /// oldest first; the last one is what [`Graph::get`] returns. A ledger
    /// keeps them all, so an in-place save never loses the copy it
    /// replaced. Backends without history answer with the latest only.
    fn history(&self, node: &NodeRef) -> GraphResult<Vec<Vec<u8>>> {
        Ok(self.get(node)?.into_iter().collect())
    }

    /// History copies with the engine session and packed revision, so a
    /// restore can name the commit that wrote that copy.
    fn history_claims(&self, node: &NodeRef) -> GraphResult<Vec<HistoryClaim>> {
        Ok(self
            .history(node)?
            .into_iter()
            .map(|payload| HistoryClaim {
                node: NodeRef::new(0, 0),
                session: 0,
                revision: 0,
                payload,
            })
            .collect())
    }

    /// A read-only graph pinned to one consistent moment: now. Every read
    /// through it (`get`, `version`, `list`, `find_tag`, `edges_at`, `edge`,
    /// `history`, `higraph`) sees the same commits, however long the caller
    /// takes, and later commits stay out. Build a page from one pinned view
    /// and it can never show half of someone else's save. A pinned view is
    /// immutable, so threads may read it at the same time. `apply` on it is
    /// refused.
    fn pinned(&self) -> GraphResult<Box<dyn Graph + '_>> {
        Err(GraphError::Storage(
            "this graph backend cannot pin a read".into(),
        ))
    }

    /// Like [`Graph::pinned`], at the commit that wrote the history copy
    /// `at` (from [`Graph::history_claims`]). When the ledger has lost that
    /// commit record, the view is the same save rebuilt from claim stamps
    /// (ADR 0122).
    fn as_of(&self, at: &HistoryClaim) -> GraphResult<Box<dyn Graph + '_>> {
        let _ = at;
        Err(GraphError::Storage(
            "this graph backend cannot read as of a past commit".into(),
        ))
    }

    /// Where `space` stands: changes every time a command that touches it
    /// (a node in it, or a relationship with an end in it) commits. Equal
    /// stamps mean nothing in the space changed in between, so something
    /// derived from the space can be kept ([`crate::Derived`]). `None`
    /// means this backend cannot tell; derive afresh every time.
    fn stamp(&self, space: u16) -> Option<Stamp> {
        let _ = space;
        None
    }

    /// The nodes that commits after `cursor` touched: every node put or
    /// deleted, and every end of a relationship linked, updated or
    /// unlinked. `None` answers only the current position. The cursor is
    /// the backend's own text and stays valid across a restart; `reset`
    /// means it is too old or not this graph's, so a follower must reload
    /// everything. See [`crate::changes`].
    fn commits_after(&self, cursor: Option<&str>) -> GraphResult<Commits> {
        let _ = cursor;
        Err(GraphError::Storage(
            "this graph backend has no commit feed".into(),
        ))
    }

    /// Call `wake` after every commit (from the committing thread; keep it
    /// short). A backend without a feed never calls it.
    fn on_commit(&self, wake: std::sync::Arc<dyn Fn() + Send + Sync>) {
        let _ = wake;
    }

    /// `get` for several nodes, answers in the same order. A backend that
    /// reads over a wire overrides this to make one round trip.
    fn get_many(&self, nodes: &[NodeRef]) -> GraphResult<Vec<Option<Vec<u8>>>> {
        nodes.iter().map(|node| self.get(node)).collect()
    }

    /// Every live node in a space. Prefer `edges_at` when a relationship
    /// narrows the set.
    fn list(&self, space: SpaceDecl) -> GraphResult<Vec<(NodeRef, Vec<u8>)>>;

    /// Live nodes in `space` whose claim carries `tag` (see [`Op::put_record`]).
    /// Payloads are never read. Text tags are hashes: see [`Tag`].
    fn find_tag(&self, space: SpaceDecl, tag: Tag) -> GraphResult<Vec<NodeRef>>;

    /// Relationships touching `node`, optionally of one kind, sorted by id.
    fn edges_at(&self, node: &NodeRef, kind: Option<&str>) -> GraphResult<Vec<Edge>>;

    fn edge(&self, id: EdgeId) -> GraphResult<Option<Edge>>;

    /// Apply the steps as one command: all succeed and are synced, or the
    /// completed steps are undone. Returns the ids of created edges in order.
    fn apply(&self, ops: Vec<Op>) -> GraphResult<Vec<EdgeId>>;

    /// Hold the command lock across a read-validate-write sequence. The lock
    /// is re-entrant, so `apply` may be called while it is held.
    fn command(&self) -> Box<dyn Guard + '_>;

    /// Read a higraph (nesting + membership + links) over the nodes of some
    /// spaces, at a sealed cut. Derived on every call; nothing is stored.
    /// See [`crate::lens`].
    fn higraph(&self, spec: &crate::lens::HigraphSpec) -> GraphResult<crate::lens::HigraphView>;
}

/// See [`Graph::commits_after`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Commits {
    pub cursor: String,
    pub touched: Vec<NodeRef>,
    /// The newest commit time (Unix ms) among them, 0 when none.
    pub at_ms: u64,
    /// More commits wait after `cursor`: ask again at once.
    pub more: bool,
    pub reset: bool,
}

/// See [`Graph::stamp`]. `graph` tells two graph handles apart (each open
/// gets its own), `seq` counts commits that touched the space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Stamp {
    pub graph: u64,
    pub seq: u64,
}

/// Something built from the graph and kept until the spaces it reads
/// change. The graph stays the only truth: the value is rebuilt from it at
/// one moment whenever a stamp moves, and a backend without stamps rebuilds
/// it on every call.
pub struct Derived<T> {
    slot: std::sync::Mutex<Option<(Vec<Stamp>, std::sync::Arc<T>)>>,
}

impl<T> Default for Derived<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Derived<T> {
    pub const fn new() -> Self {
        Self {
            slot: std::sync::Mutex::new(None),
        }
    }

    /// The value for `spaces` as they stand, built with `build` (at one
    /// moment) only when one of them changed since the last build.
    pub fn get(
        &self,
        graph: &dyn Graph,
        spaces: &[u16],
        build: impl FnOnce(&dyn Graph) -> GraphResult<T>,
    ) -> GraphResult<std::sync::Arc<T>> {
        let stamps: Option<Vec<Stamp>> = spaces.iter().map(|s| graph.stamp(*s)).collect();
        let Some(stamps) = stamps else {
            return at_one_moment(graph, build).map(std::sync::Arc::new);
        };
        // Held while building, so two callers never build the same value.
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((held, value)) = slot.as_ref()
            && *held == stamps
        {
            return Ok(value.clone());
        }
        // Stamps are read before the build: a commit landing during it only
        // makes the next call rebuild, never keeps an old value.
        let value = std::sync::Arc::new(at_one_moment(graph, build)?);
        *slot = Some((stamps, value.clone()));
        Ok(value)
    }
}

/// Run `read` against one consistent moment of `graph`: a [`Graph::pinned`]
/// view when the backend has one, the live graph when it does not. Use it
/// for a page or answer built from several reads, so a save that lands
/// halfway cannot mix old and new. Never write through it.
pub fn at_one_moment<R>(graph: &dyn Graph, read: impl FnOnce(&dyn Graph) -> R) -> R {
    match graph.pinned() {
        Ok(view) => read(view.as_ref()),
        Err(_) => read(graph),
    }
}

/// Typed helpers over any [`Graph`], including `dyn Graph`.
pub trait GraphExt: Graph {
    /// A node stored with [`Op::put_cbor`].
    fn get_cbor<T>(&self, node: &NodeRef) -> GraphResult<Option<T>>
    where
        T: for<'b> minicbor::Decode<'b, ()>,
    {
        match self.get(node)? {
            None => Ok(None),
            Some(bytes) => crate::cbor::decode(&bytes).map(Some),
        }
    }

    /// A node stored with [`Op::put_record`].
    fn get_record<T: Record>(&self, node: &NodeRef) -> GraphResult<Option<T>> {
        self.get_cbor(node)
    }

    /// A record and its [`Graph::version`], read under one lock.
    fn get_record_versioned<T: Record>(&self, node: &NodeRef) -> GraphResult<Option<(T, u64)>> {
        let _lock = self.command();
        let Some(value) = self.get_record(node)? else {
            return Ok(None);
        };
        Ok(Some((value, self.version(node)?)))
    }

    /// Every live record in a space.
    fn list_records<T: Record>(&self, space: SpaceDecl) -> GraphResult<Vec<(NodeRef, T)>> {
        let mut out = Vec::new();
        for (node, bytes) in self.list(space)? {
            let value = crate::cbor::decode(&bytes)
                .map_err(|e| GraphError::Codec(format!("{node}: {e}")))?;
            out.push((node, value));
        }
        Ok(out)
    }


    /// Every node playing `role` on the edges of `kind` at `node` (never
    /// `node` itself), with its payload, in edge order. Deleted ends are
    /// left out. One `edges_at` and one `get_many`.
    fn neighbors(
        &self,
        node: &NodeRef,
        kind: &str,
        role: &str,
    ) -> GraphResult<Vec<(NodeRef, Vec<u8>)>> {
        let ends: Vec<NodeRef> = self
            .edges_at(node, Some(kind))?
            .into_iter()
            .filter_map(|e| e.role(role).filter(|n| n != node))
            .collect();
        let bodies = self.get_many(&ends)?;
        Ok(ends
            .into_iter()
            .zip(bodies)
            .filter_map(|(n, b)| b.map(|b| (n, b)))
            .collect())
    }

    /// [`GraphExt::neighbors`], decoded as records.
    fn neighbor_records<T: Record>(
        &self,
        node: &NodeRef,
        kind: &str,
        role: &str,
    ) -> GraphResult<Vec<(NodeRef, T)>> {
        self.neighbors(node, kind, role)?
            .into_iter()
            .map(|(n, bytes)| {
                crate::cbor::decode(&bytes)
                    .map(|v| (n, v))
                    .map_err(|e| GraphError::Codec(format!("{n}: {e}")))
            })
            .collect()
    }

    /// The node playing `role` on the first edge of `kind` that touches `node`,
    /// never `node` itself. (On a chain such as newer -> older, the edge that
    /// points *at* `node` also touches it; returning `node` would loop.)
    fn follow(&self, node: &NodeRef, kind: &str, role: &str) -> GraphResult<Option<NodeRef>> {
        Ok(self
            .edges_at(node, Some(kind))?
            .into_iter()
            .find_map(|e| e.role(role).filter(|n| n != node)))
    }
}

impl<G: Graph + ?Sized> GraphExt for G {}

#[cfg(test)]
mod tag_tests {
    use super::Tag;

    #[test]
    fn text_tags_ignore_case_and_spaces_and_are_stable() {
        assert_eq!(Tag::text(16, " Pat@Example.com "), Tag::text(16, "pat@example.com"));
        assert_ne!(Tag::text(16, "a"), Tag::text(17, "a"));
        // Stored values must never change between builds.
        assert_eq!(Tag::text(16, "").value, 0xcbf2_9ce4_8422_2325);
        assert_eq!(Tag::text(16, "a").value, 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn time_tags_order_like_times() {
        assert!(Tag::time(16, -5).value < Tag::time(16, 0).value);
        assert!(Tag::time(16, 0).value < Tag::time(16, 7).value);
    }
}
