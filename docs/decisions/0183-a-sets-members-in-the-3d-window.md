# 0183 A drawing set's members, framing and openings go into the 3D window

Date: 2026-12-24. Status: accepted.
Builds on 0096 (sets proposed into the drawn model), 0158, 0177 (openings) and 0180 (verify).

## Why

The 3D window is the source of truth (0180), but proposing a set drew only its walls and floors there. Its beams, posts and headers could not be verified, so no size verified in the window reached the structural set.

## Decided

- "Propose into the model" also draws posts, beams, bays of joists, rafters and trusses, and the doors, windows and openings in walls. Each is linked to its find, so its size reaches the structural set.
- **Where they go comes from the set's own builder** (`scan::place` runs `scan::build` with nothing saved), so there is one rule for which walls a beam sits on. Heights are taken from the walls drawn in the window, which may be taller or shorter than the set's.
- **What bears on what is said as it is drawn.** A beam bears on what is under it. A bay bears on what the set's takedown (0164) says holds it: its bearing walls, beams and girders, not every partition under it. An upper wall bears on the wall below it. Where a post stands in the wall under a beam's end, the post takes that end.
- A bay is a plain roof or floor box in the window. It is there to carry load, and takes roof or floor load by the same rule the set's sheets use.
- **One takedown for framing.** Framing that says which way it spans is taken down in the window by the set's own rules, foot by foot along the wall or beam, with the loft floor inside attic trusses. The window's links say which of the walls and beams under it hold it. A first version shared a bay evenly between everything it touched: on the Bailey set that gave a beam 1.1 ft of roof where the set gives 15.8 ft.
- A girder or drag truss brings nothing by itself. It is named on what holds it, for its maker's reaction.
- A carried member brings each of two supports its reaction, not half. Walls that meet at a corner under a beam's end are one support.
- A post goes up to its beam or the beam's end follows the post, never both: said of the same two, neither has a place.
- **One size per mark.** Beams and headers the plans give one mark share one sheet in the window, and the worst of them governs, by the set's rule for a mark (0164). Without it the schedule printed several sizes for one mark. A size the engineer picked for one beam keeps that beam on its own sheet.
- A header is not drawn on its own: its opening frames it. The header's find is linked to that opening.
- A sheet started in the window for a thing from a set says "(3D window)" in its title, because the set may already have a sheet for the same mark.

## Not done

- The set's own sheet for a mark stays when the window starts one. The structural set shows the window's.
- Footings, hold-downs, stairs, lintels and beams at an angle are not proposed.
- Roofs are flat boxes. Slopes and steps within one bay are not drawn.
- A wall in the window has its prototype's height, not the plate height read from the set.
- A beam the plans show ending on nothing is drawn that way, and its sheet asks for a support.
