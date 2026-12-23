# 0148 A footing says if its bars count

Status: Accepted 2026-12-23 (aj: analyze every system of a house; "SES
already has a base, perfect it"; follows ADR 0131 and 0138).

Context: the spread footing sheet had its steel, its column, its concrete and
its soil written in the code, took one-way shear as 2√f′c, and never asked if
the bars had room to grip. A house's footings are small: in a 24 in. square
under an 8 in. pedestal a #4 has 5 in. of room and needs 13. The sheet passed
them on steel that does not work, and could not check a wall footing, uplift,
a moment or a hold-down at all.

## Decision

* **One sheet for spot and continuous footings**, still `foundation`, version
  3.0.0. `ses_concrete::footing` does the work. A sheet from before opens as
  the rectangle it was.
* **Each direction is worked twice**, as reinforced and as plain concrete, and
  the stronger counts. Bars count only when deep enough, close enough, enough
  of them, and developed; between 12 in. and ℓd they count in part. The result
  says which it was and why.
* **Shear without stirrups is 8ρ^(1/3)√f′c** (ACI 318-19 Table 22.5.5.1).
* **The soil feels everything**: load, concrete and backfill, against a gross
  allowable, unless the engineer says it is net.
* **A point load on a wall footing is spread by the soil that is left**, not at
  45 degrees, and the stem and footing are checked as the beam that does it.
* **A hold-down turns the wall about its far end**, so at a corner half the
  wall's weight counts.

## What an engineer should know

* The sheet does not check settlement, the pedestal, its dowels, or the
  anchor's pull-out.
* A plain footing in Seismic Design Category D is allowed for detached houses
  of three stories or less (ACI 14.1.4). The sheet says so, and does not know
  what the building is.
