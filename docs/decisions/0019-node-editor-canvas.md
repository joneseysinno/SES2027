# 0019 The node editor is a Blender-style canvas over the place graph

Status: Accepted 2026-12-06 (for testing). Builds on 0018.
Context: The round 2 editor (0018) was an outline plus cards. aj: "study
Blender's node editor, ours should be similar; instead of groups we have
actual higraphs and bigraphs; build them flat first, move the editor into 3D
when we build wgpu; we can link values together with edges." Concept doc
"SES node editor concept" (2026-12-06); aj: "let's go with this for the node
editor for testing". The seven open questions take the recommended answers.

Decision:

* **Scope = bigraph place.** The canvas shows one place at a time: the
  building (assemblies laid out along the load path, foundation left, roofs
  right) or the inside of an assembly or node. Tab or double-click goes in,
  Shift Tab goes up, breadcrumbs show the path. Inside a scope three frames
  stand in for Blender's group sockets: `@outside` (faces and values from
  outside the place, Group Input), `@exposes` (what the outside reads,
  Group Output) and `@numbers` (the assembly's numbers, a bundle).
* **Three edge kinds.** Value edges (dataflow, one source, many readers,
  coloured by unit, dashed when worked into a formula), relationship edges
  (one face, grey), and hubs (a relationship naming two or more faces is a
  hyperedge drawn as a diamond). Sockets: square = face, circle = stored
  value, diamond = derived (count, run, depth; read only).
* **Values link by name.** A formula may read `node.key` (dotted names) or
  a function node's id. Wiring a value onto a socket writes that name into
  the formula; nothing stores the edge apart from the formula, and the
  server derives `draft.reads` edges from formulas on save.
* **Function nodes are real nodes** (`ValueNode`: id, name, parent scope,
  formula), space 35 `tree_value`.
* **Regions = higraph blobs**, space 34 `tree_region`, one `draft.region`
  hyperedge per region (region, members, tree). Members are explicit;
  storeys are derived regions (dashed, not stored). Rule-based members are
  not built yet. Structural and architectural are orthogonal bands; a
  pattern (repeats) is one record drawn in a pattern zone.
* **Positions are the editor's, never the building's.** Rank layout in
  Rust; a dragged node is pinned in `EditorView.pins[scope][node]`, space
  36 `editor_view`. Reset layout clears a scope's pins.
* **SVG now, layout in Rust.** `suite_draft::tree::canvas` builds a
  `Canvas` and `canvas_svg`; `suites/draft-ui/src/canvas_view.js` only turns
  gestures (pan, zoom, drag, wire, double-click, Tab) into messages. The
  same `Canvas` is what a wgpu renderer will draw later.
* **Cards become the side panel**: the picked node, region or function,
  the wire chooser (which relationship, or which face of a multi-face one),
  and an add bar (element, function, region).

Not yet: criteria and calcs as read-only proxy nodes, rule members of
regions, nested region parents in the UI, 3D.
