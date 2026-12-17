# 0116 Editing in the 3D graph editor; the 2D editor retires (stage 6)

Status: Proposed 2026-12-17. This is stage 6 of the plan "3D graph editor: plan and theory" (https://claude.ai/artifact/3DKxfcyWJxgdAUBx6XQrxy).

Context: until now, the only place to draw a link was the 2D node editor (ADR 0038 G5). The ADR 0109 3D mode had no link drawing at all. The plan moves editing into the 3D editor, always through the suite that owns the link. Once that is done, the 2D editor and the ADR 0109 graph mode retire.

## Decision

* **The editor asks and never edits** (`ses_view::graph3d::Ask`). The window turns gestures into asks:
  * `Link { from, to }`;
  * `Unlink { link }`;
  * `Undo` and `Redo`.
  The host (`ses_graph_ui::editor3d`) sends each ask to the suites. Every change shows up in the next model the server sends, so the picture always comes from the graph.
* **The link tool (L, or "Link").**
  * You either drag from one node to another, or click each in turn. Escape leaves the tool.
  * A gold rubber band follows the cursor and snaps to the node under it.
  * The host asks `offers` both ways round, as the 2D editor did:
    * when no suite offers a link, it says so;
    * when one does, it links at once;
    * when several do, it lists them to pick from, showing each one's label, suite and kind.
  * Linking does not move you from where you stand.
* **Taking a link away.**
  * Each step in the side panel has a ✕.
  * Delete works when the node you stand on has exactly one link.
  * `unlink` asks the owning suite.
* **Undo and redo** (Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y, and buttons). The screen keeps a journal of the links it drew and took away.
  * Undoing a link takes it away again: it finds the edge in the current model by kind and ends.
  * Undoing a removal draws the link again through `links`.
  * Each step still goes through the suites, so it can be refused.
* **The 2D editor retires.**
  * `GraphEditor` and `GraphWindow` now show only the 3D editor, and `ses_graph_ui::space` is removed.
  * The ADR 0109 graph mode is removed from the drafting window: `ses_view::graph`, `Controls::set_graph` and the node drags, and `DraftWindow.set_graph_mode`, `on_pick` and `on_moved`.
  * `kind_color` moves to `ses_view::graph3d`.
  * The 2D renderer (`ses_wgpu::GraphRenderer`, `start_graph`) stays for now. The plan keeps a top-down flat cut for print, and stage 7 decides what of it remains.

## Checks

* A unit test covers the link tool:
  * a drag asks for a link and does not travel;
  * two clicks ask for a link;
  * Escape leaves the tool, so clicks travel again;
  * unlink and undo come out as asks.
* Headless Chromium ran the real wasm package. A drag from fb to Fb′ with the tool on asked `{"link":{…}}`, the rubber band drew (`/mnt/project-files/graph3d/stage6-link-tool.png`), and `unlink(0)` with Ctrl+Z asked `unlink` then `undo`.
* The host's calls (`offers`, `links`, `unlink`) are the same ones the 2D editor used, and they are covered by the hub's tests.

## Limits (told to aj)

* **Hubs (Shift+L), nesting a node into another (N), new nodes and deleting nodes are not built.** The suites' `GraphSource` port offers only `link` and `unlink` for two-ended links. Each of the other edits needs a new port method that every suite implements under its own rules. That is a change to the suites, not to the editor, so it should be planned with aj instead of guessed here.
* Undo covers links drawn and taken away in this window during this session. It is not the project's history.
* Saved views from the 2D editor (axes, cut, moves) are not shown until stage 7 brings views to 3D.
