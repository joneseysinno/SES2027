# 0004 All SES data goes through infinite-db

Status: Accepted 2026-12-04 (aj). Phase 1 done 2026-12-04. The bytes of
outside files have since moved out: [ADR 0196](0196-file-bytes-live-beside-the-ledger.md).

Context: SES stored its graph in ruvector-graph (in-memory maps plus one
redb commit per write, so `apply` was only atomic while the process lived,
with a hand-written undo log). aj's infinite-db 0.5 is a different kind of
store: an append-only ledger of claims (id, revision, scope, kind, endpoints
with roles, tags, payload, provenance) where every structure (graph,
hypergraph, place forest, bigraph, higraph) is a lens read from the claims
by infinite-db-reader. That is the shape aj wants for SES: everything is a
graph, relationships are links (not payload fields), tables are derived. SES
is also the test bed for infinite-db 0.5 and infinite-db-reader 0.1, so both
grow from what SES finds (see [../infinite-db/feedback.md](../infinite-db/feedback.md)).

Decision: `ses-graph` is rewritten on infinite-db `=0.5.1` behind the same
`Graph` trait, so no suite changed in Phase 1. The eight choices:

1. **Ids.** `NodeRef { space: u16, id: u128 }`; the id *is* the infinite-db
   `NodeId`, so readers, other suites and code libraries can name a node
   with no lookup table. New ids are random. Text form stays `space.hex`
   (now 32 hex digits). `EdgeId` is `u128`, the edge claim's id. No old-id
   compatibility: aj said the old `graph.redb` data was concept testing, so
   there is no importer and the ledger starts empty.
2. **Space → scope + kind.** A space is a scope (`SpaceId = space`) and a
   kind `ses.<space name>`. Relationships live in scope 1000
   (`LINK_SPACE_ID`) as kind `ses.link.<edge kind>`. Space ids are 1 to 999;
   1000 and up are the graph's own. Phase 1b/3 add project, office and code
   edition scopes.
3. **Graph-native records (Phase 1b).** References become endpoints,
   relation records (time entry, invoice line, payment, calc run) become
   hyperedges, small values become tags, the rest goes in a compact
   numbered-field codec with a version byte (not JSON). API DTOs stay JSON.
   Phase 1 stores suite payloads unchanged; edge attributes already use a
   small codec instead of JSON.
4. **Concurrency.** Keep the command lock and `Op::Expect`. A node's
   version is the number of revisions since it was last deleted, counted
   from the ledger; nothing else is stored.
5. **One intent per apply.** Check every step, build every claim, assert
   on the process's write session, and commit once. Nothing asserted is
   visible before the commit and a crash before it leaves nothing
   (tested). A failed assert or commit calls `discard()` and keeps the
   session.
6. **Read your writes.** When `commit` returns, `fetch`, `incident`, and
   the other reads see that intent. `higraph` still seals: that is a
   repeatable cut, not read-your-writes.
7. **Frames.** Not needed for Phase 1 (no frame reads). Register
   `ses.working` when the first frame-based read lands (Phase 2).
8. **Retention.** Never run `LatestOnly` compaction on SES scopes. History
   is the audit trail and the base of calc lineage. Sessions and timers stay
   in the ledger for now; revisit if their churn shows up in the numbers.

Consequences:

* Easier: a command is atomic and durable by construction (no undo log, no
  stub nodes, no base64). One id space for everything, so cross-department
  links and code-library links are plain endpoints. History, provenance,
  judgments, sealed cuts and the claim feed are now available to build on
  (Phase 2: durable change feed, calc lineage via provenance, QC and issue as
  judgments, reads at a point in time).
* `list` and `find_tag` are engine reads (`live_ids`, `find_by_tag`).
  Payload stays opaque; findable values live in tags.
* Left to do: Phase 1b suite remodels (project, invoice, analysis, plan,
  draft); Phase 2 to 4 as in the plan document.

Code: `crates/ses-graph` (mapping in `src/claims.rs`, apply in
`src/tx.rs`), `crates/ses-ports/src/node.rs`.
How it works: [../architecture/storage.md](../architecture/storage.md).
