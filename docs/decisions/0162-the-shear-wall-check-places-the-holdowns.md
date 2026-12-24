# 0162 The shear wall check places the holdowns

Status: Accepted 2026-12-23 (aj: "that depends on analysis. we do a lot of
perforated and force transfer around openings methods. so it is not automatic.
we seldom do segmented. so have the analysis place them"). Follows ADR 0135
and 0143.

Context: a holdown or strap detail put one at each end of its wall, whatever
the wall's check said. A segmented wall needs them beside its openings too; a
perforated or force-transfer wall does not.

## Decision

* **The sheet's method says where.** `WallCheck.holds` lists each place and its
  own tension. Perforated and force-transfer walls act as one length: the two
  ends. Any other method holds both ends of each full-height length.
* **Drafting only lays them there.** No rule in drafting adds one at an opening.
  With no check yet they are shown at the wall's ends, and the panel says so.
* **None where nothing pulls up.** When the checks are complete, a place with no
  uplift gets nothing. A typed uplift is for every place.
* **A wall above adds its pull at the place under it.** When it pulls where the
  wall below has nothing, no total is given and the panel says where and how
  much. How that load gets down is the engineer's to say.
* **One product for the detail**, picked for the place that asks most.
* **The sheet's openings are compared with the drawn ones**, from either side of
  the wall: a sheet that looks at it from the back is turned around. When they
  differ, the detail says so and still follows the sheet.

Nothing is saved: places are read from the check each time the model is.

## Not yet

* The straps and blocking at the corners of a force-transfer opening are not
  drawn.
* A started sheet does not take the drawn openings by itself.
* The sheet's own holdown pick (ADR 0150) is not taken as the detail's.
