# 0150 The shear wall sheet designs its anchors

Status: Accepted 2026-12-23 (aj: "the analysis sheet should do the sizing with the forces applied to span, or wall, etc."; "IBC 2024 will be the main code").

Adds to ADR 0131 and 0138. `wood_shearwall` 3.0.0.

Context: the sheet checked the panel and the end post, and left the hold-down, the sill bolts, the opening straps and the portal frame to the engineer. It also had numbers that were wrong or not on the safe side.

## Decision

* **The sheet sizes what the force lands on.** From the maker's table (ADR 0135) it takes the lightest hold-down that holds at that post, stem and place, each on its own overturning arm. Sill bolts come from the NDS yield equations at the widest usual spacing that holds. Force-transfer corners take a strap. A typed model or spacing is kept.
* **The wall type is the engineer's.** The schedule (SW6 to SW2B) is worked in full on the wall and its first type that passes is marked Suggested, but the sheet does not follow it by itself: a type belongs to the plan's schedule, not to one wall.
* **Four ways past an opening, side by side:** piers, perforated, force transfer, portal frame.
* **The portal frame is a tested assembly** (APA TT-100): its strength is a table, and its details are conditions. A hold-down under the 3500 lb it asks for fails the sheet even where statics gives less.
* **The end post buckles out of the wall.** The sheathing nailed to it holds it the other way, unless a free length is typed.

## Corrected

* Piers over 2:1 are cut for wind as well as seismic (SDPWS 2021 4.3.3.2). Piers of different widths share shear by strength with the 2b/h factor (4.3.5.5.1).
* Perforated walls: T = V h / (Co ΣLi), not V h / L, which was too low.
* Overturning is on the arm between the hold-down and the far post, not the full width, and takes SDS and roof uplift.
* Gypsum adds to wood panels for wind only.
* Force transfer is the Diekmann method (APA T555).
* A pier over its aspect limit fails the sheet.

## Left

* Rows marked `?` in the code library, the connector loads and TT-100 are to be checked against the printed pages.
* The anchor bolt of a screwed hold-down in concrete, and tension from walls stacked above, are not in this sheet.
* Redundancy ρ is part of the E that is typed or linked.
