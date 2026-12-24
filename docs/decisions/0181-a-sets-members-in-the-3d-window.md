# 0181 A drawing set's members, framing and openings go into the 3D window

Date: 2026-12-24. Status: accepted.
Builds on 0096 (sets proposed into the drawn model), 0158, 0177 (openings) and 0180 (verify).

## Why

The 3D window is the source of truth (0180), but proposing a set drew only its walls and floors there. Its beams, posts and headers could not be verified, so no size verified in the window reached the structural set.

## Decided

- "Propose into the model" also draws posts, beams, bays of joists, rafters and trusses, and the doors, windows and openings in walls. Each is linked to its find, so its size reaches the structural set.
- **Where they go comes from the set's own builder** (`scan::place` runs `scan::build` with nothing saved), so there is one rule for which walls a beam sits on. Heights are taken from the walls drawn in the window, which may be taller or shorter than the set's.
- **What bears on what is said as it is drawn.** A beam bears on what is under it. A bay bears on the walls and beams that run across its span, not on those along it. Where a post stands in the wall under a beam's end, the post takes that end.
- A bay is a plain roof or floor box in the window. It is there to carry load, and takes roof or floor load by the same rule the set's sheets use.
- A header is not drawn on its own: its opening frames it. The header's find is linked to that opening.
- A sheet started in the window for a thing from a set says "(3D window)" in its title, because the set may already have a sheet for the same mark.

## Not done

- The set's own sheet for a mark stays when the window starts one. The structural set shows the window's.
- Footings, hold-downs, stairs, lintels and beams at an angle are not proposed.
- Roofs are flat boxes. Slopes and steps within one bay are not drawn.
- A wall in the window has its prototype's height, not the plate height read from the set.
- A beam the plans show ending on nothing is drawn that way, and its sheet asks for a support.
