# 0086 A drawn model: levels, drawing with a prototype, members in the scene

Status: Proposed 2026-12-16 (Phase 1, PR 1 of the plan "Build systems and
details in the graph"; follows ADR 0083 to 0085).
Context: Phase 0 made prototypes, gestures and generators, but nothing
called them. A project had nothing to draw on, the drafting server had no
route to the library or to `protos::draw`, the wall's generators stood
studs the full height on top of one plate lying on edge, and the 3D scene
drew a drawn thing as one block.

## Decision

**A drawn model.** A project's drawn model is one thing of kind `model`
(library data in `building.kind`), inside the project's root. Its levels
are things of kind `level`: thin plates (1/16") on the model's top face,
lifted so their top face is at the level's elevation (kept as the
`elevation` prop, in quanta). Walls and floors are drawn on a level's top
face. `suite_draft::drawn` holds these rules and `sub_model` (the model
and what is in it, solved on its own so nothing else in the project is
"not related to any thing yet").

**Routes** (`/api/draft`): `GET /protos` (the library: values with who
says them, ports, draw-by, connection or not, checked), `GET
/projects/{id}/drawn` (levels, drawn things with their prototype, level,
member count and flags), `POST .../drawn/levels` (the first makes the
model), `POST .../drawn/draw` (a path or an outline in inches on a level,
through `protos::draw`), `GET .../drawn/scene`. Edits send the system
revision they started from; a stale one is refused.

**Generator options.** A generator may say `flat` (its section lies on
its wide face: width and depth swap), `at <axis> <value or formula>`
(where the first member starts; a repeat counts on from there) and
`length <value or formula>`. The 2x6 wall now lays a flat sole plate,
studs `stud_height` tall standing on it, and two flat top plates at
`height - top_plates * plate`. Stored as three more strings on the
generator's item record (old records read as before).

**Members in the scene.** `scene::from_things_with` draws a thing whose
prototype lays out members as those members (one box each, in the
thing's frame) instead of one block. Sizes come from
`drawn::section_size`: dressed sawn lumber (`2x6`, `(2) 2x10`) and TJI
I-joists by series. Sheathing and hardware are not sections; they are
left out of the drawing and flagged on the thing. Members are worked out
on every read, never stored (ADR 0084).

## Consequences

* The thin slice can draw: two levels, a wall path, a floor outline,
  framing in 3D. The window's tools (Phase 1b) only call these routes.
* Panels (sheathing) need a body of their own (a skin over a face), and
  joists are laid across a floor's bounding box, not clipped to a
  non-rectangular outline. Both are later steps.
* I-joist flange widths are typed in `section_size` until I-joists are
  catalog data with their documents (ADR 0053).
