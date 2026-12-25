# The system core

One model, [`ses_system`](../../crates/ses-system/src/lib.rs). Why:
[decision 0037](../decisions/0037-systems-core.md). The plan, one step at a
time: [system-core.md](../plans/system-core.md).

The app knows things, kinds, relationships, flows, types, roles and views.
It does not know whether a thing belongs to a building, a crane mat or a
suspension. That is data in a library. This crate has no domain words; a
test reads the source and fails if one appears.

## The words

| Word | What it is |
| --- | --- |
| Thing | One record: a kind, a level, a body, a stable id. `parent` is containment. `props` holds material and form. |
| Level | Part, element, assembly, system. Each may hold its own rank or a lower one. A wall is an assembly and a beam is an element (ADR 0136). |
| Kind | A library row: a path, a level, the faces and ports it offers, properties, and the kinds it is (`is-a`). A child inherits its parents' faces. |
| Relationship | One stored id (`rel.flush`), a word for the screen, and synonyms for search. See [relationship-vocabulary.md](../plans/relationship-vocabulary.md). |
| Place | The relationship that sets a pose: which face it meets, where along it, the gap, the quarter turns, the flip. |
| Flow | A quantity from one port to one or many. [`waves`](../../crates/ses-system/src/flow.rs) orders things so a later thing waits on everything that flows into it. A cycle is flagged and left out of the waves. |
| Type | A reusable shape with roles. Unchecked until an engineer checks it. |
| Role | A slot: a kind, a rule that makes it, the method that checks it, and how each input is fed. |
| View | A query: kind (a descendant counts), level, role name, and the thing it must sit inside. |

A kind path is the id. The graph node is a content address of that path in
space `kind_library` (43), so two imports of the same path name the same
node. Parents are `kind.is_a` edges (the child, then the parent), not
fields. [`import`](../../crates/ses-system/src/catalog.rs) writes a kind
when its record changed and links a parent that is missing; a second
import of the same library writes nothing. A kind the file does not
mention stays. A parent removed from a kind that is mentioned loses its
edge.

The file is one block per kind. `#` comments a whole line.

```
kind member/beam/header
  name Header
  level element
  is member/beam

kind support/footing
  name Footing
  level element
  is support
  prop form continuous|spread
```

`ses_building::Thing::kind_path` is the typed name for a catalog entry.
A lintel is `member/beam/lintel` in the file and is not a `Thing`: a
method for `member/beam` accepts a header and a lintel because both are
that kind. `system/beam` is a beam drawn on its own, an element. It is not
`member/beam`, the beam a method checks; its id keeps the old word because
saved projects name it.
`member/plate` is a wall plate. `plate` is the geometric parent of
sheathing, a ply and a crane mat. Form is a property of footing, not a
kind of its own. The building file and the lifting file ship in
`crates/ses-system/kinds/` and are imported when the server starts. The
lifting file adds crane, outrigger, pad, spreader bar, lug, sling and
soil, and uses `plate/crane-mat` from the building file.

A thing's id is its node in space `system_thing` (44), kept for the life
of the thing. [`ses-system-store`](../../crates/ses-system-store/src/lib.rs)
writes the record only when it changed, so an untouched thing keeps its
version. A parent is a `thing.in` edge. A place is `rel.mates` (the face,
the offset along it, the gap, the quarter turns, the flip, the lock). Any
other relationship is its meaning id, and a flow is `flow.<quantity>`.
A relationship may carry the writer's own words (`Constraint::said`,
stored as `said.*` attributes on its edge; the solver ignores them).
The root's `system.of` edge points at the project, and every thing has
`system.has` so the project can list them. Deleting a thing removes that
node and the edges that touch it, and leaves the others alone. Drafting
spaces 39 and 40 keep their records until that window is copied here.

The pure model still carries string ids. A save allocates a node for an
id that is not already one of this project's, then returns the model with
those node ids filled in. Saving that model again writes nothing.

**Revisions.** A project's system has one revision: the version of its
head node in space `system_head` (45; a content address of the project).
`load` answers it; `save` takes the revision it was made from and is
refused with a conflict (409) if anyone saved since, so a stale copy can
never delete a thing someone else added. A save that writes anything
bumps the head and announces `system/project/{id}` on the change feed
(`Store::announcing`). Links other suites held to a deleted thing (a
`check.of`, a `work.about`) come back in `Saved::dropped` so their owners
can flag them. The same relationship listed twice on a thing is refused.

## Placement

[`ses_system::solve`](../../crates/ses-system/src/place.rs) places boxes the
way the drafting window does: exact integers, quarter turns only, so a
chain of relationships does not drift. A face frame comes from the body.
The kind must offer that face, including a face inherited from a parent.
Flush slides a thing along the face it meets. Up to changes its size. Centered
lines the middles up. A circle of places is flagged.

The drafting window still solves its own designs. A test builds the same
boxes both ways and compares poses. Moving the window onto this solver is
a later step.

## Drafting designs are things (step 4)

Since step 4 the drafting window keeps its designs in the system store,
not in spaces 38 to 40. A design is one thing (kind `design`, rank system)
under the project's root. Each group and part is a thing inside it. `P1`
and `E1` are marks: the `mark` property. The thing's id is its node, and
it keeps that node for as long as it keeps its mark.
[`suite_draft::design::things`](../../suites/draft/src/design/things.rs)
does the conversion both ways.

The window types boundary functions ("joist_d / 2", "3'-6\""). Their text
stays in properties, exactly as typed. The core gets the numbers that text
works out to: the box size, the `rel.mates` place, and each relationship's
offset. A relationship's own text (its window word, offset as typed,
source, place in the list) rides on its edge as `said.*`, not as numbered
`rel.N` properties on the thing (ADR 0085). The window edits the text. Every other reader (the node editor,
checks) reads the numbers. One save writes both.

The drafting suite asks the store as a trusted suite
(`Store::trusted`), because it applies its own project rules first. A
design save reloads the system, replaces that design's things and saves.
If another design saved at the same moment, the save is retried. It is
refused only when this design moved.

A design in the 3D model has a place and the model as its parent. The model
holds it as one thing (`drawn::sub_model` stops there), with a box round its
parts (ADR 0196). Saving it keeps its place, links, systems and assembly.

On start, `DraftService::move_designs` copies each older design into its
project's system. The old nodes stay, and the new design records
`moved_from`. An old design id still opens the moved design, and a second
start copies nothing.

## The criteria building is things (step 5)

The criteria keep their building in the system store. The building is
one thing (kind `building`) under the project's root. Each part is a thing
whose kind comes from the building library (`wall`, `roof`, `floor`,
`foundation`, `support/footing`, `system/beam`, `system/post-line`).
The part's id (`roof-1`) is its mark. A criteria save keeps every part's
node; only the parts whose numbers changed get a new version.
[`ses_criteria::parts::things`](../../crates/ses-criteria/src/parts/things.rs)
does the conversion both ways.

* A part's numbers are properties, in Rust's shortest exact form, so
  they read back bit for bit.
* Each relationship is a core edge: sits on is `rel.bears_on` (one per
  part below), attached is `rel.attached`, held by is `rel.supports` from
  the support to the part, beside is `rel.abuts`. The numbers and the
  list order are a `link.NNNN` property on the part it places.
* The criteria node reads the building through `criteria.building`.
  The criteria record, the things and the criteria's own links (framing
  systems as `part.system`, roof steps as `part.adjoins`) are one write:
  `Store::save_then` lets a suite add its ops to the store's save.
* Criteria saved before step 5 keep their own `criteria.part` nodes. On
  start the server copies each current building once
  (`move_buildings`). Older criteria revisions now read the current
  building; the ledger keeps every earlier version of each thing.

Drafting reads the building from the store as a typed `Structure`; the
`BuildingSource` port is used only for a project the server has not
moved yet, and to change the building (the criteria's rules stay in
charge). A tree node whose parent is a building part links to that part's
node by `draft.child_of`. The tree's own nodes stay in spaces 32 to 37
for now.

## Types and roles (step 6)

A type is a reusable shape with roles. Each role names the kind that may
play it, the method that checks it and how its inputs are fed.
[`ses_system_store::types`](../../crates/ses-system-store/src/types.rs)
keeps them in the graph:

* A type is one node in space 47 (`type_def`), content-addressed by its
  id. Its graph version is the type's version: an edit to the type or to
  any of its roles moves it, and an unchanged save writes nothing.
* A role is one node in space 48 (`type_role`), content-addressed by type
  and name, tied to its type by `type.role`.
* `apply` writes, in one save, each player's `plays` field,
  `thing.plays` (thing → role) and `type.applied` (thing → type, attr
  `version`). A player's kind must be the role's kind or descend from it:
  a header can play a `member/beam` role, and an opening cannot.
* `out_of_date` lists the things a type was applied to at an older
  version. Editing a type flags its users and never rewrites them.
* `expected` lists the check slots: every thing that plays a role with a
  method. The calc store's `slots` (`GET /api/calc/projects/{id}/slots`)
  pairs each slot with the `check.of` check of that role, if one ran, and
  says whether it is stale.

The building types of plan §5 ship as data in
[`kinds/building.types`](../../crates/ses-system/kinds/building.types)
(`ses_system::parse_types`, `builtin_types`). The server writes each one
once, unchecked. A type already in the graph is never overwritten, because
an engineer may have checked it.

### One sheet per group of alike members (ADR 0049)

Slots are filled by the grouper, `CalcStore::make_sheets`
(`POST /api/calc/projects/{id}/sheets`; `GET` is the plan). It reads each
free slot's numbers through its role's feeds, groups them with
`ses_system::group` under the project's rule (space 51 `sheet_rule`:
tolerance in percent or in the input's unit, per-input overrides, ignored
properties, a cap), and keeps one sheet per group: `check.of` (attr
`by = group`) to every member, `check.reads` per input per member, and
evaluation feeds each input the worst of them (a feed ending in `low` is
worst when smallest). A hand-made or issued check pins its slot. A sheet
lists its members at `GET /api/calc/nodes/{id}/covers`; a member finds its
sheet at `GET /api/calc/things/{id}/checks`.

## Flows run the checks (step 8)

A library says which relationships make which flows, in a `.flows` file
next to its kinds (`crates/ses-system/kinds/building.flows`):

```text
rel.bears_on    force     own>to     each
rel.supports    force     to>own     each
```

`ses_system::derive_flows(model, rules)` turns a model's relationships
into flows, one per (thing, quantity) with every end it reaches: a thing
resting on two others is one flow with two ends. `each` gives every end the
whole of what the source passes on (a reaction per support); `equal`
divides it. The criteria building's save derives its flows this way, so a
porch roof flows into the wall it hangs on and the post line holding it.

A method says what it passes on with `Method::passes` (a quantity and a
pointer into its result): `beam` passes its support reaction, `column`
the load it takes down. A check reads what flows into its thing with the
reading `flow.<quantity>` (a type's role feeds it: `feed /loads
flow.force`). The calc store adds up each upstream check's pass, records
each upstream check at its version (`flow:<field>#n`), and records an
upstream thing with no check yet as lost, so the check stays stale until
it is checked. A check is also stale while anything upstream of it is.

`CalcStore::run_flows` (`POST /api/calc/projects/{id}/run`) re-runs the
stale checks of a project along its flows: `ses_system::waves` orders the
things, and each wave's checks run together on their own threads. A flow
loop is reported and its checks are not run.

### Lateral flows

A thing that resists another sideways **braces** it (`rel.braces`, a new
core meaning), at a face of the braced thing: a wall braces the roof at
grid line `A`. The rule `rel.braces lateral to>own length` makes one
`lateral` flow from the roof to every wall bracing it, and each end's port
is the face it braces at (`derive_flows` names an end's port after the
relationship's face; ends without one are `in`).

A method can pass one entry per receiver: `Pass::keyed("lateral",
"/lines", "label", ..)` on `wood_diaphragm` (5.0.0, whose lines now carry
`wind_lb` and `seismic_lb` at strength level). Each end takes the entry
whose `label` is its port. Ends with the same port share that entry by the
flow's share; `length` splits it by each end's `size.x`, recorded like any
geometry reading so lengthening one wall stales every wall on its line.

A reading can pick a number out of what is passed:
`flow.lateral/wind_lb`. The wood wall type feeds a shear wall's
`/wind_lb` and `/seismic_lb` that way, and its `/length_ft` and
`/height_ft` from the wall's size.

Not yet: `tributary` and `stiffness` shares, what a shear wall passes down
(hold-down forces to the wall or footing below), the criteria building
making wall lines and `braces` relationships by itself, and staleness when
a new flow is added into a thing whose check already ran (re-run it, or
run the project).

## Drawings read from a PDF (ADR 0051)

`ses-plan-read` reads a plan set, CAD or scanned (a scan is vectorized into
the same strokes first), into a takeoff of finds. `suite-draft` keeps the
review on the graph: set (`scan`) > view (`scan_view`) > find (`scan_find`),
the find's kind a `scan.is` edge to the kind library, the reader's guess a
`scan.proposed` edge, the person who ticked it `scan.checked_by`. Done
draws the finds in the 3D model, and the structural sheets are drawn from
that (ADR 0192); `scan.drawn` ties a find to its things. Sets built by an
earlier version still have a `takeoff` thing beside the model, tied by
`scan.made`, until they are next proposed. Command: Read a PDF, in the 3D
window.

An architect's set (ADR 0052) also gives levels, pitches and framing notes
(`ses_plan_read::facts`, kept on the set), and plans are lined up over each
other (`offset` on the view). "Propose structure" adds a view of proposed
footings, joist bays, headers, ridge beam and rafters
(`suite_draft::scan::frame`), checked like any find; "Structural sheets"
draws S-1 foundation, framing per floor, roof framing and schedules
(`suite_draft::scan::sheets`).

ADR 0054 adds a wall's roles (bearing, shear, non-structural: a person's
ticks over the reader's guess), moved finds and typed-over values on the
review (`FindPick.roles`, `moved`, `set`), stairs (stringers, a footing at
the foot, the opening's header and trimmers), heads and sills from the
elevations (`ses_plan_read::elevation`), shear walls that brace the floor or
roof above at a grid line (`rel.braces`, so lateral flows follow), and the
built takeoff as a drafting window source drawn as nested nodes
(`suite_draft::scene::from_things`). Placement (`ses_system::solve`) skips
relationships that place nothing.

ADR 0058 gives every find handles (window-level drag), splits outlines and
roof bays into pieces (`suite_draft::scan::pieces`, with the ASCE 7 Table
12.3-1 re-entrant corner and opening checks), reads each roof slope off the
elevations (`ses_plan_read::RoofEdge`, `SetFacts.roofs`) into its own roof
piece, draws a STAIR FRAMING sheet, builds checked headers and lintels
inside their walls, and cuts walls' openings in 3D. ADR 0060 draws each
plan as the framing plan of what its walls carry (`frame::carried_by`),
draws joists, trusses and rafters one by one (`frame::member_lines`), and
lets a person add openings (`POST /scans/{id}/finds`). ADR 0064 reads PDFs with no layers by pen weight, reads several PDFs as
one set (`read_sets`, `POST /scans/{id}/pdfs`), and keeps every PDF read in
the project's files through the `ProjectFiles` port (tagged "drawing set"
and the project code). ADR 0065 reads
pages drawn as stream arrays (AutoCAD LT), takes a framing plan's walls as
the storey under it, tells doors from windows by their swings and the
elevations, builds checked joist, truss and rafter bays (a split roof one
thing per piece at its own pitch; the drafting window draws them member by
member), and lets walls be added and deleted by hand. ADR 0066 made the
structural sheets from what the takeoff built (since ADR 0192, from the 3D
model), proposes beams
where joists end with no wall under them, and lets a person draw joists,
trusses, rafters and beams on a plan. ADR 0068 combines plans of one storey of
one building, from one PDF or several, into one view (`scan::combine`). ADR 0081 moves accept and discard onto the drawing
(`scan::chips`) and turns the right side into the properties the graph
needs, each marked typed, read, conflict or assumed (`scan::fields`). ADR 0082 reads the
whole set's numbered general notes and plan labels as assemblies
(`ses_plan_read::notes`), keeps them as note nodes, and works out which
finds each covers (`scan::notes`).

## Prototypes and connections (ADR 0083)

| Need | Use |
| --- | --- |
| A reusable system or detail | a `proto` block in `crates/ses-system/kinds/*.protos` (`ses_system::parse_protos`) |
| What it is with what it inherits | `Protos::resolve` (`Resolved`, each item `Said` by which prototype) |
| A thing's values and where they came from | `ses_system_store::protos::values` (`ValueOf`, `Source::Here` or `Source::Proto`) |
| Make a thing from one | `protos::instantiate` (writes `proto.of` at the prototype's version) |
| Change a value on one thing | `protos::set_values` (override nodes, `value.on`); `None` clears |
| A prototype changed | `protos::out_of_date`, then `protos::update_pin` |
| Keep a project tweak | `protos::save_as_variation` (a prototype `from` the original, holding only the tweak) |
| Which details fit two ports | `Protos::connections_for(kinds, a, b)` |
| Draw things from a prototype | `protos::draw` with `Gesture::Path` (one thing per run) or `Gesture::Outline` (a prism), on a face of a level (ADR 0084) |
| A drawn model and its levels | `suite_draft::drawn` (`model`, `level` kinds; `/api/draft/projects/{id}/drawn/*` routes; members drawn in the scene) (ADR 0086) |
| The library beside the 3D window: profiles, systems, details | `library.rs` (draft-ui), `ses_shapes::Section::series`, `Session::set_model` (ses-draw), `DraftService::model_drawing` (ADR 0130) |
| Details that join pulled pieces, and the pictures of details | `ses_draw::detail`, `detail_art.rs` (draft-ui) (ADR 0134) |
| Why a pulled piece is where it is on its face | `ses_draw::Keep`, `Drawing::settle` (ADR 0137) |
| What a pulled piece runs up to, lines up with, or is spaced with | `ses_draw::{Piece::upto, Keep::With, Set}` (ADR 0140) |
| Draw on a level in the 3D window | Model source + `DrawnPanel` (draft-ui); `Tool::Path` / `Tool::Outline`, `Controls::hook` (ses-view); `drawn::on_level` (ADR 0088) |
| Find where drawn things meet and join them with a detail | `drawn::port_faces` / `touching`, `DraftService::junctions_of` / `connect`, `POST /drawn/connect`, Junctions in `DrawnPanel` (ADR 0089) |
| Draw a detail's section at a junction | `drawn::section` (`Plane::across`, `slice`, `stand_on`, `svg`), `DraftService::section`, `GET /drawn/section` (ADR 0090) |
| Check a detail (shear transfer) and give drawn things their check slots | `ses_wood::shear_transfer`, `calc_members::ShearTransferCalc`, `protos::play_own_role` (ADR 0091) |
| Roof framing: truss, girder, rafter and jack reactions, uneven snow, uplift ties, ridge beam, ledger | `ses_wood::roof`, `ses_hardware::roof` (tie and hanger tables), `calc_members::RoofFramingCalc` (`wood.roof_framing`), `roof_framing.rs` (analysis-ui) (ADR 0160) |
| Print a permit sheet from the drawn model | `drawn::sheet` (layout), `drawn::pdf` (krilla), `DraftService::sheet` / `sheet_pdf`, `GET /drawn/sheet.{svg,pdf}` (ADR 0092) |
| Edit a drawn thing, grow the library | `ThingPanel`, `LibraryPanel` (draft-ui); `protos::set_values_and_fit` / `change_proto` / `fit`; `/drawn/things/{thing}/{values,proto,update,variation,place,delete}`, `POST /protos/variations` (ADR 0093) |
| Undo / redo drawn edits | `Store::snapshot` / `Store::restore` (ses-system-store), `DraftService::journaled` / `undo` / `redo` (suite-draft `server::undo`); `POST /drawn/{undo,redo}` (ADR 0094) |
| Drag handles on drawn things | `drawn::handles` (suite-draft), `ses_view::handles` + `Made::Handle` / `Made::Undo`, `set_handles` (ses-wgpu-web); `POST /drawn/things/{thing}/handle` (ADR 0095) |
| Propose a drawing set into the drawn model | `scan::propose` (plan), `server::propose` (`propose_scan`, `check_proposed`, `drawn_underlay`, prototype learner), `scan.drawn` edge; `POST /drawn/propose`, `/drawn/things/{thing}/check`, `GET /drawn/underlay`; `ses_view::underlay` (ADR 0096) |
| More systems and details | `kinds/building.protos` (ICF wall, footing, beams, slab, deck, 12 details), `kinds/framing.protos` (old details), port kinds in `kinds/connections.kind`; generator `at` per axis, `section`, `host_*` sizes; `drawn::ANY_CONTACT` (ADR 0098) |
| Draw anywhere | `drawn::on_face`, `drawn::face_pose`, `drawn::tops` (`DrawnDto.tops`), `protos::draw_at` (gap off a face), `DrawRequest.on`, `Grid::raise` (Page Up / Page Down) (ADR 0099) |
| Project-owned library | `ses_system_store::library` (`owned`, `adopt`, `library`, `take_update`, `copy_from_project`, `save_to_office`, `adopt_things`), edge `proto.came_from`; `DraftService::own`/`protos_of`; routes `/projects/{id}/protos{,/copy,/take,/to-office,/sources,/variations}` (ADR 0101) |
| Systems as bigraphs | `crates/ses-bigraph`; `ses_system::bigraph` (`of_proto`, `rule_of`, `Edit`); `library::edit`; `drawn::{SPLIT, splits_of, apply_splits}`; routes `/projects/{id}/protos/{graph,edit}`, `/drawn/things/{t}/{graph,split}`; `suite_draft_ui::graph_panel` (ADR 0102) |
| Correcting a read set | `suite_draft::scan::{add, split, chips::next_under}`, `scan::settle`, `DraftService::{add_find, split_find, join_find, view_sheets}`, routes `/scans/{id}/{finds,split,join/{find}}` and `/scans/{id}/views/{view}/sheets`; `ses_plan_read::picture::page_png` (ADR 0173) |
| Filling an added floor or roof | `suite_draft::scan::assembly::{filled, marks}`, `scan::place::What::Filled`, `DraftService::put_filled` (`server/members3d.rs`), pick values `members` and `members_run`, prototype `floor/wood-joists` (ADR 0201) |
| A floor's own joists on the sheets | `suite_draft::scan::model::{Joists, joists_id, part_of, piece_id}`, `drawn::floor_joists`, `Takedown::span_ft` (ADR 0208) |
| Pictures, hand drawings, the architect's sheets | `ses_plan_read::{photo, sketch}` (`picture_pdf`, `squared`), `suite_draft::scan::{PictureAbout, overlay}`, `DraftService::{squared_picture, overlay_scan}`, routes `/pictures/squared` and `/scans/{id}/overlay`; `suite_draft_ui` `scan::overlay` (ADR 0178) |
| Drawing sets in 3D | `DraftService::{drawn_sheets, move_sheet}` (`suite_draft::server::propose`, prop `sheet.<id>` on the level), `SheetDto`/`MoveSheetRequest`, routes `/projects/{id}/drawn/sheets{,/move}`; `ses_view::Controls::look_square` + wasm `look_square`; Model panel Read a PDF set here, Sheets in the model (ADR 0103); checking a set on them, `draft-ui/src/scan/hung.rs` (ADR 0190) |
| Draft first, system after | `kinds/generic.protos`, `Gesture::Point`, `drawn::contact_links`, `drawn::loads`, `drawn::size`, `BuildingSource::surface_loads`; `DrawnThingDto.links`, `ThingPropsDto.{loads,sizing}`, `POST /drawn/things/{t}/sizes`; `Maker::{path_max, snap_to_things}`, `Tone::Generic*` + `glass_instances`; Draft ribbon group (ADR 0110) |
| Kinds of system, named systems, assemblies in assemblies, Follow | `kinds/*.systems`, `ses_system::{parse_systems, follow}`, `vocab::declare`; `suite_draft::server::systems`; `/drawn/{systems/new,assemblies/new,assemblies/move,named/{node},delete,follow}` (ADR 0188) |
| The members a prototype makes | `ses_system::generate` (in the host's frame; give it the features and a size lookup) |
| Join things | `protos::connect` (a `conn.joins` hyperedge and the connection's own thing); `protos::connections_at` |

Rules: a relationship never has parts; a connection may. A variation holds
only what it changes. A thing holds only its overrides. Port kinds and
connection kinds live in `kinds/connections.kind`, never in the core.

## What a suite does

A suite reads things and links its own nodes to them. It does not own the
things, and a thing does not grow a field that names a suite. Older stores
still have their own enums. Each relationship they store maps to exactly
one [`Meaning`](../../crates/ses-system/src/vocab.rs), and the match is
exhaustive:

| Store | Method |
| --- | --- |
| Criteria parts editor | `Relation::core` |
| Drafting tree | `Rel::core` |
| Drafting window | `RelKind::core`, and a place is `rel.mates` |

`criteria.held` and `criteria.holds` are both `rel.supports`. Held points
backward: the other thing supports this one.

## Adding a domain

Add kinds, types, systems (`.systems`), the relationships they pass and view
styles as data; `crates/ses-system/tests/machine/` is an example. Do not add a word for that
domain to `ses-system`. A method lives in `calcs/`. When a later step
attaches one to a kind, it applies to that kind and to anything that
[`is_a`](../../crates/ses-system/src/kind.rs) that kind.
