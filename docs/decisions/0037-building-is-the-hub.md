# 0037 The building is the hub: every suite links to it, templates carry their checks

Status: Proposed 2026-12-10 (waiting for aj's OK; plan in
[docs/plans/link-building-drafting-analysis.md](../plans/link-building-drafting-analysis.md))

Context: aj wants every department linked where it needs to be: a beam
someone works on should be linked to its drafting, its calc, its time. The
first three to join are the node editor, drafting and analysis, built on
templates for a building's main systems and elements. Today the building
has one vocabulary (ADR 0034) but no stable identity: every criteria save
deletes and re-allocates the system nodes, so nothing can hold a link to
"wall W3". The building crosses `BuildingSource` as one JSON value. No calc
is linked to the thing it checks, and templates do not say how an element
is checked.

Decision (proposed):
- **The building is the hub; links point inward.** Every suite links its
  own nodes to building things (systems, elements). The building never
  links to a suite. "Everything about this beam" is `edges_at(beam)`.
- **One owner with stable ids**: a shared store crate
  `ses-building-store` (like `ses-calc-store`) owns systems (space 24),
  their relationships and framing systems (space 28). Saves diff and
  upsert; a thing keeps its `NodeRef` for life. Criteria links to the
  building instead of containing it. `BuildingSource` becomes typed.
- **A template has four faces**: shape (the relational subtree), build-up
  (layers, dead load), roles (one node per slot such as `$header`, with
  `role.checked_by` naming the method and where each input comes from)
  and details. Applying it writes `template.applied` (with version) and
  `element.plays` (element to role).
- **A check is a calc node plus `check.of`** (calc to thing). Inputs come
  through ports: geometry from the solved tree (recorded against the
  element node's version), loads (`CaseLoads`) from the check of what it
  carries, and project values by `calc.link`. One check per record, so a
  stud pattern is one check. A diaphragm's `check.of` is a hyperedge: the
  roof and every shear wall line it rests on.
- **The load path is the evaluation order**: checks run in waves down
  `part.on`, each wave in parallel; loops are flagged.
- **Kind, role and material are separate**: a CFS stud is `Thing::Stud`
  with material CFS; a spread footing is `Thing::Footing` with form
  spread; a retaining wall in a basement is the footing's `StemWall`
  checked by `retaining_wall`.
- **Other suites join by declaring link kinds** (`ses_ports::LinkKind`
  through `SuiteMeta`) and writing edges to things; a shared `Linked`
  panel shows them. The selected thing is shared across desktop windows.

Consequences: drafting and analysis stop passing the building as a
document; a change to one wall moves only that wall's version, so only its
checks go stale. Templates become the office's checked standard, linked
rather than copied. New suites (timer, invoicing, RFIs) need no change to
drafting or analysis. Cost: a migration of stored criteria parts
(copy-and-convert, ADR 0036 style), and one new space (`template_role`).
