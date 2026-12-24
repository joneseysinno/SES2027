# 0147 Start the missing lateral checks from the list

Status: Proposed 2026-12-23 (the follow-up offered to aj with ADR 0144).

Context: the lateral system's list (ADR 0144) says which walls are not checked. Each check had to be started from its own wall (ADR 0143).

## Decision

* **One button on the lateral list** starts a shear wall sheet for every wood wall in it that has no lateral check. It uses `WallChecks::start`, so the sheet reads the wall's length and height and joins it by `check.of`. A second press starts only what is still missing.
* **What the wall is made of decides.** Its design's role names the method that checks it, so a concrete wall, or a generic one not made from anything yet, is not offered a wood sheet.
* **A sheet each, not a shared one.** Each wall takes its own load, and a holdown reads its own wall's uplift. Make sheets (ADR 0049) still shares sheets among alike members, and leaves these alone.
* **No loads is not a pass.** A sheet with nothing on it passes, so the list says it has no wind or seismic load yet instead.

## Not yet

* Concrete walls, floors as diaphragms, and the bearing system.
* Loads: sharing a story's lateral load among its walls.
