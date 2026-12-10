# 0038 The node editor draws lenses over the whole graph, on WebGPU, in n-D

Status: Proposed 2026-12-10; aj decided: slice and stacked planes both at
first, two windows with shared focus, axes declared by each suite starting
with what analysis, drafting and planning need (theory and plan only; plan in
[docs/plans/node-editor.md](../plans/node-editor.md))

Context: aj: the node editor should be the visual graph king, connecting
to almost every suite to show the relationships between them; a node can
be a bigraph or higraph; analysis sheets can be built with it and linked
to billing nodes; start by linking analysis, drafting and planning; move it
to wgpu (WebGPU) like the drafting window and move in n-D space; cut that
to an attractive 2D. Today's node editor (ADR 0019) is an SVG canvas over
the building tree only. The graph lens (`ses_ports::lens`) already reads
nesting, membership and links; the drafting window already has an n-D
camera on WebGPU; the system core (ADR 0037) knows no domain.

Decision (proposed):
- The node editor draws **lenses, not suites**. Suites declare node
  styles, ports, link kinds, lens fragments and commands through
  `SuiteMeta`; the editor composes them and knows no domain.
- Bigraph place = nested cards (semantic zoom); bigraph links = wires
  through card walls; higraph blobs = SDF smooth-union blobs with
  orthogonal regions; hyperedges = hubs; flows = directed animated wires.
- Edits are **proposals** to the owning suite; the editor never writes the
  graph. Only pins and views (lens + axis map + pins) are stored.
- **Every axis is a meaning the user picks** (flow order, containment,
  suite, time, status, kind, person, free). Moving in n-D = the drafting
  window's camera, plus animated rotation between axes and slice sliders.
- Five 2D cuts from one scene: slice (default working view, with portals
  for wires leaving it), stacked suite planes with threads between them,
  dimension fog, filmstrip of neighbouring slices, focus + context.
- Built like the drafting window: `ses-graphview` (pure, tested, no GPU,
  no domain words), pipelines in `ses-wgpu`, `GraphWindow` in
  `ses-wgpu-web`, `/api/graph/view` on the server.

Consequences: one window shows how analysis, drafting and planning (later
billing) touch; analysis sheets can be built by wiring and printed as a
view; the SVG canvas retires after parity. Cross-suite links from real data
need the system store's stable ids (system-core step 3).
