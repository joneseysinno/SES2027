# 0150 The joist sheet runs on the beam engine

Status: Proposed 2026-12-23 (aj asked for a sheet for every member with a one-page, a detailed and an audit result, "the wood beam header is our closest to that format").

Context: the floor joist sheet had its own small check: one simple span, a uniform load, full shear, no bearing. The beam sheet already had clear spans and bearing, several spans and overhangs, every NDS factor with the engineer's own values, sizing first, and the three results. Its I-joists used stiffnesses 5 to 20% higher than the maker publishes.

## Decision

* **A lumber, LVL or LSL joist is a beam.** `ses_wood::floor_joist` turns the sheet into a `WoodBeamInput` whose first load is the floor over one spacing, and runs `check_beam`. One set of NDS math, one page graph, one set of pictures. The beam input gains `spacing_in`: at 24 in or less the member takes Cr.
* **An I-joist is checked against its maker's values**, on one simple span under the floor load: moment, shear, end reaction at the bearing provided, and deflection with the maker's shear term. It has its own page. More spans or a wall across it are refused with the reason.
* **I-joist values live in the code library** (`weyerhaeuser-esr-1153.code`), marked `?` until checked. Drafting's joist check reads the same rows, so its deflections changed too.
* **Added for a floor:** least bearing (IBC 2308.8.1), the line load on each support by case, the longest clear span at 12, 16, 19.2 and 24 in, and the natural frequency as advice that never fails a joist.
* `floor_joist` is 2.0.0. A 1.x sheet keeps its design span, loads and joist: clear span is the old span less the least bearing.
* A book may take topics from one above it (`from wood.beam : bending shear`), so the shared math is explained once.

## Not yet

* I-joists over several spans, web stiffeners and holes.
* Notches in lumber joists (NDS 4.4.3).
* The hanger is not picked here; the reaction is.
