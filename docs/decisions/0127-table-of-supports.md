# 0127 A beam sits on a table of supports

Status: Accepted 2026-12-22 (aj, 2026-12-22: "it will list all the supports for a beam and such. that way we can do a multi span beam").

Context: the wood beam sheet knew one opening and two ends (ADR 0080), so it could only check a simple span. aj asked for a bearing support table that other sheets can use too.

## Decision

* **`supports` replaces `opening_ft`, `left`, `right` and `same_ends`** (`wood.beam` 6.0.0): one row per support with its position, what the beam bears on and the bearing there. Two rows are the old simple span; each more adds a span. `overhang_left_ft` and `overhang_right_ft` run the beam past its end supports. The order of rows does not matter: supports are read by position and called A, B, C from the left, in the picture and grey in the table.
* **Positions run to near faces by default** (`positions_to`), so the second support's position is the opening a header is dimensioned by. Centre to centre is the other choice, as framing plans are dimensioned. Loads are measured from the first support.
* **The statics are shared**: `ses_calc::continuous` solves a beam on any number of supports (three-moment equation, exact for partial uniform and point loads) and knows nothing about wood. A concrete or steel beam sheet can use it as it is.
* **Loads are placed for the worst of each result.** Each case is solved on each span by itself, so the worst pattern is the sum of the parts that hurt. Live and roof live load are on or off by span (ASCE 7 4.3.3); snow runs through the cases of ASCE 7 7.5. A single span is simply loaded.
* **Bending is checked both ways** when there is more than one length of beam: over a support the bottom edge is in compression (`bottom_unbraced_ft`, blank = the longest span) and an unbalanced glulam uses its lower Fb.
* **An overhang's deflection limit** is over twice its length (IBC Table 1604.3).
* **Uplift is a note, not a failed check**: the sheet says how much to tie down.
* **Old sheets keep their numbers.** `migrate` moves the two ends into two rows. `Method::migrate_exprs` moves what was typed with them, and `Schema::named_cells` keeps `opening` as a name (`opening/2`) and adds `x1`, `x2`, ... Drawn members still feed `/opening_ft`; `Method::fill` writes it to the second support, because that address is stored on edges in the graph.
* **One correction to follow the NDS**: a point load within d of a support face counts in shear at x/d of itself (3.4.3.1(a)). It was left out whole.

## Checked

Against textbook coefficients, against every live load pattern tried one by one, and against a separate finite element model of the golden case with three supports and an overhang. The nine older golden cases give the same numbers as 5.0.0.

## Not yet

* The concrete beam and design aids still have one span.
* Supports are typed, not taken from the drawing: a drawn member feeds one span.
* No settlement, hinges or splices; Cb over an interior support stays 1.0.
