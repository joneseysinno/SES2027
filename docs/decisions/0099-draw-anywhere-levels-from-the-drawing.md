# 0099 Draw anywhere; levels are read from the drawing

Status: Proposed 2026-12-17 (step 1 of the plan "Fix the base before
more library systems"; follows ADR 0088, 0095).
Context: a drawn thing could only be drawn on a level (ADR 0088), so a
wall could not be drawn on a floor: it needed a level of its own. Levels
made the drawing. They should be the other way round: things are placed
relative to each other, and the levels are read from what is drawn.
Rule from the office: everything is fixed by relative relationships,
never by hard coordinates.

## Decision

* **Draw on any face.** `DrawRequest.on` (was `level`; the old name is
  still read) names the drawn thing the gesture was started on. The
  server finds which of its six faces the window's work plane lies on
  (`drawn::on_face`, square faces only, within 1/16") and places the new
  thing on that face (`Place.on`, `Place.face`), with the points in the
  face's own frame. A wall started on a floor's top stands on the floor;
  make the floor deeper and the wall rides up.
* **Or draw free.** With nothing under the cursor (`on` empty), or when
  the plane is not on any face of what it was started on, the thing is
  placed on the model's own top face, off it by the plane's distance
  (`Place.gap`, `protos::draw_at`). It is related to nothing else until
  someone relates it; nothing is stored as a world coordinate.
* **The first drawing makes the model.** A project with no drawn model
  gets one (and its project root) on the first draw.
* **Levels are read from the drawing** (`drawn::tops`,
  `DrawnDto.tops`): the tops of the things drawn directly in the model,
  grouped where they are within 1/16" of each other, measured from the
  model's datum, named by what makes them ("Top of Wood floor
  diaphragm, Wall (3)"). Computed on read, never stored.
* **Stored levels stay as reference planes**: a named height someone
  types (an architect's T.O. plate). Nothing is tied to one unless it is
  drawn on it. The `level` and `model` kinds and `system/beam` have all
  six faces now.
* **Handles work on any face** (`drawn::face_pose`): a thing's start,
  end and move handles drag in the frame of the face it is placed on,
  not only a level's top.
* **The window** (`ses_view`): Page Up / Page Down move the work plane
  along its normal by one snap step; the moved plane is free (no face
  reference, zero pinned), so a beam can be drawn 4 ft above the floor.
  The model panel lists "Levels (from the drawing)" with "Draw on top"
  (hooks the grid to that top) and keeps "Reference planes" below.
  Choosing a system no longer picks a level first.

## Consequences

* Sloped faces are not drawn on yet: a plane not square to the model
  draws free if it can, else says so.
* A thing drawn free stays loose: relating it later (snap to a face,
  dimension to another thing) is the next step of this plan.
* `DrawRequest.level` JSON still loads (`serde(alias)`).
