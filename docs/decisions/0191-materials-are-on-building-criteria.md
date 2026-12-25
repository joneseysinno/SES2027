# 0191 Concrete and rebar strengths are on Building criteria

Status: Proposed 2026-12-25 (aj: "i think we should move materials to building criteria--off of site criteria"). Changes where 0008 shows them.

Context: f′c and fy sat at the foot of Site criteria. They are a choice for the building, not a property of the ground.

Decision: the Materials pod, its inputs and its two lines are on Building criteria. Allowable soil bearing stays in the Soil pod of Site criteria, though it is stored beside them (`materials.soil_bearing_psf`).

* What is stored does not change, so no project needs converting.
* The value keys (`material/fc`, `material/fy`) do not change, so every link from another sheet still holds.
* No number changes, so no method version changes.

Consequences: a one-page Site criteria print no longer shows f′c and fy; the Building criteria print does.
