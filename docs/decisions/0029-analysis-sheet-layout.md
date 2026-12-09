# 0029 Analysis sheets share one layout

Status: Accepted 2026-12-09
Context: Criteria sheets and calculator workbenches each invented a grid
(`pod-grid`, `row2`, `ff-grid`, side-by-side calc columns, a drawing beside
its fields). Switching sheets meant learning a new arrangement, and a pod
could not be folded away.

Decision: an analysis sheet (criteria or a calculator workbench in
`suites/analysis-ui`; not the code library browser) is a scrolling page of
pods. A pod grows with its content and does not scroll. It collapses to its
header, starts open, and does not remember that. Its body is one vertical
stack: a drawing, graph, or table spans the pod (`Wide`); inputs sit in one
centered column, one field per row (`Inputs`). Pass `collapsible` and `stack`
on `Pod`. Project, plan, invoice, and codes keep `Fields` and `Row`. The
generated calculator form stacks its groups the same way and ignores
`Layout.columns` for placement; the hint stays on the method as data.

Consequences: new analysis screens follow this without a fresh grid (the
rule is in `AGENTS.md`). Sheets get longer and the reader scrolls the page.
Other suites are unchanged. Collapse is not stored.
