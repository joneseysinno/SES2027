# 0189 Sloped roofs and attic trusses

Status: Proposed 2026-12-24 (aj: "we need to be able to do sloped roof systems and attic truss systems. right now we can only do flat roofs").

Context: members a prototype lays out were boxes square to the thing they are in, so a roof could only be a flat box or flat rafters.

## Decision

* **A member may follow a line.** A generator can say where its member `starts` and `ends`: distances `along` and `across` the thing and `up` from its underside, each a formula. It `lies on`, `above` or `below` that line, with its ends cut `plumb` or square. Nothing about a slope is stored but the prototype's formulas and the thing's own values.
* **Formulas see the thing's size** (`host_length`, `host_width`, `host_height`), where the member is in its row (`here`), and how deep a named size is (`top_chord_d`). So a truss fits any span, and typing a pitch moves every member.
* **`along` says which way the ridge runs**: the `longer` side or the `shorter`, `turned` for the other end first. The members are laid out once and turned to suit.
* **A roof is drawn as the outline of its walls, on their tops.** Its body is the box from the plates to the peak. Eaves and rakes hang outside that box.
* **Clicks are squared up.** Four corners clicked by hand become a rectangle, and each side goes to the outside of the wall it is within a foot of (`roof::squared`), so a roof is as wide as its walls.
* **Five shapes** in `roofs.protos`: gable, hip and shed on rafters, gable trusses, and gable attic trusses with a room that has a width and a height. RF draws the gable on trusses, AT the attic trusses, and "Made from" changes one to another in place. The flat generic roof stays.
* **Loads follow the members** (`drawn::roof`, `drawn::loads`). Walls across the members share the span and take their eave. A wall that runs with them takes one space. The criteria's floor load on the width of an attic room comes down by the lever to the supports beside it. Roof loads stay on the level projection, as the criteria enter them.
* **A wall or beam whose top is under a sloped member bears it**, though the boxes do not touch: the high wall of a shed.
* **It says what does not fit**: a room too high or too wide, a floor chord shallow for its room (span over depth more than 22, the usual depth by SBCA), a ridge board under 3 in 12 (IRC R802.4.4), a deep seat cut, an outline that is not a rectangle.

## Consequences

* A member on a slope has no `at` and size box that means anything. Whoever draws one asks `Made::upright`, and whoever wants room round it asks `Made::bounds`.
* Prototypes stored before this read back the same: the new fields are written only where they are used.

## Not done

* Valleys, dormers and roofs over an L. Each wing is drawn as a roof of its own, and they do not cut each other.
* Scissor or vaulted trusses. (Hip trusses are decision 0191.)
* Trusses are not engineered: webs are a usual layout, and the truss maker designs them. Rafters, ridges and hips have starting sizes, and no sheet is started for them.
* A hip roof brings its load to all four walls by the distance to the next wall, as a flat one does, which is more than it brings, and without its eaves.
* Wind and snow still read the roof shape typed in the Building sizes, not the drawn roof. No drift or unbalanced snow comes from the drawing.
* Other things are not drawn on a slope: the work plane does not tilt.
