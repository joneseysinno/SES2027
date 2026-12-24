# 0168 Shear walls share by deflection, and corner straps have a length

Status: Accepted 2026-12-24 (aj: "on all the shear wall sheets, we want to use the deflection method to determine the shear per segment. wider segment will be stiffer"; "on the force transfer around opening, can we calculate a sub-region that will give us the length the corners straps need to extend into the wall before forces are developed to the sheathing strength").

Changes ADR 0150. `wood_shearwall` 4.0.0.

## Decision

* **Piers that stand alone share the line's shear by equal deflection** (SDPWS 2021 4.3.5.5.1), on Eq. 4.3-1 in full: end posts, panels and nails, and each hold-down's own stretch. The hold-down stretches only once the dead load no longer holds the pier down, so the movement is found by trial. Every hold-down offered is tried with its own stretch in the sharing.
* **A narrow pier is cut once.** Its softness is in its share. Its capacity takes 1.25 − 0.125 h/b (4.3.3.2). The 2b/h cut is the exception's, for sharing by strength, and is not taken.
* **Portal frame legs** share by the stiffness in APA TT-100: table load over table deflection.
* **Perforated and force-transfer walls share nothing inside.** Each is one shear wall held at its two ends. Co covers the first; T555's split by width gives the two piers beside one opening the same unit shear, so their panels move alike.
* **A corner strap runs into the pier as far as the sheathing needs.** A sub-region `s` wide beside the opening carries v1 = v0 (1 + T/s) beside it and v2 = v1 − F/s above and below, v0 = V/L. `s` is the longest of what v1, v2, the nails (F/s), the shape ho/s ≤ 3.5 and the strap's own nails ask. With `s` the whole pier these are T555's shears.
* **The spare strength is above V/L, not above the pier's shear**, which already holds the strap's force.
* **Where two sub-regions would lie over each other, one strap runs across the pier** and the whole pier is checked. An end pier that is too short fails the sheet.

* **Drafting draws them that long** (ADR 0165): `CornerStraps.reach_in`.

## Corrected

* A narrow piece of a perforated wall counts 2b/h of its length even where all the pieces are alike.

## Left

* No code or guide gives an equation for `s`. T555 (2022) says straps must be long enough to develop the corner forces and need not cross the pier. The equation is statics on T555's own free body; the 3.5 limit is Malone's preference.
* One sheet has one height, sheathing and hold-down for all its piers. A line of several perforated or force-transfer walls, or of piers of different heights, is not shared by stiffness yet (done in ADR 0170).
