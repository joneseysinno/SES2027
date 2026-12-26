# 0212 The CAD edits work on all that is picked

Status: Proposed 2026-12-25 (aj, 2026-12-25: "multi select and edit members assemblies and systems in bulk"). Extends 0202 and 0205.

Context: 0202 gave mirror, array, offset, align, trim and extend to one thing or one assembly at a time. 0205 made it possible to pick many. For copies "many" is only more of the same. For align, trim and extend it has to be said what each of them does.

## Decision

* **An edit is of what was picked when it was asked for.** It is one undo step, and all or none: when one cannot be done, none is, and the answer names it. One that is already where it should be is no failure; the answer counts it.
* **Trim and extend: each by itself, to the one thing clicked.** Trimmed, the same side of all stays: the one that is longer in all, or the shorter. By its own longer piece each could leave a row of joists cut on both sides of a beam. Things that run the other way are looked at by themselves.
* **Align: each by itself, or together.** By itself is where it starts, all by the same side of them. Together they stay as far apart as they are. Two that would end up in one place are refused, and Together is offered.
* **Array and offset go by the way they all run**, when they run the same way, so a row of short beams is offset beside each beam and not along it. Others go by the longer way of the box round them.
* **What stands right on the mirror line is not copied.** It is its own image, like the wall between the halves of a duplex.
* **A door picked with its wall goes with its wall.** Doors and windows picked by themselves are arrayed each along its own wall.

## Not done

* Pulled shapes: as in 0202, an edit that would have to move one says so.
* A picked thing cannot be the one clicked as the mirror; draw the line there.
