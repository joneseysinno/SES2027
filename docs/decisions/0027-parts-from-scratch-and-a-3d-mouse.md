# 0027 Parts made from scratch in the drafting window; a 3D mouse

Status: Accepted 2026-12-08 (step 5, reordered by aj: "part creation should
come before the assembly and systems"; aj also asked for the 3Dconnexion
SpaceMouse, both in one step).
Context: Steps 1-4 only showed parts that already existed (field
assemblies, the building tree). Nothing let you start from an empty window.
Positions are never stored; relationships place things (aj 2026-12-01,
12-06); the vocabulary is systems > assemblies > elements > parts.

Decision:
- **Tools in the window** (`ses_view::make`): Block (two corners, then the
  height), Rod (centre, diameter, length), Sketch (corners of a profile,
  closed on its first corner or Enter, then the depth), Hole (centre on a
  part's top or bottom, then the diameter), Place (a part, then the face and
  point it sits on). Keys B R S H P, Esc backs out. Clicks snap to the
  finest grid step clearly visible; typing a length (`4'-6`, `300mm`,
  `2', 3'6`) and Enter sets the size exactly, in the direction the cursor
  points. A tool draws on the face it starts on (the grid hooks to it) or on
  the bare grid. Tools emit a `Made` proposal (a plane, an outline, a depth,
  the node it is on), never a coordinate. What a tool is drawing is drawn
  by a lines pass over everything (`ses_wgpu::LinesPass`).
- **Designs** (`suite_draft::design`): the smallest piece of work: parts,
  elements, named values. A part's body is in its own frame (block x y z,
  rod d and length, profile corners and depth, holes), every size a
  boundary function (a length as typed, or a formula over the values). A
  part's place is one relationship: it sits on a face of another part
  (`face`, `at` along the face from its corner, `gap` off it, quarter
  `turn`s, `flip` into the face, `locked`, `source`). The first part with
  no place is where the design starts. `Design::solve` poses every part in
  exact integers (quarter turns only, so nothing drifts) and flags what it
  cannot place (missing part, a circle, a bad size). `Design::apply` turns a
  `Made` into a part and its place; sizes are written with
  `ses_units::exact` so they read back to the quantum. Place refuses a
  relationship that would go round in a circle.
- **Storage**: spaces 38 `design` (by project), 39 `design_part`, 40
  `design_element` (by design). Relationships are edges: `draft.sits_on`
  (placed part to the part it sits on, the numbers as attributes) and
  `draft.member_of` (part to element); `draft.in_design`, `draft.design_of`
  for containment. Routes `GET|POST /api/draft/projects/{id}/designs`,
  `GET|PUT|DELETE /api/draft/designs/{id}`. The window saves through the
  one save path (`keys::design`, `Doc<DesignDto>`); the scene is solved on
  the client from the document, so a typed size and a drawn one are the
  same edit.
- **Elements from parts**: check parts in the side panel and make an
  element; the scene shows elements over their parts (semantic zoom folds
  them).
- **3D mouse**: the desktop app reads a SpaceMouse straight from USB
  (`hidapi`, pure Rust on Windows and Linux, no 3Dconnexion SDK or driver
  needed) on its own thread and publishes readings through
  `ses_ui::devices`. The drafting window passes them to
  `Controls::six_dof`: object mode (the model follows the cap), turning
  about the point in the middle of the window, speeds scaled to the view,
  a speed slider in the window. Left button: everything in view; right
  button: look straight down.

Consequences: you can now start from nothing, part by part, and every part
is related to another from the moment it is drawn. Limits for now: faces
must be square to the part (no sloped faces yet), a profile's side faces
are its box's faces, holes only through a part's top or bottom, rods take no
holes, Place keeps the part's own way round (turn 0), removing a part hands
its relationship to the parts on it (they may move). No AISC shapes yet.
3D mouse: 3Dconnexion's driver settings do not apply (SES has its own
speed); on macOS their driver keeps the device to itself; Linux needs read
access to the device (udev rule). Axis directions come from the HID reports
and still need checking on aj's device. A browser build (no desktop) would
use 3Dconnexion's own web interface (3DconnexionJS) later.
