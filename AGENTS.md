# Working on SES (for AI assistants and new people)

Rust 2024 workspace: Dioxus 0.7 desktop (`crates/ses-desktop`), Axum server
(`crates/ses-server`), one embedded graph (`crates/ses-graph`). Suites live in
`suites/<name>` (pure Rust, server + typed client) and `suites/<name>-ui`
(Dioxus screens). Full map: [README.md](README.md). Deeper notes: [docs/](docs/README.md).

## Rules that matter most

1. **Saving goes through `ses_ui::Doc`.** Never call a save endpoint from a
   screen, never keep your own dirty/saving flags, never debounce in an
   effect. Name the document in the suite's `keys` module, write a
   `DocSpec`, open it with `use_doc(Some(keys::thing(id)), ..)`, edit the
   draft, show `doc.status_bar()`. Text forms use `use_doc_form` (commit on
   leaving a field); server-side edits use `doc.command`. See
   [docs/architecture/saving.md](docs/architecture/saving.md).
2. **Rules live on the suite's server**, not in the UI and not in shared
   crates: permissions, validation (accept incomplete input), history. Every
   save endpoint takes `?version=N` (`ses_ports::ExpectVersion`), adds
   `expect.op(node)` to its `apply`, and answers `graph.version(&node)`.
   Nothing announces the save: the change feed comes from the ledger. A
   new kind of document registers its space in the suite's
   `register_documents` (node -> key and revision, ADR 0120).
3. **Buttons use `Action::run`; edits sent per keystroke/change use
   `Action::queue`** (never drops work).
4. **In a Dioxus effect, never read a signal you also write.** Use `.peek()`.
   Capture changing plain values with `use_reactive!`.
5. **Suites never import each other.** Share through `ses-ports` traits or
   graph edges. Only `ses-graph` touches storage (the infinite-db 0.5
   ledger). See [docs/architecture/graph.md](docs/architecture/graph.md) and
   [docs/architecture/storage.md](docs/architecture/storage.md). When SES has
   to work around infinite-db or infinite-db-reader, log it in
   [docs/infinite-db/feedback.md](docs/infinite-db/feedback.md) with what
   would fix it and why SES gains.
6. **Anything the server needs must not live in `ses-ui`** (it pulls Dioxus).
   Put it in `ses-ports` or the suite crate.
7. **Space ids** are in `crates/ses-ports/src/node.rs`. Re-read it before
   adding one; others add them too.
8. **Keep UI code portable** (desktop now; web and mobile later): timers via
   `ses_ui::sleep`; keep `tokio` and file system calls behind a `ses-ui`
   helper (like `ses_ui::files`) so a web build can swap them out.
9. **Rust modules use `name.rs`, never `mod.rs`.** Put the module root at
   `foo.rs` and children under `foo/` (e.g. `shearwall.rs` +
   `shearwall/tables.rs`). Do not create `foo/mod.rs`.

10. **Calculators are shared methods, not suite code.** A new calculator is
    a `ses_calc::Method` in a `calcs/<family>` crate, registered in
    `crates/ses-calcs`, with golden cases. Suites only group and show
    methods (e.g. `suites/analysis-ui/src/groups.rs`). Saved calculations
    are calc nodes in `ses-calc-store`; what a calc reads from other nodes
    is a port fed by a `PortSource`, recorded as a `calc.input` edge. Bump
    the method's **major** version whenever numbers or input meaning change
    (stored calcs then need a reviewed upgrade); write a `migrate` step for
    input shape changes. Describe inputs (`Method::schema`, `sketch`)
    so `ses-calc-ui` generates the screen; rules tying inputs together go
    in `Method::edit`. Inputs that are really a project value (f′c, fy,
    bearing, a surface's loads) are declared in `Method::links` with their
    quantity concept from `ses-codes`; never copy criteria into a method by
    hand. See
    [docs/architecture/calculations.md](docs/architecture/calculations.md)
    and [ADR 0005](docs/decisions/0005-shared-values-and-code-library.md).
11. **Code clauses and coefficients come from the code library**, whose
    master copy is the database (ADR 0007; [docs/codes/](docs/codes/README.md)).
    Read it through `ses_codes::master::load_catalog` or
    `ses_codes::higraph::CodeHigraph`, not by parsing text. Library ids are
    content addresses (`ses_codes::ids`): never `alloc_node` in space 21.
    Cite provisions that exist there (`ses-calcs` checks every citation);
    until the library editor exists, add a missing one to the `.code` import
    file, never code text, `?` if unsure.

12. **Analysis sheets share one layout.** Criteria sheets and calculator
    workbenches in `suites/analysis-ui` (not the code library browser, and
    not project, plan, invoice, or codes):
    * The page scrolls. A pod does not: it grows with its content, and the
      page moves. Do not put vertical overflow on a pod. A formula wider
      than the page may still scroll sideways.
    * A pod collapses to its header (title and commands). It starts open.
      Collapse is not saved. Pass `collapsible: true` and `stack: true` on
      `ses_ui::Pod`.
    * Everything in a pod is one vertical stack. A drawing, graph, or table
      goes in `ses_ui::Wide` and spans the pod. Inputs go in `ses_ui::Inputs`:
      one centered column, one field per row.
    * Do not add `pod-grid`, `pod-grid3`, `row2`, `ff-grid`, or a side-by-side
      calc column on an analysis sheet. Other suites keep `Fields` and `Row`.
    * The input page and the results page sit side by side when the stage
      is wide enough. When it is not, one page shows and every page is a
      tab on the right edge. Do not stack those pages. Write the input
      `Page` first: the stage keeps document order, so it is on the left.
      Do not add a third page beside them (a picker is a pod).
    * A picture is white paper and sets its own background.
    See [ADR 0030](docs/decisions/0030-analysis-sheet-layout.md),
    [ADR 0055](docs/decisions/0055-stage-pages-side-by-side-or-a-right-tab.md) and
    [ADR 0062](docs/decisions/0062-dropdowns-used-by-tree-and-stage-order.md).

    **Every screen of every suite** has the edges of the 3D window
    ([ADR 0229](docs/decisions/0229-every-suite-has-the-docks-of-the-3d-window.md)):
    * Left is the suite's own screens: `Suite { rail: true }`, and an `icon`
      on each `RibbonLink`.
    * Bottom is what the page can do: `Page { commands }`, and an `icon` on
      each `Button`. The wheel (right click) and the search (Ctrl+K) read
      those buttons, so never list a command twice. A filter and the save
      status go in `status`.
    * Right is the open item, never the suite: what it is and what it is
      linked to, from the graph. A page that shows many things calls
      `ses_ui::use_beside` with the one that is picked; a suite describes
      its items with `GraphSource`.
    * Never write a color in a screen's CSS. There is a light and a dark
      set, and both are the names at the top of `ses.css` (`var(--card)`,
      `var(--field)`, `var(--ok)`). A gold fill is `var(--hot)` with
      `var(--on-hot)` on it; gold words and lines are `var(--accent)`.

13. **Every typed entry is a `ses_ui::EngineerInput`**: numbers (`value` +
    `on_value`, with `unit`), text (`text` + `on_text`), multi-line notes
    (`multiline`), and table cells (`compact: true`). Never write
    `input { value: .. }` or `textarea { value: .. }` for something a
    person types: Dioxus rewrites `value` on every render and typed
    characters get lost. **A dropdown that sets a value is an
    `EngineerInput` too** (`choice` + `choices: Vec<ses_ui::Choice>` +
    `on_choice`); what each option means goes in `Choice::about` (the info
    part), never in a paragraph under the box, and never write
    `select { value: .. }`. A select that runs a command ("Add load…") may
    stay native. Checkboxes, sliders and file pickers stay as they are.
    Give an input that sets a graph value `uses` (the address of its
    used-by tree: `ProjectCriteriaSave::uses*` on criteria sheets,
    `save.uses()` to `CalcForm` on calculators). A calculator workbench
    calls `save.use_follow(..)` and passes `locked: save.locked()` and
    `uses: save.uses()` to `CalcForm`. See
    [ADR 0033](docs/decisions/0033-one-input-component.md) and
    [ADR 0062](docs/decisions/0062-dropdowns-used-by-tree-and-stage-order.md).
    **Every engineering number is an `EngineerInput`** (anywhere a person
    may want math); where the page keeps expressions it passes `expr`,
    `on_expr`, `names` and `invalid` (`CalcForm` does this from
    `ses_calc_ui::ExprStore`). Text, choices and non-engineering numbers
    (counts, money, page numbers) use `TextEntry`, `ChoiceEntry` and
    `NumberEntry`, which skip the parser. Minus is always minus in an
    expression (`8'-6"` is 7.5 ft). See
    [ADR 0121](docs/decisions/0121-engineer-expressions-kept.md).
    **A table a person types into is a `ses_ui::InputTable`**: pass
    `columns` and `rows`, apply the `TableEdit` it answers. It brings the
    empty row (never add an "Add" button), the info button on each header,
    and delete, duplicate and link on each row. See
    [ADR 0123](docs/decisions/0123-one-input-table.md). A list of loads is
    described in the method's schema (`Schema::loads`) and drawn by
    `LoadEntries`, so its cells keep expressions too. See
    [ADR 0125](docs/decisions/0125-expressions-in-load-lists.md).
    **Every number a calculator assumes is an input** (aj, 2026-12-23): an
    optional box, blank by default, whose value in use and source come from
    `Method::in_use`; never a constant the engineer cannot see. Give each
    category its own card (`Group`; `.folded()` when seldom changed), each
    worked-out length or size a name (`Method::derived`), and each input
    `help`, `example`, and `code` or `basis` (`Schema::unexplained` is
    tested). See [ADR 0138](docs/decisions/0138-every-assumption-open.md).

14. **The building has one catalog.** A wall, floor, roof, or foundation is a
    system. A header, window, joist, trimmer, or king is an element. A ply
    is a part. Name them with `ses_building::Thing`; the rank comes from
    `Thing::rank`. Criteria is the site and the building specifics that
    determine the forces. It does not define a second wall. A sheet, a
    template, or a check reads the catalog. It does not declare its own
    part, element, or member kind. See
    [docs/architecture/building.md](docs/architecture/building.md) and
    [ADR 0034](docs/decisions/0034-one-building-catalog.md).

15. **A hook closure never captures a value that can change.** Dioxus makes
    the closure given to `use_resource`, `use_get`, `use_get_when`,
    `use_memo` or `use_effect` once, on the first render. A prop or route
    value captured there stays at its first value: the analysis page kept
    fetching and saving the first run after Duplicate. Read such values from
    a signal set on each render (or use `use_reactive!`), and give a
    component that edits one record a `key` of that record's id. See
    [ADR 0035](docs/decisions/0035-retaining-wall-your-design-and-optimized.md).

16. **The app knows no domain.** Things, kinds, relationships, flows, types,
    roles and views live in `ses-system`. A wall, a beam, a header or a
    crane mat is library data, never a type in that crate. A thing keeps
    its id for life in `ses-system-store`. A suite links its own node to a
    thing; it does not own the thing. See
    [docs/architecture/system.md](docs/architecture/system.md) and
    [ADR 0037](docs/decisions/0037-systems-core.md). A reusable system or
    connection detail is a prototype in a `.protos` file, never code; a
    thing made from it holds only its overrides
    ([ADR 0083](docs/decisions/0083-prototypes-ports-and-connections.md)).
    The plan is one step
    at a time: [docs/plans/system-core.md](docs/plans/system-core.md).

17. **Every analysis sheet prints through `ses-report`.** Build a
 `SheetDoc` (`work_from`, `own` for the sheet's tables, `schedules` for what
 gets built; `SheetDoc::criteria` for a criteria sheet) and hand it to
 `ResultsPage { doc, sheet }`, which shows and prints every view. Show results with
 `Verdict`, `ResultTable` and `StepList`, and pass `steps` to `CalcForm`.
 Never write a sheet-local report, step card or result-table CSS. Every
 input pod names a picture (`Group::view`). Printed substitutions must
 re-evaluate to their printed result (`ses-report` golden test). See
 [ADR 0046](docs/decisions/0046-one-report-audit-and-input-pictures.md).
 The audit print is a textbook (ADR 0069): a calculator's commentary is a
 `.book` file in `crates/ses-book/books/`; a sheet's results page is a
 `ResultsPage` so the book shows beside it (ADR 0075); every step a sheet prints must be
 explained by a topic (`ses-report/tests/textbook.rs`). Cite only code
 provisions the library has and textbook chapters, never an unseen page
 number; mark an unconfirmed location `?`. See
 [ADR 0069](docs/decisions/0069-audit-textbook.md).
 **A new calculator ships with its book** (`ses-calcs/src/books.rs` fails
 without one; there is no exception list). **Never type a load
 factor:** take combinations from `ses_codes::combos` for the input's
 `asce7`, set from the linked criteria (`ses_criteria::bound_asce7`). If a
 calculator does not follow the code it cites, fix the calculator. See
 [ADR 0070](docs/decisions/0070-load-combinations-follow-the-adopted-edition.md).

18. **Outside documents live once.** A file's bytes are one library blob, in the
    file store beside the ledger, never in a record: store them through
    `ses_ports::blobs::BlobStore` ([ADR 0198](docs/decisions/0198-file-bytes-live-beside-the-ledger.md)).
 A document has editions, and a project's copy (a filing) is fixed to one
 ([ADR 0203](docs/decisions/0203-editions-and-project-copies.md)): name the
 edition, not the document, for anything that depends on what the file says.
 Files that only work together are one edition, a set
 ([ADR 0214](docs/decisions/0214-an-edition-can-be-a-set-of-files.md)).
 Look inside one only through `ses-file-read`, in its own process
 ([ADR 0223](docs/decisions/0223-files-are-read-by-a-process-of-their-own.md)).
 Tags on the filing and on the document filter a project's list. Sizing reads
 catalog values linked to the edition, and opens the original only when
 someone asks. See
 [docs/architecture/files.md](docs/architecture/files.md) and
 [ADR 0053](docs/decisions/0053-project-files-and-a-document-library.md).

19. **Results are slices of one graph** (aj, 2026-12-22;
 [ADR 0132](docs/decisions/0132-results-are-slices-of-one-graph.md)):
 **one page** for the calc package, **detailed** with all the work, **audit**
 for two engineers, and the views engineers make, on every analysis page.
 A view is a `ses_report::Slice`; never write a print or a view of one
 sheet by hand. In the detailed view every step shows its
 equation, the numbers in it and the answer, *beside a picture of what it
 works from* (a free body, a strain diagram, a model). A method supplies
 these through `Method::work` (`ses_calc::work::Work`: steps,
 `StepFigure`s naming their steps, key results); `SheetDoc::work_from`
 hands them to the views. `Work` also carries the code basis, the checks
 with demand and capacity, the loads passed on and a second look by another
 method, which the electronic audit compares
 ([ADR 0148](docs/decisions/0148-every-result-has-an-electronic-audit.md));
 `calcs/members/src/wood_beam/` is the pattern. `ses-calcs/src/levels.rs` checks every
 golden case. A new calculator ships with all of it; the `NOT_YET` list of
 older ones may only shrink. See
 [ADR 0078](docs/decisions/0078-three-result-levels.md).
 **Draw forces with `ses_calc::fbd::FreeBody`** (nodes, members, actions;
 `hold`/`fix`/`cut` add the reactions), never hand-placed arrows: one look on
 every sheet, forces to scale with their values on them, N/V/M diagrams, every
 balanced body must close ([ADR 0087](docs/decisions/0087-free-bodies-as-data.md)).
 **Numbers go on the drawing**, a load's tag on its input row, and no table
 under a picture (aj, 2026-12-22). **A pod's picture shows only what that pod
 is responsible for** (`Group::view`): the load pod shows supports and loads,
 not reactions or sizes. The whole free body goes in the report
 (`Group::report`). `ses-figure` lays every picture out; when
 `ses-report/tests/pictures.rs` fails, fix the picture, never raise its limit
 ([ADR 0124](docs/decisions/0124-pictures-laid-out-for-their-size.md)).

20. **Sizing options are picked on the input page, never on the results
 page** (aj, 2026-12-23). Use `SizePicker` (`suites/analysis-ui/src/options.rs`)
 in `CalcForm`'s `after`. Every option the engineer ticks is worked in full
 and is in the results and in every print: declare `Method::choice_fields`,
 `choice` and `chosen_label`, call `use_picked`, hand it to
 `SheetDoc::options`, and show `OptionsPod`. See
 [ADR 0131](docs/decisions/0131-sizing-options-on-the-input-page.md).

## Before you finish

* `cargo test --workspace` (the desktop crate needs GTK/WebKit dev libs on Linux).
  Golden calc results: `cargo test -p ses-calcs`. Record new or deliberately
  changed ones with `SES_GOLDEN_UPDATE=1 cargo test -p ses-calcs`, and say why
  in the commit.
* `crates/ses-server/tests/http.rs` is occasionally flaky; re-run once before
  chasing it.
* If you changed how something works, update the matching file in `docs/`
  in the same change, and add a `docs/decisions/` entry for a real decision.
  Take its number from `sh scripts/decisions.sh next`, and run
  `sh scripts/decisions.sh check` before you push. **Never add a list of
  decisions** to `docs/decisions/README.md` or anywhere else: the files are
  the list, and a shared list conflicts in every open pull request.
