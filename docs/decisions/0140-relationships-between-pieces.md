# 0140 Relationships between pulled pieces: up to, in line, flush, evenly spaced, same length

Status: Proposed 2026-12-23 (steps 2 to 6 of "How relationships should behave in ses-draw"; aj: "do all the steps").

Context: a snap on a face is kept as its reason (ADR 0137), but pieces did not see each other. A beam's end kept a length and not the column it reached, columns on open ground could not line up, and a placed piece could not be moved.

## Decision

* **One answer for each blank, still no solver.** A piece's place across and along its face, and its length, each have one answer. `Drawing::settle` works the pieces out in one pass, each after those it leans on (`Drawing::leans`). A snap that would go round in a circle never lights, and `Drawing::check` refuses one that comes from elsewhere.
* **Up to** (`Piece::upto`): a pulled end that comes near another piece's face, with that face in front of it, runs up to it. The length follows. A cap plate between the two is given its room. If the face moves away the end stays as long as it was, turns red and says why.
* **In line, flush, against** (`Keep::With`): a part of this piece (low side, middle, high side of the box round it) meets a part of another one, or is a typed distance from its middle.
* **Awake pieces only.** The last three pointed at or put down are looked at, with a faint outline. Walls and floors of the model wake the same way.
* **Which wins**: touching, the middle of the face, flush, in line, evenly spaced, a third or a quarter, a whole step. **Tab** goes to the next one.
* **A row** (`Set`, `Common::Even`): its ends have their own places and the rest are worked out between them. Dragging an end respaces the row. One dragged out of the middle leaves, and nothing else moves. This is the report's recommendation; aj has not been asked again.
* **Same length** (`Common::Same`): change one and all change.
* **Dragging**: a library shape by its side, a drawn solid by the dot it shows when picked. What it was caught by holds for 18 pixels. A beam's end lets go of its column, and Tab brings the column along (decided by aj, 2026-12-23).
* **Typed is pinned** (`Piece::pins`): it does not move under the hand until it is unpinned or another number is typed.
* **The status line is a sentence.** Click a phrase for its other answers; point at one and the model rocks to show what it does (not for people who ask for less motion).
* **Finish the job**: the same piece kept the same way on two alike bases offers the rest as ghosts. Enter puts them there, as one step of undo.
* **In the graph**: `draft.up_to` (piece, to; attr `face`), `draft.lines_up` (piece, with; attrs `way`, `its`, `mine`, `by`), and one hyperedge for each `draft.evenly_spaced` and `draft.same_length` (members, attr `order`). Pins are on the piece. Older drawings open as they were.

In line is an edge from one piece to another, where the report had one hyperedge for the whole line. It gives the same line with one answer per blank. The cost: moving a piece takes along only those lined up with it, directly or through others.

## Not yet

* A piece moves over the face it is on, not to another face.
* Later points of a drawn outline, and the start of a beam, do not run up to anything.
* The end of a beam does not come flush with a face it passes over, such as the far side of a column under it.
* A round shape's side is not caught.
* Saying what lines up by chance, and putting the snap used last first.
