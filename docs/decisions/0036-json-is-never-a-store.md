# 0036 JSON is never a store

Status: Accepted 2026-12-09 (aj). All six steps and the migration engine done 2026-12-09. JSON is no longer a store anywhere in SES.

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
   claim of `data/ledger`, oldest revision first, into `data/ledger.next`,
   converting each JSON revision of a moved space. Each converter proves
   it lost nothing: the new record, turned back into the old shape, must
   serialize to the same JSON as the stored one. `verify` then compares the
   two ledgers: same live nodes, same version per node, same
   relationships, no JSON left in moved spaces, every other payload
   byte-for-byte equal. Only then are the folders swapped; the old ledger
   stays as `data/ledger.json-era-<time>`. The old JSON shapes live only in
   each suite's `legacy` module, for the migrate command. (The plan said
   "snapshot every API read"; the per-revision round trip plus `verify` is
   stronger and needs no running server.)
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

Migration engine and step 3a:

* `ses_ports::migrate::Converter` (per space; `check` does the round trip)
  and `ses_graph::migrate::{copy_convert, verify, json_left}`.
  References a record held as fields come back as relationships with a
  content-address id (`link_id`), so replaying several revisions never
  duplicates them.
* `ses-server migrate [--dry-run]`. The server refuses to start while a
  moved space still holds JSON, and says to run it.
* People and sessions are CBOR records (`PersonRecord` tags: email,
  active). A session's person is the `session.of` edge; revoking a
  person's sessions follows that edge instead of scanning every session.
* Dry run on a copy of aj's ledger (2026-12-09): 15,645 relationship
  revisions and ~10,000 node revisions replayed, verified equal; the
  migrated copy serves `/api/people` and `/api/project/projects`, and the
  unmigrated copy is refused with the message above.

Step 3b (project suite):

* Clients, projects, tasks, time entries, activity and timers are CBOR
  bodies with tags (`suites/project/src/server/store.rs`). The service
  works with views that carry references; those references are read from
  edges: `project.client`, `project.task`, `time.logs`, `time.timer`,
  `activity.on` (already there) and new `project.created_by`,
  `time.drawn`, `time.approved_by`, `activity.by`. A time entry's and a
  timer's project is the task's project, not a copy.
* Duplicate contacts are found by name-key and email tags, a project code
  by its tag, a person's timer by the `time.timer` edge at the person.
* Check on a copy of aj's ledger: every client, project, task, time,
  activity and timer revision converted (the round trip held for all),
  60 relationships made from old fields, and 32 API reads (people,
  clients, projects with members/tasks/activity/time, my time, approvals,
  timer, invoices) answered identically by the old server on the old
  ledger and the new server on the migrated one.

Step 4 (invoice and plan suites):

* Rates, the rate schedule, invoices, lines and payments are CBOR bodies
  (`suites/invoice/src/server/store.rs`). Existing edges carry a rate's
  project (`invoice.rate`), an invoice's project (`invoice.bills`) and a
  line's time entry (`invoice.draws`); new edges carry who set a rate
  (`invoice.set_by`), who last changed the schedule (`invoice.updated_by`),
  who drew up an invoice (`invoice.created_by`) and who recorded a payment
  (`invoice.recorded_by`). Reversing a payment unlinks all of its edges.
* Templates are CBOR with a starter tag (seeding finds starters with
  `find_tag`) and `plan.template_by` for the author.
* A plan is no longer one document. The plan node keeps the templates
  applied, start and phases; each card is its own node in space 42
  `plan_item`, with id = content address of (plan, task), tied by the
  hyperedge `plan.item` (item, plan, task). What a card waits for is
  `plan.depends` (item, on) with attribute `n` keeping the order people
  listed them in. Saving a plan writes the plan body and only the cards
  and dependencies that changed. A plan is found from its project by
  `plan.of`, not by a JSON field index.
* The migration engine learned split-out nodes (`Converted::nodes`) and
  keeps derived links as a set per record, so a later revision that drops
  a dependency or a card removes it.
* Check on a copy of aj's ledger: 6 template and 15 plan revisions
  converted, 52 cards split out, 178 relationships made from old fields,
  verify clean; 51 API reads (adding invoices, rates, the rate schedule,
  templates, starters and each project's plan) answered identically by
  the old and new servers. The guardrail list is down to 13 files and 90
  calls.

Step 5 (calcs, criteria, surfaces):

* **Two encodings.** Small, stable records use numbered fields. Large
  domain shapes that keep changing (calc inputs and results, the criteria
  sheet, surface loads) are *keyed CBOR* (`ses_ports::cbor::Keyed`): binary
  values with a key table per record, so each key name is written once
  and map keys are numbers into that table. Serde defaults still read older
  copies. We did not number these fields from each method's schema: that
  would tie stored data to a field order people reorder freely.
* **Calc results stay stored** (aj chose this 2026-12-09, replacing
  "recompute on read"). Recomputing can't reproduce an older major version
  of a method (upgrade review compares before and after), and a criteria
  revision reads today's surfaces, so it can't be replayed exactly. An
  issued calc is evidence.
* A calc body holds method, version, title, input, result, checks,
  warnings, fingerprint, and per port only its name, the revision shown,
  and whether it was bound. The source and its version are the `calc.input`
  edge. A port whose source node was deleted reads as stale. The author is
  `calc.author`. A snapshot (history) keeps what that save read as
  `calc.was_input` edges. These are not walked as live dependencies.
* A criteria node is `{revision, updated_at, sheet: Keyed}`, and the author
  is `criteria.author`. A surface is a numbered body with keyed kind,
  occupancy and loads.
* Check on a copy of aj's ledger: every calc, snapshot, criteria and
  surface revision converted, and verify came back clean. 87 API reads
  answered identically by the old and new servers. The new reads were
  criteria with history, criteria values, calc nodes with history, links
  and upgrade previews. The guardrail list now holds only drafting and
  ses-graph's own tests.

Step 6 (drafting, then the door closes):

* Every drafting record (assembly, library entry, tree, tree node, value,
  region, detail, view, design, design part, group) goes through one
  generic `draft::store`: a `Stored` trait names its space and its
  reference fields (`Ref`). On write the reference fields are taken out of
  the body and become edges; on read they are filled back from the edges.
  The body is keyed CBOR. New edges: `draft.created_by`,
  `draft.updated_by`, `draft.in_tree` (regions, details and views belong
  to their tree by a link, not a field).
* Retired spaces 30 and 31 (old drawings) are re-encoded as keyed CBOR
  as they are, so nothing is dropped and no JSON is left.
* `Op::put_json`, `Graph::find`, `get_json`, `get_json_versioned`,
  `list_json`, ses-graph's JSON field index and the allow-list are deleted.
  The guardrail test now fails on any of those names, and on any
  `serde_json` use inside the graph port, ses-graph or its catalog.
* `ses-server migrate` ends by scanning every space and reports
  "JSON left in the new database: none" (or the spaces that still hold it).
* Lists under an owner come back in node-id order, as the old JSON scan
  did, so ties in later sorts (two designs both named "New design") keep
  their order.
* Check on a copy of aj's whole ledger: verify clean, 237 links made from
  record fields, 52 plan cards split out, JSON left: none, ledger 14 MB
  to 11 MB. 116 API reads answered identically by the old and new servers,
  across every suite (the drafting reads added: library, starters, tree,
  building, scene, assemblies with relations, scene and view, designs).
  The only differences are `/api/me/prefs` (new in step 1) and the
  `millis` timing field in assembly relations, which is measured on read.

