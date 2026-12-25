# 0196 What is built part by part is an assembly in the 3D model

Status: Proposed 2026-12-25 (aj, 2026-12-24: one 3D window, and one place to draw). Extends 0027, 0028, 0128, 0130, 0187 and 0188.

Context: designs made with Block, Rod, Sketch, Member, Hole and Relate, drawings pulled outside the model, and assemblies measured in the field each had a view of their own with its own ribbon. None of them could stand in the model, join a system or be followed. Their documents say more than the model's things do: formulas, holes, repeats and relationships between faces.

## Decision

* **The model holds each as one thing, and its own document stays what says it.** A design's top thing is placed on a level like a wall is. A field assembly is shown by a stand-in (`field-assembly`) that points at its record. Nothing is translated, so nothing is lost.
* **`drawn::sub_model` stops at them.** Everything that reads the model (systems, Follow, the takedown, the sheets) sees one box round what is in it. Only the picture goes inside: `Service::add_built` puts the document's own scene where the box stands.
* **The box follows the document.** The thing keeps where its low corner is from the document's zero (`built.low`). When it grows on its low side, the place moves and the parts do not.
* **A change inside is one of the model's edits**: it is journaled, so undo takes it back in its turn.
* **The part tools are commands** (`BL`, `RO`, `SK`, `ME`, `HO`, `RE`, `PL`). With nothing picked, a tool that can make a first part starts an assembly in the model and goes inside it. With one picked, it goes inside that. Left with nothing in it, it is taken away again.
* **Inside one, the window keeps its docks.** The old ribbon is gone from designs.
* **What was drawn before comes in one at a time, when a person asks** (`BR`), because some of it may be trials. A loose drawing's shapes are copied into the model's drawing as an assembly with its name; the drawing stays.
* **Deleted from the model, what was brought in is only out of it**, and back on that list. What was started in the model is deleted.

## Consequences

* A document the model shows cannot be deleted from its list; it is deleted in the model first.
* A wall drawn on a part of one is drawn free at that place: its faces are not the box's faces.

## Not done

* A load goes to such an assembly as one body. Its parts have no calculations of their own.
* Mirror, array, align, offset, trim and extend: see 0200.
