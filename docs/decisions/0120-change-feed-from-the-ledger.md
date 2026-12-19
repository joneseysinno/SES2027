# 0120 Change feed driven by the ledger

Status: Accepted 2026-12-19 (step 6 of the infinite-db 0.5.1 plan, https://claude.ai/artifact/4kJgCS9gfrgesZNvvUb22p). aj chose "feed from the ledger" over keeping the in-memory feed.

Context: open screens learn of other people's saves from `GET /api/changes` (ADR 0002). Until now every server service had to call `ChangeLog::changed(key, version)` after each save: 35 hand-written calls. A save that forgot its call was never announced, and the feed lived in memory, so a restart sent every client a reset. infinite-db 0.5.1 already has a durable feed of every claim (`subscribe(&VersionVector)`).

## Decision

* `Graph::commits_after(cursor)` returns the nodes touched by commits after a text cursor (a version vector, `"<session>.<revision>"` joined by commas), plus the new cursor. `None` means "start from now". An unreadable cursor, one ahead of the ledger, or a catch-up past 20,000 claims answers `reset`. A relationship counts as touching both its ends; a removed one is traced to its last ends. `Graph::on_commit(wake)` wakes waiters after each commit.
* `ses_ports::Documents` maps a space to a resolver: touched node -> the document keys (with versions) that open screens watch. Each suite registers its own; the feed knows no suite.
* `ses_ports::LedgerFeed` serves `/api/changes`. Its cursor is `"<ledger cursor>~<manual seq>"`: the ledger part, plus the old `ChangeFeed` for suites not yet moved. A reset in either part resets the answer. `wait` wakes on either part or the deadline.
* Contacts are first: `suite_project::server::register_documents` resolves CLIENT nodes to `keys::contact`, and `update_client_at` no longer calls `changed`.

## Consequences

* A contact save reaches open screens because it committed, not because code remembered to say so (`a_contact_edit_reaches_the_feed_from_the_ledger`). The ledger cursor survives a reopen (`the_commit_feed_names_touched_nodes_and_survives_a_reopen`).
* Until every suite is moved, a server restart still resets clients, because the manual part's sequence starts over. Once the last `changed` call and `ChangeFeed` are gone, a restart no longer resets anyone.
* Next: move the remaining suites to resolvers and delete `changed`, then filter the feed by project access (a person hears only of documents they can open).
* Engine wish F-15: the feed stream should show its own cursor, so long catch-ups can page instead of resetting.

Code: `crates/ses-graph/src/feed.rs`, `crates/ses-ports/src/changes.rs`, `crates/ses-server/src/lib.rs`, `suites/project/src/server.rs`.
