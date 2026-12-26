# Calculations

How a calculator is written, stored, versioned and shown. Why it is this way:
[decision 0003](../decisions/0003-calculations-on-the-graph.md).

## The layers

```
calcs/<family>         Method impls: pure math, no UI, no storage
crates/ses-calc        the contract (Method, MethodVersion, Port, Outcome, Governing,
                       fingerprint, golden runner)
crates/ses-calcs       registry() of every method + golden cases (goldens/<id>/<case>.json)
crates/ses-calc-store  calc nodes on the graph, /api/calc, PortSource
crates/ses-program     sheets people build, run as Methods; /api/programs (programs.md)
crates/ses-figure      Sketch -> Drawing: scale, page-sized text, label spots, style, SVG for print
crates/ses-calc-ui     CalcForm + SketchView: input screens generated from a description
suites/<name>          feeds ports it owns (analysis: criteria), forwards its endpoints
suites/<name>-ui       groups methods and picks the screen (analysis-ui: groups.rs)
```

Dependencies only point down this list. A method never sees a suite; the
store never sees a method's Rust types (JSON in, `Outcome` out).

## Writing a method

```rust
impl Method for RetainingWall {
    fn id(&self) -> &'static str { ID }                 // permanent; stored calcs name it
    fn version(&self) -> MethodVersion { MethodVersion::new(1, 0, 0) }
    fn ports(&self) -> &'static [Port] { &[Port::CRITERIA] }  // only if it reads them
    fn blank(&self) -> Value { .. }
    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let input: MyInput = inputs.parse()?;
        let criteria: DesignCriteria = inputs.port("criteria")?;   // default if unbound
        let result = solve(&input, &criteria);
        Ok(Outcome::of(&result)?.governing(governing(&result)).passes(result.ok))
    }
}
```

* **Governing ratios** are the same shape for every method
  (`Governing { label, ratio, ok }`). The page header, stored node and QC all
  read them; screens do not compute their own.
* **Ports** are what other nodes feed. Declare only what the method truly
  reads: a declared port draws an edge and makes the calc go stale when the
  source changes.
* **Versions**: major when numbers or the meaning of an input change; minor
  for new optional inputs; patch for fixes that leave every golden alone.
  Changing the input shape needs a `migrate` step (one per version, tested).
* **Goldens**: add cases in `crates/ses-calcs/src/goldens.rs`, record with
  `SES_GOLDEN_UPDATE=1 cargo test -p ses-calcs`, commit the JSON. A golden
  diff in review means numbers changed: that must come with a major bump.
* Register it in `crates/ses-calcs/src/lib.rs`. A method that is not compiled
  in, such as a sheet someone built, comes through a `MethodSource`
  (`Registry::with_source`): `get` and `find` see it, the lists do not.
* `Method::not_for_issue` says why its sheets cannot be issued; the store
  refuses them.

## Calc nodes

Stored in space 9 (`analysis_run`) with history snapshots in 19. Edges:

| Kind | Roles | Meaning |
| --- | --- | --- |
| `analysis.about` | `run`, `project` | which project the calc belongs to |
| `analysis.history` | `run`, `revision` | a prior save (one per editing session, plus one per upgrade) |
| `calc.input` | `consumer`, `source` (attrs `port`, `source_version`) | what the calc read, at which version |
| `analysis.used` | `run`, `criteria` | legacy form of `calc.input`; read, never written |

Rules the store enforces:

* **Server computes.** The client sends inputs; the result is always the
  server's. Inputs are a JSON object under 16 KB.
* **Pinned version.** A node made by another major refuses saves (400) until
  `GET /api/calc/nodes/{id}/upgrade` (preview) and `POST` (accept). A node
  saved by a newer server is refused by an older one.
* **Stale is a flag.** `stale` is true when a bound source is no longer the
  current one, or has a new version. Nothing reruns on read; the server runs
  what is stale after each save (ADR 0163).
* **Issued is frozen.** `POST /nodes/{id}/issue {issued:true}` needs a
  current, non-stale calc; saves and deletes then answer 403 (not 409, so the
  client's save loop does not retry). Only admins reopen.
* **Sources referenced by a calc are frozen too.** Before editing a source in
  place, check `ses_calc_store::used_as_input`; if true, write a new revision.
* Saves take `?version=N` and announce `ses_calc_store::keys::node(id)` on
  the change feed, as in [saving.md](saving.md).

## Feeding a port

The suite that owns the data implements `PortSource` and the composition
root registers it (`CalcStore::with_source`). Analysis does this for design
criteria (`suite_analysis::server::CriteriaSource`): `resolve` returns the
criteria JSON, the current criteria node and its revision number; `current`
returns just the node, cheaply, for staleness checks; `publish_values`
creates the project's shared value nodes on demand (projects saved before
values were nodes).

A method may also name one calc in its own input. The optional JSON port
`diaphragm` is not a project-wide source. A load with `source` `diaphragm`,
or a special wall still on `load_source` `diaphragm`, names a wood-diaphragm
calc. Evaluation loads that result (one id under `diaphragm`, every id under
`diaphragms`) and records a `calc.input` edge. The calc is stale when that
diaphragm's version moves or the calc is deleted. The store only passes the
result through. A legacy special-wall link divides the governing ASD
reaction. A load row takes the line's strength-level wind, seismic, and earth.

## Linking inputs to shared values

A port hands a method a whole document. Most inputs are one number that
the project already knows (f′c, fy, allowable bearing, a roof's snow load).
Declare those in `Method::links`:

```rust
fn links(&self) -> &'static [LinkField] {
    &[LinkField::new("/wall/fc", "Concrete f′c", "concrete.fc", "psi")]
}
```

* `concept` is a quantity in `ses_codes::LIBRARY`; the unit must have the
  quantity's dimension (a test in the analysis suite checks every method).
* Saving criteria writes one value node per number (space 22), with
  `value.of` from the project, `code.denotes` to the quantity and
  `value.cites` to the provision it comes from in the project's adopted
  frame (`project.adopts` → IBC 2021 or 2024 bundle; ADR 0008). The values
  are the criteria sheets' lines that carry a concept, so sheet and values
  are one list. Only changed values (or changed citations) are rewritten.
* A value that loads part of the building (a wind pressure on a wall, an
  uplift on a roof) also has one `value.on` hyperedge to every part thing
  it acts on (ADR 0074). `ses_codes::values_on(part)` answers what acts on
  a part, for a member check that links to the loads on its own part.
* A `calc.link` edge (consumer calc, source value, attr `field`) is the
  link. Evaluation copies the value into the input, converted to the
  field's unit, and records binding `field:<pointer>` at the value's
  version, mirrored as a `calc.input` edge. The calc is stale when that
  value's version moves or the link's value is deleted.
* Blank new calcs auto-link inputs with exactly one candidate.
  `LinkField::manual()` opts out. `PUT /api/calc/nodes/{id}/links` sets
  links (type-checked: same concept, same project); `POST .../links/auto`
  links what is unambiguous.
* `LinkField::needed()` (ADR 0169) is for a site or building value whose
  blank would be unsafe as zero (S_DS). Make the input optional. A blank one
  is linked on every save, refresh and upgrade, as soon as the project has
  exactly one value. While it has none, the method fills its result's
  `missing` with `ses_calc::own::missing`, puts that first in its notes and
  does not pass. A typed 0 stays the engineer's.
* The page strip (`analysis-ui/src/calc_status.rs`) lists the links and
  offers the project's values of the right concept.
* An automatic link that finds no value when a sheet is made stays open: the
  box holds the method's starting number and takes the project's value once
  there is one, until someone types there (ADR 0170). Dead and live loads do
  not (`LinkField::follows`).

A linked input overrides whatever the form sends for it; unlink to type a
different number.

**Any box, by name** (ADR 0163). `links` is for what should link by itself.
Beyond it, every number box and load cell takes any value of the project as an
expression: `seismic_sds`, `wind_building_garage_v_ns/(40 ft)`,
`roof_beam_support_a_dead`. The name is the value's whole key with `_` for
`/`; the last part alone works while it names one value. The chain button
lists them (`ses-ui/src/fields/project_names.rs`). The values are:

* every number of the criteria sheets, with a quantity or without;
* what each sheet gives: `Method::gives` lists `Give { key, group, label,
  value, unit }`, with `Gives::cases` for a reaction by load case. Give what
  another sheet designs for, say in the label whether it is unfactored,
  strength or ASD, and never rename a key once shipped.

A last key part that is a load case (`support_a/dead`) means an unfactored
load of that case: a load row can then take the whole reaction at once.

`ses-calc-store/src/store/project.rs` records each name as binding
`name:<name>` with a `calc.input` edge, refuses loops, and after a save runs
the sheets downstream (`CalcStore::changed`, in the background; `POST
/api/calc/projects/{id}/refresh` does it now and answers what moved). Issued
sheets are never run.

**Picks** (ADR 0047). A choice input can follow a project decision the
same way a number follows a value: `LinkField::pick(path, label,
criterion, choices)` names a criterion of the criteria library
(`ses-criteria/criteria/building.criteria`) and maps each of its options
to the input's own choice id. The source is the project's pick node
(space 50, `ses_codes::picks`): `pick.of` to the project, `pick.is` to
the option's library node (space 49). Evaluation writes the mapped choice
and records the pick's version; moving the pick rewrites the pick node,
so the calc goes stale. Wood diaphragm's `/distribution` follows
`roof_diaphragm` (semi-rigid designs for the envelope).

## Checks of things (system-core step 7)

A check is a calc node that is about things in the system store.
`CalcStore::create_check` (`POST /api/calc/projects/{id}/checks`) takes a
`NewCheck`:

* `of`: the things it checks, each with a role. Each is a `check.of`
  edge (calc → thing, attr `role`). `CalcStore::checks_of(thing)`
  (`GET /api/calc/things/{id}/checks`) lists them.
* `reads`: inputs filled from things. Each is a `check.reads` edge
  (calc → thing, attrs `field`, `reading`, `unit`). The reading is an
  `ses_system::Reading` (`size.x`, `clear_span`, `span`). The store reads
  it through `ses_ports::ThingReader` (the system store implements it).

Every thing a reading came from is a `calc.input` binding `geo:<field>#<n>`
at that thing's version. The check goes stale when one of them changes,
and only then. A header's `span` reads its opening and its own bearing, so
widening one opening stales that header's check and no other. Saving the
check reads the new number.

The method is an ordinary method. It does not know that its input came
from a thing.

A type's role can name the feed for its check (`feed /height_ft size.z` in
`kinds/building.types`), so a slot filled from a type reads the right
number without anyone typing it. The first method written for this is
`wall_stud` (`calc_members::WallStudCalc`, engineering in
`ses_wood::stud`): a sawn stud under axial load and out-of-plane wind, to
NDS with ASCE 7 ASD combinations. Besides the ratios it reports
`max_height_ft`, the tallest stud of that size, spacing and load that
passes, which drafting can show beside a wall. Its assumptions (pinned
ends, sheathing bracing the weak axis) are in its notes. The openings of
the wall are rows on the same sheet, with their king and trimmer studs
counted from the wall's loads and wind.

`concrete.beam` (`calc_members::ConcreteBeamCalc`, engineering in
`ses_concrete::beam`) is the ACI 318-19 check for a rectangular, singly
reinforced, simply supported beam. Superimposed load is a named load with
D, L, S, and Lr (ADR 0048); 1.2D + 1.6L is used, and roof live or snow
replaces live when that combination is larger. A masonry lintel is that check with
opening loads: bearing, wall weight, and arching when the wall above can
form an arch. A deep member (clear span over h of 4 or less) is flagged
for strut-and-tie and is not given φMn as its design strength. A lintel
in a special wall stays on `concrete.special_shearwall`. The older `beam`
method remains the multi-material design aid.

`concrete.special_shearwall` (5.1.0, ADR 0045, ADR 0048) is described in four pods:
Wall (geometry and openings only, drawing of the geometry), Loading (free
body diagram; each load is a label and a table of wind, seismic, and earth,
taken from a building surface, a diaphragm line, or typed; Cs linked to the
`seismic.cs` quantity), and Construction with sub-pods Properties (cover
condition Exposed or ICF), General wall properties (minimum reinforcement
by default, one curtain when tw is at most 6 in) and Boundary
reinforcement (extent cover + s/2 unless 18.10.6 asks for more). Each
construction choice is a numbered step on the sheet that cites provisions
and gives the reason (ICF, low force, many openings), and the same step is
shown under its sub-pod. Each load type is its own case; cases are never combined.

`wood.beam` (`calc_members::WoodBeamCalc`, engineering in
`ses_wood::beam`) is the NDS (ASD) check for a wood beam or header on any
number of supports (a `supports` table, one row each; two rows are a simple
span, [ADR 0127](../decisions/0127-table-of-supports.md)): plies of 2x, glulam, or SCL. Tributary loads, point loads, and
partial loads are each a named load with D, L, S, and Lr (ADR 0048). A
building surface supplies the pressures; a width makes the line load. Wind
and seismic may be entered or linked from a diaphragm and are not added to
the ASD gravity combinations. Every ASD gravity combination is
checked with its own CD (and so its own CL). Shear at d, bearing on the
beam and on the studs below, and live and total deflection are checked.
`size_options` runs the same check over common sections for the sheet's
sizing table. Wood headers, ridges and beams in the building types point at
it ([ADR 0044](../decisions/0044-wood-beam-and-header.md)).

`floor_joist` (`calc_members::FloorJoistCalc`, engineering in
`ses_wood::floor_joist`) is one of a row of joists. Lumber, LVL and LSL run
on `wood.beam`'s engine, page and pictures with the floor load over one
spacing as the first load; a TJI I-joist is checked against its maker's
values from the code library. It adds least bearing, the line load on each
support by case, the longest span at each spacing and the natural frequency
([ADR 0152](../decisions/0152-the-joist-sheet-runs-on-the-beam-engine.md)).

A method whose result names a member choice declares
`Method::choice_fields` (the inputs that together are the choice: for
`wood.beam` the member kind, size, product and stock) and
`Method::chosen_label`. Such a sheet can offer **alternates**: other
choices for the contractor, kept as graph edges (space 69 `calc_offer`,
one per sheet, `offer.of` and ranked `offer.is` edges to shared space 70
`calc_option` nodes), never as a list in the input. An alternate is
checked again with the sheet's inputs, links and member reads whenever it
is read (`GET /api/calc/nodes/{id}/alternates`, `PUT` with `?version=`),
and `GET /api/calc/projects/{id}/schedule` lists every such sheet by mark
with its choice and alternates (Engineering › Schedules). See
[ADR 0079](../decisions/0079-alternates-and-schedules.md). They are ticked
in the sizing table on the input page, and each is worked in full in the
results and in print
([ADR 0131](../decisions/0131-sizing-options-on-the-input-page.md));
`wood.column` and `concrete.column` take them too. `Method::choice` leaves
out the fields a member does not use, so one member is always one option.

Such a sheet may also **size itself**: which families its sizing table
tries is a relationship too (space 71 `calc_tries`, one per sheet,
`tries.of` and ranked `size.tries` edges to shared space 72 `size_family`
nodes), read and replaced through `GET`/`PUT /api/calc/nodes/{id}/tries`
(`calc/tries/{id}` doc). The store keeps each family's value opaque; the
method defines it (`ses_wood::beam::SizeTry`). The wood beam follows the
lightest passing section until the engineer keeps one (`kept`). See
[ADR 0080](../decisions/0080-wood-beam-sizing-first.md).

## The page as a bigraph (ADR 0100)

`Method::page` describes a run's page for the node editor:
`ses_calc::page::Page` holds pods, values and compute nodes. A compute
node reads values and makes values (a functional hyperedge, also a node).
Give it the formula (`Compute::formula`, in the code library's grammar,
value ids as variables) whenever it is one formula, and
`.implements(CodeRef)` when it *is* a library equation; otherwise
`Compute::sealed` with a sentence saying what it does. Use the code
library's symbol names as value ids where it has one.

`ses-calcs/src/pages.rs` checks every golden case: the page is well formed
(`Page::problems`) and every formula and library equation gives the page's
number again within 0.1 % (`ses_codes::page_check`). A method that
describes its page comes off that file's `NOT_YET` list. The node editor
opens a calc into its page (`GraphSource::inside`; Open graph on the calc
strip); `GET /api/calc/nodes/{id}/page` returns it with the checks.

## Showing calcs in a suite

Use `/api/calc` (`ses_calc_store::client`) or, in analysis, its own
`/api/analysis/runs` which forwards there (`RunDto` carries `stale`,
`needs_upgrade`, `governing`, `issued_at`). Keep grouping and the
method-to-screen table in the suite's UI crate, like
`suites/analysis-ui/src/groups.rs`. A method missing from that table still
runs and saves; it has no button yet.

A page only reads the inputs of today's method, so `/api/analysis/runs`
sends a calc that needs an upgrade (and its older history entries) with its
inputs migrated (`service::opened`); `/api/calc/nodes/{id}` keeps sending
what was stored. The page works them as a preview beside the saved result
and saves nothing until the upgrade is accepted (`PageSave::paused`). Inputs
a page still cannot read show a notice and no result (`suite::opens`), never
the page's starting values.

In analysis, every calc page shows `PageSave::calc_status()` in its notices
(`suites/analysis-ui/src/calc_status.rs`): issued (admins reopen), needs
upgrade (preview the before/after governing ratios, then accept; the
migrated inputs reach the workbench through `HistoryRestore`), stale
(recompute with current criteria), or an Issue button. Each action is a
`Doc::command`, so it is ordered with the page's own saves. The engineering
tree adds "· stale", "· upgrade" or "· issued" to a leaf.

## Describing inputs: generated screens

A method can describe its inputs (`Method::schema`) and draw itself from
them (`Method::sketch`). `ses-calc-ui` turns that into the screen, so a new
calculator needs no hand-written form. The retaining wall is the pilot
(`calcs/retaining-wall/src/describe.rs`). Its hand-built "Classic" screen
was removed in ADR 0035; the generated form is the only input screen.

* **`Schema`** (`ses_calc::schema`): `groups` (id, label, note, `when`) and
  `inputs`. Each `InputSpec` is self-describing: `path` (JSON pointer into
  the method's input), label and symbol, help, `kind` (`Number { dim, unit,
  min, max, optional }`, `Choice`, `Toggle`, `Text`, `Table { columns }`),
  `advanced` (behind "More inputs"), `when` (visibility condition on another
  input), `code` (clause refs), `sketch` (the drawing item that shows it) and
  `drives` (labels of the governing checks it moves). An optional table
  number column (`optional: true`) clears to null when emptied.
* **Code clauses** are `ClauseRef { code, loc, title }` with an `address()`
  of `code:{code}/{loc}`. Today that is text for the info pane. When the
  design codes become graph nodes, the address is what an input will link
  to, so keep `code` and `loc` exact.
* **Units**: values are stored in the method's units (`unit`); the form
  shows and accepts SI through `ses_calc::units::convert` and converts back.
  Expressions with units (`10'+6"`) still work in number fields.
* **Live ratios**: the page passes `governing` from the live preview; each
  group header shows the worst ratio of the checks its inputs `drive`, and
  the chips light up while an input that drives them is hovered or focused.
* **Nested groups**: `Group::under(parent)` makes a sub-pod. The form draws
  a child inside its parent's pod, below the parent's inputs; a parent's
  `drives` include its children's. `InputSpec::fixed_rows()` is a table of
  extra columns for an array another table owns (no add or remove).
  `CalcForm` takes `extras: Vec<(group id, Element)>` so a page can show
  extra material (the design basis) inside a group.
* **`Sketch`** (`ses_calc::sketch`) is data, not SVG: regions, lines,
  dimensions, arrows and labels in model units (ft, y up). An item that
  shows an input names its path; clicking it focuses the field, and
  focusing the field highlights it. `warnings` are drawn under it.
* **Pictures in pods** (`Method::views` → `Vec<View>`): named sketches
  (a plan, a free body diagram, a section). A group with `view: Some(id)`
  draws that picture full width (`Wide`) at the top of its pod, above the
  inputs, so the picture sits in the pod whose
  inputs it shows; a group with a view but no inputs still shows. The
  wood diaphragm is the first page built this way (ADR 0032). A view may
  evaluate the method (the free body needs reactions); keep it cheap.
* **`Method::edit(&mut Value, path, new)`** applies one edit. The default
  just sets the value; override it when inputs are tied together (picking a
  soil preset, a wall type that implies a pressure mode). The form never
  holds such rules, so every platform gets the same behaviour.
* **Layout**: the method may still record `Layout { columns, sketch }` as
  data, and a page may pass its own `layout` to `CalcForm`. The screen does
  not use it to place groups side by side. Groups stack in schema order,
  each one a collapsible pod. The sketch is a full-width drawing above
  them. Inputs sit in one centered column, one field per row (ADR 0030).
  The workbench itself is two pages in the stage, inputs and results (criteria
  calls the second page Sheet). They sit side by side when the stage is at
  least 1056px wide; otherwise the closed page is a tab on the right
  (ADR 0055).
  A group the description leaves out of `columns` is still shown.
* **Server**: `GET /api/calc/methods/{id}/schema`,
  `POST /api/calc/methods/{id}/sketch` and `POST /api/calc/methods/{id}/views`
  (body: input JSON) serve the same
  descriptions, for the web and mobile shells.
* `schema.validate(&input)` returns the problems the form shows per field
  (limits, missing required values). It does not replace the method's own
  checks in `evaluate`.

## Reports, the audit textbook and the re-check (ADR 0046, ADR 0069)

A sheet's result is one graph, and everything people read or print is a
slice of it (`ses-report`, ADR 0132): **One page**, **Detailed**, **Audit**,
and the views engineers make. `ResultGraph::of(&Sheet)` is the graph,
`Slice` says what to show, and `slice::page(&Sheet, &Slice)` is the page, the
same on screen and on paper. The steps, `StepFigure`s and key results come
from `Method::work`; call `SheetDoc::work_from(&Method, Some(&result))`.
`ses-calcs/src/levels.rs` checks them on every golden case.
`cargo run -p ses-report --example slices -- <folder> [method]` writes the
three views of every golden case.

* **Criteria sheets**: `ses_criteria::criteria_work` runs the sheet with a
  traced code frame (`Frame::traced`), so each provision it evaluates
  becomes a step; `work::hand` adds the sheet's own arithmetic.
* **Made views**: space 80, one document each (`keys::result_view`), shared
  by the office; `/api/analysis/result-views`.
* **The audit** (`ses_book::audit`): marks per engineer, two to agree;
  one sheet in `ONE_IN` picked for a check until the calculator is marked
  proven. `/books/{method}/proven`, `/books/{method}/sheets/{sheet}`,
  `/picked-sheets`.

* **Free bodies** (ADR 0087): build a `ses_calc::fbd::FreeBody` (nodes,
  members, actions; `hold`, `fix` or `cut` add the reactions by statics;
  `simple_span` and `standing` for the common shapes; `tag` names an
  action on the drawing) and add it with `Work::add_body(step, body)`. Add
  `with_diagrams(member, &[Axial, Shear, Moment])` for N/V/M along a member.
  The renderer draws forces to scale with their values on them and prints
  ΣF and ΣM; `levels.rs` fails a balanced body that
  does not close. Test that the body gives the sheet's governing number.
  Look at the pictures with `cargo run -p ses-report --example detailed --
  <method> out.html '<json patch>'`.

* **Worked steps**: `ses_calc::WorkStep` is the one shape. `From<&ses_check::Step>`
  converts the shared step; a method with its own step type maps it in the
  sheet (the retaining wall's `work_steps`). Pass the steps to `CalcForm`
  (`steps`) so the input usage graph can find them.
* **`SheetDoc`** (`suites/analysis-ui/src/report.rs`): built from the method,
  title and input, then `.governing(..)`, `.work_from(..)`, `.own(..)` (the
  sheet's result tables, a heading each), `.schedules(..)`, `.warnings(..)`,
  `.engineer(..)`; `SheetDoc::criteria(id, ..)` for a criteria sheet. Hand
  it to `ResultsPage { doc, sheet }`: it draws the picker, the open view
  and the one Print button. `sheet` is the run, or the project for a
  criteria sheet: what a random check is about.
* **Audit textbook** (`ses-book`, ADR 0069): a method's commentary is a
  `.book` file in `crates/ses-book/books/` (add it to `ses_book::SOURCES`),
  imported into the graph at start. Each topic names the sheet steps it
  explains (`steps`, title prefixes) and the pictures it draws (`views`);
  `ses-report/tests/textbook.rs` fails when a golden step of a method with
  a book is explained by no topic. Cite code provisions by library key
  (`nds-2024 @ Eq. 3.3-6`, checked against the code library) and textbooks
  by their `source` key; a textbook location not checked against the copy
  ends in `?` and prints "verify". Never write a page number we have not
  seen. Verification marks are recorded on Analysis › Textbook. Every
  registered method needs a book (`ses-calcs/src/books.rs`, ADR 0070).
* **Load combinations** (ADR 0070): never typed. `ses_codes::combos`
  reads ASCE 7 Chapter 2 of the edition named by the input's `asce7`,
  which the method sets from its linked criteria
  (`ses_criteria::bound_asce7`); wood ASD rows carry their CD
  (`ses_wood::combos`).
* **On screen**: `Verdict`, `ResultTable` (cells over 100% marked) and
  `StepList` (typeset, with "SES re-check: n of n equations agree") from
  `result_views.rs`. Put the steps in a "How it is checked" pod.
* **Re-check**: `ses_report::verify::recheck(subst, result)` evaluates each
  printed substitution (units, √, powers, trig, min/max) and compares it
  with the printed number to half its last digit plus 0.5%. A unit change
  the line leaves unwritten (÷12,000 for in-lb to kip-ft) is named rather
  than failed. `crates/ses-report/tests/goldens.rs` runs it over every
  recorded golden: a step whose arithmetic does not follow fails the build.
* **Input usage**: `ses_calc::usage(schema, path, steps, governing, views)`
  finds the steps that name an input's symbol, the checks it drives, its
  clauses and the pictures that draw it. `CalcForm` passes it to
  `EngineerInput` (`usage`), whose graph button shows it.
* **Pictures**: give a group a `view` when it has something of its own to show, and draw it in `Method::views`. It
  shows only what that pod is responsible for. `Group::report(id)` prints a
  fuller picture there in the report, such as the free body with reactions.
  `Schema::one_picture` names the view the one-page result shows: the member
  with its loads and reactions. Without it, that page takes the first step's
  picture.
  Say what is there and put the **number in the item's own text**; there is
  no table under a picture (ADR 0124). `ses-figure` picks the scale, the text
  size and a clear spot for each label, so place a label at the thing it
  names and do not work out gaps. A dimension's `offset` is to the *left* of
  a→b: going up, a positive offset is on the left. Then say what the layout
  cannot know: `.in_units(Unit::Feet)` for a real thing (it prints to a
  standard scale), `.tinted("load", LoadKind::Snow)` for the items a load
  colors (keep its letter in the text), `tips` for what an item says when
  pointed at, `probe` for values to read along a member (`with_diagrams`
  fills it in). `SES_PICTURES=out.html cargo test -p ses-report --test
  pictures` writes every golden's pictures to one page, and `SES_FAULTS=1`
  with `-- --nocapture` lists the labels a line runs through.

Writing one: describe every input the method reads, give each a
clause where a code governs it, name the checks it drives with the exact
`Governing` labels, and add tests that every path exists in `blank()` and
every `sketch` id appears in the drawing (see the retaining wall's tests).
