use std::collections::BTreeMap;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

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
    Put { node: NodeRef, payload: Vec<u8> },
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
    pub fn put_json<T: Serialize>(node: NodeRef, value: &T) -> GraphResult<Op> {
        let payload = serde_json::to_vec(value).map_err(|e| GraphError::Codec(e.to_string()))?;
        Ok(Op::Put { node, payload })
    }

    /// Store `value` as compact CBOR (see [`crate::cbor`]).
    pub fn put_cbor<T: minicbor::Encode<()>>(node: NodeRef, value: &T) -> GraphResult<Op> {
        Ok(Op::Put {
            node,
            payload: crate::cbor::encode(value)?,
        })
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

    /// Every live node in a space. Prefer `edges_at` when a relationship
    /// narrows the set.
    fn list(&self, space: SpaceDecl) -> GraphResult<Vec<(NodeRef, Vec<u8>)>>;

    /// Nodes in `space` whose indexed JSON field equals `value`.
    ///
    /// Indexed fields are top-level JSON scalars and one nested object level
    /// (dotted names such as `site.city`). Arrays are not indexed.
    fn find(&self, space: SpaceDecl, field: &str, value: &str) -> GraphResult<Vec<NodeRef>>;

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

/// Typed helpers over any [`Graph`], including `dyn Graph`.
pub trait GraphExt: Graph {
    fn get_json<T: DeserializeOwned>(&self, node: &NodeRef) -> GraphResult<Option<T>> {
        match self.get(node)? {
            None => Ok(None),
            Some(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| GraphError::Codec(e.to_string())),
        }
    }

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

    /// The node and its [`Graph::version`], read under one lock.
    fn get_json_versioned<T: DeserializeOwned>(
        &self,
        node: &NodeRef,
    ) -> GraphResult<Option<(T, u64)>> {
        let _lock = self.command();
        let Some(value) = self.get_json(node)? else {
            return Ok(None);
        };
        Ok(Some((value, self.version(node)?)))
    }

    fn list_json<T: DeserializeOwned>(&self, space: SpaceDecl) -> GraphResult<Vec<(NodeRef, T)>> {
        let mut out = Vec::new();
        for (node, bytes) in self.list(space)? {
            let value = serde_json::from_slice(&bytes)
                .map_err(|e| GraphError::Codec(format!("{node}: {e}")))?;
            out.push((node, value));
        }
        Ok(out)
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
