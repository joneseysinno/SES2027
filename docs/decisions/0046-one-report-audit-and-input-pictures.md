# 0046 One report, a peer-review audit sheet, and a picture in every input pod

Status: Accepted 2026-12-13. The audit sheet part is superseded by
[ADR 0069](0069-audit-textbook.md): the audit print is now a textbook of
the theory and sources, not a reviewer sign-off form.
Context: Each analysis sheet printed its own report with its own CSS, step
card and tables. Fonts were large, pages scrolled too far, and drawings
scaled their text with the page. There was no record for a checker or a peer
reviewer to sign, nothing tested that the printed arithmetic follows, and
several input pods had no picture. An engineer could not see where an input
was used.

Decision: every analysis sheet prints through one crate, `ses-report`, and
shows its results with the same parts.

* `ses_calc::WorkStep` is the one shape of a worked step (number, group,
  title, formula, substitution, result, references, check, note). Methods
  keep their own step types; a sheet converts them (`work_steps`).
* `ses-report` builds the calculation report (`Report`), the audit sheet
  (`audit_html`), typeset math, SVG from a `Sketch`, and `verify::recheck`,
  which re-evaluates each printed substitution, with units, and compares it
  with the printed result.
* The audit sheet is for checking by more than one person. It has a column
  for each reviewer role (default: Checker, Peer reviewer, Approver; 1 to 5).
  It has a review record with three review cycles, the results under review,
  the arithmetic re-check, inputs with their source, and a four-point
  verification grid for every step. It ends with a general checklist, a
  comments log, and a release and seal box.
* In `suites/analysis-ui`, `SheetDoc` holds what both documents need, and
  `PrintCommand` offers "Print report" and "Audit sheet" with a reviewer
  count. Results use `Verdict`, `ResultTable` and `StepList`. A step shows
  its SES re-check line.
* Analysis pages use `Stage { dense }`: a 12.5px base. Sketch text is a
  fixed 10.5px at the drawn size (`Sketch::frame`), and drawings are capped
  at 760 × 320 px on screen.
* Every input pod names a picture (`Group::view`) drawn by `Method::views`.
* `EngineerInput` takes an optional `usage` (`ses_calc::usage`). Its graph
  button shows the steps, checks, code clauses and pictures that use the
  input.

Consequences: a new sheet gets the report, the audit sheet and the re-check
by building a `SheetDoc`; it writes only its own result tables
(`report_body`). `ses-report/tests/goldens.rs` fails when a recorded golden
prints arithmetic that does not follow (it found the λs cap missing from the
retaining wall's printed substitution). `tests/pictures.rs` fails when a pod
names a picture that is not drawn, or a drawing has NaN.
`SES_PICTURES=<file>` writes every picture to one page for review.

The retaining wall keeps its three print packages (one page, detail summary,
detail results) and adds the audit sheet. A method with a hand-built form
and no schema (the wood shear wall) lists its stored inputs by path in both
documents.

Still to do: sign-off is on paper. Recording reviewers, cycles and
dispositions on the calc node is a later decision.
