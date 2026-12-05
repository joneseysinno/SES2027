# 0008 Criteria sheets read the code library in the project's adopted frame

Status: Accepted 2026-12-05 (phase 1 of the criteria redesign)
Context: Design criteria were six thin sheets over one blob. Equations and
tables were Rust match arms labelled "ASCE 7-22" while snow used ASCE 7-16
math (finding F1). The code library (ADR 0006/0007) now holds both
editions, their formulas, tables and adoption bundles. aj asked for one
site sheet with pods and one sheet per building topic, each with drawings
that follow the building (design doc: claude.ai artifact 6eJdXqZCpc3u37RBTBozLr).

Decision: a project adopts a model code edition (`ses_criteria::Adoption`,
IBC 2021 or 2024). Sheets evaluate in a `ses_criteria::Frame` over a code
library `Catalog`, asking by output symbol ("the formula for pf", "the table
for Ie") rather than by clause number, so the same sheet code follows each
edition (7-16 §7.3.4 vs 7-22 §7.3.3, Is or no Is). Every sheet line carries
a `Cite`; a line with a quantity concept is also a shared value node.

* Site criteria is one sheet of pods: location and code, snow (pg, W2),
  wind (V, exposure, Kzt, Ke from elevation), seismic (USGS), soil (IBC
  Table 1806.2 presumptive or geotech report), rain and ice, materials.
  The old Seismic and Wind (site) ids open it.
* Roof snow is the first building sheet. Drift, unbalanced and sliding snow
  follow; building geometry is in [ADR 0009](0009-building-geometry-as-part-nodes.md).
* Graph: `project.adopts` (project, bundle) and `value.cites` (value,
  provision) edges, both content-addressed targets (`ses_codes::ids::bundle`,
  `ses_codes::ids::provision`). The server evaluates values in the frame of
  the database copy of the library, so a row corrected on the verify screen
  is the row used; screens preview with the shipped release.
* Allowable bearing stays stored as `materials.soil_bearing_psf` (value key
  `material/q_allow`) so calculator links hold. Picking a Table 1806.2 row
  sets it; the server never overwrites an entered value.

Consequences: switching IBC 2021 to 2024 re-evaluates every value and moves
its citations; F1 is fixed. Under 7-22 the low-slope minimum pm = min(pg,
pm,max) is still folded into pf with `max` (as before) and the pm,max rows
are `?` in the library, so roofs with pg near pm,max now show pm governing
(for example pg 30, RC II: 30 psf where 0.7 pg is 21). The library treats pm
as a separate load case; the roof snow sheet should split it out per roof
slope in phase 3. `LibraryCache` now reads back every stored quantity, not
only the Rust seed's, so document-library concepts (wind.kzt, soil.*) can be
values. Still to come: office-level default value nodes, `value.from`
provenance hyperedges, building geometry and its sketches.
