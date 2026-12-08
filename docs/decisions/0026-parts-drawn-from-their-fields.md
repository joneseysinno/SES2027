# 0026 Parts drawn from their fields; scenes with semantic zoom

Status: Accepted 2026-12-08 (step 4 of the plan in ADR 0024).
Context: The drafting window must replace the field view (point clouds of
field assemblies) and the drawing view (the building tree). Fields are the
record of truth for parts (2026-12-01); aj's vocabulary is systems,
assemblies, elements, parts and relationships; zooming out should hide
inner levels; positions are never stored.

Decision:
- `ses_view::scene`: a `Scene` is a place tree of `Node`s (level: system,
  assembly, element, part), each with a `Frame` relative to the focus and a
  field made of `Piece`s: box, cylinder, sphere, or an extruded profile with
  round holes, each added or cut and optionally grown. Exact `Length`s.
  The server builds it per revision and sends it; nothing is stored.
- Semantic zoom (`Scene::visible`): a node opens into its children while
  any child's thinnest side is at least 2 px on screen; otherwise it is
  drawn as itself (joists fold into their floor, trusses into the roof).
- Drawing: no meshes. Each drawn node is an instanced box of its bounds;
  each pixel marches its ray through the node's pieces in WGSL (the same
  maths the CPU picks with) and writes depth from the hit, so parts and the
  grid hide each other. Pieces are packed once per scene into storage
  buffers; per frame only the instances (eye-relative positions) change.
- Picking (`Scene::pick`) marches the same fields on the CPU in f64. A
  click hooks the grid to the face hit, its zero at the part's corner on
  that face, its axes along the part's own; the grid then reaches only
  around that part. Clicks on empty plane still move the zero.
- `suite_draft::scene` builds scenes: `from_assembly` (each part's shape
  flattened to pieces about its own centre; welds as parts) and
  `from_building` (assemblies from the placed structure: slabs, walls by
  side and thickness, foundation rings, roof prisms by form and pitch, post
  lines; elements and their pattern stations from the solved tree; sloped
  members as square bars per chord). Routes:
  `GET /api/draft/assemblies/{id}/scene`,
  `GET /api/draft/projects/{id}/building/scene`.

Consequences: one renderer for both old views, exact to the field, cheap to
update (no remeshing on edit). Approximations, listed in `Scene::notes`:
intersections draw their first shape, blends draw as unions, a cut inside a
cut draws as a cut; roofs are envelopes (hip as gable); trusses as chord
bars. Costs scale with pixels times pieces; huge scenes will want culling
and a distance-field cache (later). Clicks propose nothing yet: snapping to
relationships through the save path is step 5.
