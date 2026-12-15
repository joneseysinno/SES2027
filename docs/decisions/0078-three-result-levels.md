# 0078 Three result levels on every calculation sheet

Status: Accepted 2026-12-15

Context: aj (2026-12-15): "we don't have the short results summary--1 page
if possible--intermediate summary (what we currently have) and a detailed
results. the detailed results should contain free body diagrams of every
calculation and other pictures to show what is being done--not a summary.
every calculation step so i don't have to ask how we got the result. every
calculation sheet needs these 3 kinds of results ... put that in writing so
i don't have to make per sheet."

Decision:

* Three levels, printed from the results header of every sheet
  (`PrintCommand`): **Summary**, **Report**, **Detailed**, plus the audit
  textbook.
  1. Summary (`SheetDoc::summary`): verdict, the worst ratio of each check,
     at most `SUMMARY_KEY_ROWS` key results, one picture. One page.
  2. Report: the existing calculation report (the sheet's own tables,
     inputs, steps).
  3. Detailed (`SheetDoc::detailed`, `Report::detailed_steps`): inputs with
     their pictures, then every step followed by its figures. A figure
     shared by several steps prints once and is referenced after that.
* The method owns the content: `Method::work(input, outcome) -> Work`
  (`steps`, `figures: Vec<StepFigure>` naming step numbers, `key`). The
  default reads the steps a result stores and has no pictures.
* Enforced in `crates/ses-calcs/src/levels.rs` on every golden case: steps
  exist; every step has an equation, numbers and an answer; every step has
  at least one picture; no picture names a missing step; the summary has
  key results or governing checks and fits one page. The 24 methods built
  before this rule are on `NOT_YET`, which may only shrink (the test fails
  when a listed method passes, or the list grows). Unlike the textbook rule
  (ADR 0069) there is a list, because drawing every step of 24 sheets is
  real engineering work, done sheet by sheet.
* First sheet: the special wall (`calcs/concrete-lateral/src/work.rs`):
  stress–strain of the materials, shear and moment up the wall, a free body
  of each pier (V top and bottom, M bottom, M top = M bottom − V h, the
  couple's P, gravity, a statics check), the strain diagram with bar
  strains, stresses and forces at φPn = Pu, the design interaction diagram
  with (Mu, Pu), the gross-section stress against 0.2 f′c, the lintel
  strut-and-tie model and bars, and the input pictures where a step works
  from them.

Consequences: AGENTS.md rule 19. Each remaining sheet comes off `NOT_YET`
in its own change. A "picture" is required per step, so a step that is
pure arithmetic still names the free body its numbers come from.
