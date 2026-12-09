# 0034 One catalog for the building

Status: Accepted 2026-12-09
Context: The same physical things had been declared again on each sheet.
Criteria stored walls, floors, and roofs as "parts." The drafting tree had
its own `Kind`. Framing derived a `MemberKind` and then dropped it. Plan
reading, diaphragm checks, and shear-wall checks each had an opening.
A later sheet that added its own header or wall would have nothing to
agree with. aj: a wall is a system; criteria is the site and the building
specifics that determine the forces; parts and elements come from one
source.

Decision: `ses_building` is that source. A `Thing` has one `Rank`:
system, assembly, element, or part. A wall, a floor, a roof, a foundation,
a footing, a load-path beam, and a post line are systems. A header, a
trimmer, a king, a joist, a window, and a door are elements. A ply is a
part. Criteria stays the site and the building specifics. It does not
define a second wall.

The older enums stay, because their stored JSON already uses those names.
Each one maps onto a `Thing`, and the match is exhaustive. A block on the
load sheets is a projection of the roof systems. A check's opening is
geometry for that method, and the building's opening is `Thing::Opening`.

Consequences: a new kind is added once, in `ses_building`, and every store
that already has it points at that entry. Snow, wind, and seismic keep
reading blocks. Splitting the system nodes out of the criteria document,
so a wall keeps its graph id across a criteria save, is the next step
(the nodes are still deleted and allocated again in `block_ops`). King
studs are named in the catalog and not stored yet.
