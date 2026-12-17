# 0114 Travel in the 3D graph editor (stage 4)

Status: Proposed 2026-12-17. This is stage 4 of the plan "3D graph editor: plan and theory" (https://claude.ai/artifact/3DKxfcyWJxgdAUBx6XQrxy). With it, the model (ADR 0111), the GPU pass (ADR 0112) and the layout (ADR 0113) come together in the node editor window.

Context: aj asked for a 3D editor that "should make it simple to navigate complex graphs", where "the 3d should make traveling edges more friendly". In the plan, travel means four things:
* stand on a node and step along its links;
* keep a trail you can go back along;
* light what a node depends on, or what depends on it;
* find the way between two nodes.

## Decision

* **Graph questions, `ses_graph3d::travel`** (pure, no positions):
  * `Travel::steps(i)`: every step from a node. Links leaving it come first. Words come from the suite's declaration, read from the other side as "… (from)". A step that goes through a hub is marked.
  * `upstream` and `downstream` follow directed links only.
  * `links_within` gives the links among a set of nodes.
  * `path(a, b)` is the shortest way in either direction.
  * `search` ranks titles that start with the query first.
  * `Trail` works like browser history: Back, Forward, and a new step drops what was ahead.
* **Window maths, `ses_view::graph3d::Editor`.** It holds the camera, picking (a ray against each shown box, cards before the plates they sit on), flights and the pointer. Behaviour:
  * A click stands on a node. That node, its neighbours and their containers light up, the rest dims, and the camera flies (0.55 s, eased) so the node sits in the middle, keeping its heading but always looking well down so nesting reads.
  * Keys 1–9 step along a link. Backspace or ← goes back, → goes forward.
  * U lights everything the node depends on and D everything that depends on it. Either one flies to show the whole lit set.
  * Shift-click picks a second node. P lights the way between the two and N walks along it. Escape, or a click on empty space, lets go.
  * A drag on a card pins it (view data, on its own level). A drag on empty space orbits, a right drag pans, and the wheel zooms toward what is under the cursor.
  * A refreshed model keeps where you stand, the trail and the pins, matched by key.
  * Names never overlap, except the one for the node you stand on.
* **Drawing, `ses_wgpu::graph3d::pack`.** It turns the editor into nodes and links for the stage 2 pass:
  * a node is a hex prism when a link end plays a role named "compute" on it, so the shape comes from data, not code;
  * a card's colour comes from its badge tone;
  * plates are see-through;
  * a lit link is drawn wide and in full colour, and the rest fade;
  * a link with many ends gets an amber hub and spokes.
  * `Renderer::grid_on` turns the grid off.
* **Browser, `start_graph3d` in ses-wgpu-web (`Graph3dView`).**
  * It offers `set_model`, `go`, `go_key`, `step`, `key`, `find`, `pins`, `set_pins` and `on_said`. `on_said` reports where you stand, its steps, the trail and the light.
  * Frames run only while the camera flies.
* **Screen, `ses_graph_ui::editor3d::Graph3dEditor`.** The node editor's 3D mode now runs on this. It asks `POST .../model` again on every save.
  * Its side panel shows a search box, the card you stand on (badge, facts, what holds it), Back, Forward, "Depends on", "Feeds", "Way to second" and "Next on the way".
  * It also lists numbered steps with their words, and the trail.
  * The 2D editor stays behind "3D ▸ 2D" until stage 6.

## Checks

* There are unit tests for the following:
  * steps in both directions and through hubs;
  * upstream and downstream ignoring undirected links;
  * the shortest path;
  * search ranking;
  * the trail;
  * picking and the flight (the node lands in the middle);
  * stepping, Back and Forward;
  * U, D, P and N;
  * a drag that pins and survives a model refresh;
  * letting go;
  * names that do not overlap.
* A headless Chromium on WebGPU (lavapipe) ran the real wasm package on the wood beam page:
  * a click on the Bending pod stood on it;
  * the search for "fb =" found fb = 829 psi first;
  * standing on it listed "→ Bending check" and "← Bending stress";
  * key 1 stepped, Backspace came back, and U lit the dependencies.
  * Pictures are in `/mnt/project-files/graph3d/stage4-*.png`.

## Limits

* Moves made in the ADR 0109 3D mode were saved in views as inch offsets. They do not carry over. Pins are kept while the window is open, and saved views take them in stage 7.
* Drawing links in 3D is stage 6, so until then, links are drawn in the 2D editor.
* A click on a tiny card far away is hard to hit. Zooming toward what is under the cursor helps, and stage 5's folding makes distant cards whole pods.
* The ADR 0109 graph mode still lives in `ses_view::graph` and `DraftWindow`, unused by the node editor. Stage 6 removes it.
