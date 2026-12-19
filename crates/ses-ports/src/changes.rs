//! "Something was saved": the feed that keeps open screens current.
//!
//! Screens open documents by key (`"analysis/criteria/<project>"`) and
//! long-poll `GET /api/changes?after=<cursor>`, then reload the documents
//! named in the answer.
//!
//! The feed comes from the ledger (ADR 0120): every commit names the nodes
//! it touched ([`crate::Graph::commits_after`]), and each suite registers,
//! per space, which documents a node of that space belongs to
//! ([`Documents::register`]). Nothing has to remember to announce a save,
//! and the cursor survives a server restart.
//!
//! A resolver may name a document that did not change (a commit touched a
//! project node for another reason): it answers the document's true
//! revision, and a screen already at that revision ignores it.
//!
//! The feed carries only keys and revisions, never content: a client that
//! sees a change reloads through the suite's normal endpoint, which applies
//! the suite's own rules about who may read what.

use serde::{Deserialize, Serialize};

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};

use crate::graph::{Graph, GraphExt, GraphResult};
use crate::node::{NodeRef, SpaceDecl};

/// One saved document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    /// The document key, as screens open it.
    pub key: String,
    /// The document's revision after the save.
    pub revision: u64,
}

/// Answer to `GET /api/changes`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangesDto {
    /// Ask with `after=<cursor>` next time. Opaque text.
    pub cursor: String,
    pub changes: Vec<Change>,
    /// The client was too far behind (or the server restarted): reload
    /// every open document.
    #[serde(default)]
    pub reset: bool,
}

/// Which documents a node belongs to, with each one's revision as its
/// screens see it. `at_ms` is the newest commit time in the batch, for a
/// document with no revision of its own. Answer nothing for a node that
/// belongs to none (or no longer exists and names nothing).
pub type DocsOf =
    Arc<dyn Fn(&dyn Graph, &NodeRef, u64) -> GraphResult<Vec<(String, u64)>> + Send + Sync>;

/// Per space, what each suite says a touched node means to open screens.
#[derive(Default)]
pub struct Documents {
    by_space: RwLock<HashMap<u16, Vec<DocsOf>>>,
}

impl Documents {
    /// Nodes of `space` belong to the documents `docs_of` names.
    pub fn register(
        &self,
        space: SpaceDecl,
        docs_of: impl Fn(&dyn Graph, &NodeRef, u64) -> GraphResult<Vec<(String, u64)>>
            + Send
            + Sync
            + 'static,
    ) {
        self.by_space
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .entry(space.id)
            .or_default()
            .push(Arc::new(docs_of));
    }

    /// Each node of `space` is a document of its own, at the node's version.
    pub fn register_node(
        &self,
        space: SpaceDecl,
        key: impl Fn(&NodeRef) -> String + Send + Sync + 'static,
    ) {
        self.register(space, move |g, node, _| {
            Ok(vec![(key(node), g.version(node)?)])
        });
    }

    /// A node of `space` is the document of the node it reaches over a
    /// `kind` edge at `role` (a person's preferences, a project's rule), at
    /// the node's own version. A node with no such edge names nothing.
    pub fn register_owned(
        &self,
        space: SpaceDecl,
        kind: &'static str,
        role: &'static str,
        key: impl Fn(&NodeRef) -> String + Send + Sync + 'static,
    ) {
        self.register(space, move |g, node, _| {
            Ok(match g.follow(node, kind, role)? {
                Some(owner) => vec![(key(&owner), g.version(node)?)],
                None => Vec::new(),
            })
        });
    }

    /// The documents `nodes` belong to, one entry per key (highest
    /// revision), sorted by key. A resolver that fails is logged and skipped:
    /// a missed key costs a stale screen, never a failed save.
    pub fn changes_of(&self, graph: &dyn Graph, nodes: &[NodeRef], at_ms: u64) -> Vec<Change> {
        let by_space = self.by_space.read().unwrap_or_else(|e| e.into_inner());
        let mut out: BTreeMap<String, u64> = BTreeMap::new();
        for node in nodes {
            for docs_of in by_space.get(&node.space).into_iter().flatten() {
                match docs_of(graph, node, at_ms) {
                    Ok(keys) => {
                        for (key, revision) in keys {
                            let held = out.entry(key).or_insert(revision);
                            *held = (*held).max(revision);
                        }
                    }
                    Err(e) => tracing::warn!("change feed: documents of {node}: {e}"),
                }
            }
        }
        out.into_iter()
            .map(|(key, revision)| Change { key, revision })
            .collect()
    }
}

#[cfg(feature = "server")]
pub use feed::LedgerFeed;

#[cfg(feature = "server")]
mod feed {
    use std::sync::Arc;
    use std::time::Duration;

    use super::{ChangesDto, Documents};
    use crate::graph::Graph;

    /// The server's feed: commits from the ledger, mapped to documents by
    /// [`Documents`]. The cursor is the ledger's (see
    /// [`Graph::commits_after`]), so it survives a restart.
    pub struct LedgerFeed {
        graph: Arc<dyn Graph>,
        docs: Arc<Documents>,
        notify: Arc<tokio::sync::Notify>,
    }

    impl LedgerFeed {
        pub fn new(graph: Arc<dyn Graph>, docs: Arc<Documents>) -> Self {
            let notify = Arc::new(tokio::sync::Notify::new());
            let wake = notify.clone();
            graph.on_commit(Arc::new(move || wake.notify_waiters()));
            Self {
                graph,
                docs,
                notify,
            }
        }

        /// Changes after `after`, without waiting. `None` answers only the
        /// current position.
        pub fn since(&self, after: Option<&str>) -> ChangesDto {
            let commits = match self.graph.commits_after(after) {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!("change feed: {e}");
                    crate::graph::Commits {
                        reset: true,
                        ..Default::default()
                    }
                }
            };
            if after.is_none() || commits.reset {
                return ChangesDto {
                    cursor: commits.cursor,
                    changes: Vec::new(),
                    reset: after.is_some(),
                };
            }
            ChangesDto {
                changes: self
                    .docs
                    .changes_of(self.graph.as_ref(), &commits.touched, commits.at_ms),
                cursor: commits.cursor,
                reset: false,
            }
        }

        /// Like [`LedgerFeed::since`], but waits up to `wait` for a change
        /// when there is none yet (long polling).
        pub async fn wait(&self, after: Option<String>, wait: Duration) -> ChangesDto {
            let deadline = tokio::time::Instant::now() + wait;
            let mut after = after;
            loop {
                // Register before reading, so a commit in between still wakes us.
                let ledger = self.notify.notified();
                let now = self.since(after.as_deref());
                if after.is_none() || now.reset || !now.changes.is_empty() {
                    return now;
                }
                // Commits that touched no open document move the cursor on.
                after = Some(now.cursor.clone());
                tokio::select! {
                    _ = ledger => {}
                    _ = tokio::time::sleep_until(deadline) => return now,
                }
            }
        }
    }
}
