# 0075: The audit textbook beside a sheet's results

Status: Proposed 2026-12-15

## Context

The audit textbook (ADR 0069) was only reachable as a print from a sheet or
on Analysis › Textbook. aj wants to read the code and math behind a number
while working on the sheet, without leaving it.

Rule 12 keeps two pages on a stage: inputs on the left, results on the
right, and no third page.

## Decision

* Every sheet's results page is a `ResultsPage` (`suites/analysis-ui`,
  `result_views.rs`). Its header has a **Results | Textbook** switch. It is
  the same page, so the stage layout does not change.
* **Textbook** shows the method's book (`SheetTextbook`, `textbook.rs`):
  the intro, then every topic with its equations, idea, derivation, why,
  assumptions, limits and hand check. Under **On this sheet** are the
  sheet's own steps that the topic explains (matched by the topic's
  `steps` prefixes), with the numbers currently on the sheet and SES's
  re-check. The numbers stay live as the inputs change.
* The verify boxes are the same marks as on the textbook page. A tick or
  untick works beside the sheet. "Does not agree" needs a note, so it is
  made on the full textbook page, which the pane links to.
* Offline, the pane shows the built-in book text without marks
  (`ses_book::preview`).
* All nine calculator workbenches and the eight criteria sheets (site, roof
  snow, building loads, seismic, wind, wind C&C, building criteria, building parts)
  use it. A new sheet uses `ResultsPage` for its results.

## Consequences

* A calculation and its theory are one click apart; the print stays the
  record of what was ticked when.
* Calculators with no workbench of their own (floor joist, wall stud,
  design aids) show their book on Analysis › Textbook only.
