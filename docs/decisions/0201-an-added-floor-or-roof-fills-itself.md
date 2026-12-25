# 0201 An added floor or roof fills in its members

Status: Proposed 2026-12-25 (aj: "when i put in a assembly when reading a pdf--floor, wall, roof--it should auto populate the members of said assembly")

Context: on the check of a drawing set a person can add a wall, a floor or a roof (ADR 0173). An added wall got its studs and plates in the 3D model. An added floor became a concrete slab, because of the library's floors that one comes first by name. An added roof became a plain box, and one added on a roof plan was not drawn at all. Nothing showed on the plan.

## Decision

* **An added floor or roof is an assembly of the library, picked and set by what the set says** (`suite_draft::scan::assembly::filled`). It is worked out from its shape as it is now, for the plan and for the model alike, so dragging a side moves the members. Nothing worked out is stored.
* **A floor is joists and sheathing** (`floor/wood-joists`). They run the way with the shorter clear span between the bearing walls of the storey below. Depth and spacing are the set's notes', else usual for that span. A floor on the ground is a slab.
* **A roof is gable trusses at 24"**, or rafters where the set's notes say rafters, at the set's pitch, spanning the short way. It stands on its walls and is squared to their outsides. One added on a roof plan is over the top floor's walls. A roof in several pieces is one roof for each.
* **A person can say otherwise**, on the find: what it is made of, which way its members run, spacing, depth, pitch. That is kept on the pick and wins. A read floor or roof is filled too once somebody says what it is made of.
* **Members show on the plan at once**: a line for each joist, truss or rafter, a tick for each stud of an added wall.
* **The set's own members are not doubled.** Where its bays cover more than half of the piece, it stays a plain diaphragm and takes no load to the walls.
* **A wall takes its typed plate height and stud spacing** into the model. A wall drawn before this keeps what it has until it is corrected on the sheet.

## Consequences

* The library's floors can be told which way joists run (`along`). `floor/wood-diaphragm` is as it was, because what is in a graph already is not seeded again.
* Joists deeper than 16" are not in the library. A longer span is drawn with the deepest and the panel says it is too long.

## Not done

* Sizes are starting sizes. Nothing here checks them.
* A read upper floor nobody touched is still drawn as a slab.
* A floor's joists are in the model and on the check plan, not on the structural sheets. A roof's trusses are on both.
* Holes in a floor do not cut its joists.
