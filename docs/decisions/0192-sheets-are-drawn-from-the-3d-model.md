# 0192 The structural sheets are drawn from the 3D model

Status: Proposed 2026-12-25 (aj, 2026-12-23: the full drawing in the 3D window is the source of truth, and the sheets and calculations follow it). Replaces the takeoff of 0051 and 0066 as what the sheets are drawn from. Extends 0171, 0175, 0180, 0183 and 0190.

Context: a read set had two copies in 3D. "Build" made a takeoff, and the sheets, their picks and "Run member checks" hung on it. "Propose" drew the same finds in the model people edit and verify. A beam moved in the window stayed where it was on the sheet, and only verified sizes crossed over.

## Decision

* **One copy: the drawn model.** Done (propose) draws everything a set shows that the sheets need. What the library has no part for, such as pads, footings, floor openings and hold-downs, is drawn as a plain box at the size read.
* **What the set says travels with the thing**: its mark, schedule values and roles are its prop `scan.said`, and an opening keeps its header's in `scan.header`.
* **The sheets' model is worked out, never saved** (`scan::model::for_sheets`). The sheet rule and symbols speak of storeys, bays and headers; this puts the drawn model in those words at each read. There is nothing to rebuild and nothing to fall behind.
* **A sheet says when it is not complete**: things read from the set that are not in the model are counted, with a button that draws them.
* **What was drawn by hand is on the sheets too**, listed by its own name.
* **An older copy is brought in once.** The next Done, or "Draw them from the 3D model" on the sheets, moves sheet picks, linked calculations and their load links to the drawn things and deletes the copy. Until then the sheets still draw from the copy and say so. Where calculations are linked, an engineer has to do it.
* **The takedown is one path.** Areas on walls and posts drawn from a set go through the sheets' model and `Takedown`, so a beam's own weight and the loads typed on it reach its posts and pads.
* **The sheets open in the 3D window** (`SS`), over the model; Escape goes back.

## Consequences

* `POST /scans/{id}/build` is gone.
* A size on a sheet stays after its piece is un-verified, for as long as its calculation is linked.
* A beam that stands on nothing gets no calculation, and the reason is said.

## Not done

* A window wall takes its prototype's height, not the set's plate height.
* The sheet symbols still use Building's sheet and SVG helpers; they move before Building goes (step 6 of the plan).
