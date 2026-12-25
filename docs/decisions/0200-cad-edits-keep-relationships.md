# 0200 The usual CAD edits work on what is drawn, and store no positions of their own

Status: Proposed 2026-12-25 (aj, 2026-12-24: one 3D window, with the commands a full CAD needs). Extends 0095, 0110, 0177, 0187, 0188 and 0196.

Context: a wall or a beam could be drawn, dragged and typed over, but not mirrored, repeated, lined up, cut back or taken on. Position in SES is a place on another thing's face, and what touches what is a link the drawing finds. An edit that only wrote new numbers would leave a beam bearing on the post it was moved away from.

## Decision

* **Six commands**: Mirror (`MI`), Array (`AR`), Offset (`OF`), Align (`AL`), Trim (`TR`) and Extend (`EX`). The server has five edits behind one route; an offset is an array of one, beside it.
* **They are asked for by clicking the other thing**, not by typing where it is: mirror across that wall, line up with that beam, cut it here. So they work with a finger. A mirror line can also be drawn.
* **The answer is a place on a face.** Each edit is worked out as a box in the model's frame and then seated again: on what it stood on while it is still over that, or else on a level, as high as it was. A copy that goes up to where there is a level is placed on that level.
* **Links are found again, not carried along.** A link the drawing found (`said.made = drawn`) is dropped from what changed and looked for where it now is.
* **A copy is what the first is, not what was learned about it.** It has its type, that type's version, its own values and its openings. It is not verified, in no system and joined to nothing, and it does not say it was read from a PDF. It is in the same assembly. A picked assembly is copied as an assembly with the next number.
* **A mirror image has its front where a mirror shows it.** A wall mirrored across a line beside it turns half way round, so its outside is out on the other side too, and its doors are as far from the other end. A shed roof falls the other way.
* **Trim and extend stop where it builds.** What lands on top of something goes on over it, to bear; anything else stops at the near face. The person can say near, middle or far. A trim that would cut off a door is refused.

## Consequences

* A design is copied with a document of its own (`built::again`), so changing one does not change the rest.
* A verified wall that is cut or moved needs a new look, as when it is dragged (ADR 0180).
* What stands on a wall stays where it is when that wall's start moves.

## Not done

* Lined up is where it is now, not a rule it keeps: move the other one and this one stays. Relationships that hold are their own work.
* One thing or one assembly at a time from the window. The route takes a list.
* Shapes that were pulled, the parts of a design mirrored, and field assemblies copied: each says so.
* An outline (a floor, a roof) is not trimmed or extended to another.
* Mirrored, the studs still start from the wall's own start.
