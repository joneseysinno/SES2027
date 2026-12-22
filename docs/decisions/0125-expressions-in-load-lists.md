# 0125 Expressions in the load lists

Status: Accepted 2026-12-22. Finishes ADR 0121 for the load lists (aj, 2026-12-21: "wood beam lost expression").

Context: a number cell keeps what was typed (`12'/2`, `pg*0.7`) only if `ses_calc::exprs` can find the cell from its path. Load rows could not be found: a row keeps its magnitudes as a list of cases (`cases: [{load, value, unit}]`), a case may be missing, zero widths are not stored, and the unit depends on the row (psf on an area load, lb on a point load). So every load list kept only the worked number.

## Decision

* **A method's schema describes its load lists as data**: `Schema::loads`, a list of `ses_calc::loads::LoadList` (path, magnitude columns with their units, and what a row goes by: `RowRule::Same`, `Kind` or `Place`). The page draws the table from it and the page and the server work the expressions with it, so the two cannot disagree. It replaces the column lists each page kept.
* **A load cell goes by `/loads/2/dead`**: list, row, column. The column is a load type or `width`, `x`, `from`, `to`, `height`. It names the cell; it is not a place in the JSON. `LoadList::cell` finds the number and its unit, `LoadList::write` puts it back, adding a missing case.
* `exprs::apply` answers places in the JSON (`/loads/2/cases`), so a page sets them the way it sets any input.
* **A cell the row does not use is skipped**: x on an area load (writing it would turn the row into a point load), and the magnitudes of a linked row, which are its source's. Linking a row or changing its kind forgets those expressions.
* A changed kind changes the unit. An expression with a unit of its own (`15 psf` on a row that is now a point load) is then invalid and stops the sheet, as anywhere else.
* `ses_calc_ui::use_exprs` works a page's expressions out. `CalcForm` calls it; the wood shear wall, whose form is still built by hand, calls it itself. Its schema has no groups: the load list, and `L` and `h` as names.
* "Show the input" on a stopped sheet goes to the table when the problem is in one of its cells.

`crates/ses-calcs/src/load_lists.rs` runs an expression through every column of every load list of every method, up to the result.

## Not yet

* The printed sheet shows the expression under single inputs, not under table cells or load rows.
* The other number inputs of the wood shear wall page keep no expressions; that comes with moving it to `CalcForm`.
