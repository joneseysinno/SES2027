# infinite-db and infinite-db-reader: feedback from SES

SES is the first real consumer of infinite-db 0.5 and infinite-db-reader
0.1, and aj grows all three together. This log is the hand-off between
them: what SES ran into, what change would fix it, and **why SES works
better after that change**. Each entry is evidence first (a measurement, a
test, or a line of code), then a proposal.

How to use it:

* Add an entry when SES works around the engine or the reader, or when a
  number looks wrong. Give it the next id (F- for the core, R- for the
  reader) and never renumber.
* When aj ships a change, set the entry's status to the version that fixed
  it, delete the SES workaround in the same change, and rerun the bench.
* Priority: **P1** blocks a planned SES phase or risks data; **P2** removes
  SES code or a footgun; **P3** speed or polish.

Versions in use: infinite-db `=0.7.0`, infinite-db-reader `=0.3.0` (vkey 0.6.1 comes with them) (feature
`higraph`; used only inside `ses-graph`, for `Graph::higraph`, since
2026-12-05). Moved from 0.5.1 / 0.1.1 on 2026-12-21 to 0.6.1 on 2026-12-22, and to 0.7.0 / 0.3.0 on 2026-12-24; 0.5.2 and 0.1.2 were
never published and ship inside these.

## Summary

| Id | Area | Change | SES gains | Pri | Status |
| --- | --- | --- | --- | --- | --- |
| F-1 | core | Session logs retire themselves | No file growth; one session per command becomes free | P1 | 0.5.1 |
| F-2 | core | A commit that is visible to every read when it returns | Removes the seal-after-commit rule every consumer must know | P2 | 0.5.1 |
| F-3 | core | Live ids of a scope (and kind), latest revision only | `list` without SES's catalog; fixes a resurrect-after-delete trap in `query` | P2 | 0.5.1 |
| F-4 | core | `fetch_latest` and a revision count | `get` and `version` stay O(1) as histories grow | P3 | 0.5.1 |
| F-5 | core | State that a commit is visible all at once, and test it | SES's all-or-nothing promise rests on it | P1 | 0.5.1 |
| F-6 | core | Optional index on tag values | `find` becomes an engine query once Phase 1b moves fields to tags | P2 | 0.5.1 |
| F-7 | core | `WriteSession::discard()` | A failed command is thrown away explicitly | P3 | 0.5.1 |
| F-8 | core | Faster cold open; bootstrap that can skip payloads | Desktop starts faster with a large ledger | P3 | 0.5.1 |
| R-1 | reader | Incremental `FeedSource::apply_chunk` | A live view costs per change, not per ledger size | P1 | 0.1.1, not used yet |
| R-2 | reader | A projection index maintained from the feed | QC and department views can share one derived index | P2 | 0.1.1, not used yet |
| R-3 | reader | An app tag namespace SES can reserve | SES's endpoint space tag (TagId 1) cannot collide with reader tags | P2 | 0.1.1, not used yet |
| F-9 | core | Revision history of one id as a supported read | Lost in-place edits can be listed and restored; it found aj's "criteria don't save" | P2 | 0.5.1 |
| F-10 | core | Read a set of ids as of one commit | An old criteria revision shows the surfaces it had then, not today's | P2 | 0.5.1 |
| R-4 | reader | Keyed lookup: (owner, key) to node | Value sync stops scanning every value of a project per save | P3 | 0.1.1, not used yet |
| R-5 | reader | Per-node staleness closure over `calc.input` with versions | "What is stale because f′c moved?" becomes one reader call | P2 | 0.1.1, not used yet |
| R-6 | reader | A typed-link check: endpoint must denote concept X | The f′c-only-from-f′c rule moves from SES code into a reader profile | P3 | 0.1.1, not used yet |
| R-7 | reader | Let a profile orient an end by role even when the stored polarity is set | `ses-graph/src/lens.rs` stops rebuilding claims before the reader sees them | P2 | 0.1.1, used from 0.2.0 (with R-11) |
| R-8 | reader | Several containment kinds (and membership kinds with their region) in one profile | `code.contains` and `code.interior` nest without being renamed to `place` | P2 | 0.1.1, used |
| R-9 | reader | A source that loads relationships by the scope of their ends | The code higraph reads ~5k claims however big the project ledger grows | P2 | 0.1.1, used |
| R-10 | reader | `Admitted` from claims the caller re-read, with the cut it came from | No `admit` pass over claims that were just loaded at that cut | P3 | 0.1.1, used |
| R-11 | reader | Role polarity per (kind, role), not one map for every kind | `lens.rs` stops rebuilding nest and membership claims | P2 | 0.2.0, used (`reoriented` deleted) |
| F-11 | core | One sync per commit, and one buffered write per claim batch | `apply` drops from about 7 fsyncs to 1 or 2; on Windows 34 ms to an estimated 5 to 10 ms | P1 | 0.6.0, used: put 1.66 to 0.19 ms |
| F-12 | core | `incident` filtered by kind | `edges_at(node, Some(kind))` on a hub reads only that kind | P2 | 0.6.0, used: 1 of 4 kinds on 2,300 edges 2.8 to 1.0 ms cold, 0.28 ms warm |
| F-13 | core | `live_ids` and `find_by_tag` that cost the scope, not the ledger | `list` of a small space stays µs as drafting and the code library grow | P1 | 0.6.0: list 1 of 8,000 claims 1.6 ms to 1 µs |
| F-14 | core | Per-scope commit watermark (the cut of the last commit that touched a scope) | SES's in-memory space stamps become engine reads that survive a restart and see every writer | P3 | 0.6.1 (`last_commit`), not used: it is per claim scope, and a relationship lives in scope 1000, not in its ends' spaces, so a link change among library nodes would not move the library's stamp |
| F-15 | core | `FeedStream::cursor()` (the version vector the stream has reached) and a way to bound a catch-up | SES's ledger change feed stops rebuilding the cursor claim by claim and can page a long catch-up instead of resetting | P3 | 0.6.1, used: the feed answers 20,000 claims a page and reads on (`a_long_catch_up_comes_in_pages_not_a_reset`) |
| F-16 | core | A sealed cut that does not checkpoint, or a cheap "cut now" | `pinned()` (every consistent page) stops costing a checkpoint: 1 ms on Linux, 8.5 ms on Windows | P1 | 0.6.1: cut under 1 µs again, higraph 2.8 to 1.0 ms |
| F-17 | core | Keep every `commits.bin` record after the WAL that wrote it is retired | `as_of` / criteria history keep working; SES can drop the stamp-ceiling fallback | P1 | 0.7.0, not used yet |
| F-18 | core | `merge_branch` applies only what the branch changed, and a delete on main is a conflict | A what-if can be merged without re-stamping the whole ledger or bringing back deleted records | P1 | 0.7.0, not used yet |
| F-19 | core | Read and write a branch like the main ledger (`ReadView::Branch`) | "What if" plans and workflow edits run through the normal `Graph` reads | P2 | 0.7.0, not used yet |
| F-20 | core | A commit carries a small note: who, which command, which commit caused it | Workflow steps, activity and audit read "who did this and why" from the ledger | P2 | 0.7.0, not used yet |
| F-21 | core | Subscribe to the feed by scope and kind | A workflow watcher wakes for the few kinds it waits on, not for every drafting save | P3 | 0.7.0, not used yet |
| F-22 | core | Several open databases share one I/O pool and one memory budget | One server can host one ledger per company | P2 | 0.7.0, not used yet |
| F-23 | core | Find the revision of an id that carried a tag, without reading them all | A job opens the workflow version it was laid out from in one read | P3 | 0.7.0, not used yet |
| F-24 | core | Copy an open database, and import claims with the saves they came in | A backup runs while people work; old records can be changed without losing the past | P2 | open |
| R-12 | reader | Close a set of claims from its roots, and list what it points to outside | A workflow (or a prototype) travels between companies as one checked package | P2 | 0.3.0, not used yet |
| R-13 | reader | A standing rule over the feed that says what started and stopped matching | "Every beam has an issued calc" is kept current instead of recomputed on each save | P2 | 0.3.0, not used yet |
| R-14 | reader | `EndScopeSource` reads a branch, not only a sealed cut | `Graph::higraph` answers "what if?" like every other read | P3 | 0.3.0, used by `Graph::higraph` |

## Core (infinite-db)

### F-1 Session logs never retire by themselves (P1)

Evidence: a spike that opened one `WriteSession` per command left two files
per session in `ledger/sessions/` (51 sessions → 102 files, nothing
removed). A long-lived session's log grows for the life of the process, so
every claim is on disk twice. Retiring needs three marks and a call:

```rust
inner.mark_session_wal_sealed(id, last)?;
inner.mark_session_wal_collision_evaluated_through(id, last)?;
inner.mark_session_wal_replication_confirmed_through(id, last)?;
inner.retire_session_wal(id)?; // true; leaves a `<id>.retire` marker file
```

SES workaround (`ses-graph/src/tx.rs`, `rotate`): one session, commit per
apply, rotate every 1024 commits. ADR 0004 decision 5 had to change because
of this.

Proposal: in the embedded profile (no replication), `commit` records the
three marks itself, and `WriteSession` retires its log on drop or on an
explicit `close()`. Clean up `.retire` markers on open.

Engine change: infinite-db 0.5.1 certifies the embedded gates on `commit`,
truncates the live WAL, and deletes finished logs on drop, `close`, or
open. SES pins `=0.5.1`, uses one session per apply, and deleted `rotate`.

SES works better because: the plan's "one session per command" becomes the
simple, correct choice again, the disk holds each claim once, and no
consumer has to learn the replication marks to stop a leak.

### F-2 `incident` can lag a commit that has returned (P2)

Evidence: right after `commit`, a live `incident(node)` missed the new edge
7 times in 200 (spike, release build). `seal()` fixes it and is cheap
(about 1 µs to 0.1 ms measured). The docs say so, but it is easy to miss:
SES's tests caught it only statistically.

SES workaround: `apply` seals after any command that changes relationships.

Proposal: return what is needed to wait on from `commit` (`IntentCommitOutcome`
carrying the cut, plus `db.wait_indexed(&outcome)`), or a `commit_visible()`
that returns only after the indexes hold the intent.

Engine change (D-050-18, amended): `commit` returns only when `fetch`,
`incident`, and the other reads see the intent. SES deleted `seal_now`.

SES works better because: "durable and visible to the next read" becomes
one call, and every future reader of SES data (QC, departments) is safe by
default.

### F-3 No "live ids of a scope" read; `query(scope)` returns old revisions (P2)

Evidence: `Database::query(scope)` drops tombstone claims but keeps every
earlier revision of the same id, so a deleted node's old revisions still
come back (spike: 3 revisions plus a tombstone of one id, all 3 returned).
It also clones every shard snapshot, O(all claims). `iterate_kind` needs a
registered frame and a sealed cut.

SES workaround: `catalog.rs` keeps live ids per space, rebuilt from
`bootstrap` at open and maintained by `apply`.

Proposal: `live_ids(scope, kind: Option<&Kind>, view) -> Vec<NodeId>` from
an index like the incidence index's `latest_live`; rename `query` to
`query_revisions` (or make it latest-only).

Engine change: `live_ids` is the live-id read. `query` is latest-live.
SES `list` uses `live_ids` then `fetch_latest`.

SES works better because: `Graph::list` becomes a direct engine read, SES
memory no longer holds a copy of every id, and nobody can resurrect a
deleted record by listing a scope.

### F-4 `fetch` returns the whole history (P3)

Evidence: `get` and `version` call `fetch(id)` and use only the last
revision or a count. Today `get` takes about 1 µs because histories are
short. Calc nodes and criteria are saved often, and every save is a
revision, so the cost grows with use.

Proposal: `fetch_latest(id, view) -> Option<Claim>` and
`revision_count(id, view, since_tombstone: bool)`.

Engine change: both reads are on the shard view. SES `get` and `version`
use them.

SES works better because: the hottest reads stay constant-time however
long a record's history gets, which matters once history is the audit
trail (ADR 0004 decision 8).

### F-5 Is a commit visible all at once? (P1, question)

Evidence (reading `write.rs`, not a failure seen): `commit_session_intent`
enqueues the intent shard by shard, syncing each. If shard 2 fails after
shard 0 took its batch, can a reader see half the command until restart?
The intent checkpoint is already in the session log, so recovery likely
restores the whole command, but the in-memory window is not documented.

Proposal: state the invariant ("an intent is visible entirely or not at
all, in memory and after recovery") in SEMANTICS.md, and add a
fault-injection test that fails one shard mid-commit (there is already
`testing_fail_next_sync`).

Engine change (D-050-21): a commit is visible entirely or not at all.
SES keeps the all-or-nothing tests.

SES works better because: SES promises suites "all or nothing" per command
and rests that on this; with it written down SES can delete its last
defensive code.

### F-6 Payload is opaque, so field lookups are SES's job (P2)

Evidence: SES's `find(space, field, value)` is served by lazy field
indexes in `catalog.rs` that parse JSON payloads. That is right for an
engine that treats payload as opaque, but Phase 1b moves the findable
values (project code, status, name key, rate class) into claim tags.

Proposal: an optional index on `(scope, kind, TagId, value)`, declared per
kind, with `find_by_tag(..)`. Live and sealed reads like `incident`.

SES works better because: after Phase 1b, every `find` is an engine query
at a cut (so "projects with status active at last month's cut" works), and
SES's field index code goes away.

Update 2026-12-09 (ADR 0036): SES now writes node tags (`Op::put_record`,
keys from 16 up, text as a stable FNV-1a 64-bit hash) and answers
`Graph::find_tag` from its own tag index, rebuilt at open from the claims'
tags without reading a payload. An engine `find_by_tag` would replace that
index one-for-one.

Engine change (D-050-22): `find_by_tag`. SES `find_tag` calls it and
deleted `catalog.rs`.

### F-7 No way to discard a session's pending claims (P3)

Evidence: when an assert fails halfway through a command, the session
still holds the earlier claims and the next `commit` would publish them.
SES drops the session and opens a new one.

Proposal: `WriteSession::discard()` that drops the pending intent and
retires the log.

Engine change: `discard` drops the pending claims and keeps the session.
SES calls it on a failed apply.

SES works better because: the failure path is explicit and leaves no
orphan log.

### F-8 Cold open and bootstrap cost (P3, watch)

Evidence: first open of an empty ledger took 359 ms in a cold spike run and
6.5 ms warm; reopening 5,902 claims takes about 32 ms (bench below).
`bootstrap` hands back every claim with its payload, which SES only needs
for ids and scopes at open.

Update 2026-12-19, Windows, infinite-db 0.5.1: SES open no longer
bootstraps. Reopening 5,902 claims takes 170 ms on that bench.

Proposal: none yet. Watch as data grows; a bootstrap that can skip
payloads, or R-1's persisted cursor, would keep start time flat.

Engine change: open rebuilds latest, live, and tag maps from claims.
SES open no longer bootstraps payloads.

SES works better because: desktop start time stays flat as an office's
history grows.


### F-11 A commit costs about seven fsyncs (P1)

Evidence, 2026-12-19, `ledger_bench` under `strace -f -c`, Linux container,
902 commits: 0.5.0 made 4,529 fsyncs (4 on the session WAL and 1 on a shard
log per commit). 0.5.1 makes 6,332: 5 on the session WAL, 1 on the shard
log, 1 on `meta/commits.bin`, plus an `ftruncate` of the WAL and a fresh
open of `commits.bin` and the session's `.retire` marker per commit. The
WAL writes each claim as three unbuffered `write` calls (length, bytes,
checksum). Same machine, commit average went from 0.92 ms to 2.05 ms. On
aj's Windows machine `FlushFileBuffers` is several ms each, so one put is
34 ms (feedback measurements below).

Proposal: in the embedded profile, make the WAL the only file synced on
commit (one sync), write the batch's frames as one buffer, and let shard
logs and `commits.bin` be rebuilt from the WAL on recovery, synced at a
checkpoint (every N commits or on close). Certify the gates in memory and
truncate the WAL at the checkpoint, not every commit. Keep `commits.bin`
and the marker open. On Windows, try a write-through handle
(`FILE_FLAG_WRITE_THROUGH`) for the WAL instead of `FlushFileBuffers`.

SES works better because: every save, drag, and edit is one `apply`; the
desktop feels instant only when that is a few ms on Windows.

### F-12 `incident` cannot filter by kind (P2)

Evidence: `Graph::edges_at(node, Some(kind))` reads every edge on the node,
then fetches and drops the other kinds. A project or code-library hub holds
hundreds of edges of many kinds; 203 call sites use `edges_at`.

Proposal: `incident(node, polarity, kind: Option<&Kind>, view)` from an
index keyed `(node, kind)`.

SES works better because: a page that follows one relationship pays for
that relationship, not for every link on the hub.


### F-13 `live_ids` reads the whole ledger (P1)

Evidence: in 0.5.1, `live_ids(scope, ..)` clones the latest claim of every
id in every shard (payload included) and then keeps the ones in `scope`.
`find_by_tag` walks every tag key of every shard to find one key. A
`ReadView::Sealed` read of `live_ids`, `revision_count`, or `fetch_latest`
scans every claim snapshot. Bench, 2026-12-19: `list` of a space holding one
record, in a ledger of about 8,000 claims, takes 1.9 ms; the cost grows with
the ledger, not the space. SES calls `list` 22 times outside tests, six of
them on the code library.

Proposal: keep a per-shard `scope -> set of live ids` map beside `latest`
(maintained where `latest` is), answer `find_by_tag` with a `HashMap::get`
on `(scope, tag, value)` (kind as a filter after), and give sealed reads the
same maps as of the cut, or a per-id revision list so they can binary-search.

SES works better because: `list` and `find_tag` stay constant as the office's
ledger grows, so no SES-side catalog ever has to come back.

Also seen, cause not traced yet: `expect + put` on a node with 400+
revisions takes 2.8 ms against 1.7 ms on a fresh node, after SES stopped
reading history on that path (step 2). The extra time is inside `commit`.


### F-14 No "last change to this scope" read (P3)

Evidence, 2026-12-19: SES caches the code library's derived reading (157 ms
to rebuild) until the library changes (ADR 0119). To know when it changed,
`ses-graph` counts commits per space in memory, so the count resets on every
open and cannot see another writer.

Proposal: `last_commit(scope) -> Option<VersionVector>` (or a per-scope
sequence) kept with the shard views' latest maps.

SES works better because: derived values can be checked against the ledger
itself, also across a restart or a second writer (sync in 0.5.2).

### F-15 A feed stream does not show where it has reached (P3)

Evidence, 2026-12-19: SES's change feed (ADR 0120) keeps a client's place as
a version vector and calls `subscribe(&from).next_chunk(n)`. The stream tracks
its own position but has no getter, so `ses-graph::feed` rebuilds the vector
from each claim's session and revision. A catch-up longer than 20,000 claims
is answered with a reset (the client reloads), because a chunk cannot say
"stopped here, more to come" in a form SES can hand back as a cursor.

Proposal: `FeedStream::cursor() -> VersionVector`, valid after each
`next_chunk`, so a long catch-up can be paged.

SES works better because: the cursor comes from the engine, not from SES's
reading of claim stamps, and a client that was away a long time catches up in
pages instead of reloading every open screen.

### F-16 Every seal is a checkpoint (P1)

Evidence, 2026-12-21, 0.6.0: `seal_vector` waits for the vector and the
indexes, then calls `checkpoint()`, which takes the commit gate and syncs
shard tails and `commits.bin`. `ledger_bench` "pinned(): take a cut" went
from under 1 µs on 0.5.1 to 0.98 ms. SES seals for every pinned page
(ADR 0118), every higraph read and every as-of view; the change feed
stopped sealing (it reads `read().version_vector()` now, 2 µs per poll).
On aj's Windows machine a cut takes 8.5 ms, nine times a whole save
(0.91 ms), and the 51-node higraph read 18.2 ms. The checkpoint also holds
commits back while it runs.

Proposal: a seal that only waits for the vector and the indexes (the cut is
readable without the tail being durable), with checkpoints left to their
own schedule; or a `read().cut()` that answers a `SealedCut` for what is
already stable.

SES works better because: consistent pages cost what live ones do again, and
reads never queue behind a checkpoint.

### F-17 Keep every commit record after WAL retirement (P1)

Evidence, 2026-12-21, live ledger `data/ledger`, infinite-db 0.6.0: `meta/commits.bin`
was 1076 bytes, magic `IDB_CMT4`, 14 records, sessions 57 and 58 only. The
oldest remaining commit was 2026-12-18. Shards still held 61,830 claims,
including criteria copies from sessions 1–56 (the failing stamp was
`session 55 revision 1797545101607:0:55:392`). Session WALs were already
retired, so open could not rebuild the missing records (`rebuild_commit_log`
only replays WALs still on disk). `cut_for_revision` then failed with
`no commit published`, `Graph::as_of` returned a storage error, and
`GET /projects/{id}/criteria` answered 500. Recovery treats a lagging log as
rebuildable from WALs (D-050-23) and rewrites `commits.bin` on open; once
the WALs are gone, a short or replaced log is permanent. Claim stamps cannot
reconstruct the version vector: a save can cross a millisecond, and two
saves can share one.

Proposal: `commits.bin` is the durable index of every commit whose claims
are in the shards. Checkpoint, conversion and recovery keep every such
record. A rewrite never replaces the file with a suffix of itself. Open
refuses, or repairs from shards, when a live claim's `(session, revision)`
has no commit. Until then SES falls back to a stamp ceiling (ADR 0122).

SES works better because: history, restore and issued calcs can read the
ledger as of the commit that wrote a copy, without a SES guess, after any
restart.

### F-18 A branch merge rewrites the whole ledger and undoes deletes (P1)

Found 2026-12-23 while reviewing how project workflows could use branches for
"what if" plans. SES does not use branches yet, so no SES data is affected.

Evidence, infinite-db 0.6.1, a scratch crate calling `Database` directly:

* **One edit re-stamps everything.** Fork, append one changed claim, merge
  with `Interactive`. `MergeResult::applied` held every live claim of the
  ledger, and `merge_branch` asserts each of them again:

  | Claims in the ledger | Claims on the branch | Applied | Merge |
  | --- | --- | --- | --- |
  | 2,000 | 1 | 2,000 | 13 ms |
  | 8,000 | 1 | 8,000 | 74 ms |
  | 32,000 | 1 | 32,000 | 527 ms |

  Every SES node's `version` would go up by one, so every open screen's next
  save would be refused as stale and every calc's recorded `source_version`
  would look out of date.
* **A delete on main is lost without a conflict.** Claim 7 is on main; fork;
  the branch edits it; main tombstones it; merge. Both `Interactive` and
  `PreferTarget` gave 0 conflicts and claim 7 was live again with the
  branch's payload.

Cause (`branch_overlay.rs`, `merge_branch`): `target` is built from
`export_claims()` over all scopes, not the branch's, and skips tombstones, so
a deleted id falls back to its last live revision and looks unchanged. The
merge then walks every id in `target`, and an id the branch never touched
counts as applied. `ids.contains` inside that loop is also quadratic.

Proposal: merge only the ids in the branch's overlay. Take each id's latest
revision on main, tombstone included; a delete on one side and an edit on the
other is a conflict, and `PreferTarget` keeps the delete. Return and assert
only claims whose content differs from main. Tests: a one-edit merge applies
one claim at any ledger size, and both delete cases above.

SES works better because: accepting a "what if" plan writes the few records
that changed, and versions keep meaning "someone saved this".

### F-19 A branch cannot be read (P2)

Evidence (reading 0.6.1): `ReadView` has `Live` and `Sealed` only.
`InfiniteDb` offers `fork_branch` and `merge_branch`; writing to a branch is
`Database::append_branch`, outside a session, and rewrites the branch's whole
overlay file each time. `fetch_latest`, `incident`, `live_ids` and
`find_by_tag` cannot see an overlay, so a plan changed on a branch cannot be
opened, scheduled or checked there.

Proposal: `ReadView::Branch(&BranchView)`, the fork's cut with the overlay on
top, accepted by the same reads as `Sealed`; a write session opened on a
branch; an append-only overlay log; `drop_branch`. Needs F-18 first.

SES works better because: `Graph` could hand out a branch the way it hands
out `pinned()` and `as_of`, and every suite's existing code would answer
"what if we add this review step?" or "what if the wall moves?" unchanged.

### F-20 A commit cannot say who made it or why (P2)

Evidence (reading 0.6.1): `CommitRecord` is a session, two revisions and a
version vector. `IntentOperationKind::Custom(u32)` is the only room for
meaning. SES therefore stores who and why in three ways: `*.author` and
`*_by` edges, fields such as a time entry's `why`, and activity records whose
text is an English sentence written in a second commit that may fail (it is
logged and skipped). A workflow must know that this calc was issued by this
person, or by the workflow because of that commit, so that it acts once and
never answers its own change.

Proposal: `commit_with(session, CommitNote)`, where the note is opaque bytes
(capped, for example at 1 KiB) plus an optional cause, the `(session,
revision)` of an earlier commit. It is stored durably with the commit,
returned by the feed and by `cut_for_revision`, and carried by
`export_batch`. The engine never reads it. F-17 has to hold for notes too.

SES works better because: activity, audit and workflow history become one
read of the ledger, written in the same commit as the change itself, and a
reaction can be traced back to its cause.

Built since (ADR 0133): SES now needs the cause for real. When a workflow
asks another suite for something ("prepare a draft invoice"), the plan writes
the asking in one commit, the other suite commits the draft in its own, and a
third commit writes the answer beside the asking. After a crash between them
SES can only say "asked, not answered: look before asking again", because the
draft carries nothing that names the request. With a cause on the draft's
commit, SES would look for a commit caused by its own and finish the record.

### F-21 The feed cannot be narrowed (P3)

Evidence (reading `ses-graph/src/feed.rs`): `subscribe(&cursor)` returns every
claim after the cursor. Each follower reads all of them and maps each to its
nodes, with an extra read for a removed relationship. That is fine for open
screens, which share one feed. A workflow watcher waits for a few kinds
(`check.of`, `file.on`, calc nodes) while drafting and scans write most
claims. Not measured yet, hence P3.

Proposal: `subscribe_where(&cursor, FeedFilter { scopes, kinds })`, applied
to the feed's keys before claims are read. The cursor still advances past
what was skipped, so it stays a normal cursor.

SES works better because: waiting for a fact costs that fact's traffic, and a
catch-up after a restart does not read a day of drafting to find one filing.

Built since (ADR 0133): the workflow watcher (`PlanService::watch`) is that
reader. Any commit from any suite wakes it, and since it cannot tell which
job moved it looks at every open job with a reaction (numbers in
Measurements). It is safe, because it reads how things stand and not what
happened, but the cost follows the number of jobs times the number of saves.

### F-22 Each open database has its own threads and memory (P2)

Evidence (reading 0.6.1): `Database::open_with` starts its own `IoPool`
(`io_threads`, by default one per CPU) and index partitions (also one thread
per CPU by default), and `memory_budget` is per database. SES reads contacts,
rates, templates, invoices and libraries as "everything in the space", so the
safe way to host several companies is one ledger each. Twenty companies on an
8-core server would start 160 I/O threads and 160 index threads by default,
and an idle company would hold as much cache as a busy one.

Proposal: an `EngineRuntime` (I/O pool, index workers, one memory budget
shared by least recent use) passed in `OpenOptions`, and a cheap close or
sleep for a ledger nobody is using. Measure open time and idle memory for 1,
20 and 100 small ledgers.

SES works better because: company data is kept apart by the file system, not
by a filter every query has to remember, at a cost that follows use.

### F-23 An old revision can be found only by reading them all (P3)

Evidence (`suites/plan/src/server/store.rs`, `body_at`): a job stays on the
version of a workflow it was laid out from, so SES must read version 3 of a
template that is now at 9. `history(id, view)` returns every revision's
payload and SES decodes them from the newest back until the number matches.
Writes that do not change the content (a rename of the owner, an archive)
add revisions too, so the engine's revision count is not the version. The
cost grows with the edits a template has had (numbers in Measurements).

Proposal: `revision_where(id, tag, view)`, which answers the latest revision
of an id that carried a given tag, using the tag index over history (F-6
covers live claims only). SES would tag each content version. A `history`
that yields revisions lazily, newest first, would already do most of it.

SES works better because: opening "what changed between your version and this
one" costs two reads, however often a workflow has been edited, and criteria
and code revisions could use the same call.

### F-24 A database cannot be copied while it is open (P2)

Evidence (`crates/ses-server/src/files.rs`, `backup`): `copy_database` wants
"nothing else" to have the database open, so SES copies the folder of a closed
ledger and the server has to stop for a backup. Second, `merge_claims` keeps
revisions but records one commit for each session, so `as_of` would show the
whole session at every past save. `crates/ses-graph/src/rewrite.rs` works
around it: it deletes `meta/commits.bin`, calls `repair_commit_log_with`, and
gives the real spans to `record_past_commits`. That took 9 s for 8,000 saves on
a dev build. It also has to give an encrypted copy a new recovery key.

Proposal: a copy of an open database at a sealed cut. And
`import(claims, spans)`, which records the commits it is given; or a
`copy_database` that takes a function from a claim's payload to a new one.

SES works better because: a nightly backup needs no stop, and a record can
change shape without its history moving to today.

## Reader (infinite-db-reader)

### R-1 `FeedSource::apply_chunk` is O(ledger) per chunk (P1)

Evidence (reading `source.rs`): after merging a chunk, `apply_chunk`
recomputes `visible(&self.by_id)`, which walks and clones every live claim.
SES's live views get one chunk per command, so each write would cost a
full copy of the visible set.

Proposal: keep `claims` incrementally (touch only the ids in the chunk)
and return the changed ids from `apply_chunk`.

SES works better because: SES can build its catalog, the change feed
(Phase 2) and department views on `FeedSource` without the cost growing
with the ledger.

### R-2 A projection index maintained from the feed (P2)

Evidence: SES needs "live ids per scope" and "ids whose field F equals v".
Both are generic: a key extracted from each latest claim, kept current
from the feed. SES wrote them by hand (`catalog.rs`).

Proposal (domain-free, D-R16): `Projection<K>` built from a profile or a
closure `Fn(&Claim) -> Vec<K>`, maintained by `apply_chunk`, with live and
sealed reads and a crash-safe cursor like the incremental views.

SES works better because: the catalog becomes a few lines of profile, and
the same primitive serves QC queues, "all calcs that read this criteria
revision", and department dashboards.

### R-3 App tag namespace (P2)

Evidence: SES stores each relationship end's space in endpoint tag
`TagId(1)` (`ses-graph/src/claims.rs`). The reader reserves tag ranges for
its profiles (`TagRegistry`, spans of at least 2^12).

Proposal: document the range an application may take, or have SES
register an `ses` namespace through `TagRegistry` stored as claims. SES
will move its tags there in Phase 1b either way.

SES works better because: a reader profile can never read SES's space tag
as a weight or name.

Update 2026-12-09: SES node tags use keys from `Tag::FIRST_KEY` (16) up,
numbered per space. Still not registered with `TagRegistry`.

### F-9 Revision history of one id as a supported read (P2)

Evidence: aj reported "design criteria still do not save". The ledger held
every in-place auto-save of the criteria node, so `Graph::history` (new,
`ses-graph/src/lib.rs` `payload_history`: every payload since the last
tombstone) showed the cause at once: the "Residential preset" button
replaced the whole criteria (site, seismic, snow) and the next auto-save
wrote that over revision 16. SES now lists those copies in the criteria
history panel so a wiped revision can be restored.

Change: a documented `history(id)` read (revisions since the last delete,
oldest first, with commit time), instead of SES filtering `fetch`.

Engine change: `history(id)`. SES `history_claims` returns the session
and revision of each copy.

SES works better because: every auto-saving screen gets undo for free,
and diagnosing "it didn't save" is one read, not a guess.

### F-10 Read several ids as of one commit (P2)

Evidence: criteria surfaces are separate nodes. Restoring an old criteria
revision from history shows today's surfaces, because SES can read the
criteria node's old payload but not "the surfaces as they were then".

Change: `as_of(commit)` for `get` and `edges_at`.

Engine change: `cut_for_revision`. SES criteria history loads surfaces
and blocks at that cut.

SES works better because: history entries and issued calcs can show the
whole picture at a point in time (criteria with their surfaces, a calc with
the values it linked).

### R-4 Keyed lookup by owner and key (P3)

Evidence: `ses_codes::sync_values` reads every value of a project
(`value.of` edges, then each payload) on every criteria save to find the
node for `material/fc`. About 40 values per project today.

Change: a projection index (owner, key) to node, kept from the feed (see R-2).

SES works better because: value sync is O(changed values).

### R-5 Staleness closure over versioned input edges (P2)

Evidence: `ses-calc-store` decides staleness per binding: the binding's
recorded `source_version` against the source's version now
(`store.rs` `bindings`). With values as nodes this is precise (changing
wind does not stale a footing linked to f′c, test
`only_the_linked_value_moving_makes_the_calc_stale`), but asking "what is
stale in this project" loads every calc.

Change: the reader's `staleness_closure` taking SES's `calc.input` edges
with a `source_version` attr as provenance pins.

SES works better because: a project dashboard of stale calcs is one call.

### R-6 Typed links as a reader rule (P3)

Evidence: `CalcStore::checked_links` refuses a link unless the value's
`code.denotes` quantity equals the input's concept.

Change: a reader constraint "endpoint role `source` must denote concept X".

SES works better because: the rule is data in the code graph, so other
suites (drafting, QC) get the same check without SES code.

### R-7 Role-based orientation for claims with a stored polarity (P2)

Evidence: SES writes every relationship subject first (first end Tail),
whatever it means: `code.contains` is `item → in`, so the part is the tail.
The place forest wants the container at the tail. `Profile.role_polarity`
only applies to `Polarity::Neutral` ends, so `ses-graph/src/lens.rs`
rebuilds each nesting and membership claim with new ends (same id, session
and revision) before handing them to `Higraph::read`.

Change: a profile option "orient by role", where `role_polarity` wins over
the stored polarity for the kinds the profile names.

SES works better because: the lens passes the cut's claims straight
through; no copies, and the reader's view keeps the real claim kinds.

### R-8 Several containment kinds in one profile (P2)

Evidence: the code library nests by two relationships (`code.contains`
provision in section, `code.interior` formula in provision). The profile
has one `containment_kind`, so the lens renames both to `place` (and
`code.adopts` / `code.scope` to `member`, carrying the region as a tag).

Change: `containment_kinds: Vec<String>`, and membership kinds paired with
their region value.

SES works better because: with R-7 the SES side of a higraph is only a
profile (data), which is what D-R16 wants a domain kit to be.

### R-9 Load relationships by the scope of their ends (P2)

Evidence: SES keeps every relationship in one link scope (1000) with the
end's space as an endpoint tag. `CutSource { scopes: [21, 1000] }` loads
every relationship in the ledger to find the ~3k that touch the library.
Today the ledger is mostly the library, so it is 4,973 claims; it grows
with every time entry and calc link.

Change: a source (or selector pushed into the core read) that keeps
relationships whose ends are in given scopes, or per-scope link scopes as
a documented pattern.

SES works better because: reading the code higraph stays at library size
(about 30 ms) on a ledger with years of project data.

### R-10 Admitted from re-read claims (P3)

Evidence: after the R-7 rebuild, `lens.rs` calls `admit(&claims, &cut)` to
get an `Admitted`, which filters claims it already knows the cut admitted.

Change: an `Admitted::from_cut_claims` for claims that came from a
`CutSource` at that cut. Disappears with R-7.


### R-11 Role polarity is one map for every kind (P2)

Evidence, 2026-12-19, reader 0.1.1: `Profile.orient_by_role` (R-7) reads
`role_polarity`, one `role -> polarity` map for the whole profile. The code
library's spec names `edition` as the blob of `code.scope` (its symbols)
and as the member of `code.adopts` (its bundle), so `edition` must be a
tail on one kind and a head on the other. One map cannot say that, so
`ses-graph/src/lens.rs` still rebuilds each nest and membership claim with
two ends before the reader sees it. R-8, R-9 and R-10 are in use: SES's own
kinds name containment and membership (regions per kind, no renaming), the
higraph loads only its spaces through `EndScopeSource` (51 nodes in a ledger
with 2,600 other links: 2,401 claims read and 9.6 ms before, 101 claims and
2.8 ms after), and `Admitted::from_cut_claims` replaces the second admit.

Proposal: `role_polarity_by_kind: BTreeMap<(String, String), Polarity>`
(kind, role), checked before `role_polarity`, kept in the stored profile
encoding.

SES works better because: the lens hands the reader SES's claims as stored,
and a profile alone says what each relationship means.

### R-12 Package a subgraph with its edges to the outside (P2)

Evidence (reading 0.6.1 and reader 0.2.0): `export_batch` and `import_batch`
move a list of claims between databases with their origin, and
`verify_signatures` checks who signed them. Choosing the list is left to the
caller. SES already closes a prototype over its parents and held parts by
hand to copy it into a project (`ses-system-store/src/library.rs`), and a
workflow would need the same walk over steps, sub-workflows and roles.

Proposal: `package(roots, profile, cut) -> Package { claims, open }`. The
profile names the relationships that travel (contains, uses) and those that
stop. `open` lists each end that points outside, with its role, so the
importer can bind it to something of its own (a role, a rate class, a
document tag) before the import commits. Refuse a package with an unbound
required end.

SES works better because: sharing a workflow with another company cannot
leak a client or a rate by following one edge too far, and one walk serves
workflows, prototypes and sheets.

### R-13 A standing rule over the feed (P2)

Evidence (reading reader 0.2.0): `IncrementalGraph` and `Projection` stay
current from the feed, but `rules::staleness_closure` recomputes from a full
set of claims. Workflow conditions are rules of that kind over a
neighbourhood: every member of this project has a `check.of` from an issued
calc; a document tagged `soils` is filed here.

Proposal: a rule made of selectors joined by roles, with `every` and `some`,
kept current by `apply_chunk` and answering the change: which roots started
matching and which stopped. `every` claims absence, so it is evaluated at a
cut (D-R7). Domain-free (D-R16): what counts as "issued" is a tag the caller
names. `staleness_closure` could become one such rule (R-5).

SES works better because: a step finishes or reopens when its proof changes,
at a cost that follows the change and not the size of the project, and the
rules are tested in one place instead of once per suite.

Built since (ADR 0133): the first signals are written by hand, one reader
each: `analysis.issued`, `analysis.passes`, `library.filed`, `time.approved`,
`invoice.issued`, `invoice.paid`. All six have the same shape, "every" or
"some" member of the project of a kind has a tag, state or edge, plus the
members it rests on with their versions. They are recomputed on each read of
a plan and on each pass of the watcher.

## Measurements

Same container, 2026-12-24, infinite-db `=0.7.0` (reader `=0.3.0`): put one
node 0.41 ms, 5,000 puts in one command 28 ms (36 on 0.6.1), reopen of 8,503
claims 26 ms (50), open empty 16 ms (21), higraph 0.56 ms (1.04), pinned cut
1 µs. Encryption (`OpenOptions::encryption`) and saved catalogues stay off:
aj 2026-12-24, no encryption until the first release.

Workflows (ADR 0133), 2026-12-23, infinite-db `=0.6.1`, 4-core cloud
container (Linux), release build, one run
(`cargo test --release -p suite-plan --all-features how_long -- --ignored --nocapture`).
Jobs of 100 steps, each waiting on one signal and with one reaction; the
signal is a test one that costs nothing, so real suites add their own reads:

| Operation | Time | Entry |
| --- | --- | --- |
| lay out 100 steps on a new job | 16 ms | |
| open the plan | 2.6 ms | |
| the watcher's pass after a commit, 1 job | 2.6 ms | F-21, R-13 |
| the same, 20 jobs | 76 ms | F-21, R-13 |
| find version 1 of a template edited 200 times | 17 ms | F-23 |

Same container, 2026-12-22, infinite-db `=0.6.1` (reader `=0.2.0`):
pinned(): take a cut under 1 µs (0.98 ms on 0.6.0, F-16); higraph 51 nodes
among 2,600 links 1.04 ms (2.84 ms); commits_after 3 µs; put one node
0.40 ms and 5,000 puts in one command 36 ms. The put rows ran about twice
0.6.0's numbers on this shared container the same day and need a rerun on
a quiet machine (Windows) before reading anything into them.

Same machine, 2026-12-21, 4-core cloud container (Linux), crates.io
`=0.6.0` and reader `=0.2.0` against `=0.5.1` / `=0.1.1` (main at 6d3990a):

| Operation | 0.5.1 | 0.6.0 |
| --- | --- | --- |
| open empty ledger | 3.5 ms | 1.2 ms |
| apply: put one node | 1.66 ms | 0.19 ms |
| apply: link a 3-way hyperedge | 1.75 ms | 0.20 ms |
| apply: expect + put | 1.63 ms | 0.21 ms |
| apply: 5,000 puts in one command | 52.7 ms | 0.8 ms |
| expect + put, 400+ revisions | 2.05 ms | 0.25 ms |
| edges_at, hub of 300 | 0.28 ms | 0.30 ms |
| edges_at, 1 of 4 kinds on 2,300 edges (first read) | 2.8 ms | 1.0 ms |
| list 300 | 0.39 ms | 0.22 ms |
| list 1 of about 8,000 claims | 1.63 ms | 1 µs |
| pinned list 1 of about 8,000 | 1.72 ms | 7 µs |
| pinned(): take a cut | < 1 µs | 0.98 ms (F-16) |
| higraph, 51 nodes among 2,600 links | 3.5 ms | 2.8 ms |
| commits_after (change feed poll) | | 2 µs |
| reopen with 8,503 claims | 47 ms | 28 ms |

Commits are 8 to 9 times faster (F-11); small-space reads cost the scope
(F-13). The one step back is the seal (F-16).

`cargo run -p ses-graph --release --example ledger_bench`, Windows (aj's
machine), 2026-12-21, infinite-db 0.6.0, against the 2026-12-19 run on 0.5.1:

| Operation | 0.5.1 | 0.6.0 |
| --- | --- | --- |
| open empty ledger | 54 ms | 135 ms |
| apply: put one node | 34 ms | 0.91 ms |
| apply: link a 3-way hyperedge | 42 ms | 0.91 ms |
| apply: expect + put | 34 ms | 0.89 ms |
| apply: 5,000 puts in one command | 428 ms | 68 ms |
| commit (average) | 37 ms | 0.95 ms |
| edges_at, 1 of 4 kinds (first / warm) | | 1.5 / 0.40 ms |
| list 1 of about 8,000 claims | | 1 µs |
| pinned(): take a cut | | 8.5 ms (F-16) |
| higraph, 51 nodes among 2,600 links | | 18.2 ms (mostly its seal) |
| commits_after (change feed poll) | | 8 µs |
| reopen with 8,503 claims | 170 ms | 162 ms |

A save on Windows went from 34 ms to under 1 ms. F-16 is the Windows cost
now: every pinned page and higraph read pays an 8.5 ms checkpoint. Opening
an empty ledger got slower (54 to 135 ms; new files and index threads at
create), which only matters for the first start.

Same machine, 2026-12-19, 4-core cloud container (Linux), crates.io
`=0.5.1` and reader `=0.1.1`, compared with the commit before the bump
(a2203ce, 0.5.0):

| Operation | 0.5.0 | 0.5.1 |
| --- | --- | --- |
| open empty ledger | 6.9 ms | 3.9 ms |
| apply: put one node | 0.80 ms | 2.04 ms |
| apply: link a 3-way hyperedge | 1.19 ms (with seal) | 1.93 ms |
| apply: expect + put | 0.83 ms | 1.97 ms |
| get | 4 µs | < 1 µs |
| edges_at, 1 edge | 7 µs | 2 µs |
| edges_at, hub with 300 edges | 1.58 ms | 0.43 ms |
| list 300 | 1.10 ms | 0.62 ms |
| apply: 5,000 puts in one command | 78 ms | 79 ms |
| commit (average of 902) | 0.92 ms | 2.05 ms |
| reopen with 5,902 claims | 52 ms | 34 ms |

Reads got 1.5 to 3.7 times faster; a commit got 2.2 times slower (F-11).

Step 2 (2026-12-19, same container): SES's `version` and Put checks no longer
read a node's history. `version` on a node with 500 revisions went from
76 µs to under 1 µs. New bench rows: `expect + put` on 400+ revisions
2.8 ms (engine side, F-13 note), `edges_at` for one of four kinds on a hub
of 2,300 edges 2.9 ms (F-12), `list` of one record in about 8,000 claims
1.9 ms (F-13).

`cargo run -p ses-graph --release --example ledger_bench`, Windows,
2026-12-19, infinite-db 0.5.1:

| Operation | Time |
| --- | --- |
| open empty ledger | 54 ms |
| apply: put one node | 34 ms |
| apply: link a 3-way hyperedge | 42 ms |
| apply: expect + put | 34 ms |
| get | 1 µs |
| edges_at, 1 edge | 4 µs |
| edges_at, hub with 300 edges | 0.80 ms |
| list 300 | 0.75 ms |
| find_tag | < 1 µs |
| apply: 5,000 puts in one command | 428 ms |
| commit (average of 902) | 37 ms |
| seal (average of 0) | 0 |
| reopen with 5,902 claims | 170 ms |

Earlier numbers, 4-core cloud container, 2026-12-04, infinite-db 0.5.0:
open 6.5 ms, apply 0.96 ms, commit 0.93 ms, 5,000 puts 42 ms, reopen
32 ms. Those runs sealed after links; this run does not. Almost all of an
`apply` is still the commit's fsyncs.

Code library higraph (2026-12-05, `cargo test --release -p ses-codes`,
same container): the shipped library is 4,973 claims (about 2,000 records
and 3,000 relationships).

| Operation | Time |
| --- | --- |
| `CodeHigraph::read` (seal, load, re-orient, `Higraph::read`, enclosure per bundle and edition) | 27-34 ms |
| `master::load_catalog` (whole library back as a catalog, via `list` + `edges_at`) | 15 ms |
| import of the whole release into an empty ledger | one command |

### R-14 A higraph cannot be read on a branch (P3)

Evidence (0.7.0 trial): `get`, `list`, `edges_at`, `find_tag` and `history`
all go through a `ReadView`, so they answer on a branch as they are
(test `ses_reads_answer_on_a_branch_and_leave_main_alone`).
`Graph::higraph` goes through the reader's `EndScopeSource`, whose `cut` is a
`SealedCut`, and `Admitted` holds one too. A branch view is neither.

Proposal: let the reader's sources load at a `ReadView`.

SES works better because: a branch could be handed out as a whole `Graph`.
Today only the code library reads a higraph, so nothing waits on this.
