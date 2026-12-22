# 0121 Engineer expressions are kept, with one units reader

Status: Accepted 2026-12-21 (EngineerInput plan, https://claude.ai/artifact/EkxjTUQSF6AC7VuhH3HGpf; aj: "lets execute it with the recommendations").

Context: an engineering number box took math (`12ft*15psf`) but stored only the number, so the paper trail of how the engineer got it was lost. SES also had two unit readers (`ses_ui::expr` and the drafting `ses_units`) that disagreed on `8'-6"`.

aj's rules (2026-12-21):

* Every engineering number is an `EngineerInput`, anywhere a person may want math. Most entries are plain numbers; the expression is the calculator and the paper trail.
* Text, choices and non-engineering numbers (counts, money, page numbers) use plain inputs that skip the parser.
* **Minus is always minus.** Feet and inches join by sitting side by side, spaced or compact: `8' 6"` and `8'6"` are 8.5 ft; `8'-6"` is 7.5 ft.
* A solver bubble shows the answer while typing.
* An expression that cannot be worked makes the whole sheet error, with the input clearly marked. No "keep the last good value".

## Decision

* **One formula language reads units**: `ses_formula::units` (units table, `Dims`, `Qty`, `read(src, field_unit, names)`, `explain`). `ses_formula::parse` (no units) is unchanged; `parse_with` turns unit literals into `Expr::Qty`. `ses_ui::expr` is a thin wrapper (`evaluate`, `evaluate_with`). The guard test lists both readers.
* **Expressions are stored on the run** beside its input, by input path: `CalcBody` field 15 `exprs`, `SaveNode.exprs`, `CalcNodeDto.exprs`, `SaveRun.exprs`, `RunDto.exprs`, `RunDraft.exprs`. The method still reads plain numbers.
* `ses_calc::exprs::apply(schema, input, exprs)` works every expression out in the order their names need and writes the numbers into the input. A name is another number input on the sheet (its symbol, else the last part of its path). Unknown names, wrong units and loops are `Problem`s.
* The server works expressions in before every save and **refuses** the save with the problems (`SesError::Invalid`). The page does not send a save while any expression is invalid.
* `EngineerInput` (number mode) takes `expr`, `on_expr`, `names`, `invalid`. A committed expression is handed over with its number; a plain number clears it. Idle, the box shows the number with an ƒ mark; focus shows the expression. Tab completes a name. The solver bubble reads `8 ft − 6 in = 7.5 ft (was 8)`. The info part has a **Worked** block (expression, numbers in, answer, names used). `invalid` marks the box `!`, explains below it, and shows the expression as typed.
* `ses_calc_ui::ExprStore` (expressions + problems) is provided by `use_page_save`. `CalcForm` hands each number input its expression and names, reworks every expression when an input moves, and fills `problems`. `ResultsPage` shows "The sheet is not run" with the problems and a "Show the input" jump instead of results.
* Prints: `Report::inputs_with` prints `= <expression>` under each worked number; `SheetDoc` takes the page's expressions.
* Plain inputs: `ses_ui::TextEntry`, `ChoiceEntry`, `NumberEntry` (digits, `$`, thousands commas only; `read_plain`). They are the same box underneath, so typing protection (rule 13), info part and locked state stay the same. `CalcForm` uses them for text and choice inputs.

## Consequences

* The 8 pages on `CalcForm` keep expressions now (wood beam, wood column, crane pad, wood diaphragm, concrete beam, concrete column, special shear wall, retaining wall). Hand-built pages and table cells still take math but keep only the number, until they move onto the same store.
* Expressions are kept in the stored unit, so not while a form shows metric. A linked input never keeps one.
* While a sheet is invalid the last save stays on the server. Closing the page then drops the invalid expression; the stored run is the last valid one.
* Names across sheets (`B2.reaction`), criteria values by name, and "suggest a link" (a typed number that matches a project value) are later steps. Criteria values that are linked into a sheet are already sheet inputs, so they can be named.
* **Drafting (`ses_units::parse`) still reads `3'-4"` as 3 ft 4 in.** Stored drafting text, the protos library and printed drawings use that spelling, and changing it needs a migration of stored values. It is a separate change.

Code: `crates/ses-formula/src/units.rs`, `crates/ses-calc/src/exprs.rs`, `crates/ses-ui/src/fields/engineer_input.rs`, `crates/ses-ui/src/fields/entries.rs`, `crates/ses-calc-ui/src/exprs.rs`, `crates/ses-calc-store/src/store.rs`, `suites/analysis-ui/src/page_save.rs`, `suites/analysis-ui/src/result_views.rs`.

## Update 2026-12-22 (aj, after testing)

* **Enter commits and leaves the box** in number mode.
* **Every number input has a name**, shown as a chip beside its label: its symbol, else the last part of its path without a unit ending (`/opening_ft` is `opening`). A clash takes the whole path (`roof_dead`).
* **Criteria values are names on every sheet**: `ses_calc::exprs::criteria_names` gives each project value the last part of its key (`pg`, `sds`, `fc`), or its whole key when that is shared (`surface_roof_dead`). The sheet's own names win. The page loads them from `/criteria/values` into `ExprStore::globals`. The server reads `values_of(project)` and uses `apply_with`.
* **Table cells keep expressions** (`/loads/2/w_plf`). Removing a row drops its expressions and moves the ones below it up (`ExprStore::remove_row`). This is why the wood beam page lost expressions: its loads are table cells.
* **Layout**: label right-aligned in the left half of the row, box in the right half, so stacked inputs line up. A fixed spot for the ƒ or ! mark and a minimum unit width keep the buttons aligned too. A number box is never narrower than about 8 characters.

## Update 2026-12-22: an entry that cannot be read stops the sheet too

An unknown name or a misspelt unit typed into a box was marked "Not saved", but it never reached `ExprStore::problems`, so the results of the old number stayed up. Only a stored expression that broke later stopped the sheet.

* `ses_ui::UnreadInputs` is a page's list of committed entries that cannot be read. Every number box below it puts itself on the list and takes itself off when it is fixed, put back with Escape, or gone. So table cells and hand-built pages stop as well, not only inputs that keep expressions. Text still being typed does not count.
* `use_page_save` and `use_project_criteria` keep the list, which covers every analysis and criteria sheet. `ResultsPage` shows "The sheet is not run", names each input with what was typed, and has "Show the input". The header and the pods show no ratios, and there is nothing to print.
* The entry never reached the input, so other inputs keep saving, and the stored run is the last valid one.
