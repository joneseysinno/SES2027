# 0001 One save path; rules stay local

Status: Accepted 2026-12-01

## Context

Design criteria never auto-saved. The auto-save effect in
`suites/analysis-ui/src/criteria_save.rs` read a signal it also wrote, so in
Dioxus 0.7 it re-ran itself forever and the 400 ms debounce never fired.
Looking further found each suite saving its own way:

* Criteria: per-page copies, a 409 that stayed stuck forever, saves lost when
  you left the page, history that looped forever once two revisions existed.
* Calculators: saved only on focus-out; last write wins.
* Plan task editor: a second quick edit was dropped while the first was in
  flight (`Action::run` returns early when busy).
* Drafting: revisioned commands, the closest to right.

Suites are about to be linked to each other (criteria feeding calculators,
calculators feeding each other), which needs one consistent idea of "the
current version" and "saved".

## Decision

Share the plumbing, keep the rules local.

* **Client:** every screen loads and saves through `ses_ui::Doc` from a
  `DocStore` provided above the router. One copy per key, one save loop per
  document, three-way merge on 409, one status chip.
  Buttons and commands use `Action::run`; edits sent as you type use
  `Action::queue`.
* **Server:** each suite keeps its own rules: who may edit, what is valid
  (incomplete input is accepted), the revision check under
  `graph.command()`, and how history is kept (one history row per editing
  session, not per auto-save).
* **Graph:** `GraphExt::follow` never returns the node it started from.

See [architecture/saving.md](../architecture/saving.md).

## Consequences

* A new screen gets auto-save, conflict handling and status for free by
  writing a `DocSpec`.
* Two screens showing the same thing can no longer disagree.
* Every save endpoint must accept a revision and answer 409 when it is stale.
* Left to do: server push for other people's edits, flush on window close,
  version stamps in the graph itself so suites do not each write the check.
