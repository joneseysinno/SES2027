# 0232 One small, see-through dock at the bottom of a sheet

Status: Proposed 2026-12-26 (aj: the analysis buttons were not in a dock at the bottom; "make these smaller and transparent. should adapt to screen size"; "are other suites missing their bottom dock also??"). Refines the bottom edge in [0229](0229-every-suite-has-the-docks-of-the-3d-window.md).

## Decision

* **Two pages side by side have one dock**, in the middle of the stage: the inputs' commands end where the results' begin. It is CSS only (`.stage[data-pages="2"]` in `ses.css`); each `Page` still says its own `commands`. In a narrow stage the open page shows its own.
* **No boxes.** The dock is icons and words over the page. What the page shows fades out behind it (`.page:has(.page-dock)::after`), since bare words over a table of numbers cannot be read. It is not a mask on the page: that would cut the panels that open over it.
* **Its size follows the window** through four names on `.page` (`--cmd-h`, `--cmd-w`, `--cmd-icon`, `--cmd-type`): 46px high, 54px in a window of 1700 by 950 or more, 38px under 1100 wide or 700 high.
* **What acts on the whole page is in the dock**, not in a pod: the lookups on Site criteria, adding on Roof snow and Building loads, making member sheets, creating a planned project, rates, adding to the library. "Residential surfaces" replaces every surface, so in the dock it asks first.

## Not in the dock, on purpose

* A button that acts on one row stays on its row. My work, Review desk, Approvals, Schedules, the code library and Account have only those, or a form's own button, so they have no dock.
* The decisions on a review stay under the line that says which project they are for.
