# 0102 Systems as bigraphs

Status: Proposed 2026-12-17 (step 3 of the plan "Fix the base before
more library systems"; follows ADR 0083, 0098, 0101).
Context: prototypes were graph nodes, but the parts inside them (a
wall's studs, plates, sheathing) were text rules nobody could open, see
or change in the window, and a detail was found by code comparing port
kinds. The office wants systems built as bigraphs it can see and edit
per project.

## Decision

* **`ses-bigraph`** is a small domain-free crate other suites can use
  (analysis pages will): a place graph (each node's parent), a link graph
  of hyperedges with a kind, an optional payload id (a reified link) and
  an optional outer name (open: bound outside), **pattern nodes** for a
  row of alike members with **split-out members** (`Bigraph::split`), and
  **reaction rules** (`Rule`: a redex of nodes by control and sort joined
  by a link kind, and a reactum node holding a link to each end;
  `matches` takes an `is_a` test for sorts).
* **A prototype is a bigraph** (`ses_system::bigraph::of_proto`): it
  holds its values, ports, patterns (generators), roles, joins and the
  prototypes it holds, those nested with their own insides. Links: a
  port or pattern `is` its kind and a join `takes` a port kind (open
  names `kind:<id>`, the outer interface), a formula `reads` the values
  it names, a holder `sets` values on what it holds.
* **A detail is a reaction rule** (`bigraph::rule_of`): where ports of
  its two joins' kinds meet, it may go. `Protos::connections_for` now
  runs the rules over the two ports' bigraph and gives the same offers
  as before (tested both ways round).
* **Edits through the graph go to the project's own copy**
  (`library::edit`, `POST /projects/{id}/protos/edit`): set, add or
  remove a value; set a pattern's rule, size, at, length, section, runs,
  role or kind; copy or remove a pattern; give a port another kind. An
  inherited value or pattern becomes the copy's own when changed. A
  changed prototype is unchecked until an engineer checks it again.
* **A drawn thing's graph** (`GET .../drawn/things/{t}/graph`) is its
  prototype's with its own values, each pattern's member count, and the
  members split out of it. **Split out** one member of a row with a size
  of its own (`POST .../split`, prop `split.<pattern>.<index>`): it is a
  node of its own in the graph and is drawn at that size; the rest stay
  the pattern. An empty size puts it back.
* **Open graph** in the window (`GraphPanel`, on a drawn thing and on a
  prototype of the project's library): boxes inside boxes for the place
  graph, what each node is joined to under it, the open names it binds,
  values and pattern fields edited in place.

## Consequences

* The `.protos` files stay the seed and share format; the graph is
  where a project's library lives (ADR 0101).
* The 3D nodes view (ADR 0050) does not show a prototype's graph yet;
  the panel is a nested list.
* A split member keeps the pattern's position; giving it a hanger or a
  detail of its own is later work.
