# 0013 The building is connected parts; blocks are made from them

Status: Accepted 2026-12-05 (phase A: model, storage, migration; phase B: parts editor; phase C: overhang and porch loads)
Context: Blocks (ADR 0009) are boxes placed in absolute plan coordinates.
They are slow to enter (a porch is a whole block with its own x and y),
have nowhere for overhangs, and do not know that a roof sits on walls that
sit on a floor. aj asked for simpler parts, each describing one feature,
connected to each other so that everything is relative: "roof -> wall ->
floor -> walls -> floor -> foundation", with a porch roof attached to the
house and overhangs per side. A relative model is also what a drawing
reader can fill from scanned sets: it needs relationships and a few local
numbers, not exact coordinates.

Decision: `ses_criteria::parts`. A **part** is a foundation, floor, wall
(one per side, so an L or an irregular plan is more walls), roof (form,
pitch, ridge, heel, overhang per side, surface) or post line. A part holds
no position. **Relationships** place parts: `on` (upper sits on lower
parts; also the gravity load path), `attached` (a roof on a wall: below
eave, depth, start along the wall, width), `held` (an attached roof's free
edge on a post line), `beside` (a foundation against a side of another).
Only a root foundation may be locked (`at`); otherwise it is at the origin.
`Structure::resolve` places every part in passes; a part placed twice,
naming a missing part, or in a loop is flagged, never guessed.

The load sheets keep reading blocks: `Structure::blocks` makes one block
per roof (an attached roof becomes a mono block sloping away from its wall;
`Block.reversed` covers mono roofs falling toward +x or +y). So nothing in
the snow, wind or seismic numbers changed and no golden moved.
`Structure::from_blocks` turns blocks into parts (foundation, floor, four
walls per story with the eave split evenly, roof with the block's id, and
`beside` where a block shares an edge with an earlier one).

`BuildingGeometry { blocks, parts }`. A save calls `sync`: a building that
blocks describe fully (`block_editable`) follows its blocks, so a client
that edits only blocks still works; any other building follows its parts,
so a stale block list can never drop a porch. Clients call `blocks_edited`
or `parts_edited` after their edit.

Graph: each part is a node in space 24 `building_part` (CBOR `PartRec`),
linked by `criteria.part` (attr `order`). Relationships are edges:
`part.on` (one `upper`, one or more `lower`: a hyperedge), `part.attaches`
(attrs below_eave, depth, from, width), `part.held`, `part.beside` (attrs
side, offset), each with attr `order` so they read back in entered order.
`part.adjoins` steps are still derived on save, now between roof parts.
Criteria saved as `criteria.block` nodes are read as blocks and given
parts; the next save writes parts and removes the block nodes.

Phase B (the parts editor, `suites/analysis-ui/src/parts_editor.rs`):
the geometry screen shows the parts as a graph, one row per rank up the
load path (`Structure::ranks`: footings and posts at the bottom, roofs on
top), lines for relationships (solid sits on, dashed attached, dotted
held). Click a part to edit its numbers and connections, or connect it to
another part (`Structure::connect`, which says why a pair cannot take a
relationship). "Add" puts a part next to the selection connected the
obvious way (four walls on a floor, a roof on that story's walls, a porch
roof attached to a wall, a beam then posts holding it). Roof overhangs are
set for the gable ends or the eaves in one go, or per side. Starters:
one story, two story, and aj's house (ICF on a footing, 8:12 main roof
with gable-end overhangs, two 5:12 porch roofs on the upper walls level
with the eave, each held by a beam on posts). New parts: `Footing` (placed
under the foundation that sits on it; a foundation's own `on` carries load
only), `Beam` (held along an attached roof's free edge, holding posts), and
`FoundationForm` (slab, stem wall, ICF, crawl, basement). The block editor
remains, folded away, for simple boxes only.

Consequences:
* Phase C (done): blocks carry `overhang` and `porch`. Roof snow adds an
  ice dam load of 2pf on eave overhangs (7.4.5; warm roofs only, stated on
  the sheet). Wind adds the net uplift on a windward eave overhang (28.3.3
  GCp 0.7 underneath with Fig. 28.3-1 zone 2 / 2E on top; 27.3.3 Cp 0.8
  underneath when directional). A porch roof gives no story shear (no
  walls) and is loaded as a roof overhang: 30.11 attached canopies are
  flat canopies only. Seismic leaves porch walls out of the weight. The
  elevations draw overhangs. New library entries are marked `?`.
* Porches made easy (2026-12-05, from the Rickert set): beams and posts
  were hard to enter because `held by` only worked from the roof's side,
  standing posts on a footing silently dropped what placed them, and a
  porch took five steps. Now: `Relation::Holds` ("holds up") is the
  reverse of `held by`, and "beam sits on posts" is read as held by;
  posts' `on` (footing, deck floor, foundation) only sets their base and
  takes load (`carries_only`), never placement; a footing is placed under
  a post line as well as under a foundation. `Structure::add_porch`
  (editor: "Porch: roof, beam and posts") makes roof + beam + posts +
  footing on the selected wall in one go, with the main roof's heel.
  `PartKind::Posts { count, bays_ft, base_ft }`: posts centred on the line
  at the given spacings (`post_stations`), so `beam_spans` gives the
  beam's spans; stored in `PartRec` fields 16/17, base in `height`. An
  attached roof's high edge is wall top + its heel (like a roof on walls),
  and a beam or posts under a roof sit below its heel. The roof running
  past the beam is the roof's overhang on its free side
  (`set_past_beam`), its ends `set_porch_ends`. Starter `rickert` (38 x
  28 basement, 9 ft + 6 ft knee walls, 8:12, front/back 5:12 decks on 4
  posts each, post screws) is tested against the drawings (ridge 27'-10",
  post height within 3 in of 11'-5 1/2") and rebuilt by hand in a test.
* Overhangs now draw in the plan (dashed roof edge), in the elevations
  (the roof runs past the wall at its own slope on an eave, level at a
  gable end) and in the roof snow sections.
* Still open: C&C on overhangs and porch roofs, seismic weight from part
  dead loads (surfaces still give it), beam design from `beam_spans`,
  stairs and landings past the porch.
* A roof on walls of two foundations takes their bounding box: keep L
  shapes as two roofs for now.
* The `on` chain is the gravity load path for a later load takedown.
