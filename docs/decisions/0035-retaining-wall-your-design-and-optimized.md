# 0035 Retaining wall: your design is the sheet, the optimized design rides beside it; a page follows the run it shows

Status: Accepted 2026-12-09 (aj: "changed the footing size but the result
still calculated it and made it huge. 24 ft footing when a 3 ft should have
been good enough ... perhaps we put optimized and user input design side by
side so we can see the difference"; "duplicated and changed name, did not
update in the tree"; "let's get rid of the classic and just use the
generated").

## Context

Three separate faults made the retaining wall sheet look untrustworthy.

1. **The 24 ft footing was the search giving up, drawn as a design.** aj's
   wall (10 ft, 9.5 ft of soil, pinned, propped, qₐ = 1,500 psf) was on a
   *gross* bearing basis, carried over from the cantilever example the run
   started from. On a gross basis the soil and surcharge over the soil-side
   projection (γHₛ + q = 1,085 psf) are footing load. A pinned wall is
   centred, so that projection is about half the footing: widening adds
   one-sided load as fast as it adds area. For large B, q_max tends to
   (p/2 + w_f)(1 + 6e/B) with e/B → p/8 / (p/2 + w_f), independent of the
   wall load, so no width passes. The footing search tried every size up to
   its 24 ft × 36 in. limit, failed, and returned the *last size tried* (and
   the thickest wall tried, 10 in. for a wall that passed at 8). The page drew
   that as the footing. The overburden warning only fired at γHₛ ≥ qₐ, which
   this wall does not reach, so nothing said why.
   By hand, the 3 ft × 12 in. footing aj entered: gross q_max = 3,790/3 ×
   (1 + 6 × 0.306/3) = 2,037 psf (fails); net q = 2,524/3 = 841 psf (passes,
   56 %). Both numbers are pinned by tests.
2. **The engineer's sizes were never used.** The sheet showed only the
   designer's wall; `/footing/width` etc. in the form were "starting points"
   the search replaced (footing size overrides were an idea, not built).
3. **A page kept showing, and saving into, the run it was opened on.**
   `AnalysisSuite` fetched the open run with a resource whose closure captured
   the route's selection on the first render; Dioxus makes that closure once.
   After Duplicate (or a click on another sheet in the tree) the route and the
   tree moved to the new run, the fetch did not, and the workbench (not keyed
   by run) kept its first `PageSave`. Renaming "the copy" renamed the
   original; every edit went to the original too. Reproduced in the app before
   the fix. The tree also only refreshed when the *open* document went
   Saving → Saved, which the stale page never did. The history sidebar had
   the same captured-route fault.
   Separately, the history-restore signal was owned by `ProjectLayout` but
   written from the document store's task (a parent scope); Dioxus warned that
   it could be dropped while in use.

## Decision

* **Your design is the sheet.** `check_yours` holds the stem thickness and the
  footing (width, thickness, projection past the soil face) as entered, uses
  the bars the engineer fixed, and lets the designer pick only bars left on
  Designer, for those sizes. It never changes a size. `optimize` is the
  designer's lightest wall for the same criteria (designer limits apply; the
  engineer's sizes and bars do not). `RetainingWallResult` carries both
  (`optimized`, absent on results stored before v9). Ratio chips, the sheet
  and Print are for your design; a "Sheet for" switch shows the optimized one.
  A side-by-side pod lists sizes, bars, steel, concrete and every D/C, with
  "Use optimized sizes" to copy the designer's stem and footing into the
  inputs. New sheets and the examples start at the designer's sizes
  (`Inputs::with_optimized_sizes`) so they pass as entered.
* **A failed search shows the entered footing**, the first wall that passed,
  and on a gross basis says why widening cannot work and what the designer
  gets on a net basis.
* **Method v9** (major bump, goldens re-recorded). `migrate` moves a v8 held
  stem thickness (`design.thickness`) into `wall.thickness`, the thickness the
  sheet now checks, and clears the hold.
* **Classic screen removed.** The generated form gained what only Classic had:
  the soil-type preset (Bowles), the gross/net choice (no longer hidden under
  Advanced), and the project SDC note with a k_h prefill button. The what-if
  group is now "Your reinforcement".
* **Pages follow the route.** Seeded workbenches are keyed by run id;
  `AnalysisSuite` and the history sidebar feed their fetches from signals set
  from the route on each render. The engineering tree also refetches whenever
  the change feed announces any save (`DocStore::changes`). The
  history-restore signal is owned by the root scope.

## Consequences

* What the engineer types is what is checked and printed; the designer is a
  reference beside it, not a replacement.
* Stored v8 runs show "upgrade"; accepting moves the held thickness as above.
  Their footing becomes "your" footing (it was whatever the run held, often
  the example's), so review the comparison after upgrading.
* Every evaluation runs both designs. The held check is cheap; the optimizer
  costs what it did before.
* Rule for screens (AGENTS.md rule 14): a closure given to `use_resource`,
  `use_get`, `use_get_when` or `use_effect` must not capture a plain value
  that can change on a later render; read it from a signal (or
  `use_reactive!`), and key a component by the record it edits.
* Not done: a footing-size limit for the optimizer, gross bearing measured
  against a gross allowable (qₐ + γD_f), and the same captured-value audit in
  the other suites (plan-ui's new project form has one candidate).
