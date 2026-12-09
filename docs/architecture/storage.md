# Storage: SES on the infinite-db ledger

The ledger is the only store. JSON is a generated view (API bodies,
exports), never stored ([ADR 0036](../decisions/0036-json-is-never-a-store.md)).
The desktop keeps one value outside it, the server URL, in
`%APPDATA%\SES\server.url`.

Everything SES stores is a claim in one infinite-db 0.5 ledger at
`<SES_DATA_DIR>/ledger`. Only `crates/ses-graph` calls infinite-db; suites
use the `Graph` trait ([graph.md](graph.md)). Why: [ADR 0004](../decisions/0004-all-data-through-infinite-db.md).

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
| `get` | `fetch(id)`, latest revision, unless it is a tombstone or in another scope |
| `version` | count of revisions since the last tombstone |
| `list(space)` | live ids from the catalog, then `fetch` each |
| `find_tag(space, tag)` | catalog tag index, built at open from the claims' own tags (no payload read) |
| `find(space, field, value)` | legacy: catalog field index over JSON payloads (built on first use); goes with ADR 0036 |
| `edges_at(node)` | `incident(node)`, then `fetch` each edge claim |
| `edge(id)` | `fetch(id)`, latest revision |
| `apply(ops)` | check all, build all claims, assert, one commit; seal if links changed; update catalog |

The **catalog** (`src/catalog.rs`) is SES's in-memory view: live ids per
space and per-field indexes. It is rebuilt at open from one `bootstrap`
read of the ledger and kept current by `apply`. It exists because the
engine has no "live ids of a scope" read and the payload is opaque to it;
see feedback F-3, F-6 and R-2 for what would remove it.

## Guarantees and how they are tested

`crates/ses-graph/src/tests.rs`, section "infinite-db conformance":

* a crash between assert and commit leaves nothing (`a_crash_before_commit_leaves_nothing_behind`);
* every node, version, delete and relationship survives reopen;
* relationships are readable right after every apply (150 rounds of link and unlink);
* steps inside one command see each other (put then delete, update then unlink);
* an id belongs to one space for life;
* `find` follows updates and deletes;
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
