# 0093 Drawn things are edited through their values; the library is a family tree

Status: Proposed 2026-12-16 (Phase 2 of the plan "Build systems and
details in the graph"; follows ADR 0083-0092).
Context: after Phase 1 a person could draw and join, but not change what
was drawn: no way to see a value's source, change it, swap a prototype,
move or delete a thing, or grow the library without a drawn thing.

## Decision

**Properties of a drawn thing** (`GET .../drawn/things/{thing}`,
`ThingPanel`, shown for the thing picked in the window or the list):
* every value with where it comes from ("here", or the prototype that
  says it), the prototype's value beside one changed here, a formula's
  result; type to change (sent on leaving the box), ↺ to take the
  prototype's back (`POST .../values`, `None` clears);
* the body follows the values in the same change
  (`protos::set_values_and_fit`, `fitted_body`: a path thing's
  `thickness` and `height`, an outline's `depth`), so members, junctions,
  sections and the sheet follow;
* **Made from**: the prototypes of the same kind drawn the same way;
  changing keeps the values the new one also has and drops the rest
  (`protos::change_proto`; refused across kinds or draw-by); the new
  prototype's own role is played (ADR 0091);
* **Update** when the prototype changed since the thing was pinned;
* **Save as variation** when values were changed here (`save_as_variation`
  from ADR 0083);
* **Corner at / Length / Turn / Delete** (`POST .../place`, `.../delete`):
  typed moves and stretches on the level; delete takes what is inside the
  thing and every connection joining it.

**The library** (`LibraryPanel`): prototypes as a family tree (each under
the one it varies), each variation showing only the values it changes,
and **Make variation** by typing only what differs (`POST
/api/draft/protos/variations`, library editors only; refuses unknown
values and empty variations; starts unchecked). Two shipped variations:
`wall/wood-2x6-24`, `wall/wood-2x4-16`.

## Consequences

* Nothing about a drawn thing is edited except through its values,
  prototype or place, so the model stays derivable.
* Not yet: dragging handles in 3D (moves are typed), tracking lines and a
  command line, and undo. Undo needs the graph to keep edge history (it
  keeps node payload history only); until then a delete or change is
  undone by hand.
