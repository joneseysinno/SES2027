# 0130 One 3D window and its library

Status: Accepted 2026-12-22 (aj: "we need to combine the 3d windows functions into 1. the draft part is more like a library of systems. wall, roof, floor are all systems", and for the profiles "perhaps a library panel on the right to allow user to select systems and profiles and details").

Context: walls and floors were drawn in one view with one set of tools, pulled pieces (ADR 0128) in another, and neither could sit on the other. Profiles showed only once their name was typed.

## Decision

* **The 3D model is where things are drawn.** `DraftView::Model` shows the project's systems and one pulled drawing together. The systems stay the server's (`Scene` from `/drawn/scene`); the drawing stays the window's `Session`. `Session::set_model` puts the one round the other.
* **A project's model has one drawing**, a `PULL_DRAWING` marked `model`, started the first time someone who may edit opens the model (`POST /projects/{id}/model-drawing`). It is not listed with the others.
* **A thing of the model that a piece sits on is a node of the drawing** (`Shape::Thing`: its key and its box). So a wall's top is a face like any other: the grid, the ties and `on` work unchanged. The node follows its wall when the wall changes (`Drawing::follow`); if the wall goes, the piece stays where it was last. In the graph it is tied to the wall by `draft.stands_for`. Nothing is kept for a thing only pointed at.
* **The biggest thing whose outside was hit** is the one drawn on: the wall, not the stud in it. A slope is not a box's face, so it cannot be drawn on yet.
* **One order of undo.** The session keeps a place for each of the server's edits among its own (`set_host_steps`), so Ctrl+Z takes back whichever came last.
* **The library is the panel on the right**, replacing the Draft toolbar and the profile dropdown. *Profiles*: every AISC shape and stock lumber size drawn to its true outline, by family and series, no typing needed. *Systems*: the generic wall, beam, column, floor, roof and footing (ADR 0110), then the project's and the office's own. *Details*: where in the model each fits, and one click to join all of those places (one undo step each). *In the model*: what the side panel showed before; picking a thing opens it.
* **Older views stay.** Drawings made outside the model are listed as loose drawings and "Put in the model" copies one in. Designs keep their own view and tools (Hole, Relate, Member), which the model does not have yet.

## Not yet

* A system drawn on a pulled piece is placed there but not tied to it.
* Details join systems. Joining the faces of pulled pieces comes next.
* A piece on the side of a wall is measured from the middle of that side at the wall's foot, so lengthening the wall one way moves it half as far.
