# 0117 Views, print and scale for the 3D graph editor (stage 7)

Status: Proposed 2026-12-17. This is stage 7, the last stage, of the plan "3D graph editor: plan and theory" (https://claude.ai/artifact/3DKxfcyWJxgdAUBx6XQrxy).

Context: stages 1–6 made the 3D editor the node editor. Three things were left. Saved views (ADR 0038) kept 2D axes and a cut, not what you arranged in 3D. Paper still needs a flat picture: aj's rule is that everything ships as 2D paper. And the plan promised that thousands of nodes stay usable.

## Decision

* **A saved view keeps the 3D look.**
  * `SavedView.look: Option<Look3d>` holds the drags (pins by graph key, mm), the containers folded by hand, and the camera's eye and target.
  * It is stored as CBOR field 12 of the view record, so views saved before it still read.
  * The view also keeps its scope (`request.scope`). Opening a view in another scope loads that model first and then puts the look on it.
  * This is view data only, never the graph. The plan's answer to "are drags graph data?" stays no.
  * `Editor::eye_target`, `folded` and `set_look` back this; the camera flies to the saved look. In wasm they are `look()` and `set_look(json)`.
  * The panel has a Views list: name it (an `EngineerInput`), Save, click to open, ✕ to delete. Saving under an existing name replaces that view.
* **The flat cut for print.**
  * `ses_graph3d::print::flat_svg(model, layout, title)` is pure. It draws the same layout from straight above:
    * plates as shaded boxes, shallow first;
    * cards with their title and subtitle, cut with … to fit;
    * each link as a curve from the right side of its start to the left side of its end, arrowed when directed;
    * a link with more than two ends in view as spokes into an amber hub dot.
  * Drags and folds print as they are, because it reads the editor's own layout. Whatever sits inside a fold is not drawn.
  * "Flat cut (print)" shows it over the window with Print (landscape, its own frame) and Close.
  * This is the flat cut the plan kept when 2D retired. It is not the old 2D editor.
* **Scale.**
  * A test builds 50 pods of 100 nodes with 20,000 links, then runs layout, view and pack.
  * In a debug build, layout takes about 130 ms (once per edit), and view plus pack take about 50 ms (per frame). A release build is several times faster.
  * The GPU side is two instanced draws (ADR 0112). It was not measured here, because this container has no real GPU.

## Not done

* **GPU text.** Labels stay HTML, capped at 60 that never overlap. The plan moved GPU text to "later if needed", and nothing here needed it yet.
* The flat cut is one page, scaled to fit. Very large graphs should print a fold at a time.
