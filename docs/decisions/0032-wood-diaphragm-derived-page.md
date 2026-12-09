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
* **Earth allowable**: 2.0 changed it to `(vn/2.8)×(0.9/1.6)` and called
  the earlier vn/2.0 a bug. That was wrong: no provision requires 2.8 for
  soil. See the 4.0.0 addendum below; the basis is now the engineer's
  choice, wind (vn/2.0) by default.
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

## Addendum 2026-12-09: input fixes (method 3.0.0)

aj reported three problems after 2.0 shipped. Reproduced in the running
desktop app before fixing:

* **Wall position snapped back.** Table number cells parsed with no unit,
  so `25'` or `25 ft` failed to parse and the edit was dropped without a
  word. Cells now parse in the column's unit (`ses_ui::evaluate_expression`
  gained `lb`/`kip`), and a cell that still cannot be read keeps the typed
  text, turns red and says why. No generated table drops an entry silently.
* **Two zones would not take a Zone B schedule.** Zone B started blank
  (null), and a `<select>` with no matching option shows its first option,
  so picking "6 in" fired no change. Every generated choice now shows
  "Choose…" when its value is none of the options. `Method::edit` fills
  Zone B with the next lighter schedule and Zone A's length with what the
  loads need (rounded up to a foot) when two zones are chosen.
* **Changing the nailing did not move the ratio.** With two zones the
  Zone A length check (3.5) sat under the Sheathing chip, and its ratio is
  set by Zone B, not by the boundary (Zone A) nailing that aj changed. Zone
  A and Open front now have their own ratios, each pod shows only the
  ratios its inputs move, and a Zone B denser than Zone A fails 3.5.
* 2-1/2 in and 2 in nailing on 2 in framing gave a dead end (a generic "no
  table entry" error and no result). `edit` switches the framing width to 3
  in when they are picked; the lookup error, for the API and old saves,
  now says what to change.

Version 3.0.0 because ratios and one pass/fail changed; the input is the
same, so 2.0 → 3.0 migration is the identity.

## Addendum 2026-12-09: earth allowable basis is a choice (method 4.0.0)

aj pushed back on 2.0's earth allowable. SDPWS 2021 4.1.4 gives the ASD
factor ΩD = 2.0 for wind and 2.8 for seismic and says nothing about soil.
The 2.8 came from an inference about the old PWF basis (the seismic
nominal × 0.281), not from a provision, and calling the earlier vn/2.0 a
bug was a mistake. aj's practice treats earth as a sustained, non-seismic
load: vn/2.0 for the ASD factor, times 0.9/1.6 to move the 10-minute table
value to permanent duration (NDS Table 2.3.2).

* New input `earth_basis` in the Earth pod: **wind** `vn/2.0 × 0.9/1.6`
  (default) or **seismic** `vn/2.8 × 0.9/1.6` (conservative).
* Step 3.4 shows the chosen factor with the numbers substituted, and the
  Zone A length uses the same basis for Zone B's earth allowable.
* 4.0.0 because the default earth allowable rises by 1.4 against 2.0/3.0.
  The input migrates unchanged (an absent `earth_basis` reads as wind, which
  is also what 1.x used); saved runs go through the reviewed upgrade.
