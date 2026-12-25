# 0199 Each mark is its own record, kept on disk until the server has it

Status: Proposed 2026-12-25 (aj: autosave, and several people marking up one
set at once; build it inside SES). Extends 0053 and 0195. Makes one exception
each to 0001 and 0036.

Context: today one person checks a set out, marks it up and forgets to check
it in. A set saved as one document would bring that back as conflicts: two
people drawing at once would each hold an old copy.

Decision:

* **Nobody edits the PDF.** A mark is a record on a filing (project and
  document) and a page, so a shared catalog's marks stay on their project.
  Its place is in points from the page's top left (0195).
  Since 0203 it also names the edition it was drawn on.
* **One record a mark, one change at a time.** There is no version to agree
  on, so two people never conflict over a sheet. The parts of a change are
  separate: a new place and a new color sent apart both land. For the same
  part, the last to reach the server wins.
* **The screen picks the mark's id**, so a change sent twice is made once.
* **Unsent changes wait on this computer's disk**, one small file each under
  `SES/unsent/<server>/<person>`, and are removed when the server answers.
  This is the exception to 0036: the ledger cannot hold what has not reached
  it. It is a queue, never read as the truth.
* **Marks do not go through `ses_ui::Doc`'s save** (the exception to 0001).
  They are read through it, so other people's arrive by the change feed (0002).
* **A mark taken off stays, marked removed.** It can be put back, and a
  page's revision (the sum of its marks' versions) only goes up.
* **Anyone who works on the project may draw, and change any mark** (aj,
  2026-12-25: keep history, and those with permission can change). The ledger
  keeps every version. `mark.last` is relinked in the same commit, so each
  version, read as of its commit, names who stored it. Going back to an
  earlier version is a new change and loses nothing.
* A filing with marks cannot be removed.
* **A scale belongs to an area of a page**, and the smallest area round a
  place gives its scale. A detail inside a plan has its own. Dimensions store
  their ends, not their length, so a corrected scale corrects them all.

Consequences:

* The waiting files are not encrypted, unlike the ledger (0181). They hold
  marks, not the drawing, and only until they are sent.
* A change the server refuses is kept and shown, to try again or discard.
* The change feed carries finished marks only. Names, pointers and strokes
  as they are drawn need another way to travel, and a decision of their own.
