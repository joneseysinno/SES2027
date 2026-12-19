# 0002 Versions in the graph, changes on a feed

Status: Accepted 2026-12-02

## Context

After [0001](0001-one-save-path.md) every screen saved through `ses_ui::Doc`,
but three things were left:

* Each suite wrote its own revision check (a `revision` field in the record,
  compared by hand). Contacts, office rates and calculator runs had none: last
  write won.
* You only saw someone else's change when you reloaded or your own save hit
  a conflict.
* Closing the window could drop the last half second of typing.

## Decision

1. **The graph counts versions.** Every node has `Graph::version` (bumped on
   each `Put`), and `Op::Expect { node, version }` refuses the whole command
   if the node moved. A save endpoint takes `?version=N`
   (`ses_ports::ExpectVersion`) and adds the op. No suite record needs a
   revision field.
2. **Saves are announced on one feed.** (Superseded by ADR 0120: the feed now comes from the ledger and nothing calls `changed`.) `ses_ports::ChangeLog` is handed to
   each service (`with_changes`); after a successful save it calls
   `changed(key, revision)` with the same key screens open the document
   under (each suite's `keys` module). The server keeps the recent changes in
   memory and serves `GET /api/changes?after=seq`, held open up to 25 s
   (long polling: plain JSON over the API client every platform already has,
   no websockets).
3. **The client store watches it.** A key it has open that moves past its
   revision reloads and merges. Commands (`Doc::command`) go through the same
   loop, so server-side edits are ordered with saves and retried on 409.
4. **Leaving waits for saves.** Window close and sign-out call
   `DocStore::flush_and_wait` (max 5 s).

## Consequences

* A new document gets conflict protection by adding one op and one query
  parameter, and live updates by one `changed` call.
* The feed carries keys and revisions only; reading still goes through each
  suite's endpoint and rules.
* The feed is in memory; a server restart makes clients reload what they
  have open (`reset`).
* The storage engine must implement versions. Done for the
  ruvector-backed `ses-graph`, and kept in the infinite-db rewrite
  (2026-12-04, [0004](0004-all-data-through-infinite-db.md)): a version is
  the count of ledger revisions since the last delete.
