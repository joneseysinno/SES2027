# 0081 Accept and discard on the drawing; the right side shows the properties the graph needs

Status: Proposed 2026-12-15
Context: aj: "can we then put the accept and discard buttons on the drawing
next to the walls, roofs, floors, decks etc. that would make it quicker and
easier to accept or reject. then we could use the right panel for properties
that will be needed for the graph--wall height, roof pitch etc." This is
steps 1 and 2 of the plan aj approved on 2026-12-15 (PDF reader plan doc).
Steps 3 (reading the whole set, notes into assemblies) and 4 (assemblies as
types) come after.

## What was wrong

The review screen checked finds in a list on the right: a checkbox and a
kind dropdown per row. Finding a wall meant hunting between the list and the
picture. The plan picture only said dashed (unchecked) or solid (checked).
Values the graph needs (plate height, opening heads, framing spacing) were
either assumed in Build or typed in one or two special boxes.

## Decision

**On the drawing** (`suite_draft::scan::chips`, pure and tested):

- Each find gets a ✓ / ✕ chip. A wall's sits off its middle, outside the
  building line (`chip_at` picks the side away from the outlines' middle).
  An outline (floor, roof, foundation, deck) has it in its top-left corner.
  Framing bays, footings and beams have it at their middle.
- Openings show their chips only when their wall is selected or under the
  pointer, so a wall with five windows is not a pile of chips.
- Chips closer than about two chip widths fold into one badge with the
  count still to check (`fold`). Clicking it selects them all.
- Accepted: a small ✓ (click to undo). Discarded: a faint ↶ (click to bring
  it back).
- Keys on the drawing: A accepts, D discards, U undoes, Tab goes to the next
  to check (`next_to_check` over `check_order`: the learner's least-sure
  order, then the reader's confidence). After A or D the next one is picked.
  Shift+A on a wall also accepts the doors and windows in it
  (`with_openings`); a plain accept does not (aj).
- Drag a box on an empty part of the drawing: everything wholly inside is
  selected (`inside`); A or D then acts on all of it.
- "N left to check here" sits on the drawing.
- Fills are transparent (aj): unchecked dashed, accepted solid, both with
  a see-through fill.

**On the right** (`suite_draft::scan::fields`, pure and tested;
`suites/draft-ui/src/scan/props.rs`):

- The selected find's kind (an `EngineerInput` dropdown), accept / discard
  / undo, a wall's bearing / shear / non-structural, and the values the
  graph needs for that kind (`fields_for`):
  - wall: plate height (9 ft default), thickness (measured), stud depth and
    spacing (2x6 at 16 in, the office default aj confirmed);
  - opening: width (measured), head height, opening height;
  - floor and foundation: finish floor elevation, framing depth, spacing;
  - deck: elevation, joist depth, spacing (aj: decks carry elevation and
    framing only for now);
  - roof: eave and rake overhangs (each piece's pitch stays over the
    drawing, where the pieces are);
  - framing bays and beams: spacing, depth;
  - footing: width (measured), depth.
- Each value carries where it came from (`value_of`): **typed** (a person,
  kept in `FindPick::set`), **read** (off the drawings), **conflict** (two
  sheets disagreed), **assumed** (the office default), **missing**. Typed
  beats read beats default.
- Several selected: one value shown where they agree; typing sets it on all.
- Under the panel, a short list of what is left to check on this plan,
  least sure first.

**Disagreements between sheets.** When plans combine (ADR 0068) and both
sheets give a value the panel offers, and they differ, the base sheet (the
architect's plan, which sorts first) keeps its value and the other is kept
beside it as `<key>.other` = "value (sheet)". aj: the architect's set wins
by default; the person of authority decides by typing a value.

**Build reads the values.** `plate_ft` stands a wall that tall (over the
levels' height and the default); a footing's `depth_in` sets its depth;
typed values on a find now replace the read ones before Build sees them. A
deck (`floor/deck`, new in the kind library, `is floor`) is built as a
thing on its storey's floor with its values; its ledger and lateral path
come later.

## Not done

- No GUI click-through here (no GTK in the container).
- The panel's floor elevation does not yet show the level read off the
  elevations (Build still uses those levels).
- Step 3 will fill values from the notes (an assembly's "2x6 @ 16"), shown
  as read with the note they came from.
