# 0092 A permit sheet is laid out from the drawn model and printed with krilla

Status: Proposed 2026-12-16 (Phase 1f of the plan "Build systems and
details in the graph"; closes Phase 1; follows ADR 0089-0091).
Context: the thin slice ends in a PDF: what was drawn, joined and
checked has to reach a sheet without being drawn again.

## Decision

**Nothing on the sheet is typed.** `DraftService::sheet` gathers, and
`drawn::sheet::svg` lays out, one 17 x 11 in. landscape sheet (S1):
* **Framing plan** of the highest level with things on it: each thing's
  outline dashed, each member it lays out (joists) as its plan box; walls
  on lower levels filled. A 4 ft scale bar.
* **Callouts and details**: one detail per kind of connection joined in
  the model (before any is joined, per kind of detail made for a
  junction's ports), numbered 1, 2, 3; a callout `n / S1` at each
  junction; each detail is the section of ADR 0090, nested with its own
  view box. Up to three details on the sheet.
* **Checks**: every check slot (ADR 0091) of the model's things: thing,
  role, method.
* **General notes**: the notes of every prototype drawn or joined, once
  each.
* **Title block**: project, sheet title, number; NOT FOR CONSTRUCTION
  while any prototype used is unchecked.

**Printing.** `drawn::pdf::from_svg` (server feature): `usvg` reads the
SVG with the system's fonts, `krilla` + `krilla-svg` draw it on a page of
its size, text kept as text. Routes `GET .../drawn/sheet.svg` and
`.../drawn/sheet.pdf`; the Model panel's **Print sheet (PDF)** saves it
under "SES Sheets" and opens it.

## Consequences

* Change a prototype, a detail or a value and the next print follows.
* The checks list says which checks exist, not their results: the
  analysis suite owns runs, and the sheet does not read them yet.
* One sheet, one plan: several levels, sheet sets and the office's own
  title block are Phase 6 (with aj's permit-set examples).
