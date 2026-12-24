# 0180 Verified in the 3D window, a thing is sized by its sheet

Date: 2026-12-24. Status: accepted.
Builds on 0110 (loads from links), 0144 (systems), 0164 and 0175 (sheets that size what is drawn), 0177 (openings).

## Why

aj: once a member or an assembly is verified by the engineer, SES makes it a system by creating and linking its calc sheet, and the sheet optimizes and sizes it for the structural sheets and the 3D drawing. Verified means verified in the 3D window, in the full drawing: that is the source of truth. Members that repeat need one sheet, not one each. A header with the same or less load and the same or less length than one already calculated is linked to that calculation; 2x6 is the least.

## Decided

- **Verify** is an engineer's button on a thing in the 3D window. It is a `draft.verified` edge from the thing to the engineer, so the thing's record does not change and no check goes stale. A find accepted on the PDF check screen is read right, not verified.
- Verified, a thing joins the systems it is plainly part of. A wall nothing bears on is asked about, never guessed: click Bearing or Lateral, and its sheet starts then.
- Its sheet starts by itself: `wood.beam`, `wood.column`, `foundation`, `wall_stud`, a `wood.beam` for each header, and `wood_shearwall` for a lateral wall. Loads and spans are read from what bears on it.
- **One sheet for members that repeat.** A member shares a sheet when one member on it covers all the others: no shorter, and no less of any load anywhere. The sheet is worked for that one, so it holds for the rest. It shares only when its own size would be the same, so a small window is not given the garage door's header. When a member outgrows the calculation it shares, it gets its own. Bearing walls of one design and height share one stud.
- Post, footing and stud sheets now follow the smallest size that works until an engineer picks one (`follow`), as beam sheets do. This replaces what 0175 says of them. A post read from the plans with a size keeps it, and so does a size an engineer drew.
- **Sizes are not copied.** The 3D window, sheet S1 and the structural set ask the sheets each time they draw. In the structural set, a thing verified in the 3D window speaks before what the set itself built.
- The edge keeps where the thing was and what it carried. Moved, it needs a new look, and is drawn as drawn until then. When only its load changes, its sheets run again after an engineer's edit; after a drafter's edit it asks for an engineer.
- A sheet with no loads sizes nothing. A stud sheet also waits for its wind, because no one has typed it.

## Not done

- The beams, posts and windows of a PDF set are not proposed into the 3D window (ADR 0096 draws walls and floors), so only what is drawn there can be verified. The structural set takes the size as soon as a thing in the window is linked to its find.
- No sheet starts by itself for steel, concrete, joists, trusses and diaphragms. Verifying one says so.
- A beam needs two supports and at most a foot of overhang. Kings and trimmers are not checked.
- A wall's drawn thickness and stud layout do not change with its stud sheet.
- A sheet is not merged with another after both have been looked at.
