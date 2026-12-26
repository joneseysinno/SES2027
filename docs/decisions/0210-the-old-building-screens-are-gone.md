# 0210 The old Building screens are gone; what they held is drawn in the 3D model once, when asked

Status: Proposed 2026-12-25 (aj, 2026-12-24: "get rid of the building part--outdated"). Extends 0187, 0192 and 0196. Replaces 0018, 0019 and 0020 where they describe screens; their records stay as 0018 stored them.

Context: a building used to be typed as connected parts, framed in a node editor, and drawn as its own sheets and its own 3D view. The model in the one 3D window has since taken over drawing, framing, checking and the structural sheets (ADR 0187 to 0202). Two things still leaned on the old side: wind, snow and seismic read the typed sizes, and the structural sheets used its page and line drawing code.

## Decision

* **Removed:** the Building sheets, the Building 3D view, the node editor for a building, its drawing view and its company templates, with their routes. The old paths `/drafting/sheets` and `/drafting/building` open the 3D model.
* **The typed sizes stay, beside the sheets that read them.** "Building parts" is now "Building sizes" in Analysis, under Design criteria. `/drafting/parts` goes there. No number changes: the same record is read by the same code.
* **What was typed or framed is drawn in the model once, when a person asks** (`BR`, Bring in). Levels, footings, foundation walls, walls, floors, roofs, beams and posts become the same things a person draws, on the same prototypes, and bear on each other through links found the usual way. It is one edit, so one undo takes it back out. It stands clear of what is already drawn.
* **It says what it leaves out** instead of guessing: a slab with no thickness, stair openings, the run of an eave past a porch beam, screws.
* **Nothing saved is deleted.** Tree, value, region, detail, view and template records keep their spaces and their converters. Only the tree and its values are read.
* **The structural sheets have their own page code** (`suite_draft::page`).

## Consequences

* After it is drawn, the model and the typed sizes are two records. Changing one does not change the other, until wind, snow and seismic read the model.
* Drafting no longer changes the criteria's building: `BuildingSource` only reads.
* Company templates made in the node editor have no screen. Their records are kept.
* The project graph window (ADR 0038), also called a node editor, is another thing and stays.

* A sheet's own results still say "Drafting" where a number came from the typed building. Those words are part of a saved result, and changing them would need a new major version of each sheet and put every saved one out of date. They come right when the model fills the sizes in.

## Not done

* The model does not fill in the sizes for wind, snow and seismic yet.
* The flat check of a PDF set and the separate views of a design, a drawing or a field assembly stay, because each still does something the model's window does not.
