# 0131 Sizing options are picked on the input page and printed with the results

Status: Accepted 2026-12-23 (aj: "whenever we give the user sizing options,
it needs to be on the input page--user selects. each option the user gives
must be in the results so we can print the results in the calc package")

Context: the wood beam, wood column and concrete column sheets each had
their own sizing table, on the results page. Results held controls that
changed the inputs. The sections offered to the contractor (ADR 0079)
printed as one line and a ratio, so a calculation package did not show that
they work. The columns could not offer any.

## Decision

* **Picking is an input.** A sizing table, "Use", "Follow Suggested again"
  and "Use optimized" sit on the input page, in the pod whose inputs decide
  them (`CalcForm`'s `after`, drawn below that pod's inputs). The results
  page shows; it never picks.
* **One table**: `SizePicker` (`suites/analysis-ui/src/options.rs`). Each
  row has *Use* (this is the sheet's member) and *Option* (the contractor
  may build this too, up to six). The row on the sheet and every ticked row
  always show, also when the list is short, and so does a ticked section
  whose family is no longer tried.
* **Every ticked option is worked in full**, live, with the sheet's inputs
  (`use_picked`), and is data on the sheet's document
  (`SheetDoc::options`, `ses_report::OptionSheet`: label, ratios, summary
  rows, steps with pictures).
  * Results page: an *Options* pod with every check of every member side by
    side, then each option's own results and steps.
  * Summary print: that table. Report: the table and each option's results.
    Detailed: every step and picture of each option, on its own pages.
* **Options are kept as before**: edges to shared option nodes (ADR 0079),
  never a list in the input, never with a stored result. One that stops
  working after a load change says so on the page and in print.
* **A choice is only the fields its member uses** (`Method::choice`,
  `Method::with_choice`). A glulam's choice no longer carries the plies the
  sheet happened to hold, so the same glulam is the same option on every
  sheet, and changing the sheet's member does not untick it. Options saved
  before read as the same member.
* **`wood.column` and `concrete.column` declare a choice**, so they take
  options and have a schedule by mark. No number changes, so no version
  changes.

The concrete column's sizing table now uses the project's ASCE 7 edition,
as its check already did.

## Left

* The retaining wall already compares its two designs on the input page and
  has no list of sizes to tick. Its results page still switches between the
  two designs, which is a view, not a pick.
* The audit textbook prints the sheet's own member only.
