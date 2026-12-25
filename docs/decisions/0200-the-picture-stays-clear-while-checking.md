# 0200 The picture stays clear while checking, and the next piece is one key away

Date: 2026-12-25. Status: accepted (aj: "after assembly or member is verified when we are verifing, we need an effective method to be able to select others next to it. sometime the button stays in the way of other elements and such making it impossible to select fromt he picture").
Changes 0081 (buttons on the drawing). Builds on 0095 (handles), 0180 (Verify), 0187 (dock and wheel) and 0190 (checking on hung sheets).

## Why

On a PDF every find had its own ✓ and ✕, or a mark once accepted, drawn in feet. Zoomed in they grew with the plan and lay over the small pieces beside them. A click meant for a post accepted or undid something else. A handle did the same: a click on one picked nothing. After Verify in the 3D window nothing led on to the next piece.

## Decided

- **A click on the picture picks what is there.** Only what is picked has buttons, one set however many are picked. They keep one size on the screen and go where they lie over the least of the other finds.
- What was accepted has a solid line and no mark. Pick it to put it back.
- What lies on something is picked before it: framing bays, footings and outlines are under walls, posts and openings, and what was said not there is under everything.
- A handle, on a PDF or in the 3D window, moves something only when it is dragged. A click on it is a click on what is under it.
- **Going on:** after Right or Not there on a PDF, the nearest one like it that is left is picked: wall after wall, then the rest. Tab and Next still go to the least sure. If it is out of the picture, the sheet is carried to it.
- An **arrow key** goes to the one like it that lies that way, on a PDF and in the 3D window.
- In the 3D window **Next like it (NX)** takes Verify's place in the dock and on the wheel once a piece is verified, so a run of walls is Verify, Next, Verify, Next in one spot. When none is left the place is Take back's.
- **Shift or Ctrl and a click** on a PDF adds to what is picked, or takes it out.

## Not done

- Selecting several in the 3D window, and verifying them at once, is its own work.
- An arrow key in the 3D window goes by the piece's ends and middle, so a wide floor or roof is found by its corner.
