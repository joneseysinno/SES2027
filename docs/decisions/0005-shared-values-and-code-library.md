# 0005 Criteria values are shared nodes; calculators link to them

Status: Accepted 2026-12-04 (aj: "execute the code graph plan", "design
criteria needs to be able to be linked to all other calculators").

Context: design criteria were one JSON document per project. A calculator
read the whole document through the `criteria` port, so any edit (a wind
speed) marked every calc that read criteria stale, a footing included. Most
calculators did not read criteria at all: a beam's dead load or a retaining
wall's f′c was typed again on each calc, so nothing in the graph said "this
number is the project's f′c". `docs/CODE_GRAPH_PLAN.md` asks for quantities
typed by concept (CG2), symbols that denote them per edition (CG3) and a
registry of kinds (CG0).

Decision: start the code graph in SES (waves C0 and C1) and make every
criteria value its own node.

1. **Code library (space 21, crate `ses-codes`).** Editions, quantity
   concepts (`concrete.fc`, `load.snow`, `seismic.sds`...) typed by
   dimension, and edition symbols with one `code.denotes` edge each. Seeded
   idempotently on first use; a changed definition is a new revision of the
   same node. Identifiers and paraphrased names only (plan section 0).
2. **Shared values (space 22).** Saving criteria syncs one node per value
   (material f′c/fy/bearing, V, pg, pf, Ie, SS/S1/SDS/SD1, and each
   surface's D, L, Lr, S, Di, R, W, E). Edges: `value.of` (project to value)
   and `code.denotes` (value to quantity). A value node is rewritten only
   when its number, unit, label or source changes, so its graph version
   moves exactly when that value moves. Payload is minicbor (marker 0xC5,
   version 1), not JSON.
3. **Links (`calc.link`).** A method declares linkable inputs
   (`Method::links`: JSON pointer, concept, unit, auto or manual). A link
   edge says "this input *is* that value". Every evaluation copies the
   value in, unit-converted, and records a `calc.input` binding
   `field:<pointer>` at the value's version. Changing f′c makes only the
   calcs linked to f′c stale. The input keeps its copy, so a calc still
   shows and reproduces what it used.
4. **Typed.** A link is refused unless the value denotes the concept the
   input expects (a wind speed cannot feed f′c) and belongs to the same
   project.
5. **Auto-link.** A calc created blank links each automatic input that has
   exactly one value of its concept in the project (f′c, fy, bearing).
   Ambiguous ones (a beam's dead load: which surface?) are left for the
   engineer. A calc created with inputs keeps its numbers. Crane pad
   bearing is manual (pads usually bear on mats, not the building soil).

Consequences: staleness is per value, not per document; "what reads this
f′c?" is a graph walk (`dependents`). The old `criteria` port still exists
for methods that need the whole document (retaining wall SDC). Next: CG4
(unit-system validity), surfaces as nodes in a place forest so a beam links
to "the roof" instead of a value key, office-level values (office f′c
standard owned by the office node, projects override), and a code higraph
(edition > chapter > clause) the links can cite.
