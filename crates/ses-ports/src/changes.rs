//! "Something was saved": the feed that keeps open screens current.
//!
//! A suite's server calls [`ChangeLog::changed`] after every successful
//! save, naming the document by the same key its screens open it under
//! (`"analysis/criteria/<project>"`). Clients long-poll
//! `GET /api/changes?after=<seq>` and reload the documents they have open.
//!
//! The feed carries only keys and revisions, never content: a client that
//! sees a change reloads through the suite's normal endpoint, which applies
//! the suite's own rules about who may read what.

use serde::{Deserialize, Serialize};

/// One saved document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    /// Position in the feed; strictly increasing.
    pub seq: u64,
    /// The document key, as screens open it.
    pub key: String,
    /// The document's revision after the save.
    pub revision: u64,
}

/// Answer to `GET /api/changes`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangesDto {
    /// Ask with `after=seq` next time.
    pub seq: u64,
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

/// For tests and for services built without a feed.
pub struct NoChanges;

impl ChangeLog for NoChanges {
    fn changed(&self, _: &str, _: u64) {}
}

#[cfg(feature = "server")]
pub use feed::ChangeFeed;

#[cfg(feature = "server")]
mod feed {
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use std::time::Duration;

    use super::{Change, ChangeLog, ChangesDto};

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
        recent: VecDeque<Change>,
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

        /// Changes after `after`, without waiting. `None` answers only the
        /// current position (a client's first call).
        pub fn since(&self, after: Option<u64>) -> ChangesDto {
            let state = self.state.lock().unwrap();
            let Some(after) = after else {
                return ChangesDto {
                    seq: state.seq,
                    changes: Vec::new(),
                    reset: false,
                };
            };
            let oldest_kept = state.recent.front().map(|c| c.seq).unwrap_or(state.seq + 1);
            let reset = after > state.seq || after < self.epoch || after + 1 < oldest_kept;
            if reset {
                return ChangesDto {
                    seq: state.seq,
                    changes: Vec::new(),
                    reset: true,
                };
            }
            ChangesDto {
                seq: state.seq,
                changes: state
                    .recent
                    .iter()
                    .filter(|c| c.seq > after)
                    .cloned()
                    .collect(),
                reset: false,
            }
        }

        /// Like [`ChangeFeed::since`], but waits up to `wait` for something
        /// to arrive when there is nothing yet (long polling).
        pub async fn wait(&self, after: Option<u64>, wait: Duration) -> ChangesDto {
            let deadline = tokio::time::Instant::now() + wait;
            loop {
                // Register before checking, so a change between the check
                // and the wait still wakes us.
                let notified = self.notify.notified();
                let now = self.since(after);
                if after.is_none() || now.reset || !now.changes.is_empty() {
                    return now;
                }
                if tokio::time::timeout_at(deadline, notified).await.is_err() {
                    return self.since(after);
                }
            }
        }
    }

    impl ChangeLog for ChangeFeed {
        fn changed(&self, key: &str, revision: u64) {
            {
                let mut state = self.state.lock().unwrap();
                state.seq += 1;
                let seq = state.seq;
                state.recent.push_back(Change {
                    seq,
                    key: key.to_string(),
                    revision,
                });
                while state.recent.len() > KEEP {
                    state.recent.pop_front();
                }
            }
            self.notify.notify_waiters();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn clients_catch_up_from_where_they_were() {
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
        fn a_stale_or_foreign_position_resets() {
            let feed = ChangeFeed::new();
            assert!(feed.since(Some(3)).reset);
            let now = feed.since(None).seq;
            assert!(feed.since(Some(now + 10)).reset);
            for i in 0..(KEEP as u64 + 5) {
                feed.changed("k", i);
            }
            assert!(feed.since(Some(now)).reset);
        }

        #[tokio::test]
        async fn a_waiting_client_wakes_on_a_change() {
            let feed = std::sync::Arc::new(ChangeFeed::new());
            let start = feed.since(None).seq;
            let f = feed.clone();
            let waiter =
                tokio::spawn(async move { f.wait(Some(start), Duration::from_secs(5)).await });
            tokio::time::sleep(Duration::from_millis(50)).await;
            feed.changed("k", 1);
            let got = waiter.await.unwrap();
            assert_eq!(got.changes.len(), 1);
            let quiet = feed.wait(Some(got.seq), Duration::from_millis(30)).await;
            assert!(quiet.changes.is_empty());
        }
    }
}
