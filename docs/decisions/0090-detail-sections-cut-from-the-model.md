# 0090 A detail's section is cut from the drawn model at its junction

Status: Proposed 2026-12-16 (Phase 1d of the plan "Build systems and
details in the graph"; follows ADR 0089).
Context: a junction (ADR 0089) says where two drawn things meet and which
detail joins them. A permit set needs that detail drawn. Drawing it by
hand would make a second truth beside the model.

## Decision

**Cut, don't draw.** `GET /api/draft/projects/{id}/drawn/section?a&a_port&b&b_port`
answers a `SectionDto` (title, detail, cut count, notes, SVG):

* The plane is square to the longest run of the box where the two
  ports meet (`drawn::meeting`, not grown by the tolerance), through its
  middle (`section::Plane::across`). A wall-top-to-floor-edge junction
  is cut across the wall; a wall corner (meeting runs up) is cut in plan.
* Each thing's members (from its prototype, ADR 0086) become boxes in
  the model's frame (`drawn::world_box`). `section::slice` marks those the
  plane passes through as *cut* (box with both diagonals, the framing
  convention), those within 24" beyond as *beyond* (outline), and each
  thing's own body as a dashed *envelope* (it holds what is not drawn as
  members, such as sheathing).
* The detail is the connection made there, or else the first detail
  that fits (said in a note). Its generated members with a section size
  (blocking) stand on the lower thing's top at the meeting line, inside
  the upper thing (`section::stand_on`); where a cut member already
  fills more than half that spot (an edge joist over a wall that runs
  with the joists) none is added and a note says so. Not done for plan
  cuts.
* Notes: each inner connection the detail uses with its set values
  (`from <param>` read from the connection's values, else the
  prototype's), the detail's own notes, and "Unchecked" until an engineer
  checks it.
* One label per kind of cut member in view, with a leader. 60" x 48"
  window around the meeting.

The Model panel's junctions get a **Section** button that shows the SVG.

## Consequences

* Change the prototype (a 2x8 wall, LTP4 instead of A35) and the section
  changes with it; there is nothing to redraw.
* Clips and nails are notes, not symbols, until hardware has shapes.
* Sheathing and rim boards are not members yet, so they show only in the
  envelope. Dimensions and a stated scale come with the sheet (1f).
