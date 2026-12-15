# 0065 Structural sets read, doors told from windows by their swings, framing built into the drawing window, walls added and deleted by hand

Status: Proposed 2026-12-15
Context: aj loaded the Anderson house's architectural set and the
garage/ADU structural set (AutoCAD LT) together: "still did not do the roof
and floor framing in the 2d drawing window ... i should be able to put the
roof slopes on the roof framing. it did not seem to add the new roof when i
split the original. it does not let me delete walls and/or add them to the
plan. it did add and nest doors and windows. the scan can not seem to tell
the difference between doors and windows, even when most doors have the
door swing symbol. elevations should help in distinguishing those."

## What was wrong

- **The structural set read as empty.** AutoCAD LT lists a page's drawing
  as an array of streams that the page points to (`/Contents 2 0 R`, with
  `2 0 obj [3 0 R 4 0 R ...]`). `lopdf`'s page reader takes that for an
  empty page, so 7 of the 8 sheets had nothing on them and the set said
  "no plan views". This was the real cause of aj's "no plans" report
  (ADR 0064 fixed flattened PDFs, which was a separate case).
- **Structural plan titles.** "ROOF FRAMING" and "LOFT FRAMING" have no
  "PLAN" in them, so they were not seen as plans. A detail drawn in plan
  ("TYPICAL CORNER REINFORCING (PLAN VIEW)") was taken for one.
- **Doors and windows.** Openings were typed by layer. The Anderson set
  draws its windows on the door layer, so nearly every opening came out as
  a door.
- **Framing never became things.** Proposed joist, truss and rafter bays,
  and beams, were drawn on the sheets but not built ("making them things
  comes next"), so the drafting window had no floor or roof framing. A
  rafter bay split into pieces with their own pitches was not built
  either.
- **Walls.** You could add openings but not walls, and taking a wall off
  meant finding "Not there (reject)" in the kind list.

## Decision

**Read the page as drawn.** The page's content is read from its
`Contents`, a stream or an array of streams, direct or referenced. Plan
titles are any "... PLAN" or a short "... FRAMING". Titles with DETAIL,
TYPICAL, SECTION or PLAN VIEW are not plans.

**A framing plan's walls are the storey under the framing.** This follows
aj's rule from ADR 0060 ("the main floor plan would be the same as the
second floor framing structurally"). "SECOND FLOOR FRAMING PLAN" shows the
main floor's walls (storey 1), "MAIN FLOOR FRAMING" the foundation's
(storey 0), and "ROOF FRAMING" or "LOFT FRAMING" the top storey's (taken
as 2). So an architectural set and its structural set line up storey by
storey, and a wall drawn on both is built once. With the Anderson house
and ADU sets together, S-2 sits on the main floor plan (offset 0) and S-3
and the roof framing sit on the second floor plan (offset -4.5 ft).

**Doors swing.** The reader now keeps every curve drawn (`Sheet.arcs`). An
opening is a door when a curve about a quarter circle of its width (or
half its width, for a pair) starts at a jamb. Where a plan draws swings (at
least two openings have them), an opening with no swing is a window,
whatever layer it is on. The elevations then correct both ways: a "door"
with its sill 1 ft or more up is a window, and a "window" from the floor up
and 6 ft or taller is a door (a slider or patio door has no swing on the
plan). The Anderson house set went from nearly all doors to 17 doors and 15
windows.

**Framing is built.** Each checked joist, truss, rafter or beam bay on the
proposed layout is built as a thing. It sits on top of the walls of the
storey that carries it (`roof`: the top storey; `floor:<plan>`: the storey
under that plan; `walls:<plan>`: that plan's storey), as deep as its
members. A bay split into pieces is one thing per piece (`R1a`, `R1b`),
each with its own pitch. What a person set on a find (pieces, pitches,
overhangs) now reaches the build. The drafting window draws a bay member
by member: a 1 3/4 in wide member every `spacing_in`, plus one on the far
edge, running the bay's `span` way. A roof bay with a `pitch` and a `rise`
side (the proposal now marks R1 `+` and R2 `-`, toward the ridge) tilts
each rafter up from the eave, so the roof shows its slope.

**Walls by hand.** Selecting a floor outline offers "Add wall": a 10 ft 2x6
wall across the middle of the piece. Selecting a wall offers "Add wall
beside": a copy 4 ft over. Both are dragged into place like any wall. New
walls are keyed WN1, WN2, and are checked, with their thickness and length.
"Delete" on any selection marks it not there; ticking it again brings it
back.

**Wall finds** also note the layer and pen weight they were read from
(ADR 0064).

## Not done

- Beams, posts and joists drawn on a structural set's framing plans are
  not read as finds yet; the proposal still lays out its own framing.
- Roof pieces R3 and up (from the elevations) do not know which way they
  climb, so they are drawn flat with their pitch noted. Tilting them needs
  the high side, which can be set as `rise` on the find.
- Swings drawn as short straight lines (no curves) are not seen.
- Not clicked through in the desktop app (no GTK in the build container).
