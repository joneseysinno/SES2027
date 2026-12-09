# 0030 Steel shapes and lumber as part bodies; the Member tool

Status: Accepted 2026-12-09 (step 8; aj: "next step" after ADR 0029, which
named real shapes as the next pick).
Context: Parts could be blocks, rods and drawn profiles only. A W12x26 or a
2x10 had to be drawn as a block, so it neither looked right nor carried the
properties a check needs. `ses-steel` had nine W shapes without flange
sizes; `ses-wood` six nominal sizes.

Decision:
- **`crates/ses-shapes`**: a pure catalog. Steel: 1,349 AISC shapes (W, HP,
  S, M, C, MC, L, rectangular HSS, round HSS, Pipe) with the AISC Shapes
  Database values as packaged by steelpy 1.1.1 (PyPI, Apache-2.0; license
  kept in `data/`), trimmed to outline dimensions, weight, area, I, S, Z, r
  and J. Lumber: NDS standard dressed sizes by rule (2x-4x: 1/2" under up to
  6", 3/4" under from 8"; timbers 5" and up both ways: 1/2" under), props
  computed. Names fold the way people type them (`W12X26`, `w12x26`,
  `HSS6x6x1/4`, `HSS6.625x0.280`, `L4x4x1-1/4`, `2x10`). Outlines have no
  fillets or tube corner radii (drawing only; properties are the
  database's).
- **`Body::Section { shape, length, along }`**: a shape by name running
  `length` along its own x, y or z. Lying (x or y), its depth stands up off
  the face it sits on and its width is across; standing (z, a column), its
  width is along x and its depth along y. The window draws the real outline
  (I, channel, angle, tube with its inside cut, round tubes as cylinders,
  lumber as a rectangle). Up to / between (ADR 0029) change its length.
  No holes through shapes yet.
- **Member tool** (key W): the shape box in the tool bar (suggestions from
  the catalog), click the start and the end (or type its length): a beam
  lying on the face, centred on the line, along the grid. V switches to a
  standing column: click where it stands, type or pull its height; centred
  on the point. The first member of a design is drawn on the floor grid
  along x or y. New members get a default material by family (A992 for W
  and HP, A500 Gr C for HSS, A53 Gr B for pipe, A36 for the rest, DF-L
  No. 2 for lumber); people change it in the panel.

Consequences:
- A steel frame or a joist bay is drawn with the shapes it is made of, and
  each part knows its section properties for the checks to come.
- `ses-steel`'s nine-shape list and `ses-wood`'s `Nominal` can move onto
  this catalog later (not done here).
- Not done: fillets and corner radii, multi-ply lumber (`(2) 2x10`),
  I-joists, LVL and glulam sizes, rotating a shape about its length (a W
  on its side), holes and copes in shapes.
