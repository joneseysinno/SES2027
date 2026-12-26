# 0215 Pictures beside the seismic inputs

Status: Proposed 2026-12-25 (aj: "Yes", to the same live pictures on seismic, snow and building criteria as the wind pages have)

## Decision

* **The seismic page and the Seismic group on Site criteria have live pictures** (`ses_criteria::seismic_input_views`), with the behaviour of ADR 0197: beside the boxes or over them, the box in hand lights its place, a click on a size goes to its box. The page parts are shared in `pictured.rs`.
* **Site criteria** shows the ground motion on its way up: SS and S1 in the rock, SMS and SM1 over the soil, SDS and SD1 at the building, then the design spectrum.
* **The seismic page** shows the building's period on that spectrum, the shear walls with R and ρ, and the free body: the force on each level and the V that holds it.
* **The story table shows its weight where it is typed**: the levels as bars to one scale, then over each level's rows one bar a component. The table is long, so one picture at its top would scroll away.
* **A value not known shows its name**, never a number nobody entered.

## Left

* The component table of a drawn building is still on the results page, without a picture of its own rows.
