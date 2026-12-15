# 0072 Roof snow is worked out roof by roof: typed roofs are nodes that may follow a drawn part, and ps of every roof leads the sheet

Status: Proposed 2026-12-15

Context: aj (2026-12-15): "roof snow needs to be refactored for the user to
be able to find the sloped roof snow load, p_s. right now we will enter
values in manually, but when we get the drawing up to speed, we will grab
most of the values from them."

The Roof snow sheet (ADR 0010) found ps only for blocks drawn in Drafting,
used one Ce and one Ct for the whole building, encoded only the
non-slippery Cs curves, and printed ps as one line among a dozen in each
block's pod, below the flat-roof factors. Without a drawing there was no
ps at all.

Decision:

* A roof is a `SnowRoof` (`ses_criteria::roof_snow`): name, the building
  part it follows (optional), shape, pitch, eave to ridge W, eave overhang
  (each optional), thermal condition (Table 7.3-2 row, or the sheet's Ct),
  roof R-value, ventilated, exposure (Table 7.3-1 column, or the sheet's
  Ce), surface (slippery and unobstructed or not), typed Ct and Ce.
  `roofs_of` gives the roofs the sheet loads: the typed ones, then every
  drawn roof no typed roof follows (as before, with the sheet's factors).
* A typed roof that follows a part reads each blank number from the
  drawing. Clearing a typed number hands it back to the drawing; this is
  how "grab most of the values from the drawing" happens without a
  migration.
* Storage (graph-first): one node per typed roof in new space 66
  `snow_roof` (numbered-field CBOR, enums keyed), `criteria.roof`
  (criteria, roof; attr `order`) and `roof.follows` (roof, building part
  thing). Not a field of the criteria record. Saves replace them like
  surfaces.
* Each roof gets its own Ce, Ct, pf, Cs, ps. Values published per roof:
  `roof/<id>/theta` (building.roof_slope), `w` (snow.eave_to_ridge), `ce`,
  `ct`, `r`, `slippery`, `cs`, `ps` (snow.sloped_roof), plus the existing
  unbalanced, parapet and ice lines. The per-roof pf is a sheet line only,
  so `snow.flat_roof` keeps one value and auto-linking still finds it.
* Code library: both editions' Fig. 7.4-1 now encode the slippery curves
  (7-16 knee 5/10/15°, 7-22 none at Ct of 1.1 or less, 10/15°), 7-16
  7.4.1's R-value condition for warm slippery roofs, 7-22 Table 7.3-2 rows
  (cold ventilated 1.2) and Table 7.3-3 (Ct by R-value and pg; SES
  interpolates both ways; R over 50 is 1.2), and the ice dam trigger per
  edition (7-16 R under 30 / 20 ventilated; 7-22 Ct under 1.1) as an
  `icedam` formula. All marked `?`. The 7-22 pm,max rows (25/30/35/40)
  were confirmed against ICC's published summary and lose their `?`.
* The page: inputs left (Roofs first, then Factors for every roof),
  results right with "Sloped roof snow ps" first: a tile per roof and a
  table of slope, Ce, Ct, surface, Cs, pf, ps, pm, uniform. The page
  subtitle names ps of each roof. Every input is an EngineerInput with its
  help in the info part and a where-used tree (`/roofs/<i>/<field>`).

Consequences:

* A 7-22 heated roof with no R-value takes Ct = 1.2 (most insulated row),
  noted on the sheet; a 7-16 roof with no R-value counts as warm for ice
  dams and is not given the slippery line.
* Sliding snow uses the upper roof's own pf and the 1/4 on 12 limit when it
  is slippery.
* Open for aj: 7-22 Ct of exactly 1.1, curve (a) or (b); table numbering
  7.3-2 vs 7.3-3 for the R-value table; the 7-22 ice dam trigger.
