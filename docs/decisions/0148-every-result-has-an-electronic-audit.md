# 0148 Every result has an electronic audit

Status: Accepted 2026-12-23 (aj: "we want a one page result that would be good for the calc package, a detailed result that would show every little calc, code applied, detail and an electronic audit result. the wodd beam header is our closest to that format read and perfect it").

Adds to ADR 0132. The three views stay; the wood beam is the sheet the others copy.

Context: the one page gave ratios twice and no demand, capacity or code basis. The detailed view named results whose working was hidden (the load combinations, the moment, the design shear). The audit view was a book for two engineers, and nothing recorded what a computer had already checked.

## Decision

* **A method hands over the working, not only the steps.** `ses_calc::work::Work` gains five optional parts: `basis` (the codes of this run), `checks` (demand, capacity, ratio, combination and clause of each limit), `passes_on` (what goes to the member below, by case, unfactored), `diagram` (one picture beside the elevation on the one page) and `second` (a number found again by another method). Tables that belong to a step go in `tables` and print under it.
* **The electronic audit** (`ses_report::audit`) is a part of the result graph (`Kind::Electronic`). Each time a page is made it works the printed arithmetic again, divides each check again, holds the verdict to the checks, compares the second looks, sums the free bodies, looks up every citation in the code library, and lists the values the engineer replaced. Each line is *agrees*, *differs* or *engineer*: what a computer cannot settle is named, never passed over.
* The one page prints its result in one line, in red if anything differs. The audit view opens with the whole record, and it saves as a JSON file with the inputs, so the same run can be repeated later.
* **It is not the two engineers' audit** and never counts as one of them.
* **A second look is a different method**, not the same code run twice. The beam's comes from a direct stiffness model (`ses_calc::stiffness`), while the sheet uses statics and the three-moment equation.
* A sheet in the settled form joins `SETTLED` in `crates/ses-report/tests/audit.rs`; from then on every recorded case must agree. That list may only grow.

## Found by it on the first day

* The adjusted values cited NDS "4.3.1", which is a table, also for glulam and LVL (5.3 and 8.3).
* LVL design values cited the NDS instead of the maker's guide.
* Older sheets print unit slips: floor joists "12 psf × 16 in / 12", and shear transfer "134 lb × 12 / 6 in.". Their own threads fix them.

## Wind on a beam (`wood.beam` 7.0.0)

The sheet drew wind and did not check it. A porch roof is lifted, so every ASD combination with wind is now worked, up and down: bending (with the bottom edge unbraced when the beam is lifted), shear, bearing, and the net uplift at each support. Wind goes down to the post with the other cases. Found on the Bailey porch beams (S-2, B2-11 and B2-12), which are recorded with the rest of that sheet's beams in `crates/ses-calcs/src/bailey_beams.rs`.

## Left

* `floor_joist`, `wood.shear_transfer`, `retaining_wall` and `concrete.special_shearwall` have lines that differ.
* The audit reads printed text, so an equation in words is not worked again. It says how many equations it read.
