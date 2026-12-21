# 0122 as_of when the commit log lost a record

Status: Accepted 2026-12-21

Context: the criteria page reads every past copy with `Graph::as_of`, which asks infinite-db for `cut_for_revision`. That lookup needs `ledger/meta/commits.bin`. On 2026-12-21 the live ledger's `commits.bin` held only sessions 57 and 58 (14 records, 1076 bytes). Claims from sessions 1–56 were still in the shards, and the session WALs were already retired, so open could not rebuild the missing records. Every criteria history copy then failed with `no commit published`, and `GET /projects/{id}/criteria` returned 500. A rebuild of the server cannot restore those records. Claim stamps alone cannot name a commit: one save can cross a millisecond (logical resets) and two saves can share a millisecond (logical keeps climbing). Feedback F-17 asks the engine to keep the log complete.

## Decision

* `as_of` still uses `cut_for_revision` when the record is there. That cut stays exact.
* When the engine answers `no commit published`, `ses-graph` builds `SealedCut::at_ceiling`. If the node has a later history copy, the ceiling is the stamp just before that copy: a criteria save writes the criteria node first and its surfaces, blocks and roofs after, and the next save of that node is the next copy. The last copy has no later copy, so later claims of the same session stay in the save while each is at most 750 ms after the one before (session 1 of the live ledger stalled 505 ms between claims of one save).
* The last-copy fallback is approximate. Two saves closer than 750 ms can be read as one. A later copy of the same node is the usual case for criteria history (`skip_latest` leaves the current copy out). The criteria page loads, and history is readable again.
* `HistoryClaim` names the node, so `as_of` can find that node's next copy. The claim-stamp index is built once per handle and dropped on the next commit.

## Consequences

* A damaged `commits.bin` no longer takes the criteria page down.
* History as-of that save is exact again once the engine keeps every commit record (F-17). The fallback then stays unused.
* Code: `crates/ses-graph/src/lib.rs` (`cut_of`). Test: `as_of_still_reads_when_the_commit_log_lost_the_record`.
