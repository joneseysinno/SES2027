# 0172 A line of any walls shares by deflection

Status: Accepted 2026-12-24 (aj: "on all the shear wall sheets, we want to use the deflection method to determine the shear per segment. wider segment will be stiffer").

Finishes ADR 0168. `wood_shearwall` 5.0.0.

Context: piers of one segmented wall shared by equal deflection. A line made of several perforated or force-transfer walls, or of walls of different heights, did not.

## Decision

* **One sheet holds the line.** The wall on the sheet is the main wall. `line_walls` adds the others, each with its own kind, length, height and dead load, and `line_openings` their openings. They take the sheet's sheathing, posts, kind of hold-down and sill bolts. The loads are then the line's.
* **Every wall is a mover** (`movers.rs`): springs with a weight and a part of its shear. Segmented walls go in pier by pier, on Eq. 4.3-1. A perforated wall is one length ΣLi under V / (Co ΣLi). A portal frame is TT-100's load over its deflection.
* **A force-transfer wall moves by the mean with the load each way** (APA T555). A pier turning towards an opening stands on the sheathing below it, so it is as tall as from that sill to the top of the wall; towards a door or the wall's end it is the full height. Before, the sheet took the worst pier at full height, which made the wall too soft to share with others.
* **Inside a force-transfer wall the piers share by stiffness too** (aj: "let's make perforated and FTAO walls distribute the force by stiffness"). Every pier moves alike. T555 splits by width; statics closes for any split (T_i = V_i L / V - b_i, strap F = v_band T_i), and SDPWS 4.3.5.2 asks only for a rational analysis. The corner straps, blocking, sill bolts and deflection all use the new shears, and T555's by-width shears print beside them.
* **A perforated wall keeps the code's check.** Co goes with a uniform vmax = V / (Co ΣLi) from tests of whole walls, for shear, hold-downs and anchorage alike, so SDPWS leaves no split to choose. The stiffness split is worked beside it, each pier held to the sheathing's full allowable, and the larger ratio governs.
* **Hold-downs and shares are found together.** Pick, share, pick again. A wall never goes back to a lighter hold-down, so it ends.
* **Every wall is checked in full** under its part, by the same code as a wall alone, and one that fails fails the line. Its steps print after the main wall's as "W1-3.1", and on the one page its worst check speaks for it.
* **A wall with a seismic load and no SDS does not pass**, unless both dead load factors SDS goes into are typed. The result says so first.

* **Strap and blocking run until the sheathing can take it** (aj, 2026-12-24: "it is just statics ... we have to block and strap the full length or until the force is reduce to the acceptable plf"). The length is the longest that the shear beside the opening, above and below it, and along the nails ask for, or the strap's own nails. The results give the blocking beside the strap and how the force falls along both. The shape limit h_o / s of 3.5 from ADR 0168 was a judgment, not statics, so it is off unless typed.
* **When the full pier is not enough** the sheet says what the sheathing would carry there and what would fix it.

## Left

* The piers inside a perforated wall are given the wall's end hold-down each, for want of a published stiffness of an inner piece.
* The published deflections are not of one kind: T555's mean is of narrow piers and comes out softer than the perforated equation for a like wall, so a force-transfer wall in a mixed line may be given too little. Its strength is seldom what governs; where it is, check it at its part by length too.
* The walls take one sheathing. SDPWS 4.3.5.5.1 is for walls of the same materials and construction.
* The hold-down in a force-transfer pier's deflection is the wall's own, stretched by v h of that pier less its dead load.
* The walls' order and spacing along the line are not asked, so the tie between them is the diaphragm sheet's.
