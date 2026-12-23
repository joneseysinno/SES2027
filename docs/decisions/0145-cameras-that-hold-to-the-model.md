# 0145 The zoom keeps its distance, a second camera, the best angle, and kept views

Status: Proposed 2026-12-23 (aj: "when i get close to an object, the zoom will jump past the object ... keep the camera in place (at a radius??) and zoom with the lens. what if we have multiple cameras that give us best angle and depth"; then "let's build the 4 phases").

Context: the wheel aimed at the work plane under the cursor, not at the part, so the eye went through the part. With no plane under the cursor every notch was a fixed 4.5 ft. The window marches rays and has no meshes, so a camera is only a rule from a pixel to a ray. That makes other rules cheap.

## Decision

* **Radius, then lens.** `Controls::zoom` aims at the part under the cursor. The eye goes toward it and stops `RADIUS` (3 ft) short; from there the lens narrows, down to 0.2 degrees. Zooming out does the same backward. Over nothing it keeps the last depth. Backing away may pass through a wall but does not stop inside one.
* **The lens slides, the eye does not turn.** Zooming at a cursor off the middle shifts the lens (`Camera::shift`), so the picture is a pure crop and the way back is exact. The next orbit or pan goes on from there.
* **A second camera** (L): a circle at the cursor with its own camera. *Closer* is four times the lens. *See through* leaves out the part under the cursor. *Best angle* looks at the joint by the cursor from where it shows best, or square on to the face. It replaces the loupe, which magnified only the grid. It is a second picture laid over the first (`Renderer::render_glass`), so the parts shader knows nothing of it.
* **The best angle** (B, `ses_view::best_angle`): 72 places round the joint, 121 rays from each, and the one whose faces share the picture most evenly wins (viewpoint entropy, Vázquez 2001). What stands in front costs, and so does each part of the joint not seen. Among like ones it takes the one that turns the camera least. B again goes to the picked piece's next joint.
* **A kept view is a node** (V, `ses_draw::View`). It stores no position in space: the eye, what it looks at and which way is up are in the axes of what it is held to, a face of a piece or a joint. The column gets longer and the view goes up with it. While you look through one the camera goes along; moving the camera lets go.
* **A detail carries its view.** A view of one joint can be used at every place of its detail. The axes at a joint are out of the column's end and along the beam, so the picture is the same at each. B then goes to that view. It stays with the detail's latest version.
* **In the graph**: space 85 `pull_view`; `draft.view_of` (view, drawing); `draft.looks_at` (view, at; attr `face`). On the wire a view is `v1`.
* **When its piece is taken out** a view stays where it was, held to the ground.
* **The camera travels** to a new view in half a second, round what it looks at, and jumps for people who ask for less motion.

Also fixed: rows and pieces of one length (ADR 0140) were left out on the wire, so a save lost them. They go as `even1`, `same1`, by their first piece.

## Not yet

* B and the circle know joints of pulled pieces. For the project's walls, floors and holdowns, B shows the whole picked thing, and the circle looks square at the face.
* `RADIUS` is one number for everything. It may want to follow the size of the part.
* A view on a printed sheet, and a view held to two pieces at once.
* Seeing through leaves out one part, not a wall with all in it.
