# 0009 Building geometry is part nodes joined by step hyperedges

Status: Accepted 2026-12-05; storage superseded by 0013 (blocks are now made from parts)
Context: The building sheets (roof snow drift and sliding, seismic, wind)
need the building's shape: heights, roof forms, and where a high roof meets
a lower one. Engineers enter it on the criteria screens, so it has to be
quick to type, and the drawings have to follow the numbers.

Decision: The building is a list of plan blocks (`ses_criteria::Block`:
rectangle, eave height, roof form and pitch, ridge axis, parapet, stories,
the roof surface it carries). Steps are never entered; `ses_criteria::steps`
finds them from shared edges and edge heights. On the graph each block is a
node in space 24 `building_part` (compact CBOR, no relationship fields),
linked to the criteria node by `criteria.block` (attr `order`); each step is
a `part.adjoins` hyperedge (`upper`, `lower`; attrs side, length, height,
lu_upper, lu_lower). A save replaces the blocks like surfaces. Mean roof
height, slope and each step's height become shared values
(`building.mean_roof_height`, `building.roof_slope`, `building.step_height`).
The sheet's drawings (plan, elevations, a section per step) are
`ses_calc::View`s drawn by `SketchView`; dimensions point at block inputs.

Consequences:
* The roof snow sheet (phase 3) reads steps straight from the geometry,
  so a changed height moves the drift.
* Only rectangles and four roof forms for now; L-shapes are two blocks.
  Intersecting gables and valleys are not modelled.
* Older criteria revisions in History show today's blocks (as surfaces
  do; feedback F-10).
