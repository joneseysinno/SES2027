# 0036 JSON is never a store

Status: Accepted 2026-12-09 (aj). Steps 1 and 2 of 6 done 2026-12-09.

Context: aj asked where SES still persists JSON. The JSON *database* went
with ADR 0004 (ruvector + redb replaced by the infinite-db 0.5 ledger), but
the JSON *format* stayed inside it. Phase 1 of ADR 0004 kept every suite's
payload unchanged, and `Op::put_json` / `get_json` / `list_json` stayed in
the graph port as a convenience that later features copied. Measured on
aj's ledger on 2026-12-09: about 60% of payload bytes are JSON text (calc
runs are most of it), in 22 server files with 66 write calls. Fields such
as `author`, `project`, `tree` and `bindings.*.source` are references held
inside that JSON instead of links, and `find` builds its index by parsing
the JSON (`crates/ses-graph/src/catalog.rs`). The desktop also kept
`%APPDATA%\SES\settings.json`. Old stores no code opens were still around:
`data/graph.redb`, the infinite-db 0.4 folders in `data/`, and
`data.broken/` committed to git.

Decision: infinite-db is the only store, and nothing in it is JSON. JSON
exists only as a generated view: API bodies on the wire, exports, golden
test files.

1. **A record is links + tags + a CBOR body.** A field that names another
   node is an edge endpoint (a relation record such as a time entry or an
   invoice line is a hyperedge). A value we find or sort by is a claim tag.
   The rest is numbered-field CBOR (`ses_ports::cbor`), no field names.
2. **Calc results are recomputed on read**, not stored: a result is a pure
   function of input, linked values and method version (goldens prove it).
   A run keeps its fingerprint and pass/governing tags. An issued calc
   keeps a frozen result snapshot. Inputs are CBOR keyed by the method's
   numbered schema paths; linked values stay `calc.link` edges.
3. **Six steps**, each green on its own: (1) guardrail, settings, dead
   data; (2) a `Record` port and `find` by tags; (3) auth + project;
   (4) invoice + plan; (5) analysis + calc runs; (6) drafting, then
   `put_json` / `get_json` / `list_json` are deleted from the port.
4. **Migration is copy-and-convert.** `ses-server migrate` replays every
   node's revisions from `data/ledger` into `data/ledger.next`, converting
   each JSON record; every API read is snapshotted before and compared
   after, with node and link counts per space. Only an exact match swaps
   the folders; the old ledger stays as `data/ledger.json-era`. The old
   JSON readers live only inside the migrate command.
5. **The guardrail**: `crates/ses-ports/tests/no_new_json_store.rs` fails
   when a file not in `crates/ses-ports/json-store-allowlist.txt` calls the
   JSON door, or a listed file calls it more (or fewer, so the list only
   shrinks).

Step 1 (this change):

* Home dashboard prefs moved from `settings.json` to a `person_prefs` node
  (space 41) per person: CBOR body, `prefs.of` edge (`prefs` → `person`),
  `GET/PUT /api/me/prefs?version=N`, change-feed key `me/prefs/<person>`,
  loaded and saved through `ses_ui::Doc`. They now follow the person to any
  machine.
* The server URL is the one value that cannot be in the database (the app
  needs it to reach the database). It is a one-line text file,
  `%APPDATA%\SES\server.url`.
* On first start, an old `settings.json` is converted once: its URL goes to
  `server.url`, the file is renamed `settings.json.old`, and each person's
  hidden dashboards are moved onto their prefs node at their next sign-in.
  The `legacy` reader in `crates/ses-desktop/src/settings.rs` is read-only
  and goes once every machine has converted.
* `data.broken/` removed from git; `scripts/tidy-old-data.ps1` moves
  `graph.redb` and the 0.4 folders into `data/old` (nothing deleted).

Consequences:

* Easier: storage shrinks (aj's TimeRec measured 327 B JSON vs ~98 B CBOR);
  renaming a Rust field never touches stored data; the reader sees who is
  linked to what without SES code in the way; `find` no longer parses
  payloads.
* Harder: each record type needs a numbered CBOR struct and its links
  written out; numbers are forever (add, never reuse).
* Plan and inventory: the Claude doc "Where SES still stores JSON, and how
  to remove it" (2026-12-09).

Step 2 (records and tags in the port):

* `ses_ports::Record` (CBOR body + `tags()`), `Op::put_record`,
  `get_record`, `get_record_versioned`, `list_records`.
* `Op::Put` carries `tags: Vec<Tag>`, written on the claim itself. `Tag`
  keys start at 16 (below is the graph's), are numbered per space and are
  forever. Text is a stable FNV-1a 64-bit hash of the trimmed, lower-cased
  value, so `find_tag` answers candidates (compare the decoded record when
  exactness matters).
* `Graph::find_tag(space, tag)` is answered by a tag index in
  `ses-graph`'s catalog, rebuilt at open from claim tags; it never reads a
  payload. The JSON `find` stays only until its last caller moves.
