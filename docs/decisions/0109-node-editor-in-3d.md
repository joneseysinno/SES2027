# 0109 The node editor in 3D, on the drafting window's graphics

Status: Proposed 2026-12-17.

Context: aj, 2026-12-17, about the 2D node editor looking into a page: "the graph is not very readable and i can't modify anything ... there is no way to follow an edge since i can not highlight the edge, move nodes around to where i like them ... straight line like this is impossible to read". Then: "not in the drafting window, use those graphic to make the node editor". So the editor stays its own window, and it draws with the same engine as the drafting window (`ses_view` controls, picking and nodes view, `ses_wgpu` renderer).

## Decision

* **Graph mode in `ses_view`** (`ses_view::graph`, `Controls::set_graph`). It turns the nodes view on and the grid off. In this mode:
  * every edge is a bowed curve with an arrowhead, coloured by its word (feeds, makes, cites...);
  * a click near an edge picks it, so the edge and both of its ends light up and the chip names it ("A → C (feeds)");
  * a click on a card picks it and lights all of its edges, so the rest dim;
  * a left drag on a card or pod moves it across the floor and carries everything inside it (`Scene::move_node`). The host hears how far it moved (`on_moved`, inches);
  * a left drag on empty space orbits (as do Alt-drag and middle-drag), a right drag pans and the wheel zooms;
  * names are placed so they don't sit on top of each other. Pods, the picked card, the ends of lit edges and the card under the pointer are always named, and zooming in shows more names. Long names are cut short with "…".
  * the camera fits the graph's box and looks from above, tipped toward you.
* **`ses_graph_ui::space`** turns the hub's `GraphScene` into a `ses_view::Scene`:
  * open cards (pods) become glass and the other cards become slabs, coloured by badge;
  * children sit one step above the card they are in;
  * hubs become small spheres with a spoke to each end.
  * Outermost cards are re-laid **left to right by flow** (`columns`): a card that feeds another stands in an earlier column. For a page this gives loads, section, material and span, then the checks, then the result. What is inside a card keeps its place from the hub's layout.
* **`GraphEditor`** starts in 3D and keeps 2D behind a toggle. In 3D:
  * looking into a page opens every pod once (one the person shuts stays shut);
  * a picked edge shows "Edge: A · word → B" with ✕ unlink;
  * a picked container offers Open and Close;
  * "Undo moves" clears every drag.
* **Moves are kept in saved views.** `SceneRequest.moves` (node → inches) is saved with a view (`Rec` field n(11)) and applied on top of the layout. The hub ignores it. Nothing about a move is written to the graph itself.

## Limits

* In 3D you can't draw a new link by dragging, because a drag now moves the card. Use the 2D toggle for that until a "draw link" tool is added.
* Pressing inside a pod's glass grabs the pod, so to orbit over a crowded area use Alt-drag or middle-drag.
* Moves live in the window until a view is saved. Re-asking the scene keeps them, but closing the window without saving loses them.
* The whole-project view also uses the flow columns in 3D, so the Across and Down axes only lay out what is inside a card.
* Checked in headless Chromium (WebGPU on Mesa's software Vulkan) with a real wood beam page: picking a card, dragging, zooming and naming all work. It has not yet been clicked in the desktop app.
