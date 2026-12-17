# 0103 Drawing sets read in the 3D window

Status: Proposed 2026-12-17 (step 4 of the plan "Fix the base before
more library systems"; follows ADR 0051, 0096, 0099).
Context: a PDF set was read and checked on its own 2D review page, and
only its plan lines reached the 3D window (ADR 0096). The office asked to
"replicate the drawing set in 3D": read it where the model is, see its
sheets in place, and check what it proposes there. The office's rule
holds throughout: everything is placed relative to something else, never
by hard coordinates or a north arrow; sheets align to each other the way
the building is built. 2D does not retire: everything still ships on
paper, and the 2D review page stays.

## Decision

* **Sheets hang in the model** (`DraftService::drawn_sheets`,
  `GET /projects/{id}/drawn/sheets` → `SheetDto`). A plan hangs on the
  top of the level it was proposed on, as the lines the underlay drew
  (ADR 0096). Each face of the set's read roofs gives an elevation,
  standing on the plan's footprint edge that faces that way (hinged on
  the plan edge, like folding a set out of a box), its bottom at the
  lowest floor level. Its lines are the level lines read and the roof
  outline from the read pitches. Each sheet has a corner, its across and
  up directions and a size, all in the model's inches.
* **A nudge is relative.** If a sheet sits off, the person moves it
  (`POST /drawn/sheets/move`, `MoveSheetRequest { sheet, by_in }`); the
  nudge is kept on the level it hangs from (prop `sheet.<id>` = "a,b"),
  so it moves with that level and never becomes a coordinate of its own.
  Moving it back to zero removes the prop.
* **Look at a sheet**: `ses_view::Controls::look_square(corner, u, v,
  size)` (wasm `look_square`) sets the work plane onto the sheet, pinned,
  and looks square at it, orthographic. Drawing then happens on the
  sheet's plane, wherever it is.
* **Read a PDF set in the 3D window**: the Model panel's "Read a PDF set
  here" reads one PDF or several (the first makes the set, the rest are
  read into it, ADR 0064) and proposes it into the model at once.
* **Check in place**: picking a proposed thing in the window puts ✓ Right
  / ✗ Not there at the top of the panel, as well as on its row.
* The window's underlay is now every hung sheet's lines.

## Not done

* **Sections** are not hung: the reader does not keep where a section's
  cut line is on the plan, so there is nothing to hang one on yet.
* **Elevation linework** is not kept by the reader, only its facts
  (levels, roof edges, pitches, north rotation), so an elevation in 3D
  shows level lines and the roof outline, not the architect's lines.
* Which way a roof face rises across its elevation is guessed (toward
  the middle of the face) because the read roof edge keeps no up side.
* A nudge is not an undo step.

## Consequences

* Reading, seeing and checking a set happen in one place, the model.
* Sheets stay relative: a level moved moves its plan and elevations.
* The 2D review page is unchanged and still the place to fix a reading
  find by find; how 2D and 3D share one review is left for later.
