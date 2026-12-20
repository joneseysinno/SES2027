# 0120 Change feed driven by the ledger

Status: Accepted 2026-12-19 (step 6 of the infinite-db 0.5.1 plan, https://claude.ai/artifact/4kJgCS9gfrgesZNvvUb22p). aj chose "feed from the ledger" over keeping the in-memory feed.

Context: open screens learn of other people's saves from `GET /api/changes` (ADR 0002). Until now every server service had to call `ChangeLog::changed(key, version)` after each save: 35 hand-written calls. A save that forgot its call was never announced, and the feed lived in memory, so a restart sent every client a reset. infinite-db 0.5.1 already has a durable feed of every claim (`subscribe(&VersionVector)`).

## Decision

* `Graph::commits_after(cursor)` returns the nodes touched by commits after a text cursor (a version vector, `"<session>.<revision>"` joined by commas), plus the new cursor. `None` means "start from now". An unreadable cursor, one ahead of the ledger, or a catch-up past 20,000 claims answers `reset`. A relationship counts as touching both its ends; a removed one is traced to its last ends. `Graph::on_commit(wake)` wakes waiters after each commit.
* `ses_ports::Documents` maps a space to a resolver: touched node -> the document keys (with versions) that open screens watch. Each suite registers its own; the feed knows no suite.
* `ses_ports::LedgerFeed` serves `/api/changes` with the ledger cursor alone. `wait` wakes on a commit or the deadline.
* Every suite registers its documents (`register_documents` in project, invoice, library, plan, analysis, draft, calc store, system store, graph view, auth prefs), wired once in `ses_server::register_documents`. Helpers: `register_node` (the node is the document, at its version), `register_owned` (the document of the node it reaches over an edge), `register` (anything else; gets the commit time for documents with no revision, such as a project's plan). A resolver answers the revision the document's GET returns, so a screen already there ignores it; naming a document that did not change is harmless.
* `ChangeLog`, `NoChanges`, `ChangeFeed`, every `with_changes` and all 35 `changed` calls are gone (PR 127 moved contacts first; the next PR moved the rest).

## Consequences

* A contact save reaches open screens because it committed, not because code remembered to say so (`a_contact_edit_reaches_the_feed_from_the_ledger`). The ledger cursor survives a reopen (`the_commit_feed_names_touched_nodes_and_survives_a_reopen`).
* A server restart no longer resets anyone (`a_restart_keeps_the_feed_cursor`).
* A removed graph view is not announced: its node has no edge left to name its project, and no screen follows the views list yet.
* Resolvers run per poll. They are point reads (a version, one record, one edge), so this is cheap; a cache keyed by cursor can come later if many screens poll.
* Filtered by access: each resolver answers a `Doc` with a `Scope` (`Office`, `Project(p)`, `Person(p)`), and `LedgerFeed` passes on only what the caller may open: the project suite's `access(p, project).read` (asked once per project per poll), or the person themself (`people_hear_only_of_documents_they_may_open`). Contacts, rates, the library's documents and the drafting library are office-wide.
* Engine wish F-15: the feed stream should show its own cursor, so long catch-ups can page instead of resetting.

Code: `crates/ses-graph/src/feed.rs`, `crates/ses-ports/src/changes.rs`, `crates/ses-server/src/lib.rs`, `suites/project/src/server.rs`.
