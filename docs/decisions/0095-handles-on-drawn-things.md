# 0095 Drawn things have handles the window drags; the server moves them

Status: Proposed 2026-12-16 (Phase 2 follow-up of the plan "Build systems
and details in the graph"; follows ADR 0093, 0094).
Context: after ADR 0093 a drawn thing could be moved and stretched only by
typing a corner, a length or a turn in its properties. Drafters move ends
with the mouse.

## Decision

* **The server says where the handles are** (`suite_draft::drawn::handles`,
  `DrawnThingDto.handles`): a thing drawn by a path (a box run along its
  own x) has `start` and `end` on its centre line at its base, each moving
  along the run (`along` is the run's direction), and `move` in its
  middle; a thing drawn by an outline has `move` at its corner. Inches in
  the model's frame, from the solved poses, so they are where the window
  draws the thing.
* **The window knows nothing about walls** (`ses_view::handles`): the host
  hands it `[{key, name, at_in, along?}]` (`set_handles`). It draws the
  picked thing's handles as small squares facing the camera; a left press
  within 9 px takes one, and the cursor drags it over the horizontal
  plane through it: onto another thing's handle when within the snap
  radius (shown faint while dragging; "end to end" joins), else whole
  grid steps from where it was, along its line when it has one. The chip
  says how far. On release it proposes `Made::Handle { key, name, to_in }`
  like any other tool; it never moves anything itself.
* **The server turns a drop into a place** (`POST
  .../drawn/things/{thing}/handle {revision, handle, to_in}`,
  `drawn::handles::drag`): the point is taken into the level's frame;
  `end` sets the length to the distance from the start along the run,
  `start` keeps the end still and moves the corner, `move` moves the thing
  so its middle lands on the point. Less than an inch left is refused.
  The result goes through `place_thing`, so members, junctions and checks
  follow and undo (ADR 0094) takes it back in one step.
* **Ctrl+Z / Ctrl+Y over the window** propose `Made::Undo { redo }`; the
  drafting window calls undo or redo on the drawn model.

## Consequences

* Handles on the corners of an outline (reshaping a floor) and a turn
  handle are not there yet; turn is typed (ADR 0093).
* A run only stretches along itself: dragging an end sideways does not
  swing it (turns are quarter turns on a level). Swinging would need
  non-square runs.
* Snapping is to other handles and the grid; snapping to any face of
  another thing (the drawing tools' snaps) is the next step.
