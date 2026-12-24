# 0155 Wind on a house: steep roofs, overhangs, porches

Status: Proposed 2026-12-23
Context: aj asked for analysis sheets that cover every residential wood
project, with the Bailey house as the worked example. Run on that house,
the two wind sheets (ADR 0012, 0074) left out or understated loads a house
always has.

## Decision

* **The push on a sloped roof is in the shear.** Zones 2 and 3 act on the
  roof's upright projection, added when they add, left out when they pull
  back. The minimum counts 8 psf on that projection beside 16 psf on walls.
* **The least horizontal dimension is the building's.** Blocks within 1 ft
  stand together; the rectangle around them gives it. It can be typed. It
  used to be each block's own, so a 12 ft wing was not low-rise.
* **A load along the roof diaphragm** (`w_ns`, `w_ew`, plf, concept
  `wind.diaphragm_line_load`): the top half of the top story and all above.
* **Net roof uplift** (`up`, `upE`, concept `wind.roof_uplift`, positive
  up) beside the outside pressures.
* **Porch roofs use the house's mean roof height**, not their own eave.
* **C&C on gables and hips over 7° to 45°**, on overhangs (roof zone plus
  wall, 7-22 section 30.7) and on open porch roofs, each net uplift with
  concept `wind.overhang_uplift`. Not less than 16 psf either way (30.2.2).
* **The three results of ADR 0148.** Checks are the limits the low-rise
  procedures rest on (h, least width, roof slope). Loads by block go on the
  one page. The second looks take another route: velocity pressure from the
  weight of air, shear by strips of each face, uplift from the roof's two
  sides, coefficients read on the figure's log scale. Both methods leave
  `NOT_YET` and join `SETTLED`.

## Where the new coefficients come from

ADR 0074 asked for the printed figures, not memory. Nobody here had them
open, so every new figure keeps its `?`:

* 7-22 Fig. 30.3-2B to 2G: a published MIT-licensed encoding
  (oasiseng/roof-wind-calculator) whose author checked it against the
  figures, commentary equations and errata. A test gives back 14 values of
  2024 IRC Table R301.2.1(1).
* 7-16 Fig. 30.3-2B to 2F: worked back from 2021 IRC Table R301.2.1(1). It
  stops at 100 ft², so that value is held for larger areas.

## Not covered

Single-slope roofs over 7° that are not porches, wind across the ridge in
the directional procedure at 10° or more, overhang curves at 7° or less,
7-16 hips over 27°, torsional cases. The sheets say so where it applies.

## Consequences

* Shear on roofs over about 25° goes up. Both methods go up a version.
* Keys: `wind_cc/{block}/roof_framing/{rp,1,2,3}`, `roof_cladding/..`,
  `overhang_framing/{1,2,3}`, `overhang_cladding/..`. On a porch block
  `roof_framing` and `roof_cladding` are already net uplift.
