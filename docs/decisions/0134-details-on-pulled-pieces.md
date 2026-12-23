# 0134 Details that join pulled pieces

Status: Accepted 2026-12-23 (aj: "we can add a detail easily between the column end face to the beam bottom face to show how the beam and column are connected. the project could then easily add details to all the columns and beams with the same connection").

Context: a beam pulled onto a column (ADR 0128) sat on its end face with nothing between them, and details (ADR 0102) joined only the model's systems.

## Decision

* **A detail is said once and used wherever its two faces meet.** `ses_draw::Detail` holds only its own sizes. The first is the **cap plate**: a standing steel shape's end to the bottom of an I-shape laid over it.
* **A use is a node of the drawing** (`Shape::Joint`): it sits `on` the column's end, joins the beam's bottom (`Piece::over`), and is made to a detail. The beam then sits on the joint's end, so the plate's thickness lifts it by the same walk that places everything else. Its pull is the plate's thickness at that place, so pulling it thicker is a change to that place alone.
* **What it looks like is worked out, not stored** (`Drawing::fit`). The plate covers the column and the beam's flange; bolts stand outside the column on each side where the beam runs far enough, midway between web and flange edge. Change the beam, column or direction and it is sized again from the same record.
* **Places are found from the relations first.** Where a beam sits on a column's end; then other columns whose end the beam's bottom would meet (within 1/32") once its own seat has a plate. Nothing is joined that would not fit.
* **A detail in use is not rewritten** (as ADR 0102's pinned uses): a change makes a new one that says which it replaces, places on the old one are counted, and "Update them" moves them over. A place with its own thickness keeps it. An old one goes when nothing uses it.
* **What stops fitting is said, not fixed**: a gap under the beam, a plate running into it, a beam that no longer passes over.
* **In the graph**: space 82 `pull_detail`, `draft.detail_of` (detail, drawing), `draft.joins_face` (piece, over; attr `face`), `draft.made_to` (piece, detail). So it answers "where is this detail used" and "what does this column hold up".
* **From the library**: `Session::edit` takes a `ses_draw::Edit` (join, change, renew) and each is one step of undo.
* **Every detail in the library has a picture** (`detail_art.rs`, schematic), tested to exist and to differ. Square, rectangular and round HSS are shelves of their own.

## Not yet

* Sizes are something to start from. Nothing checks the plate, the bolts or their spacing.
* Only the cap plate: no base plates, shear tabs or wood connectors on pulled pieces, and a joint cannot yet join a pulled piece to a system's wall or column.
* Two beams that meet over one column get a plate each.
* A second column under a beam is not placed by it: lengthen one column and the other place says there is a gap.
* Details belong to a drawing. The model has one drawing, so there they are the project's; the office library does not hold them.
