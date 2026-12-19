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
//! and the cursor survives a server restart. Suites not moved yet still
//! call [`ChangeLog::changed`]; the server merges both.
//!
//! The feed carries only keys and revisions, never content: a client that
//! sees a change reloads through the suite's normal endpoint, which applies
//! the suite's own rules about who may read what.

use serde::{Deserialize, Serialize};

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};

use crate::graph::{Graph, GraphResult};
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

/// What a suite's server is handed to announce saves.
pub trait ChangeLog: Send + Sync {
    fn changed(&self, key: &str, revision: u64);
}

/// Which documents a node belongs to, with each one's revision as its
/// screens see it. Answer nothing for a node that belongs to none (or no
/// longer exists and names nothing).
pub type DocsOf =
    Arc<dyn Fn(&dyn Graph, &NodeRef) -> GraphResult<Vec<(String, u64)>> + Send + Sync>;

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
        docs_of: impl Fn(&dyn Graph, &NodeRef) -> GraphResult<Vec<(String, u64)>>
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

    /// The documents `nodes` belong to, one entry per key (highest
    /// revision), sorted by key. A resolver that fails is logged and skipped:
    /// a missed key costs a stale screen, never a failed save.
    pub fn changes_of(&self, graph: &dyn Graph, nodes: &[NodeRef]) -> Vec<Change> {
        let by_space = self.by_space.read().unwrap_or_else(|e| e.into_inner());
        let mut out: BTreeMap<String, u64> = BTreeMap::new();
        for node in nodes {
            for docs_of in by_space.get(&node.space).into_iter().flatten() {
                match docs_of(graph, node) {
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

/// For tests and for services built without a feed.
pub struct NoChanges;

impl ChangeLog for NoChanges {
    fn changed(&self, _: &str, _: u64) {}
}

#[cfg(feature = "server")]
pub use feed::{ChangeFeed, LedgerFeed};

#[cfg(feature = "server")]
mod feed {
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use std::time::Duration;

    use std::sync::Arc;

    use super::{Change, ChangeLog, ChangesDto, Documents};
    use crate::graph::Graph;

    /// How many recent changes a slow client can catch up on.
    const KEEP: usize = 2048;

    /// The server's in-memory feed. Sequence numbers restart with the
    /// server; `epoch` (start time) tells clients when that happened.
    pub struct ChangeFeed {
        state: Mutex<State>,
        notify: tokio::sync::Notify,
        epoch: u64,
    }

    struct State {
        seq: u64,
        recent: VecDeque<(u64, Change)>,
    }

    /// The hand-announced part of a feed position (see [`ChangeFeed::since`]).
    pub(super) struct Manual {
        pub seq: u64,
        pub changes: Vec<Change>,
        pub reset: bool,
    }

    impl Default for ChangeFeed {
        fn default() -> Self {
            Self::new()
        }
    }

    impl ChangeFeed {
        pub fn new() -> Self {
            // Start sequence numbers at the boot time so a client holding a
            // number from before a restart is always behind, never ahead.
            let epoch = crate::now_ms().max(0) as u64;
            Self {
                state: Mutex::new(State {
                    seq: epoch,
                    recent: VecDeque::new(),
                }),
                notify: tokio::sync::Notify::new(),
                epoch,
            }
        }

        /// Hand-announced changes after `after`, without waiting. `None`
        /// answers only the current position.
        pub(super) fn since(&self, after: Option<u64>) -> Manual {
            let state = self.state.lock().unwrap();
            let Some(after) = after else {
                return Manual {
                    seq: state.seq,
                    changes: Vec::new(),
                    reset: false,
                };
            };
            let oldest_kept = state.recent.front().map(|c| c.0).unwrap_or(state.seq + 1);
            let reset = after > state.seq || after < self.epoch || after + 1 < oldest_kept;
            if reset {
                return Manual {
                    seq: state.seq,
                    changes: Vec::new(),
                    reset: true,
                };
            }
            Manual {
                seq: state.seq,
                changes: state
                    .recent
                    .iter()
                    .filter(|c| c.0 > after)
                    .map(|c| c.1.clone())
                    .collect(),
                reset: false,
            }
        }
    }

    impl ChangeLog for ChangeFeed {
        fn changed(&self, key: &str, revision: u64) {
            {
                let mut state = self.state.lock().unwrap();
                state.seq += 1;
                let seq = state.seq;
                state.recent.push_back((
                    seq,
                    Change {
                        key: key.to_string(),
                        revision,
                    },
                ));
                while state.recent.len() > KEEP {
                    state.recent.pop_front();
                }
            }
            self.notify.notify_waiters();
        }
    }

    /// The server's feed: commits from the ledger, mapped to documents by
    /// [`Documents`], merged with what suites not moved yet announce by
    /// hand. The cursor is `<ledger cursor>~<hand seq>`.
    pub struct LedgerFeed {
        graph: Arc<dyn Graph>,
        docs: Arc<Documents>,
        manual: Arc<ChangeFeed>,
        notify: Arc<tokio::sync::Notify>,
    }

    impl LedgerFeed {
        pub fn new(graph: Arc<dyn Graph>, docs: Arc<Documents>, manual: Arc<ChangeFeed>) -> Self {
            let notify = Arc::new(tokio::sync::Notify::new());
            let wake = notify.clone();
            graph.on_commit(Arc::new(move || wake.notify_waiters()));
            Self {
                graph,
                docs,
                manual,
                notify,
            }
        }

        /// Changes after `after`, without waiting.
        pub fn since(&self, after: Option<&str>) -> ChangesDto {
            let (ledger_at, manual_at) = match after.and_then(|a| a.split_once('~')) {
                Some((l, m)) => (Some(l), m.parse::<u64>().ok()),
                None => (None, None),
            };
            let first = after.is_none();
            let manual = self.manual.since(if first {
                None
            } else {
                Some(manual_at.unwrap_or(0))
            });
            let commits = match self.graph.commits_after(if first {
                None
            } else {
                Some(ledger_at.unwrap_or("?"))
            }) {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!("change feed: {e}");
                    crate::graph::Commits {
                        reset: true,
                        ..Default::default()
                    }
                }
            };
            let cursor = format!("{}~{}", commits.cursor, manual.seq);
            if first {
                return ChangesDto {
                    cursor,
                    changes: Vec::new(),
                    reset: false,
                };
            }
            if commits.reset || manual.reset {
                return ChangesDto {
                    cursor,
                    changes: Vec::new(),
                    reset: true,
                };
            }
            let mut changes = self.docs.changes_of(self.graph.as_ref(), &commits.touched);
            changes.extend(manual.changes);
            ChangesDto {
                cursor,
                changes,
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
                let manual = self.manual.notify.notified();
                let now = self.since(after.as_deref());
                if after.is_none() || now.reset || !now.changes.is_empty() {
                    return now;
                }
                // Commits that touched no open document move the cursor on.
                after = Some(now.cursor.clone());
                tokio::select! {
                    _ = ledger => {}
                    _ = manual => {}
                    _ = tokio::time::sleep_until(deadline) => return now,
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn hand_announced_changes_catch_up_from_where_they_were() {
            let feed = ChangeFeed::new();
            let start = feed.since(None).seq;
            feed.changed("a/x/1", 2);
            feed.changed("a/x/2", 5);
            let got = feed.since(Some(start));
            assert!(!got.reset);
            assert_eq!(got.changes.len(), 2);
            assert_eq!(got.changes[1].key, "a/x/2");
            let none = feed.since(Some(got.seq));
            assert!(none.changes.is_empty() && !none.reset);
        }

        #[test]
        fn a_stale_or_foreign_hand_position_resets() {
            let feed = ChangeFeed::new();
            assert!(feed.since(Some(3)).reset);
            let now = feed.since(None).seq;
            assert!(feed.since(Some(now + 10)).reset);
            for i in 0..(KEEP as u64 + 5) {
                feed.changed("k", i);
            }
            assert!(feed.since(Some(now)).reset);
        }
    }
}
