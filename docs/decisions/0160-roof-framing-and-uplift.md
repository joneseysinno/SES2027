# 0160 Roof framing and uplift is one sheet

Status: Accepted 2026-12-23 (aj: "we want to be able to analyze each member and every system"; the roof was the one system with no sheet).

Context: SES had criteria for roof snow and wind but nothing that carried them to a truss, rafter or tie. On a truss roof the engineer does not design the truss. The engineer has to know its reactions, the net uplift, the tie, and what the ledger or ridge beam does.

## Decision

* **One method, `wood.roof_framing`, with four kinds**: truss, girder truss, rafter with its ridge beam, and jack on a ledger. They share one set of loads and combinations, so they share a sheet.
* **Trusses are the manufacturer's.** The sheet gives their reactions by case, the uplift and the loads for the submittal, and says so. It never checks a chord or a plate.
* **Every arrangement of snow is a load set of its own**: balanced, unbalanced each way, drift, sliding, eave ice. Drift and sliding are each added to balanced snow, not to each other. Each ASD combination is run with each arrangement.
* **A member can run beside a step** as well as into it. It takes the mean drift over the strip of roof it carries. The first truss off a wall is the worst on many houses.
* **Uplift is 0.6W with 0.6 of a separate dead load** the engineer can lower. Overbuild and attic dead never count.
* **Corners are a second uplift** (zone 3), on the whole member: a safe bound that needs no zone map. It sizes the tie, hanger and rafter, and is not passed on to the beam or wall. Left blank, the sheet says corners were not checked.
* **Ties and hangers are tables** in `ses_hardware` from Simpson catalog C-C-2026. The sheet takes the first tie, from the least uplift value up, that holds the uplift with any lateral load.
* **The rafter follows the smallest size that passes** at its spacing until the engineer keeps one. The ridge beam is run through the wood beam check, not a second one.
* A ridge beam or a ledger must hold the top ends. Rafters held by ceiling ties push the walls out and are not this check; the sheet says so.

## Left

* Rafters with ceiling ties, hips and valleys.
* Girder hangers: the truss maker's.
* No engineer has checked the typed tie and hanger values against the printed catalog.
* The overhang uplift link uses `wind.cc_pressure` until the wind sheet's own overhang value (`wind.overhang_uplift`) is merged.
