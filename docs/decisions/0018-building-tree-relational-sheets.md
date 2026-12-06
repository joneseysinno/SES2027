# 0018 The building is one relational node tree; sheets are 2D, Rickert style

Status: Accepted 2026-12-06 (round 2). Supersedes 0017.
Context: Round 1 (0017) stored library items with `at`, `z` and rotation,
pieces with `at[3]`, and made a drawing model beside the ADR 0013 parts. aj:
"you still tried to make coordinates instead of graph style and
relational." aj wants the office's sheet style (the Rickert set): no 3D
view, plans, sections and elevations in 2D, trusses and rafters as single
lines; a way to make relationships and build the node tree; a node tree
editor more detailed than the building geometry one, in a separate window.
Design doc: "SES drafting round 2: one relational node tree, Rickert-style
2D sheets" (2026-12-06). Unanswered questions take the recommended answer.

Decision:

* **One tree.** The ADR 0013 parts (foundation, floors, walls, roofs,
  beams, posts) are the top of the tree; `suite_draft::tree` hangs the
  framing under them: rims, joists, beams, headers, blocking, plates,
  studs, trusses, rafters, posts, sheathing, finishes, plies, openings.
  A node holds what it is (kind, mark, spec, b and d as inch formulas,
  params, role structural or architectural) and its parent. It holds no
  x, y, z, `at` or rotation. Only the foundation is fixed in space.
* **Relationships carry position.** Faces (top, bottom, N/E/S/W, inside,
  outside, start, end, axis) on parts and nodes. Kinds: between (with
  past-a/past-b), along (flush or offset), offset from, repeats (from a
  face at a spacing up to a face, first, allowed range), sits on, flush.
  Each has props: locked, source (drafter, template, engineer, PDF, AI),
  touches only. A part is named by its part id (part nodes are re-made on
  each criteria save).
* **Ordered resolver.** `Tree::solve` places parts, then nodes in passes;
  each relationship fixes the run, the across position or the vertical.
  Disagreements, loops and missing relationships become flags on the
  node, not errors. Floor depth comes from the members (joist + sheathing)
  and the building re-solves until stable, so a deeper joist lifts the
  walls and the ridge. Trusses and rafters get a profile from the roof's
  pitch and heel. Patterns skip openings. 3D is in memory only.
* **Templates** (`tree::library`) are subgraphs with stand-ins (`$asm`,
  `$on`, `$eave_a`, ...). Applying one replaces an assembly's children;
  any assembly can be saved back as a company template. Built-ins: TJI
  11-7/8 @16 (with and without a stair), 2x10 @16, scissor and common
  trusses @24, porch rafters 2x8 @24. Template children stay derived until
  split.
* **Sheets** (`tree::sheet`, `tree::svg`): paper inches, 36x24, 1/4" = 1'-0",
  title block on the right. A-4 elevations (datums, stacked dims, pitch
  triangle, hidden foundation), S-1 floor framing plans (dashed joists,
  beam and header callouts, span callout, legend), S-2 roof framing plan
  and typical section. Trusses and rafters are single lines (chords only).
  Every group carries `data-node` so a click names the node.
* **Storage.** Space 32 BUILDING_TREE (one per project, revisioned), 33
  TREE_NODE (one per node), edges `draft.tree_of`, `draft.node_in`,
  `draft.child_of`, and one `draft.rel` hyperedge per relationship whose
  endpoints are the nodes by role and whose attrs name each face as
  `node@face`. Space 29 DRAFT_LIBRARY now holds templates; 30 and 31
  (round 1 drawings) are retired. The draft suite reads the building from
  the criteria through a `BuildingSource` port in ses-ports (no suite
  imports another).
* **Windows.** ses-ui gains `use_windows` / `provide_windows` and shared
  picks between windows. The desktop opens a real OS window with the same
  API client and person and its own document store (edits reach the main
  window through the change feed); closing the main window or signing out
  asks each window to send its edits and close. Without a shell (web,
  tests) the editor shows in place.
* **Node editor** (draft-ui `node_editor`): tree outline with flag counts,
  an assembly card (numbers, templates that fit, add an element, save as
  a company template), a node card (fields, kind, role, params, each
  relationship with face pickers and props, used by, split the first one
  off a pattern, duplicate, remove) and a plan or section preview. The
  parts (building geometry) editor stays the simple view.

Consequences: round 1's `drawing` module, its routes and screens are
removed. Not yet: the graph view of relationships, siding and roofing
patterns, walls framed as studs, the PDF reader proposing tree nodes, the
GUI clicked through by a person.
