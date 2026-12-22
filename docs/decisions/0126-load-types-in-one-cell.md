# 0126 Load types in one cell of the load table

Status: Accepted 2026-12-22 (aj: "this table looks almost like the current load table except I want to put load types nested in 1 cell with another table").

Context: a load list had a column for each load type (D, L, S, Lr, W, E). Most cells were zeros, the columns were narrow, and a row did not read as one load with its types.

## Decision

* A cell of `ses_ui::InputTable` can hold a small table: `CellKind::Amounts` (the types on offer) and `CellValue::Amounts` (one `AmountLine` for each type the row carries). It is drawn by `crates/ses-ui/src/fields/amounts.rs`.
* It follows the outer table's rules (ADR 0123): there is always an empty line, the first entry makes it real, and there is no Add button. An amount typed first takes the type shown grey, the next one the row does not have. A type picked first makes a line at 0. Tab out of the empty line goes to the next empty line.
* A type is on a row once, so a line offers only the types no other line has. A line can be removed; duplicating one has no meaning.
* **An amount is edited as if its type were a column** (`TableEdit::Set`, `Expr` and `Add` with the type as `col`). Two edits are new: `Retype` and `Clear`. So stored rows (`TypedLoad::cases`) and expression paths (`/loads/2/dead`, ADR 0125) are what they were, and saved sheets open unchanged.
* Lines keep the order they were entered in, which keeps the cursor in place. Each shows its unit, since the unit follows the row's kind or the type.
* A linked row lists what its source gives, read only and without zeros.

`LoadEntries` uses it on all seven sheets with a load list.

## A method's own table (2026-12-22)

The special concrete wall's gravity "Point loads" is a `Kind::Table` with a field for each type (`dead_kips`, `live_kips`). `InputSpec::nested("Load types")` draws the columns with the same heading as one such cell. Rows are stored as before: a type the row does not have is 0, and changing a line's type moves its number (and expression) from one field to the other. Since a 0 cannot say that a type was just picked, `CalcForm` remembers the lines touched on the page (`LineOrder`), which also keeps a line in place while its amount passes 0.

## Folded to one line (aj, 2026-12-22)

aj: "when we blur the load input cell, the nested table should be condensed into 1 line like the label of the load in the picture".

* A cell nobody is in shows `D 15, L 40 psf`, written like the pictures: thousands commas, and the unit once for the amounts that share it. An ƒ says one of them was worked from an expression; pointing at it shows which.
* A click or Tab opens the lines with the cursor in the first amount. Leaving the cell (a click elsewhere, Tab past the last line, Enter) folds them.
* A cell with an entry that cannot be read stays open, because that entry stops the sheet and has to be seen.
* A linked row is always folded, since there is nothing to type.
* The empty row, and a row with no types yet, keep their one empty line.
