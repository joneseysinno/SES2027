# 0020 Relationships read left to right; detail nodes; a drawing view

Status: Accepted 2026-12-07 (for testing). Builds on 0018 and 0019.
Context: aj on the 0019 canvas (2026-12-07): "much better, but we still need
more control and friendlier ux. skip the sheets for a drawing view that users
can draw ... adjust certain aspects of the assembly in the draft editor --
length of wall, roof pitch ... storeys should be translucent tabs at the left
... the node tree editor flow is backwards ... inputs on left and outputs on
right of nodes including relationships ... need the ability to add detail
nodes for the details."

Decision:
- Relationships are verb nodes on the canvas (`rel:{i}`). Faces and number
  params come in on the left (`f:{j}`, `p:{name}`); on the right the verb
  gives the slot it fills on its member (`out` -> `slot:run|across|vertical`)
  and, for Between / SitsOn / Flush, a `joint`. Elements take slots on the
  left and give faces on the right, so every wire runs left to right. At
  building scope the place links are verbs too (`plink:{i}` -> `slot:place`);
  hubs are gone. Value wires are hidden by default; values show as chips.
- Detail nodes (`DetailNode`, space 37 `tree_detail`, hyperedge
  `draft.detail_at`) take a relationship's joint plus the members they are at,
  name a `ses_framing::detail::DETAILS` entry, and give `schedule` and `check`
  (hexagon socket). They are graph records, not payload.
- Drawing view (`tree::draw`, draft-ui `draw_view`) is the default building
  screen; sheets are one click away. Storeys are vertical translucent tabs on
  the left (roofs, floors top down, foundations). The plan is drawn from the
  same sheet functions. Users select, drag grips (foundation length/width) and
  edit props (wall height, roof pitch/heel/eaves/rake, floor thickness, posts,
  beam depth, footing). Placing a beam or a joist bay writes relationships
  (Between / OffsetFrom / Flush / Repeats / SitsOn), never coordinates; an
  offset is stored in quarter inches from a face.
- Building edits go through a new port method `BuildingSource::set_building`
  (default Forbidden). AnalysisService implements it through `save_criteria`,
  so the criteria rules hold: engineers only, revision checked.
  `POST /api/draft/projects/{id}/building` runs `draw::edit`, saves, and bumps
  the tree revision.

Consequences: the canvas reads like a sentence (faces -> verb -> slot).
Details can be added, scheduled and later checked. Drafters who are not
engineers cannot change assembly sizes yet (they get Forbidden); a drafter
write path needs a rule decision. Not built: drawing walls freehand, detail
checks (the `check` socket is a placeholder), snapping beyond half inches,
sections/elevations in the drawing view.
