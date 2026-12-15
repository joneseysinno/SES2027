# 0066 Structural sheets are made from the drawing; framing and the beams that hold it up are drawn by hand

Status: Proposed 2026-12-15
Context: aj, after loading the Anderson house and ADU sets: "how come the
structural sheets show more roof framing than what is in the structural
drawings. the sheets should be made from the drawings. we need to be able
to show in the drawings the joists, rafters, and trusses and all beams
that hold them up in the structural drawings."

## What was wrong

The sheets and the drawing came from two different places.

- **The sheets** (`scan::sheets::structural_sheets`) drew every proposed
  piece that was not rejected: checked ones, and unchecked ones with a `?`.
  Before a proposal existed, they drew a fresh proposal.
- **The drawing** (the takeoff in the drafting window, ADR 0054 and 0065)
  holds only what Build made, and Build makes only checked finds.

So on the Anderson set the roof framing sheet showed R1 and R2 (the main
10:12 roof) plus R3 and R4 (the 6:12 pieces read from the elevations),
while the drawing showed only the pieces aj had checked. The same split
applied to stairs, headers and footings.

## Decision

1. **The sheets are made from the drawing.** `GET /scans/{id}/sheets`
   reads what the takeoff built. It follows the `scan.made` edges from
   each find to its thing. A split bay's other pieces are the things with
   the same mark, sheet and kind.
   - Only built walls, openings, posts, stairs, footings, headers and
     framing are drawn.
   - The built things' pitch, spacing, depth, member type, span, material
     and rise win over the read values.
   - Every member is drawn as checked (no `?`). The status line reads
     "DRAWN FROM THE BUILT TAKEOFF".
   - Floor outlines stay.
   - Until something is built, the endpoint answers *not found* and says
     to Build first.
   - `structural_sheets(.., None)` still draws the whole proposal, for
     the example tool and the tests.
2. **The beams that hold up the framing.** When the proposal makes a joist
   or truss bay that has an end with no bearing wall under it, it now also
   proposes a beam along that end. The beam is `B<storey>.<n>`, kind
   `member/beam`, on the walls of the storey below, with confidence 0.4,
   and it notes which bay it carries.
   - Its reason says a beam on posts carries the bay there, unless the
     bay cantilevers. The engineer decides.
   - The ridge beam (RB1) and the headers were already proposed.
3. **Framing drawn by hand.** On a plan, with a floor outline (or one of
   its pieces) selected, the review screen offers:
   - "Add joists" and "Add floor trusses" on a plan under a floor, or
     "Add rafters" and "Add roof trusses" on the top plan;
   - "Add beam" on any plan.

   These are `POST /scans/{id}/finds` with a `plan`. The find goes into
   the structural layout view, moved from the plan's frame by that plan's
   offset. Its keys are `JN#`, `TN#`, `RN#` and `BN#`. It is checked from
   the start.
   - Its starting props come from `frame::drawn_framing`: members span
     the short way; joists are 11 7/8" at 16"; floor trusses 18" at
     19.2"; rafters 9 1/4" at 24"; roof members take the set's pitch.
   - A person drags the find into place like any other.
   - Proposing again keeps finds added by hand (prop `added=true`).
     Before, a new proposal deleted any layout find it did not make.
   - The framing is built like proposed framing: on the walls that carry
     it, member by member in the drafting window (ADR 0065).

## Consequences

- One truth: what is on a sheet is in the drawing, and the other way
  round. Something checked but not yet built is on neither, until Build
  is pressed again.
- A preview of an unbuilt proposal is no longer on the sheets. The review
  screen still shows the whole proposal on each plan.
- The unsupported-end beams are proposals, so they are unchecked like any
  other. Posts under them are not proposed yet.
- Not done:
  - reading the joists and beams drawn on a structural set (the ADU's
    S-2 and S-3) as finds;
  - sheets drawn from the things' solved positions, so that a move made
    in the drafting window shows up on the sheets (things are not moved
    there yet).
