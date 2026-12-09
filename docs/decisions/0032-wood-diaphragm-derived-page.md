# 0032 Wood diaphragm: loads by source, wall lines linked by label, flexible or rigid, a derived page with pictures in pods

Status: Accepted 2026-12-09 (aj asked for it; choices below are the
recommended ones and are open to aj's review in the PR).

Context: the wood diaphragm (method 1.1) already took any number of wall
lines and typed line loads (wind, seismic, earth) as a single plf with tip
loads, and treated every bay as a simple span. aj asked for a derived page
with pictures in the pods where a picture helps (geometry, a free body
diagram with the loads), earth, wind and seismic entry, and three or more
resisting wall lines.

Decision (method 2.0.0, major: numbers change):

* **Loads are entered by what makes them**, one table per kind, each row
  over all or part of the length (`from_ft`/`to_ft`, blank = whole length):
  wind `w = p·h + extra`; seismic `w = Cp·(q_D·W + w_walls)` with Cp the
  diaphragm force coefficient from the seismic sheet; earth is the top
  reaction of a wall spanning from a pinned base to the diaphragm,
  `R = γh³/(6L) + qh²/(2L) + extra`. Point loads replace tip loads and may
  sit anywhere.
* **Wall lines carry a label; shear walls link to their line by label**
  (`wall_segments[].line`), not nested inside it. Rigidity per line is
  optional (default: shear wall length on the line, or the depth if none).
* **One statics engine** (`ses_wood::diaphragm::lines`): any distribution
  produces wall-line reactions, then V(x) and M(x) come from equilibrium.
  Flexible = lever rule bay by bay (overhangs cantilever off the end bay).
  Rigid = `V·k/Σk + T·k·d/J` with inherent torsion and optional ±5%
  accidental torsion on seismic; walls in the other direction are left out
  of J (conservative for these lines). Envelope = both, larger force
  everywhere. Default flexible. A "Flexible or rigid?" step compares the
  diaphragm deflection with 2 × the wall-line drift (ASCE 7-22 12.3.1.3).
* **Combinations** add `0.6H − 0.6W` and `0.6H − 0.7E` (H at 0.6 where it
  resists, ASCE 7-22 2.4) since partial loads make sign matter.
* **Earth allowable fixed**: `(vn/2.8)×(0.9/1.6)`, the AWC/PWF basis
  (seismic nominal × 0.281). 1.1 used vn/2.0, 1.4 times that basis.
* **Zone A** is read off the shear diagram (every x where v exceeds the
  Zone B allowable), not a triangle formula.
* **The page is derived**: the input screen is `CalcForm` built from
  `describe::schema()` (the same description `GET /api/calc/methods/
  wood_diaphragm/schema` serves). Pictures come from the new
  `Method::views` (plan, free body diagram of the governing combination
  with V and M, basement-wall section) and are drawn in the pod whose
  group names them (`Group::view`). Results show per-line and
  per-combination tables derived from the outcome.

Not done (next): link wind p, Cp and dead loads to the project's criteria
(`Method::links`), feed wall-line reactions into wood shear wall calcs as
`calc.input` edges, let a wall line point at a building-tree wall node,
both directions in one run (would allow orthogonal walls in J), printing
the pictures.

Consequences: saved 1.x diaphragms upgrade through `migrate` (1.1 → 2.0
moves plf loads into the rows' extra plf and tips to point loads, segments
to `wall_segments` with A, B, C labels) and need the reviewed upgrade.
