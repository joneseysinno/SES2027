# 0128 Drawing by pulling

Status: Accepted 2026-12-22 (aj, 2026-12-22: "let's start building this for our 3d window. we can start with AISC profile library for predefined profiles ... also allow user to draw own profile to pull with start with pulling the point").

Context: it was difficult to draw anything. The window had many tools, each making its own kind of thing, and a finished gesture went to the server before the thing appeared. aj asked for a `ses-draw` crate that owns drawing in the 3D window: primitives that make things, graph based, easy to learn, small to store, readable by the analysis suite from the same graph.

## Decision

* **One verb.** A point pulls into a line, a line into a face, a face into a solid. A library profile is a face already drawn, so it pulls the same way. Pulling what is there changes it. `ses_draw::Session` turns the mouse and keys into this; typing a length makes the pull exact.
* **One piece is one node.** A solid is bounded by distance fields that are its edges, combined by "and" (`Profile::edges`): a W shape has four (width, depth, length, less the pocket beside the web), and its mirror comes from `|x|` and `|y|`.
* **One field for every library shape.** Every AISC section is a rounded box less one rounded pocket, mirrored or not (`ses_view::Section2`, `Prim::Section`, `sd_section` in `parts.wgsl`). No mesh.
* **Positions are relations.** A piece stores the face it sits on and how far along that face it starts, never where it is in space. `Drawing::frames` walks the relations, so a longer column lifts its beam. There is no layout grid to hold positions (aj). A piece on no other is on the ground.
* **Faces have names** (`FaceId`: start, end, side n) that stay when sizes change, so a relation, and later a detail or a load, stays attached.
* **The pull happens in the window.** The page's `Session` holds the drawing, draws every step itself and hands the host the whole drawing once per finished change. The host puts it in its `Doc`, the one save path. A save writes only the pieces that changed.
* **Stored as** `PULL_DRAWING` (78) and one `PULL_PIECE` (79) per piece, with `draft.pulled_for`, `draft.piece_of` and `draft.on_face` (attr `face`). On the wire pieces go by id, so two people's changes to different pieces merge.

* **The grid comes to the face** (aj, 2026-12-22: "the grid would align with that surface"): pointing a tool at a face lays the grid on it from the nearest corner, drawn on the part itself. Ties run from the cursor to the edges with their lengths; caught at a middle, a third or a quarter they turn gold and say which. The grid only helps the hand: what is stored is still the face and the distance along it.

## Checked

Every AISC shape in the library measures as published: area within 0.75% (pipe 3.5%), strong axis inertia within 3% (pipe 4.5%). W10x22: 6.492 in², 119.0 in⁴, 11.4 in⁴ against 6.49, 118, 11.4. The library lists no fillet radius, so the fillet is fitted to the published area.

This check found that unequal angles were drawn lying on their long leg: AISC's `b` is the long leg and its `d` the short one. Fixed in `ses-shapes`, so angles in designs drawn before now stand up.

## Not yet

* Flanges of S, C and MC shapes taper; ours are flat. Weak axis inertia of an S shape is 15 to 24% off, so use the published numbers for those (`ses_shapes::Shape::props`).
* No cuts or holes, no joining of two solids into one, no arcs in a drawn outline.
* Pieces on the ground are measured from the drawing's start, not from each other. Relations between pieces ("in line", "evenly spaced", centred) and details that join two faces come next.
* Moving a placed piece along its face.
* Designs, the drawn model and assemblies stay as they are.
