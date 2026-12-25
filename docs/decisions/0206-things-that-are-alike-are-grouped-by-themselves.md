# 0206 Things that are alike are grouped by themselves

Status: Proposed 2026-12-25 (aj, 2026-12-25: "connect the multiple select with an automatic similar type member system with an auto grouping of a similar type member systems"). Extends 0205 and 0188.

Context: 0205 lets a person pick several things, but the person still has to find which belong together. A list of thirty rows all called "Wall, 2x6 @ 16" does not say which are 9' and which are 10'.

## Decision

* **Alike means the same type and the same sizes.** The type is the prototype, or a pulled shape's profile. The sizes are the values the prototype has: 9' and 108" are the same, and a value typed as the type already has it changes nothing. How long a thing is drawn and where it stands do not count, as with a mark on a plan.
* **An assembly someone made is alike to another when what is in them is alike.** Two frames of the same two columns and beam are one group.
* **The groups are worked out, never stored.** Each time the model is read the server says, for each thing, its type's name and only the values that some other thing of that type has different (`DrawnThingDto::type_name`, `differs`). Change a wall's height and it is in another group at once. Undo needs nothing for it.
* **Two levels.** A type is one row, and under it a row for each size it comes in. One of its kind has no row over it. The same rows are in Systems, Assemblies and Members, and start shut, so a long list is short. The one that is picked is always shown.
* **A row over others is a pick of all of them** (0205), so what goes for several goes for a group: values, type, verify, systems, delete.
* **"All like it" (`SA`) widens a step each time**: the same type and size, the whole type, then all of that kind. The panel has the same as a button, and lists the groups in a mixed pick, to keep one.

## Consequences

* A group is not a system of 0188. To name one and keep it, pick the group and use New system; what is drawn later does not join that by itself.
* Verifying a thing does not take it out of its group, though its sheet may size it differently: the row says its size.
* A thing with a document of its own (0196) is alike to nothing.

## Not done

* The studs and plates a wall's type lays out are part of the wall, so they are not listed or grouped.
* Calculation sheets are still shared by the rule of 0180, not by these groups.
