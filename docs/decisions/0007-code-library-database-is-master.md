# 0007 The database is the master copy of the code library

Status: Accepted 2026-12-05 (aj: "put it into the db and then build the
higraph from that; once the higraph is built, build the verify screen")
Context: ADR 0006 loaded ten editions from `.code` text files, re-seeded
into the graph whenever the files changed. The text was the master and the
graph a copy, so documents could not be generated from the graph with
confidence, edits had nowhere to go but the text, and every install gave
the same provision a different random id (no stable reference for sync,
shipping a prebuilt library, or a calc citing a clause by id).

Decision: the ledger holds the master copy; text is an import and an
export format; structure is read from the ledger as a higraph.

* **Content-addressed ids.** A library record's id is FNV-1a-128 of its key
  (`p:ASCE 7-22/7.3`), a library relationship's id the hash of its kind,
  ends and identity attributes (`ses_codes::ids`). Written with the new
  `Op::LinkAs` (link with a caller-chosen id; re-attribute in place).
  Records found at old random ids are moved on the next start.
* **Lossless records.** Editions carry key, units, scope and order;
  provisions their written number and order; symbols their variable name;
  bundles their order and `code.adopts` its position. Everything else is
  an edge. `master::load_catalog` rebuilds the full catalog from records
  and edges; a test proves export(import(release)) = export(release).
* **Imports, not re-seeding.** The release built into the binary is
  imported once per release (stamp). An import writes only what differs.
  The starter library only fills gaps. An edit is the same path: load,
  change, import; the ledger keeps every earlier revision.
* **Higraph from the ledger.** `Graph::higraph(spec)` (new port, `ses_ports::lens`)
  is done in `ses-graph` by infinite-db-reader 0.1's `Higraph` at a sealed
  cut. The code spec: `code.contains` and `code.interior` nest,
  `code.adopts` (region ADOPTED) and `code.scope` (region NOTATION) are
  membership, and uses/supersedes/withdraws/denotes are links.
  `CodeHigraph` adds printed order and labels from the records.
* **Documents are generated from the ledger.** `verify.md` and the
  calculator citation check now read the library back from a ledger, not
  from the text.

Consequences:
* Every install, and a shipped sealed library later, names provisions the
  same way, so `calc.cites` edges and sync can use ids directly.
* The verify screen (next step) walks `CodeHigraph` and records a check as
  a write to the ledger; it does not need the text files.
* Hand comments in `.code` files are not stored; the export is canonical.
  Until the library editor exists, corrections still go in through the
  `.code` import files, and the next start imports them.
* The lens re-orients SES relationships before the reader sees them and
  loads every relationship claim to find the library's; logged as R-7 to
  R-10 in `docs/infinite-db/feedback.md`. Read cost today: about 30 ms for
  the 4,973-claim library (release build).
* Verify screen (step 3, same day): `ses_codes::{browse, checks}`, the
  analysis suite's `/codes` routes and `/analysis/codes` in the desktop.
  Checks are records in space 23 joined to the item and the person by a
  `code.checks` hyperedge; checked items are kept on a release import.
* Not done: shipping a prebuilt sealed library file with a user overlay
  (needs layered ledgers in infinite-db), the commentary region, editing
  equations and adding provisions from the screen.
