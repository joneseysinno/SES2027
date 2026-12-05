# 0013 The building is connected parts; blocks are made from them

Status: Accepted 2026-12-05 (phase A: model, storage, migration)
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

Consequences:
* Phase B: a stack editor (quick starts, add story, add porch, add wing,
  overhangs in one click for all four sides or per side). Until then the
  block editor stays, and turns itself off when the parts hold something
  blocks cannot show.
* Phase C: checks that need parts (ice dams on eave overhangs, overhang
  and attached-canopy wind, porch sliding width, seismic weight from part
  dead loads). Overhangs and heels are stored but not yet used by loads.
* An attached roof is treated by the wind sheet as an enclosed block until
  phase C.
* A roof on walls of two foundations takes their bounding box: keep L
  shapes as two roofs for now.
* The `on` chain is the gravity load path for a later load takedown.
