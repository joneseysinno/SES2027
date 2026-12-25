# 0194 Hip roofs on trusses

Status: Proposed 2026-12-25 (aj: "on a hip roof, we usually have a hip girder truss at approx 8' in with jack trusses to it with the corners handstacked out").

Context: decision 0189 drew a hip only on rafters, and brought its load to all four walls as a flat roof does. The office's usual hip lands most of each hip end on the side walls at one place, under the girder truss, and the drawing did not show that place.

## Decision

* **One more shape, `roof/hip-trusses`**, laid out from the same roof line as the others. `girder_in` (8') is how far in the middle of the girder stands from the outside of the end wall.
* **Trusses between the girders are one row.** Each rises to the hip on its side or to the ridge, whichever is lower, and is flat between. So the ones near an end step up with flat tops and the ones past the hips are common trusses, with no second rule.
* **Jacks and corner rafters are one row across the end**, even about the middle of it. Those that reach the girder are jack trusses; those that meet the hip first are cut by hand. A hip rafter runs from the eave corner to the girder, with jack rafters from the side wall and ceiling joists.
* **The girder is drawn in plies** (`(2) 2x6`), so it is seen as heavier. How many it needs is the maker's.
* **Loads** (`World::hip` in `drawn::loads`): an end wall takes half a jack and the eave. A side wall takes its share of the span between the girders, half a jack's length and the eave in the corners, and a point load at each girder.
* **What hangs on a girder** (`roof::girder_sf`): half of each jack, and two thirds of what each hip rafter carries, because that load grows from nothing at the corner to its most at the girder. For 8 ft in on a 28 ft span that is 91 sf, 45 to each wall.

## Consequences

* A header or a wall under a girder's end sees it. The wall's stud sheet already says to put a post under a load that lands at one place.
* In the corners the walls are loaded as if every rafter there were full length. That is up to a quarter of the corner more for each wall than it brings.

## Not done

* The girder's load is not sent to the truss maker's sheet, and no uplift or hanger is picked at it.
* The hip and corner rafters have starting sizes and start no sheet.
* A second girder further in, a hip at one end only (a gable at the other), and a hip truss dropped for the sheathing.
* A beam or column holding up a girder's end away from a wall: a beam along the wall line reads the point load, a column does not.
