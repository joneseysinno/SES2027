# 0118 Pinned reads and batch reads in the Graph trait

Status: Accepted 2026-12-19 (aj asked for step 3 of the infinite-db 0.5.1 plan, https://claude.ai/artifact/4kJgCS9gfrgesZNvvUb22p).

Context: a page is built from many reads (the criteria page reads the criteria node, its surfaces, blocks, roofs, stories and picks). Live reads each see the newest commit, so a save landing between two of them can show half of it. infinite-db 0.5.1 can read everything at one sealed cut, and SES already did that by hand for criteria history (an `AsOf` wrapper that took a new cut on every read and still listed live). Suites also walk edges and then `get` each end one at a time, which is cheap in process but would be one round trip per node for a remote backend (web, phones: the full-stack goal).

## Decision

* `Graph::pinned()` returns a read-only `Graph` pinned to one sealed cut: now. Every read through it (`get`, `version`, `history`, `list`, `find_tag`, `edges_at`, `edge`, `higraph`) sees the same commits. `apply` and `alloc_node` on it are refused. It is `Send + Sync`, so threads can read one view at once (tested).
* `Graph::as_of(copy)` is the same view at the commit that wrote a history copy. It replaces `get_as_of`, `edges_at_as_of` and `edge_as_of`, and criteria's `AsOf` wrapper is gone. When the commit log has lost that record, [ADR 0121](0121-as-of-when-the-commit-log-lost-a-record.md) rebuilds an approximate cut from claim stamps.
* `Graph::get_many(&[NodeRef])`, with a default loop, so a remote backend can make it one round trip. `GraphExt::neighbors(node, kind, role)` and `neighbor_records` return the far ends of one kind of edge with their payloads (one `edges_at`, one `get_many`).
* `ses_ports::at_one_moment(graph, |g| ...)` runs a multi-read builder on a pinned view, or live where a backend cannot pin. The criteria page uses it.

## Consequences

* A pinned view costs one seal (about 1 µs) and reads at about live speed: `get` 1 µs, `edges_at` on one edge 11 µs (live 1 µs), a 300-edge hub 0.43 ms (`ledger_bench`, 2026-12-19). `list` costs the whole ledger either way until infinite-db fixes F-13.
* Moving more page builders onto `at_one_moment` and `neighbors` is caller by caller, hottest first. Nothing breaks if a caller stays live.
* Writes never go through a pinned view; a read-validate-write sequence still uses `Graph::command` and `Op::Expect`.

Code: `crates/ses-ports/src/graph.rs`, `crates/ses-graph/src/pinned.rs`.
