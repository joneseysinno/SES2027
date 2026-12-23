# 0148 Kings and trimmers are sized on the stud wall sheet

Status: Accepted 2026-12-23 (aj asked for sheets that size "with the forces
applied to span, or wall", for "each member and every system")

Context: `wall_stud` checked one typical stud under four typed line loads.
It left out the wall's own weight, shear, the earthquake force on a heavy
wall, and the studs beside openings, which govern a tall wall with a wide
door. Those studs had to be a `wood.column` sheet each, with the wind of the
opening worked out by hand.

## Decision

* **An opening is a row on the wall's sheet** (`StudInput::openings`). Its
  kings take half its wind and its trimmers half of what its header carries,
  from the wall's own loads. A girder's reaction on the header is typed in
  the row.
* **A count of zero is Auto**: the fewest that pass, up to eight. A typed
  count is checked as typed.
* **Kings carry the opening's wind as a uniform load over their height.** At
  the header this gives the same moment as the header's side reaction, and at
  midheight never less.
* **Loads are lists** like every other sheet's (ADR 0138): areas over a
  width, and line loads.
* The wall's earthquake force out of plane (ASCE 7 12.11.1) is checked when
  SDS is given.
* `wall_stud` is 3.0.0. A saved 2.0.0 sheet opens with its four line loads as
  one list and no wall weight, so its ratios do not change; shear is added.

Consequences: a wall with openings is one sheet. A post under a beam that is
not in a wall stays `wood.column`. The header stays the beam sheet's.
