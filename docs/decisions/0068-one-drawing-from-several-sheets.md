# 0068 One drawing from several sheets: plans of one storey combine into one plan

Status: Proposed 2026-12-15
Context: aj: "i do not want a different drawing when multiple pdfs are put
in to read. i want to combine pdfs into the 1 drawing set. take information
to make 1 good drawing. if i have arch and structural drawings, combine
them into our own graph format."

## What was wrong

ADR 0064 read several PDFs as one set and lined their plans up. But each
plan stayed its own view. On the Anderson house:

- The architect's MAIN FLOOR PLAN and the engineer's S-2 SECOND FLOOR
  FRAMING PLAN draw the same walls (both 53 x 32 ft), yet they were two
  drawings to check.
- So were the SECOND FLOOR PLAN, S-3 LOFT FRAMING and ROOF FRAMING.

Build deduplicated walls between them, but the review screen did not.

## Decision

Plans of the same storey of the same building become one view in the set's
graph. This happens when a set is read, when a PDF is added ("+ PDF"), and
on demand with "Combine into one drawing" (`POST /scans/{id}/combine`)
for sets read before this change.

- **Which views:** grouped by `scan::combine::groups`.
  - Their storey comes from the title (`storey_of`, where a framing plan
    counts as the storey under it).
  - Their outlines must share at least half the smaller one, in the set's
    lined-up frame. A detached garage drawn at the same storey stays apart.
  - The floor plan is the one the others join. If no view in the group is
    a floor plan, the first sheet in order is.
- **Which finds are the same** (`combine::match_finds`, from shapes and
  kinds alone):
  - Walls (of any kind) on one line: within half the thicker wall plus
    6", and sharing half the shorter one's length.
  - Openings in the wall they were matched to, overlapping.
  - Boxes sharing half the smaller one.
  - One outline per plan.
- **A find both sheets show** is one find. It takes the props it lacked. It
  records `also_on`, the other sheet. While it is unchecked, the surer
  reading's kind and reason win: a door read from its swing on the
  engineer's sheet beats a guess. A check on either sheet counts. Headers
  and other layout finds whose host was the other find now point at this
  one.
- **A find only one sheet shows** moves into the plan's frame and joins
  it. It gets a new mark (walls `W#`; openings follow their wall's mark)
  and records `from_sheet`.
- **The view** keeps its title. Its sheet reads "Page 1 + S-2". Its
  picture gets the other sheets' lines, and its notes get their notes.
  The other views go.

Anderson house, both PDFs:

- MAIN FLOOR PLAN + S-2: 27 finds both show are one, and 1 joined.
- SECOND FLOOR PLAN + S-3 + ROOF FRAMING: 95 finds both show are one, and
  12 joined.
- S-1 FOUNDATION stays its own plan (storey 0).

## Consequences

- One drawing per storey to check and build, made from everything the
  sheets say.
- Joining cannot be undone by a button. Reading the PDFs again (a new set)
  gives the views back.
- What a structural sheet draws inside the floor is not read yet: joists,
  beams, and posts drawn as lines. So "take information" covers walls,
  openings, stairs, outlines, levels, pitches and notes. Framing drawn on
  the engineer's sheets is the next step.
