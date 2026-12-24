# 0166 A new sheet is marked as an example

Status: Proposed 2026-12-24 (found while opening every sheet in a blank project; the engineer can change it).

Context: a new member sheet opens with complete example numbers (`Method::blank`), so that it runs and draws at once. Its result then read PASSES before anyone had typed on it, and it printed like a finished sheet.

## Decision

* **While nobody has typed on a sheet, it says "Example values"** beside its title and at the top of its results, and gives no PASSES or FAILS. The one page, detailed and audit prints, and views engineers make, say the same. The audit file carries `"example": true`.
* **The numbers stay.** The ratios, checks and pictures show what the sheet does.
* **How it is known.** A sheet is untouched when its input equals `Method::blank()` (`ses_calc::example::untouched`). Left out of the comparison is what fills by itself: project links (`Method::links`), the code edition, and the member a sizing table picks (`choice_fields`). An expression counts as typing.
* **The first edit of anything else clears it.** Typing the example's own numbers back brings it back, unless they were accepted.
* **"Use these values", a button beside the mark, clears it for good** where a real member matches the example (the Bailey loft matches the joist example). The calc stores that its values are its own (`own`, `POST /api/calc/nodes/{id}/own`). A calc made with inputs starts that way; a copy keeps what its original had.
* **Criteria sheets are not marked:** they start empty.

## Consequences

* Choosing another size, or changing only a linked value, leaves the mark on: the spans and loads are still the example's.
* A method that fills an input by itself must list it in `choice_fields` or `links`, or the mark clears too early.
