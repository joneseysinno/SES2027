# 0136 A snap is kept as its reason

Status: Proposed 2026-12-23 (step 1 of "How relationships should behave in ses-draw", written for aj: "the next major undertaking is the relationship snapping ... make that part of the drawing friendly and easy to do and smart").

Context: ties already caught middles, thirds and quarters of a face (ADR 0128), but only the distance was stored. A post snapped to the middle of a 4 ft plate stayed 2 ft from one end when the plate was stretched to 6 ft.

## Decision

* **What is lit when you click is what is kept.** There is no relationship tool. A piece put on a face keeps, each way along it, one `ses_draw::Keep`: a share of the way (a half, a third, a quarter), else its distance from the nearer edge. The chip names it before the click ("centered both ways on W10x22").
* **One answer each way.** A new one replaces the old, so two can never disagree and nothing needs a solver. `Drawing::settle` works every place out again from the answers when a face changes.
* **Typed means that distance**, even where it comes to the middle.
* **Shift** puts a piece on the same spot without keeping why.
* **A picked piece shows what holds it**: gold ties for a share, one blue tie to the edge it keeps its distance from, and the words in the status line.
* **In the graph** it is on the edge that already says which face: `draft.on_face` gains `across` and `along` (`1/2`, `low 97536`, `high 0`, in quanta from an edge). No new record. `Piece::at` stays as where it was last seen, for a face that cannot be found, and moving with a face is nobody's change when two people's edits merge.
* **A beam a joint lifts is measured on the column**, not on the plate, because the plate is sized from the beam.
* **Older drawings keep nothing** and open as they were.

## Not yet

* Only a piece's own spot is kept: for a drawn outline that is its first point. Later points of an outline, and the far end of a beam, still catch but keep a distance.
* Changing or dropping one from the window: take the piece back and put it again. Dragging one free comes with step 4.
* Up to, Flush, In line, Same size, Evenly spaced, and anything on open ground.
* On a face with a notch, a piece keeps to the part of the face nearest where it was.
