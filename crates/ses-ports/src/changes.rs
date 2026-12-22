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

/// Who may hear that a document changed. The feed carries only keys, but a
/// key names a record, so a person hears only of documents they could open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// Anyone signed in (the office's contacts, rates, libraries).
    Office,
    /// People who may read this project.
    Project(NodeRef),
    /// This person only (their preferences).
    Person(NodeRef),
}

/// One document a node belongs to: its key, its revision as its screens see
/// it, and who may hear of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doc {
    pub key: String,
    pub revision: u64,
    pub scope: Scope,
}

impl Doc {
    pub fn office(key: String, revision: u64) -> Self {
        Self { key, revision, scope: Scope::Office }
    }
    pub fn project(project: NodeRef, key: String, revision: u64) -> Self {
        Self { key, revision, scope: Scope::Project(project) }
    }
    pub fn person(person: NodeRef, key: String, revision: u64) -> Self {
        Self { key, revision, scope: Scope::Person(person) }
    }
}

/// Which documents a node belongs to. `at_ms` is the newest commit time in
/// the batch, for a document with no revision of its own. Answer nothing for
/// a node that belongs to none (or no longer exists and names nothing).
pub type DocsOf = Arc<dyn Fn(&dyn Graph, &NodeRef, u64) -> GraphResult<Vec<Doc>> + Send + Sync>;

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
        docs_of: impl Fn(&dyn Graph, &NodeRef, u64) -> GraphResult<Vec<Doc>> + Send + Sync + 'static,
    ) {
        self.by_space
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .entry(space.id)
            .or_default()
            .push(Arc::new(docs_of));
    }

    /// Each node of `space` is an office-wide document of its own, at the
    /// node's version.
    pub fn register_node(&self, space: SpaceDecl, key: impl Fn(&NodeRef) -> String + Send + Sync + 'static) {
        self.register(space, move |g, node, _| Ok(vec![Doc::office(key(node), g.version(node)?)]));
    }

    /// A node of `space` is the document of the node it reaches over a
    /// `kind` edge at `role` (a person's preferences, a project's rule), at
    /// the node's own version, heard by `scope` of that owner
    /// (`Scope::Project`, `Scope::Person`). A node with no such edge names
    /// nothing.
    pub fn register_owned(
        &self,
        space: SpaceDecl,
        kind: &'static str,
        role: &'static str,
        scope: fn(NodeRef) -> Scope,
        key: impl Fn(&NodeRef) -> String + Send + Sync + 'static,
    ) {
        self.register(space, move |g, node, _| {
            Ok(match g.follow(node, kind, role)? {
                Some(owner) => vec![Doc { key: key(&owner), revision: g.version(node)?, scope: scope(owner) }],
                None => Vec::new(),
            })
        });
    }

    /// The documents `nodes` belong to, one entry per key (highest
    /// revision), sorted by key. A resolver that fails is logged and skipped:
    /// a missed key costs a stale screen, never a failed save.
    pub fn changes_of(&self, graph: &dyn Graph, nodes: &[NodeRef], at_ms: u64) -> Vec<Doc> {
        let by_space = self.by_space.read().unwrap_or_else(|e| e.into_inner());
        let mut out: BTreeMap<String, Doc> = BTreeMap::new();
        for node in nodes {
            for docs_of in by_space.get(&node.space).into_iter().flatten() {
                match docs_of(graph, node, at_ms) {
                    Ok(docs) => {
                        for doc in docs {
                            match out.get_mut(&doc.key) {
                                Some(held) => held.revision = held.revision.max(doc.revision),
                                None => {
                                    out.insert(doc.key.clone(), doc);
                                }
                            }
                        }
                    }
                    Err(e) => tracing::warn!("change feed: documents of {node}: {e}"),
                }
            }
        }
        out.into_values().collect()
    }
}

#[cfg(feature = "server")]
pub use feed::{LedgerFeed, MayRead};

#[cfg(feature = "server")]
mod feed {
    use std::sync::Arc;
    use std::time::Duration;

    use std::collections::HashMap;

    use super::{Change, ChangesDto, Documents, Scope};
    use crate::graph::Graph;
    use crate::node::NodeRef;
    use crate::roles::Principal;

    /// May this person read this project? (The project suite's rule.)
    pub type MayRead = Arc<dyn Fn(&Principal, NodeRef) -> bool + Send + Sync>;

    /// The server's feed: commits from the ledger, mapped to documents by
    /// [`Documents`]. The cursor is the ledger's (see
    /// [`Graph::commits_after`]), so it survives a restart.
    pub struct LedgerFeed {
        graph: Arc<dyn Graph>,
        docs: Arc<Documents>,
        may_read: MayRead,
        notify: Arc<tokio::sync::Notify>,
    }

    impl LedgerFeed {
        pub fn new(graph: Arc<dyn Graph>, docs: Arc<Documents>, may_read: MayRead) -> Self {
            let notify = Arc::new(tokio::sync::Notify::new());
            let wake = notify.clone();
            graph.on_commit(Arc::new(move || wake.notify_waiters()));
            Self {
                graph,
                docs,
                may_read,
                notify,
            }
        }

        /// What `p` may hear of changes after `after`, without waiting.
        /// `None` answers only the current position.
        pub fn since(&self, p: &Principal, after: Option<&str>) -> ChangesDto {
            self.page(p, after).0
        }

        /// One page of [`LedgerFeed::since`], and whether more commits wait.
        fn page(&self, p: &Principal, after: Option<&str>) -> (ChangesDto, bool) {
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
                return (
                    ChangesDto {
                        cursor: commits.cursor,
                        changes: Vec::new(),
                        reset: after.is_some(),
                    },
                    false,
                );
            }
            let mut asked: HashMap<NodeRef, bool> = HashMap::new();
            let changes = self
                .docs
                .changes_of(self.graph.as_ref(), &commits.touched, commits.at_ms)
                .into_iter()
                .filter(|d| match d.scope {
                    Scope::Office => true,
                    Scope::Person(person) => person == p.person,
                    Scope::Project(project) => {
                        *asked.entry(project).or_insert_with(|| (self.may_read)(p, project))
                    }
                })
                .map(|d| Change {
                    key: d.key,
                    revision: d.revision,
                })
                .collect();
            (
                ChangesDto {
                    changes,
                    cursor: commits.cursor,
                    reset: false,
                },
                commits.more,
            )
        }

        /// Like [`LedgerFeed::since`], but waits up to `wait` for a change
        /// when there is none yet (long polling).
        pub async fn wait(&self, p: &Principal, after: Option<String>, wait: Duration) -> ChangesDto {
            let deadline = tokio::time::Instant::now() + wait;
            let mut after = after;
            loop {
                // Register before reading, so a commit in between still wakes us.
                let ledger = self.notify.notified();
                let (now, more) = self.page(p, after.as_deref());
                if after.is_none() || now.reset || !now.changes.is_empty() {
                    return now;
                }
                // Commits that touched no open document move the cursor on;
                // a long catch-up reads its next page at once.
                after = Some(now.cursor.clone());
                if more {
                    continue;
                }
                tokio::select! {
                    _ = ledger => {}
                    _ = tokio::time::sleep_until(deadline) => return now,
                }
            }
        }
    }
}
