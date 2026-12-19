# 0119 Derived values kept until their space changes

Status: Accepted 2026-12-19 (step 5 of the infinite-db 0.5.1 plan, https://claude.ai/artifact/4kJgCS9gfrgesZNvvUb22p).

Context: every code-library browse call (library, outline, item, flagged) and every wood material lookup rebuilt the whole code library from the ledger: higraph, every record decoded, table rows pivoted. With today's library that is 18,790 claims and about 157 ms in a release build, on every click. The library changes only when a document is imported or an item is checked. `LibraryCache` had the opposite problem: it was built once per process and never saw quantities a later import added.

## Decision

* `Graph::stamp(space) -> Option<Stamp>`. `ses-graph` keeps, in memory, a commit counter and the counter at each space's last change. A command bumps every space it touches: the space of each node it puts or deletes, and the spaces of every end of each relationship it links, updates or unlinks. A failed or empty command bumps nothing. `Stamp.graph` is a random id per open handle, so values never carry over between ledgers or restarts. Pinned views and backends that cannot tell answer `None`.
* `ses_ports::Derived<T>` holds one value with the stamps it was built at. `get(graph, spaces, build)` returns the held value while the stamps are equal, and otherwise builds again at one moment (`at_one_moment`). With no stamps it builds every time. The ledger stays the only truth: a derived value is rebuilt from it, never written back.
* `CodeHigraph::cached` (a `Derived` keyed on `CODE_LIBRARY`) serves `browse::*` and `material::wood`. `LibraryCache` seeds once and keeps its index in a `Derived`, so it follows imports.

Not chosen now: the reader's `Projection<K>` kept from the claim feed (R-1, R-2). It updates per change and keeps a cursor on disk, which suits big, busy project data. The library changes rarely and a full rebuild after a change is ~150 ms, so a stamp is the simpler right tool here. Projections come with the durable feed (step 6).

## Consequences

* A warm browse read of the library takes about 1 µs instead of 157 ms (`the_cached_library_is_shared_until_the_library_changes`).
* Anything else derived from one or a few spaces can use `Derived` the same way.
* Stamps are per process. If two processes ever write one ledger, stamps would miss the other's commits; today the server is the only writer.

Code: `crates/ses-ports/src/graph.rs` (`Stamp`, `Derived`), `crates/ses-graph/src/tx.rs` (bumps), `crates/ses-codes/src/higraph.rs`, `crates/ses-codes/src/store.rs`.
