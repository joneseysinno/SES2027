# 0050 — The drafting window shows the structure as nodes, and a right click shows a node's relationships

**Status:** Proposed 2026-12-14

aj asked to see "the nodes of the structural building with translucent
boundaries" in the drafting window, and, because SES is graph based, to
"right click on a node and see its relationships: analysis sheet, material,
etc."

## Decision

**Nodes view (key N, or the Nodes button).** The window already draws the
place tree (system > assembly > element > part) with semantic zoom. In the
nodes view:

* Every system and assembly is drawn as **glass**: its own field (the wall
  slab, the roof prism) grown a little, shaded mostly at the rim, so a face
  seen edge-on glows and a face seen flat is nearly clear. A node with no
  field of its own (an element grouping its copies, the building) gets a
  rounded box around everything under it. The building's shell is faintest,
  an element's box is a hint, assemblies carry the picture.
* Elements' parts (joists, trusses, studs, posts) stay solid inside the
  glass.
* Each boundary gets a **dot** at its heart and its **name** beside it
  (nearest first, at most 60, overlapping names dropped), a thin thread to
  the dot of what it sits in, and a **wire** for each relationship the
  scene carries (`bears on`, `attached to`, `supports`, `abuts`).

The boundary is the same signed distance field the parts are drawn from
(ADR 0026), so no mesh is made. It is drawn in its own pass after the
opaque parts and the grid: alpha-blended, depth tested, depth never
written. The ray marches on the distance's size, so with the camera inside
a boundary (inside the building's shell) it finds the far side instead of
filling the screen.

**Right click.** A right press that is released within 4 px is a click,
not a pan (a right drag still pans). It picks the solid part under it, or
in the nodes view the innermost boundary the ray passes through, and hands
the host the node's **chain** (the node, then each node it sits in), each
with the graph node it stands for and what the drawing knows about it
(facts: kind, size, length, material, copies, spacing).

The card asks the graph `GET /api/graph/projects/{id}/around/{node}`: the
node, what it sits in and holds, and every link to it from every suite,
read from the node's side with the declared word, never a made-up inverse:
"This bears on Foundation", "Main roof bears on this", "Wood beam B1
checks this". Rows group by the other node's suite (Relationships,
Analysis sheets, Tasks). A related node that is in the window is a click
away (the window flies to it and picks it); a node with its own screen
opens there. A copy of a repeated element is not its own graph node: the
card says so and shows its element's relationships.

## What changed to make that possible

* `ses_view::Scene` carries `about` (scene key to graph node and facts)
  and `links` (relationships by key). `from_building` fills them; the
  draft server maps a part's mark to its thing and a tree node's id to its
  node.
* `ses_ports::describe`: `NodeInfo.facts` (what a suite says a node is) and
  `NodeInfo.open` (where its screen is), and `Around` / `Near` /
  `NearLink`. `ses_graphview::around` builds it from the same suite parts
  the node editor scene uses, so a person sees only what each suite lets
  them see.
* The system store's things report their properties as facts (kind, the
  role a type gave them, their props, less order and stored link numbers).
* The calc store now reports `check.of` links (a check to the thing it
  checks, "Checks") and says each calc opens at
  `/projects/{p}/engineering/runs/{id}`. The node editor draws these links
  too.

## Not yet

* Framing-tree elements (joist bays, headers, rims) are tree nodes, not
  things, so no suite describes them and the graph has no relationships
  for them yet. Their card shows what the drawing knows. They join the
  system core in a later step (system-core plan).
* Material is a property today, read as a fact. A material as its own node
  (a "made of" relationship to a library material with grade and
  properties) would make it a link like the others.
* Check slots (a type says a thing needs a check that has not been run)
  are not listed yet; only checks that exist are.
* The card does not edit; draw links in the node editor.
