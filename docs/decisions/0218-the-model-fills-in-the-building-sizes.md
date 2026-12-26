# 0218 The 3D model fills in the sizes for wind, snow and seismic

Date: 2026-12-26. Status: accepted (aj decided that the full drawing in the 3D window is the source of truth; how the sizes follow it is our choice).
Builds on 0013 (the building as parts), 0189 (sloped roofs) and 0210 (Building sizes).

## Why

Wind, snow and seismic read a building typed on Building sizes. The same house is drawn in the 3D model, so an engineer entered it twice, and the two could differ without anyone seeing it.

## Decided

- **Building sizes reads the model and shows what it would fill in, or what would change.** An engineer takes it with one button. The model never changes a load on its own.
- Drafting says what is drawn (`DrawnShape`: roofs, walls, floors) through the port `ShapeSource`. `ses_criteria::parts::drawn::propose` makes the building from it, and it is saved like a typed one. Nothing new is stored.
- **One part of the building for each roof**, with the storeys of wall and the floors that are under it. Lines within a foot of each other are one line, so parts that touch make a step for drift.
- A roof's shape comes from the ways its rafters or top chords run down, not from its name: one way is a mono-slope, two a gable, more a hip.
- **What the drawing does not say is asked for.** A roof drawn as an area only (a PDF set's trusses) has no slope, so the engineer gives the shape and the pitch, once. Areas at one height are joined, and cut into the fewest large rectangles.
- The height of the ground is shown and can be changed. It is worked out: the model's zero when the lowest walls stand up to 6 ft over it, else the bottom of those walls, and after that as the sizes have it.
- A roof is open below, like a porch, when less than half of its outside edge has a wall under it and the walls do not stand around most of it. If only the first is true it counts as walled, and the page says so.
- A roof that was there keeps its id, load surface and parapet, so wind settings and typed snow roofs stay on it. It is known by its id, else by covering most of the same place.

## Not done

- A roof whose outline is not a rectangle counts as the rectangle around it.
- North is the model's y.
- One shape and pitch for all roofs drawn as areas; change one afterwards under Parts.
- Beams, posts and footings typed on Building sizes are not carried over. The page says so first.
- The wind and snow sheets do not say that the model has changed. Only Building sizes does.
- A drawn wall's stud sheet still takes the part with the most wind (0213).
