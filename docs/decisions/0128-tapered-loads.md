# 0128 Tapered loads in the load table

Status: Proposed 2026-12-22 (aj: "we need an effective way to make tapered loads on the beam").

Context: a distributed load on the wood beam sheet was the same over its whole length. A hip, a wall at an angle, drifted snow or a gable wall had to be cut by hand into several uniform rows, each a little wrong.

## Decision

* **Three more kinds of load row, and one second value.** Where the taper is, is a choice of the row's Kind:
  * *Area, tapered width (psf)*: the load width runs from LW at From to LW at To. The pressures stay, so the row can still follow a building surface.
  * *Area, tapered load (psf)*: each load type has a second amount at To.
  * *Line, tapered (plf)*: the same in plf.
* **Why a kind and not a box that is always there**: most loads are uniform. Their rows look and Tab as before. The "LW at To" column shows only while a row uses it, and the second amount only in a row that tapers.
* **A blank second value is the same as the first.** Choosing a tapered kind changes no number until something is typed, and a forgotten box does not drop load unseen. Going back to a uniform kind drops the second values.
* **One thing tapers per row.** A width and a pressure that both taper make a parabola, which a straight line is not; that load is entered as a tapered line load.
* **A load that rises and falls is two rows** meeting at the peak (Duplicate, then swap the values).
* **Stored** as `TypedLoad::taper` (`width`, `load`), `width_to_ft` and `CaseAmount::to`, all left out when not used, so saved sheets read as before. The second value's column and expression path is the first one's with `_to` (`/loads/2/dead_to`), so it takes math and names like any cell. A list offers the kinds when its method says so (`LoadList::tapers`).
* **The statics are exact**: `ses_calc::continuous::Piece` has a value at each end, and reactions, support moments (three-moment equation), shear and moment are closed form. No strips.
* **`wood.beam` is 6.1.0.** No result of an existing sheet changes.
* **The picture draws the slope**, each tapered band on its own scale, with both ends in its label. The report gets a "Tapered loads" step with each load's two ends, its resultant and where that acts.

## Left

The concrete beam sheet takes only uniform loads over its whole span, and its own statics; it can take tapers when it moves to `ses_calc::continuous` (ADR 0127). Columns, walls and footings have no load along a length to taper.
