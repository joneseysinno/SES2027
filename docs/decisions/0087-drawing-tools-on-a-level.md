# 0087 Path and Outline tools draw library systems on a level

Status: Proposed 2026-12-16 (Phase 1, PR 2 of the plan "Build systems and
details in the graph"; follows ADR 0086).
Context: ADR 0086 gave the server levels and a draw route, but the 3D
window had no way to call them: its tools (block, sketch, member) only
make parts of a design.

## Decision

**Two window tools** in `ses_view::make`: `Path` and `Outline`. Neither
has a hotkey: the Model panel sets them from a prototype's `draw-by`.
* Path: click corners on a face; each run stays square (the corner moves
  to whichever plane axis the cursor is further along); typed lengths
  work as in the sketch tool. A second click where the last one was (or
  on the last corner), or Enter, finishes it. Squaring moves a corner off
  the cursor, so "click the last corner again" is judged by the pixel of
  the last click, not only by the corner. Hands the host
  `Made::Path { on, plane, pts }`.
* Outline: like the sketch tool, but closing it hands the host
  `Made::Outline { on, plane, pts }` with no depth (the prototype gives
  it).

**Hooking the grid to a level.** `Controls::hook(key)` (wasm `hook`)
sets the grid's zero on the top face of a node without picking it, so a
tool draws on that plane and names that node even where nothing is under
the cursor. Levels are drawn as a 6" frame round their edge (not a
plate), so what is below stays in sight.

**The Model source** in the drafting window (`⬚ Model`) shows
`/drawn/scene`, with a side panel (`DrawnPanel`): levels (add one with a
name and an elevation; "Draw here" hooks the grid to it), the library's
systems with their values ("Draw" sets Path or Outline), what is drawn
with its member count and flags, and the library's details. A path or
outline the window hands back goes to `POST /drawn/draw` with its plane:
the server turns plane points into points on the level
(`drawn::on_level`; anything but the level's top is refused). The scene
then updates in place (same camera) and the grid is hooked again.

## Consequences

* The thin slice can be drawn by hand: levels, walls by clicking corners,
  floors by an outline, each shown as its framing.
* Runs are square only (the core turns things by quarter turns). Angled
  walls wait for turns that are not quarter turns.
* In the headless test browser (software Vulkan), any redraw after a
  click or a focus paints the canvas white, on main as well; the tools'
  output was checked there through what they hand back, and the scene
  before any click renders. Needs a look on a real GPU.
