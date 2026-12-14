# 0054 Walls say what they do, finds can be moved, stairs and elevations are read, and the takeoff is drawn as nodes

Status: Proposed 2026-12-14
Context: aj, after the first Anderson proposal (ADR 0052):
"things missed: ftg for the stairs, framing for the stairs. Things that need
to be added: ability to change elements (missed wall corner on second floor
plan; right click that wall and drag it to correct length, snap to corner
line; change roof overhangs and such); read windows and doors from elevation
plans and wall height, just import full walls into lateral, also gives
header/lintel available heights; distinguish partition walls from
structural walls (bearing, shear, non-structural, simple check boxes;
non-structural should uncheck bearing and shear); import into the drafting
window as our nested node drawing."

## Decision

**A wall's roles are three boxes on its row.** Bearing, Shear and
Non-structural. The reader guesses (bearing: exterior, 7" and thicker, or
carrying 4 ft of wall above; shear: exterior or concrete/ICF walls at least
4'-6" long, the 2:1 aspect ratio of a 9 ft wall); the row says the guess
and why. A tick is the person's and wins (`FindPick.roles`, stored on the
find as `FindRec` n(7)). Ticking Non-structural clears both; unticking it
goes back to the guess. "Not structural" in the kind list is renamed "Not
there (reject)": a partition is a wall that is built, just not structural.

**Finds can be moved, and typed over.** Right-click a wall on the plan
picture and drag either end along its run; it snaps to the drawing's lines
across the run (the corner the reader missed), to other walls' faces and
centerlines, and to the ends of walls in line, and shows the length as it
goes. The move is the person's (`FindPick.moved`, `FindRec` n(8)); the read
shape stays on the find and "Back to as read" clears it. Everything
downstream (the proposal, the sheets, the build) uses the moved shape.
A proposal's values can be typed over (`FindPick.set`, `FindRec` n(9)):
the rafter bays carry Eave and Rake overhang boxes; typing one proposes the
roof again with it. Proposing again keeps a person's roles, moves and
values by key.

**Stairs are read and framed.** Treads are looked for on every layer when
no layer is named for stairs (Anderson draws them on `roof`), with stricter
runs (five treads 9 to 13 in apart, 2'-6" to 6 ft long) so shelving and
siding are not taken for a stair. Each flight gets stringers (a new kind,
`member/beam/stringer`: three to 3 ft wide, four past it, risers worked out
from floor to floor at 7 3/4" or less); a flight on the lowest storey gets
a footing at its foot; the floor it climbs to gets a doubled header and two
trimmers round the hole. Which end is the foot is a guess (it climbs toward
the outside wall), said so on the find.

**Elevations give heads and sills.** `ses_plan_read::elevation` finds each
NORTH/SOUTH/EAST/WEST ELEVATION, its strip of the sheet (to the emptiest
upright line between titles), its scale and level lines, and the openings
drawn on it: rectangles with one side ending at both corners and uprights
to the other side (which may be the long ground line under a door), the
outermost kept. `takeoff::heads_from_elevations` matches each elevation's
openings in a storey's height band to the plan openings in the exterior
walls facing that way, at the shift along the face that lines up the most
by position and width, trying each way north may point (Anderson's plans
have north pointing down). Matched plan openings get `head_ft`, `sill_ft`,
`height_ft` and the elevation's name; a "door" with a sill over a foot is a
window. Headers and lintels then carry the room above the head: to the
underside of the floor framing above (its depth from the notes plus the
subfloor) or to the top of wall on the top storey, on the find and in the
schedule's HEAD / ROOM column. A head above that line is flagged, not
hidden. Which way north points is kept with the set's facts (`north_deg`)
and the compass words follow it.

**Full walls go to lateral.** Building a set gives every wall `bearing` and
`shear` props, and each shear wall a `rel.braces` relationship to what sits
on it (the next storey's floor, or a roof diaphragm made over the top
storey), at a grid line: walls along x within 2 ft of each other share a
letter (south to north), walls along y a number (west to east). The flow
rules already turn that into the lateral flow (`rel.braces` in
`kinds/building.flows`, system-core step 8).
Placement now skips relationships that do not place anything (braces,
bears on) instead of flagging them, and does not wait on them.

**The takeoff is a source in the drafting window.** Once a set is built,
the window lists it ("▦ name"); it is drawn by `scene::from_things` from
the system model: each thing its solved box, nested by its parent (the
takeoff a system, storeys assemblies, walls and footings elements,
openings parts), so the nodes view (ADR 0050, turned on when the takeoff
opens) draws storeys as glass round their walls and walls round their
openings, with the braces as wires. The right-click card works on it since
its keys are the things' ids.

## Consequences

- Members other than footings are still drawn on the sheets, not built as
  things (ADR 0052's gap).
- The elevation reader needs level marks in the view and rectangles for
  openings; an elevation drawn with arched heads or openings broken by
  trim lines reads fewer. Openings it cannot match keep no head.
- Shear walls bracing a storey's own floor diaphragm (a wall line under a
  floor) is by the storey order; a split-level building needs a person to
  say which diaphragm a wall braces.
- The stair's foot is a guess; a person can reject or (later) flip it.
