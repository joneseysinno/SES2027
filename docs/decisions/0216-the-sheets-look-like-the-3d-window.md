# 0216 The sheets look like the 3D window

Status: Proposed 2026-12-26 (aj, about the analysis sheets: "Can we change out up to match ses-draw", read as "our UI")

Context: Drafting is one dark window with see-through icons at its edges ([0187](0187-one-window-for-drafting.md)). The analysis sheets were white, with a navy tree always beside them and a row of pills on top, so going from a beam in the model to its sheet looked like going to another program.

## Decision

* **Colors by name.** `Suite { drawn: true }` sets the window's colors (dark panels, soft white words, gold for what is picked) on the names in `ses.css`. A screen never writes a color of its own; it uses `var(--card)`, `var(--field)` (a box a person types in), `var(--on-accent)`, `var(--ok)`, `var(--bad)` and the rest. The other suites keep the light set.
* **The ribbon is a rail.** `Suite { rail: true }` puts its buttons down the left edge as icons. Each shows its name when pointed at and opens its list beside it. A gold edge says the open sheet is in that list.
* **The project tree slides over the page** from the menu button, as in Drafting, and closes when a sheet is chosen. The sheet has the 272 px. The Engineering home page keeps the tree beside it (`docked`).
* **Paper stays white.** Pictures and the one-page, detailed and audit views are what gets printed, so they look like paper on the dark page, as a PDF sheet does in the 3D window. The dark colors are under `@media screen`: nothing printed changes.
* **A narrow screen folds as in [0219](0219-pages-fit-a-phone.md)**: its strip and rows take the place of the rail, in these colors.
* The code library and the audit textbook take the colors and keep their ribbon of words.

## Consequences

* The layout of a sheet (0030, 0055), its boxes, Tab order and live pictures are as they were. Two pages fit side by side in a window 272 px narrower than before.
* A new icon button in the rail needs an icon (`RibbonLink { icon }`, `RibbonMenu { icon }`).

## Not done

* The dock of commands along the bottom, two-letter commands and the wheel: a sheet's commands stay in its header.
* Projects, planning, invoices and the library stay light.
