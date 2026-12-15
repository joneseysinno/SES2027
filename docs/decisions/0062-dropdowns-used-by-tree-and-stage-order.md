# 0062 Dropdowns are EngineerInputs; every input can show where its value goes; stage pages keep document order

Status: Proposed 2026-12-15 (aj: "the dropdowns are not patterned after the
engineer input ... the info about a dropdown should be in the info part";
"in the design criteria sheet, we should have the ability to look at the
graph tree where value is used. all of that should be the same across all
inputs"; "the input panel should always be on the left and results should
always be on the right, unless screen is too small, then we use the tabs on
the right side. right now sometimes just the results sheet shows up").

## Context

* ADR 0033 made `EngineerInput` the one box a person types into, but left
  selects native. A dropdown sat in a bare `label.field` with its meaning
  in a grey paragraph under it (or nowhere), no info button, no graph
  button, no "linked" lock, so a sheet read as two kinds of input.
* ADR 0046 gave calculator inputs a graph button (steps, checks, clauses,
  pictures on this sheet). Criteria inputs had none, and nothing showed
  where a value goes *across the project*: which sheets link to it, what
  those feed and what they check.
* ADR 0055 put a sheet's pages side by side or behind a right-hand tab.
  Three things made the results page open alone or sit on the left:
  1. **Registration order was effect order.** Each `Page` pushed itself
     onto the stage's list from a `use_effect`. Dioxus 0.7 runs effects in
     a `BTreeSet` ordered by (component height, `ScopeId`), and scope ids
     are reused slab slots, so after some navigation the results page could
     register first. The list order drove the grid column (`data-index`)
     and which page a narrow stage opened: results on the left, or results
     alone with the inputs behind a tab.
  2. **The chosen tab was a page id.** A workbench that remounts (the first
     save of a new sheet moves it to its run's address, which changes its
     key) gets new page ids; the choice no longer matched and the stage fell
     back to whichever page had registered first, so the toggle "did
     nothing" or flipped back.
  3. **A third page.** The Analysis suite (no project open) added a
     "Project" page beside every criteria sheet and new sheet. Three pages
     need 1592px to sit side by side, so on most screens one page showed and
     two were tabs.

## Decision

1. **Dropdown mode of `EngineerInput`**: `choice` + `choices`
   (`ses_ui::Choice { id, label, about, group }`) + `on_choice`. Same row,
   label, info button, graph button, lock and `compact` table form as a
   number. What each option means is its `about`, listed in the info part
   (the chosen one marked), never as a paragraph under the box. Options
   with a `group` sit under an `optgroup`. A stored id the list does not
   offer still shows ("not offered now"); nothing chosen shows "Choose…".
   Like the text box, the select has no `value` attribute (volatile in
   Dioxus): options use `initial_selected`, and later values go through the
   same idle-only script. `ses_calc::schema::Choice` gains `about`, so a
   method can describe its options.
2. **Where it is used, across the project**: `EngineerInput { uses }` takes
   an address that answers a `ses_ports::describe::UseNode` tree; the graph
   button shows it under "Across the project", below the sheet's own usage
   when there is one. The tree is read along graph links, not stored:
   * `GET /api/calc/sources/{node}/used-by`: a shared value or pick node,
     then the calcs linked to it (`calc.link`, or the `calc.input` binding
     evaluation records), the calcs that read those (`calc.input`, six
     deep), and the things each calc checks (`check.of`). A linked
     calculator input uses it for the value it reads.
   * `GET /api/analysis/projects/{p}/criteria/used-by?field=&choices=&pick=`:
     a criteria input. Which value nodes it moves is found by asking, not by
     a second who-reads-what list that could drift from the formulas: the
     input is nudged (a number by 10%, a flag flipped, a dropdown to each
     other option, eight at most) and the values are worked out again in the
     code library's frame (`ses_criteria::uses`). Each value that moved is a
     graph node; below it, the same calc-store walk. A building criterion
     also shows its pick node's readers.
3. **Stage order is document order.** A page takes a number when it is
   created (creation runs in the order pages are written), the stage keeps
   its list sorted by it, and after each change reads the pages' order from
   the document and follows it. The side-by-side grid no longer assigns a
   column by list position: pages fill columns in document order, so inputs
   (written first) are always on the left. The chosen tab is remembered by
   its label, which survives a remount. Every page has a tab on the narrow
   rail, the open one filled, so the rail reads as a toggle. The project
   picker is a pod on the Analysis and New sheet pages, not a page.

## Consequences

* Every dropdown on the analysis sheets and calculator forms (criteria,
  building criteria, seismic, wind, building loads, geometry, parts,
  framing, load entry, shear wall, criteria links) is an `EngineerInput`.
  Pickers that run a command ("Add load…", "Add a building load…", the
  starter and add-part pickers, the reviewers count) stay native: they are
  buttons with a list, not values. Drafting, planning, project and invoice
  screens still have native selects; they move next.
* The used-by tree for a criteria input costs one evaluation of the
  criteria values per nudge (at most nine), only when the graph button is
  opened.
* Inside the criteria, "pg works out pf" is found by evaluation, not read
  from an edge. Storing it as `value.uses` edges at save would make that
  step a graph link too (and let other screens walk it without the
  criteria); that is the natural next step if the tree is used a lot.
* ADR 0055 stands; this changes how its order and tab choice are kept.
