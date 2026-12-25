# Storage: SES on the infinite-db ledger

The ledger is the only store of records. The bytes of outside files are in
`<SES_DATA_DIR>/files`, named by hash ([files.md](files.md),
[ADR 0198](../decisions/0198-file-bytes-live-beside-the-ledger.md)). JSON is a generated view (API bodies,
exports), never stored ([ADR 0036](../decisions/0036-json-is-never-a-store.md)).
The desktop keeps one value outside it, the server URL, in
`%APPDATA%\SES\server.url`.

Everything SES stores is a claim in one infinite-db 0.7.0 ledger (reader 0.3.0) at
`<SES_DATA_DIR>/ledger`. Only `crates/ses-graph` calls infinite-db; suites
use the `Graph` trait ([graph.md](graph.md)). Why: [ADR 0004](../decisions/0004-all-data-through-infinite-db.md).

The files can be encrypted: [encryption.md](encryption.md).

## What a claim is

A claim is one asserted fact. It never changes; a change is a new revision
of the same id, and a delete is a tombstone revision.

| Field | SES use |
| --- | --- |
| id (`NodeId`, u128) | `NodeRef.id`, or `EdgeId` for a relationship |
| revision (HLC stamp) | assigned by the engine at assert |
| scope (`SpaceId`) | the SES space (1 to 999); relationships use 1000 |
| kind | `ses.<space name>`, or `ses.link.<edge kind>` |
| endpoints (role, node, polarity, tags) | a relationship's ends; first is the tail, the rest are heads; tag 1 holds the end node's space |
| tags (u32 → u64) | a record's findable values (`Record::tags`): keys from 16 up, numbered per space; text as a stable 64-bit hash |
| payload (bytes) | the suite's record as numbered-field CBOR (older suites still JSON until ADR 0036 finishes); edge attributes in a small length-prefixed codec |
| provenance | Phase 2: which inputs (id + revision) a calc result came from |

## How `Graph` maps onto the ledger

| Graph call | What happens |
| --- | --- |
| `alloc_node` | random u128 not seen in the ledger |
| `get` | `fetch_latest(id)`, unless it is a tombstone or in another scope |
| `version` | `revision_count(id, since_tombstone: true)` |
| `list(space)` | `live_ids(space)`, then `fetch_latest` each |
| `find_tag(space, tag)` | `find_by_tag` on the claims' own tags (no payload read) |
| `edges_at(node)` | `incident(node)`, then `fetch_latest` each edge claim |
| `edge(id)` | `fetch_latest(id)` |
| `history` | engine `history(id)` |
| `pinned()` | `seal` once; a read-only `Graph` whose every read uses `ReadView::Sealed(&cut)` (`src/pinned.rs`) |
| `as_of(copy)` | `cut_for_revision` of that history copy, then the same pinned graph at that cut. If `commits.bin` has lost the record, a ceiling just before the node's next copy, or a same-session stamp chain for the last copy ([ADR 0122](../decisions/0122-as-of-when-the-commit-log-lost-a-record.md)) |
| `get_many` | `fetch_latest` per node, one call |
| `apply(ops)` | check all, build all claims, assert on the open session, one commit |

Open opens the ledger and one write session. It does not bootstrap every
payload to rebuild a catalog.

## Guarantees and how they are tested

`crates/ses-graph/src/tests.rs`, section "infinite-db conformance":

* a crash between assert and commit leaves nothing (`a_crash_before_commit_leaves_nothing_behind`);
* every node, version, delete and relationship survives reopen;
* relationships are readable right after every apply (150 rounds of link and unlink);
* steps inside one command see each other (put then delete, update then unlink);
* an id belongs to one space for life;
* `find_tag` follows updates and deletes;
* session logs are retired as commits pile up;
* 10,000 nodes list and reopen.

## Speed

Run `cargo run -p ses-graph --release --example ledger_bench` after any
infinite-db or reader bump and update the table in
[../infinite-db/feedback.md](../infinite-db/feedback.md#measurements).

## Rules

1. Only `ses-graph` imports `infinite_db`. Readers (`infinite-db-reader`)
   are added behind ports in `ses-ports`, the same way.
2. Pin infinite-db with `=`. A bump is its own change with the bench rerun
   and the feedback log updated.
3. Never compact SES scopes to latest-only. History is the audit trail.
4. Do not reuse an id across spaces; `apply` refuses it.

## Moving JSON records to CBOR (ADR 0036)

A suite that moves a space off JSON adds a `legacy` module with the old
JSON shape and a `ses_ports::migrate::Converter` for the space, listed in
`ses_server::converters()`. From then on the server refuses to start on a
database that still holds JSON in that space; `ses-server migrate` (with
the server stopped) replays the ledger into a fresh one, converting, and
keeps the old one as `ledger.json-era-<time>`. `--dry-run` checks
everything and changes nothing. See `crates/ses-graph/src/migrate.rs`.

A converter answers, per old revision, the new body and tags, the
relationships the old fields implied (`links`) and any nodes split out of
the record (`nodes`, e.g. a plan's cards). Both get content-addressed ids
(`link_id`, `content_id`), so replaying several revisions of one record
keeps what is unchanged, removes what a later revision dropped, and never
makes duplicates. Edge attributes are part of a link's content address.

Two body encodings (both behind the same CBOR envelope):

* numbered fields (`#[n(0)]`), for small stable records (people, projects,
  invoices, plan cards, prefs);
* keyed CBOR (`ses_ports::cbor::Keyed<T>` as a field), for big serde shapes
  owned by `ses-criteria`, `ses-calc` and calculators that keep growing:
  the record carries its key names once, values refer to them by number,
  and serde defaults read older copies.

## Changing old records and keeping their time

`migrate` gives every record the time of the move. `ses_graph::rewrite` does
not: it carries every claim over with its own revision, then records each past
save again, so `history` and `as_of` answer as before. It compares the new
ledger with the old, claim by claim and save by save, before it takes the old
one's place. `ses-server files move` uses it.
