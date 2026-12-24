# 0172 A size changed on a structural sheet is changed on its analysis sheet

Status: Accepted 2026-12-23

Context: the structural sheets read their sizes from analysis (ADR 0158),
but nothing went the other way. aj asked that a change on the structural
sheets change the analysis sheets.

Decision:

- There is still one size, and it is on the analysis sheet. Picking a size
  on a structural sheet asks analysis to put it there
  (`MemberChecks::resize`), and every drawing reads it back. Nothing is
  copied into the drawing.
- A person picks from the sizes the analysis sheet's own page offers, each
  with its ratio under the loads the drawing gives, so what does not work is
  known before it is picked.
- A size belongs to the sheet, and a sheet checks a whole mark, so all pieces
  of the mark change. The screen says how many before a size is picked.
- A beam picked by hand is kept when the loads move. "Lightest that works"
  goes back to following them. Posts and footings always hold what they are
  given.
- What it passes its load to runs again: the pad under a post.
- Pads and strips are drawn, and posts labelled, at the size analysis has.
- The analysis suite's own rules hold: only an engineer changes a sheet, and
  an issued sheet is refused.

Consequences: beams, headers, sawn posts and footings can be changed from
either side.

Not done: the 3D window still shows a footing at the size read from the
plans. Shear walls and hold-downs are changed on their own sheets.
Dimensions on a sheet cannot be typed over. One beam of a mark cannot be
given a size of its own from the sheet.
