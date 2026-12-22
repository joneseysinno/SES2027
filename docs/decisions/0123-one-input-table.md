# 0123 One input table

Status: Accepted 2026-12-22 (aj: "the input table component, foundation to all other input tables").

Context: every table a person types into was hand-built: its own CSS, its own "Add" and "Remove" buttons, left-aligned headers with no explanation. The calculator form had one (`Kind::Table`), the load lists on seven sheets another.

aj's rules (2026-12-22):

* Headers are centred in their columns, each with an info button.
* Cells have rounded corners.
* There is always an empty row. Filling it makes a new empty row, so there is no Add button.
* Each row can be deleted, duplicated and linked.

## Decision

* `ses_ui::InputTable` (`crates/ses-ui/src/fields/input_table.rs`) is the only table for typed entries. Its cells are the existing inputs (`EngineerInput`, `TextEntry`, `ChoiceEntry`), so typing protection, units, math and expressions come with them (ADR 0033, ADR 0121).
* It holds no rows. It takes `columns` and `rows` and answers a `TableEdit` (`Add`, `Set`, `Expr`, `Duplicate`, `Delete`, `Link`, `Unlink`); the page applies it.
* **The first entry in the empty row makes it real**, not the last. Waiting for a full row would hold typed values nobody has saved. The other cells take the values shown grey in the empty row (`TableColumn::start`), which the page puts in.
* The empty row hands over when a cell is left, not per keystroke, and Escape throws the entry away. Its key carries over when it becomes real, so the cursor stays where Tab put it.
* **A row links to what the page offers** (`links`), as whole rows: the page fills the cells the link owns and marks them `locked`. With nothing to offer, the button is disabled and says why.
* Row buttons are out of the Tab order: Tab goes from the last cell to the next row.
* `fixed` shows rows that another table owns (`InputSpec::fixed_rows`): no empty row and no buttons.

* A blank name shows the tag the sheet's picture gives that row (`P1`, `W1`, `TableCell::placeholder`), so the picture needs no table of its own. With `path` each row has the id `ses_ui::input_id("/loads/2")`, and clicking a load's label in the picture goes to its row.

Used by: `CalcForm` for every `Kind::Table` (diaphragm, special concrete wall), and `LoadEntries` (wood beam, wood and concrete column, concrete beam, wood and special shear wall, retaining wall). In `LoadEntries` a row links to a building surface or a diaphragm line; this replaces the "Add a building load…" and "Link a diaphragm line…" menus and is stored as before.

Two fixes to what the cells are built on came with it:

* `EngineerInput` keeps its first text as the box's initial value for good. A new one showed up in a box that had the cursor but no typing yet, so the next key landed after it (`3` then `5' 6"` read 35.5 ft). Escape in a box that hands over on leaving (`live: false`) no longer hands the text over.
* `PageSave::use_follow` takes the document's expressions only when the document's own changed. It used to put the old ones back over an expression committed right after typing.

## Not yet

* ~~`LoadEntries` cells do not keep their expressions.~~ They do since [ADR 0125](0125-expressions-in-load-lists.md).
* Rows of a method's own tables have nothing to link to. That needs row identity, which JSON rows lack; it belongs with inputs becoming graph nodes.
* The other typed tables (seismic stories, member sheets, drafting, plans, rates, contacts) still use their own markup. Move each when it is next touched.
