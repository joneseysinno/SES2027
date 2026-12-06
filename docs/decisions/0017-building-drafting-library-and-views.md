# 0017 Building drafting: a company library, 3D items, views as SVG

Status: Accepted 2026-12-06 (round 1). Superseded by 0018 (no stored
coordinates; one relational tree; 2D sheets only).
Context: aj wants a drafting suite like a drafting program: add
assemblies, elements and parts from a library into a drawing window, see
them as 2D views, and use SVG now for the pictures and later for the
documents, even once the screen moves to 3D (wgpu). The stored node must
hold the 3D model so that any view can be made from it. Boundaries are
functions (a floor's depth is joist depth + sheathing depth); ceiling and
flooring are finishes and never part of the building height; the height
comes from the members. A structural storey is a floor, deck or roof plus
the walls, beams and posts it bears on; non-bearing walls under it are
drawn lighter and can be turned on. Words follow IFC: assembly > element >
part (doc "SES drafting: discipline views as 2D SVG layers derived from
the graph", 2026-12-06).

Decision: `suite_draft::drawing`, pure Rust, used by the server and the
desktop alike.

* **Library items** (`item`): an assembly, element or part described once
  by parameters (numbers or formulas over the parameters above them) and
  pieces. A piece is a box written as formulas (`at`, `size`), with an
  optional tilt (rafters), spin, repeat (one record for a row of joists),
  `when` (optional finishes), role (structural, finish, other), plan style
  (office spec: joists dashed, beams and posts shaded, sheathing hidden),
  and `of` (a part of an element: plies of a beam, top plates of a wall).
  Formulas are a small language (`expr`): + - * / ^, min, max, floor,
  ceil, round, abs, sqrt, trig, deg, rad, pi, and `i` inside a repeat.
  z = 0 is the face an item bears on.
* **Built-ins** (`builtins`): I-joist and 2x10 floors, a deck, a 2x6 wall
  (plate height drives the stud length), a gable rafter roof, a built-up
  LVL beam (element of plies), a 6x6 post, a pad footing, and two single
  parts; plus a two-storey starter drawing with a deck on a beam, posts
  and footings.
* **Drawings** (`model`): items placed with a plan position and a turn.
  Each placed item carries its own copy of the library item, so editing
  the library never changes a drawing. An item that sits on others bears
  at the highest structural top among them; otherwise at its own
  elevation. Loops are flagged, never guessed. Only structural pieces set
  an item's top, so finishes never move what sits on it. Storeys, the
  bearing and reference walls of each, and the building height are
  derived.
* **Views** (`views`, `svg`): a view spec (plan of a storey, structural
  or architectural; elevation N/E/S/W with the story pole; 3D from the
  south-west) is worked out from the 3D boxes into a display list (groups
  per placed item with its id, shapes with style classes, notes). The
  desktop draws the list as SVG elements; `svg::to_svg` writes the same
  list as an SVG document (export, documents, and later sheets next to the
  wgpu screen).
* **Storage**: space 29 `draft_library` (company items; no project, every
  signed-in person reads them, admins, engineers and drafters change
  them; built-in keys are refused), space 30 `drawing` (one per drawing,
  `draft.drawing_of` its project), space 31 `drawing_item` (one per placed
  item, `draft.placed_in` its drawing). "Sits on" is a `draft.sits_on`
  hyperedge (upper, lower...), never a field. `draft.placed_from` links an
  item to the company library item it came from. Saves name the revision
  they start from; a stale save is refused (409) and the desktop merges.
* **API** (`/api/draft`): `GET/POST /library`, `PUT/DELETE /library/{id}`,
  `GET/POST /projects/{id}/drawings`, `GET/PUT/DELETE /drawings/{id}`,
  `POST /drawings/{id}/svg` (a view spec in, an SVG document out).
* **Desktop**: the Drafting department opens on Drawings (palette, view
  tabs, inspector, storeys and heights), with Library (editor with a live
  3D and elevation preview) and the field assemblies beside it.

Consequences:
* Changing a joist depth moves every view and the roof (tested: 11-7/8"
  to 14" lifts the ridge 2-1/8").
* Not yet: dragging in the window (positions are typed; adding with an
  item picked sets it on that item), drawings linked to the building parts
  of ADR 0013 and the framing systems of ADR 0015 (round 2: a floor part
  calls out a library assembly), openings, hips and trusses, sections,
  dimension strings beyond overall length, sheets with title blocks,
  hidden-line removal beyond painter's order, and the wgpu screen.
* The library is company-wide with no versions pinned in drawings; a
  drawing keeps its copy, so a library edit reaches a drawing only when
  the item is placed again.
