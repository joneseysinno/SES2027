# 0072 The seismic sheet takes W from a story table of components × areas

Status: Proposed 2026-12-15

Context: aj (2026-12-15): "Seismic building sheet needs to allow the user to
select component(s) from building loads and enter the area of component to
determine the effective seismic weight going into the story. this is the
current spreadsheet i use to calculate the story seismic weight. i then plug
that weight into another program to find the ELF forces per story. we want
to combine those into 1."

The office spreadsheet ("Seismic Story Weight") has a component load table
(Dead, Live, Snow per component; effective psf = D + snow factor × S, the
Utah 2021 formula max(0.2, 0.2 + 0.025(A − 5)) applied whatever pf is) and,
per story area, rows of component × tributary area summed into a story
weight. The seismic sheet already had ELF (12.8) and 12.14, but took weight
only from the drawn blocks.

Decision:

* `SeismicBuildingCriteria.weight_from`: `building` (the drawn building, as
  before) or `stories` (the story table). Existing projects keep `building`.
* The story table is levels (name, height above the base hx) and rows (a
  Building loads surface or a typed psf, a tributary area, a note, a
  storage flag). A row's seismic psf is the surface's dead load plus the
  12.7.2 shares for its kind, each from the code library in the adopted
  edition: roof snow `pws` on roof surfaces (the Utah amendment where it
  applies), partitions `pwp = max(pp, 10)` on floor surfaces when a
  partition load is entered, 25% of live `pwl` on rows marked storage.
  Levels at or below the base, and rows without a component, area or level
  height, are listed and left out of W.
* Graph first. A level is a node in space 67 `story_level`
  (`story.level` to the project, attr order); a row a node in space 68
  (space 68) `story_item` (`story.at` to its level, `story.uses` to the Building loads
  surface node). Records hold only what was typed. Both are
  content-addressed by (project, id), so a row keeps one node for life and a
  later Drafting measurement can link to it. They belong to the project,
  like picks (ADR 0047): an older criteria revision shows today's table.
  The criteria record no longer carries levels or rows.
* wx per level is published as a shared value (`seismic.wx`); the sheet
  prints Cvx and Fx per level by name. The where-used tree reaches the
  table's cells (`uses.rs` now walks list rows in a pointer).

Differences from the spreadsheet, on purpose (the code wins):

* Snow joins W only above the edition's threshold (pf > 30 psf in ASCE 7-16
  and Utah IBC 2021; pf > 45 psf at 15% in ASCE 7-22 and Utah IBC 2024). The
  spreadsheet added it at every pf.
* Partitions (item 2) and storage (item 1) are added when entered.
* The spreadsheet's wall-line seismic sheets use Cs × weight; ELF level
  forces are Cvx V, larger than Cs wx at upper levels.

Consequences: goldens for every method whose input embeds the criteria
re-recorded for the new default fields (no numbers moved); new golden
`seismic_building/story_table`. Not done: area links from Drafting, the
12.14 count of stories uses the table's levels in W, and diaphragm forces
Fpx (12.10.1.1).
