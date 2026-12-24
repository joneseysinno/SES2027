# 0165 Corner straps come from the shear wall check

Status: Accepted 2026-12-23 (aj: "yes", to drawing the force transfer corner
straps and blocking from the sheet). Follows ADR 0150 and 0162.

Context: a force-transfer wall works only with straps and blocking at the
corners of its openings. The sheet sizes the strap; nothing drew it.

## Decision

* **They belong to the wall, not to a detail someone joins.** A drawn wood wall
  whose check is by force transfer gets them; change the method and they go.
  Nothing is saved, and the strap is changed on the sheet.
* `WallCheck.corners` carries the strap and each opening's pulls. Drafting
  (`drawn::corners`) lays it out.
* **One strap over each corner**, half its length on the opening's side and as far
  into the wall beside it as the sheet says (ADR 0166): along the header
  above the opening, and along the sill below it. A door has none below.
* **Blocking backs the part beside the opening**: a 2x for a strap up to
  1 1/2" wide, a 4x for a wider one. The sheet does not size it.
* They go on the outside: the face away from the floors at the wall, as the
  floor-to-floor straps do. With floors on both sides or none, the back, where
  the wall type has its sheathing.
* Where the drawing has the opening, its corners are used, not the sheet's.
* **What does not fit is said:** a strap longer than the wall beside the opening,
  straps that overlap in a narrow pier, an opening too narrow for two.

## Not yet

* Blocking is drawn as one board through the studs, not cut between them.
* A drawn wall cannot yet be given an opening in the window, so the panel says
  that the sheet has one and the drawing has none.
