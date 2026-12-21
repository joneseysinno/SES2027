# The graph and linking suites

All SES data is one graph: nodes joined by named edges with roles, stored
as claims in one infinite-db ledger ([storage.md](storage.md)).
Everything links to everything, but suites stay separate crates. This page
is how to link them without tangling them.

Code: `crates/ses-ports/src/graph.rs` (the trait every suite uses),
`crates/ses-ports/src/node.rs` (space ids), `crates/ses-graph` (the only
crate that touches storage; how it maps onto the ledger is in
[storage.md](storage.md)).

## Pieces

* **Space**: a kind of node with a fixed id, e.g. `spaces::PROJECT` (4),
  `spaces::ANALYSIS_CRITERIA` (13). Ids live in `ses-ports/src/node.rs`,
  1 to 999 (1000 and up belong to the graph itself). Pick the next free one
  and re-read the file first: several pieces of work add spaces.
* **Node** (`NodeRef { space, id }`, id is a random u128 and also the
  ledger's claim id; text form `4.<32 hex digits>`): one record. New
  records use the compact codec: `Op::put_cbor` / `graph.get_cbor::<T>`
  (`ses_ports::cbor`, minicbor numbered fields behind marker byte 0xC5 and
  a version byte), or keyed CBOR (`ses_ports::cbor::Keyed`) for large shapes
  that keep changing. There is no JSON door any more (ADR 0036); the test
  `crates/ses-ports/tests/no_new_json_store.rs` keeps it shut. JSON may be
  produced *from* the graph (API answers, exports), never stored in it.
  References go on edges,
  not in the payload. A new record implements `ses_ports::Record`
  (CBOR body + `tags()`), is written with `Op::put_record` and found with
  `graph.find_tag(space, Tag::text(KEY, ..))`.
  `graph.history(&node)` returns every payload since the last delete.
  `graph.history_claims(&node)` also names the engine session and revision
  of each copy, so a restore can read surfaces and blocks as of that commit
  (`as_of`; [ADR 0121](../decisions/0121-as-of-when-the-commit-log-lost-a-record.md)
  when the commit log has lost the record).
* **Edge**: a named relationship with *roles*, e.g. kind
  `criteria.supersedes` with roles `newer` and `older`. An edge may join more
  than two nodes. `graph.edges_at(&node, Some(kind))` lists edges touching a
  node.
* **Op list**: `graph.apply(vec![...])` runs puts, deletes, links and unlinks
  as one command: all or nothing.
* **Version**: `graph.version(&node)` counts the node's `Put`s since it was
  last deleted (0 = absent), read from the ledger's revisions.
  `Op::Expect { node, version }` in an op list makes the whole command fail
  with `GraphError::Stale` (HTTP 409) if the node moved. This is the shared
  revision check; see [saving.md](saving.md).

## Rules

1. **Only `ses-graph` talks to storage.** Suites use the `Graph` trait from
   `ses-ports`.
2. **A suite never imports another suite.** To use another suite's data, go
   through a port trait in `ses-ports` (`ProjectLookup`, `PersonDirectory`,
   `BillableTime`, `ActivityLog`, `ProjectWork`) or follow an edge to a node
   kind the other suite publishes.
3. **Edge kinds are namespaced by the suite that owns them**
   (`criteria.supersedes`, `analysis.run`). The owner decides what the edge
   means; other suites may read it.
4. **Read-check-write under the lock.** Validation that depends on what is
   stored (uniqueness, totals) goes between `let _lock = graph.command();`
   and `graph.apply(...)`. A plain "has it changed since the client loaded
   it" check needs no lock: put an `Op::Expect` in the op list.
5. **Directed walks pick the role explicitly.** `graph.follow(node, kind,
   role)` returns the node in `role` on the first matching edge, and never
   `node` itself. On a chain (newer to older), filter for the edge where your
   node is the *other* end. The criteria history once looped forever because
   it followed the edge that pointed back at the starting node. Keep a
   `seen` set on any walk.

## Linking calculations

Calculations follow these rules through `ses-calc-store`; you rarely write
the edges by hand. Details in [calculations.md](calculations.md).

* **What a calc read is an edge.** `calc.input` (roles `consumer`,
  `source`; attrs `port`, `source_version`) points from the calc node to the
  exact node it read, e.g. the criteria revision. Runs saved before this
  have the older `analysis.used` edge; both are read.
* **Only real reads draw edges.** A method declares its ports; one that does
  not read criteria (a crane pad) is not linked to them and never goes stale
  over them.
* **Treat a linked node as frozen.** Once anything points at a node as "the
  version I used", it must not be edited in place
  (`ses_calc_store::used_as_input`). Make a new revision instead (see the
  session rule in [saving.md](saving.md)).
* **Stale is a flag, not a recompute.** When the source moves on, the calc
  shows `stale`; the stored result stays the evidence until someone saves it
  again. `GET /api/calc/sources/{id}/dependents` walks everything downstream.
* **Read the source through the same `Doc` key** on the client
  (`use_criteria_doc(project)`), so an edit upstream shows downstream at once.
* **Never copy upstream values into a record as truth.** Keep a snapshot for
  the report if needed, but the edge is the link.

## Outside documents

A file the office did not draw (a manufacturer PDF, a soils report) is one
library document. Projects file it; they do not each store the bytes.
Catalog rows on that document are what an element is sized from. The
original opens only when someone asks. See [files.md](files.md).
