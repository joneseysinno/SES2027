# 0205 Several things are picked and changed together

Status: Proposed 2026-12-25 (aj, 2026-12-25: "we need to be able to multi select and edit members assemblies and systems in bulk. change the height of multiple walls at once for example"). Extends 0093, 0094, 0180, 0187 and 0188.

Context: the 3D window held one pick. The height of ten walls was ten edits and ten undos, and the floor over them had to be moved by hand.

## Decision

* **A pick is one thing or a list of them.** With Shift or Ctrl held a click adds or takes out, and a drag draws a box: to the right it takes what is all inside, to the left what it touches, as in other CAD programs. "Pick several" (`SE`) does the same with no key, for a finger. In a list, Shift runs from the last one to this one, and a button on each group takes all of it, which is how a whole system is picked. "All like it" (`SA`) takes every one made from the same type.
* **A box picks what the open list lists**: assemblies, members, or both when none is open. Never a detail, and an opening only while members are open. The count over the model narrows a mixed pick to one kind.
* **The panel shows only the values they all have.** Where they differ, the box is empty and says what each has; left empty it changes nothing. A number that starts with + or - goes up or down from what each has.
* **One change is one request, one undo step, and all or none.** When one thing cannot take it, none changes and the answer names that one.
* **What rests on them goes with them.** A floor read from a plan stands on its level and only says it bears on the walls. When all it bears on moved the same, it moves the same, and then what is on it. When only some moved, it is left and that is said. This is for changes to several; a change to one leaves the rest as before.
* **Commands that go for one go for several**: verify, systems, hide, new assembly, delete.

## Consequences

* A pulled shape can be picked with the rest, put in systems and deleted, but has no values to share. Each one deleted is an undo of its own, because it is an edit of its own drawing.
* A box uses the box round each thing, turned as it is turned, so it can touch a thing's empty corner.
* Shift held when a pull starts draws a box. Held after it starts, it still places free.

## Not done

* Moving or turning several at once.
* Parts inside an assembly built part by part (0196) are picked one at a time.
