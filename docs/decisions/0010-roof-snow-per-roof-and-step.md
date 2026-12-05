# 0010 Roof snow is worked per roof and per roof step, from the code library

Status: Accepted 2026-12-05
Context: The roof snow sheet gave one flat-roof value for every surface.
Drifts, sliding and unbalanced snow need the building (ADR 0009), and the
adopted edition changes the math (ASCE 7-22: W2 in the drift height,
windward drift width 8 times its height, no Is).

Decision: `ses_criteria::roof_snow` works each block (slope factor Cs,
balanced ps, the low-slope minimum pm as its own uniform case,
unbalanced snow on hip and gable roofs, windward drift at parapets) and
each roof step (balanced depth hb, clear height hc, leeward and windward
drifts, sliding snow). Every number is a formula of the adopted edition in
the code library (`Frame::eval` on `gamma`, `hd`, `hdw`, `hdc`, `wd`, `wdw`,
`pd`, `Cs`, `ps`, `pwu`, `pun`, `pus`, `wus`, `psl`); Rust only picks the
case (slope limits, narrow roof, hc/hb < 0.2, which edge sheds snow).
Drifts and sliding are added to ps, never to pm. The value Building loads
uses for a roof surface stays the larger of pf and pm. Sections draw the
snow at its depth (load / γ), so the drawing is the snow profile.

Consequences:
* Drift height, width and surcharge at each step, the unbalanced
  surcharge and sliding load are shared values calculators can link to
  (`snow.drift_load`, `snow.drift_width`, `snow.unbalanced_surcharge`,
  `snow.sliding`).
* Under ASCE 7-22 drift heights need W2 (Site criteria); without it the
  sheet says so and leaves drifts out.
* The new encodings are marked `?` until checked against the printed
  standards: Cs curves (non-slippery only), 7-16 Fig. 7.6-1 as a formula
  with lu at least 20 ft, 7-22 windward width (8 hdw, also when hd > hc),
  narrow-roof and sliding rules carried from 7-16.
* Not covered: adjacent separate structures (7.7.2), roof projections
  other than parapets, slippery roofs, intersecting roofs and valleys,
  rain-on-snow, ponding.
