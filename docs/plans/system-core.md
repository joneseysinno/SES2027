# Plan: one system core; buildings, crane mats and turbines are data on it

Status: **Accepted (aj, 2026-12-10). Step 3 done.** The core and the kind
libraries are in `crates/ses-system`. The store is `crates/ses-system-store`
(space 44). Next is step 4 (the drafting window on the store).
Decision record: [ADR 0037](../decisions/0037-systems-core.md).
Words: [relationship-vocabulary.md](relationship-vocabulary.md).

## 0. The principle (aj, 2026-12-10)

> A building should be a system that can be linked together. The system
> can be anything: a building, a turbine engine, a crane mat, a suspension
> system. That is the joy of the graph. We plan for specifics instead of
> building the base to grow into and then building the specifics.
>
> **The app doesn't know if it is a building or a suspension system. It
> controls what is linked and makes the analysis, drawing and reports
> work.**

> **The template for a project is what creates the linkage and the base
> for specific projects (residential home, suspension system, crane mat).
> Users, or AI through MCP, define those. The app still does not know or
> care. Plate analysis will be linked with the meshless solver. My dreams
> are varied and big, so we must stay robust.**

So the app's code knows only: things, kinds, relationships, flows, types,
roles, checks, views and links. Whether a thing is a header or a coil
spring is **data** in the graph. The app's job is the links, and running
the analysis, drawing and reports over whatever is linked.

Three things follow from the second quote and are part of the core
(§3.5 to §3.7): **project templates** decide what a project links and
shows; **templates are defined as data** by people or by AI through MCP,
through the same API the screens use; **solvers are plug-ins** behind the
same check link, so a meshless plate solver and a closed-form beam
method are the same to the app.

Rev 1 of this plan (a building store, building templates, building
checks) is replaced. The building is the first **library** of kinds and
types loaded into the core; a crane mat library is the second, to prove
the core is general.

This file is for Cursor (or any agent) to run one step at a time. Each
step is one PR. Read [AGENTS.md](../../AGENTS.md) first; its rules win.

---

## 1. What aj asked for

Link the node editor, drafting and analysis, so the beam someone works on
is linked to its drawing, its calc and (later) its time. Make other suites
(timer, invoicing) and other kinds of systems easy to add. Then templates
for a building's main systems and elements: roof diaphragm (special case),
walls (headers, lintels, wood and CFS studs), beams, columns, foundations
(footings, spread footings, retaining walls as the stem wall of a footing).

## 2. What SES has today (review, main at `8091e64`)

### 2.1 Four separate models of "a thing made of things"

| Store | Spaces | General or specific? |
| --- | --- | --- |
| `ses_criteria::parts::Structure` (parts editor) | 24, 28 | **Building only.** Closed `PartKind` enum; North/East sides; `on/attached/held/beside`. Stored *inside* the criteria document. |
| `suite_draft::tree` (node editor, drawing view) | 32-37 | **Building only.** Stand-ins `$eave_a`, `$end_b`; North/South faces; `AppliesTo` = floor, roof, porch roof. |
| `suite_draft::design` (drafting window) | 38-40 | **Already general.** Parts with a body, holes, free-text `kind` and `material`, a place and relationships (flush, up to, centered) on their *own* faces; groups at any level. The spreader bar and a joist floor use the same tools. |
| `suite_draft::model` (field assemblies) | 20 | General (SDF fields), spreader bar. |

`ses_building::Thing` (ADR 0034) is a **closed Rust enum** of 25 building
words. It made the building agree with itself, but a turbine blade or a
crane mat cannot be added without changing a shared crate. That is the
"planning for specifics" aj is pointing at.

### 2.2 Calculators

`ses-calc` is already general: a `Method` has ports, links and an outcome;
a calc node records what it read (`calc.input`, with the source's version)
so a change marks it stale. A calc is linked to its **project**, never to
the thing it checks. `PortKind::CaseLoads` exists, but no calc feeds
another yet.

### 2.3 Templates

Two, both specific: `tree::library::Template` (subtree with building
stand-ins, space 29) and `ses_framing::template` (floor build-ups in Rust
code). Neither says which method checks which slot.

### 2.4 What blocks linking

SES has **no general store for things.** Each suite keeps its things
inside its own document, so their ids live only as long as one save:

1. Criteria saves delete and re-allocate every building part
   (`drop_block_ops` + `block_ops`, `suites/analysis/src/server/criteria.rs`
   ~711). Tree nodes name their parent by **string** for that reason.
2. Design parts and groups are nodes, but `P1`/`E1` are strings inside
   one design.
3. `BuildingSource` passes the whole `Structure` as one JSON value.
4. Kinds are Rust enums: the vocabulary of things is code, not data.

## 3. The core

```
┌─────────────────────────── THE APP (knows no domain) ───────────────────────────┐
│ Thing        a node: a kind, a level, a stable NodeRef for life                 │
│ Kind         a node in a kind library: is-a links, the faces and ports it       │
│              offers, what it may contain, which quantities it carries           │
│ Relationship an edge between faces of things (flush, offset, up to, centered,   │
│              pattern, lock, part of, hosted in ...)  -> places things            │
│ Flow         an edge carrying a quantity port to port (force, torque, heat ...) │
│              -> the order checks run in                                          │
│ Type         a template: a reusable subtree of things, relationships and roles  │
│ Role         a slot in a type; names the method that checks it                  │
│ Check        a calc node linked to the thing(s) it checks                       │
│ View         a drawing, schedule or report: a query over things + a style       │
│ Link kind    any suite's node linked to a thing (task, time entry, invoice)     │
│ Project tmpl what a kind of project loads, links, checks and shows              │
│ Solver       closed-form method or region solver (meshless, FEA) behind check  │
│ Definition   one API for all of the above: screens, files, MCP (people or AI)  │
└──────────────────────────────────────────────────────────────────────────────────┘
       ▲ libraries (data)          ▲ methods (calcs/*)          ▲ view styles
  building, lifting, later         beam, column, crane_pad,     S-sheets, framing plan,
  mechanical, vehicle ...          retaining_wall ...           calc package, BOM
```

**Levels** are generic: system > assembly > element > part (ADR 0028
already uses these in the drafting window). A system can hold systems (a
building holds walls; an engine holds a turbine).

### 3.1 Same core, four domains

| Core | Building | Crane mat | Turbine engine | Suspension |
| --- | --- | --- | --- | --- |
| System | house, wall, roof | mat layout | engine, turbine | corner |
| Element / part | stud, header / ply | timber mat / lamination | blade / root | spring / coil |
| Relationship | flush, bears on, hosted in | abuts, centered on | concentric, part of | concentric |
| Flow | gravity and lateral force | outrigger force to soil | torque, heat | wheel load |
| Type | wall type W2: 2x6 @ 16 | 8x4 ft oak mat, 3 plies | stage 1 blade | coilover kit |
| Role → check | `$header` → `beam` | `$mat` → `crane_pad` | `$blade` → later | `$spring` → later |
| Views | plans, S-sheets, schedules | mat layout, bearing report | section, BOM | BOM |

The building's load path (`part.on`, ADR 0013) is just its **force flow**.
Generalised to "a flow of a quantity", the same wave-by-wave check runner
works for outrigger → mat → soil, and later for torque down a shaft.

### 3.2 Kinds are data with is-a (out of the box)

A kind library is a **graph space**, like the code library (ADR 0007):
content-addressed kind nodes with `kind.is_a` links.

```
thing
 ├─ member ── beam ── header, lintel, rafter, joist, rim
 │          └─ column ── post, king, trimmer, stud
 ├─ plate ── sheathing, crane mat, ply
 ├─ support ── footing (form: continuous | spread), stem wall
 └─ void ── opening;  filler ── door, window
```

* A method says which kinds it checks (`beam` checks any `member/beam`),
  so **a header and a lintel are checked by `beam` because they are
  beams**. A new kind inherits checks, faces and views from its parents.
* Material and form are properties, not kinds: a CFS stud is a `stud`
  with material CFS; a spread footing is a `footing` with form spread.
* A library can be imported at runtime from a file (like `.code`
  imports), so a new domain needs no recompile. `ses_building::Thing`
  becomes typed names for the building library's ids, for code that
  wants them; the core and store see only `KindRef`.

### 3.3 Faces and ports come from the kind

Today faces are fixed lists (tree: North/East/Inside/...; window:
bottom/top/left/...). In the core a **kind offers named faces**: a box
body gives six local faces; a wall kind adds interior face, exterior
face, centerline, start, end; a shaft adds axis. North and East are not
faces: they belong to a **site frame** that a root system may be placed
in. A turbine has no North. Ports are faces that carry a flow.

### 3.4 Views make drawing and reports domain-free

A view is a stored query ("things of kind `member/beam` in this system")
plus a style from a library (framing plan, schedule columns, calc report
layout). Sheets, schedules and the calc package are views, so the
drawing and report code never names a header. A header schedule is "rows
= things playing role `$header`, columns = mark, size, span, check ratio".

### 3.5 Project templates create the linkage

One level above a type is the **project template** (a "residential
home", a "crane mat lift", a "suspension system"). It is a graph record
that says, for a project made from it:

* which **libraries** it loads (kinds, types, view styles): building, or
  lifting, or both;
* the **root system** and its starting subtree (a house: site frame,
  foundation, floors, walls, roof; a crane mat lift: crane, outriggers,
  mats, soil);
* which **flows** exist and which relationships imply them;
* which **checks** are expected by role, and which **solver** runs each
  (§3.6);
* which **views** and **reports** the project has (S-sheets and a calc
  package; or a mat layout and a bearing report);
* which **suites** link in and how (a plan template from the planning
  suite, rate schedule for invoicing, the timer's default subjects);
* the **project values** it needs (criteria for a building; crane
  capacity and soil bearing for a mat).

Creating a project from a template is one command that writes the root
system, `project.from_template` (attr version) and the links above. The
planning suite already has templates that create plans (`plan_template`,
space 15); a project template **links** to a
plan template rather than copying it. A project template changed later
flags projects made from an older version; it never rewrites them.

The project suite's `category` field ("house, ICF, lift plan") becomes a
link to the project template the project was made from.

### 3.6 Solvers are plug-ins behind the check link

A check today is a closed-form `ses_calc::Method` (beam, column,
retaining wall). Plate analysis by a **meshless solver** is a different
animal: it reads a *region of the graph* (a plate thing, its supports,
holes, the loads flowing in), not a dozen numbers, and it may run long,
on a GPU, or in another process. The core treats both the same:

* A **solver** is registered like a method, with an id, a version, the
  kinds and roles it can check, and what it reads: `numbers` (today's
  methods) or `region` (a subgraph: things, faces, relationships, flows,
  and their fields).
* A region solver gets a **snapshot** of that subgraph at fixed versions
  (`calc.input` edges to every thing it read, so any change marks it
  stale) and returns an outcome: results by thing and port (reactions
  become flows into the supports), fields for views (stress, deflection
  contours), and findings.
* **Fields fit meshless.** The drafting suite already keeps geometry as
  signed distance fields (SDF, the record of truth since 2026-12-01).
  Meshless methods work on point clouds and implicit geometry without a
  mesh, so a plate's SDF body can go straight to the solver, and the
  point cloud is derived, as the drafting suite already does.
* Long runs are **jobs**: the check shows "running", results land as a new
  calc version; the solver can run on the server, the desktop GPU, or a
  remote worker. The app does not care where.
* The same port takes a future FEA engine, a frame solver, a CFD or
  thermal solver for a turbine. The check link, staleness, views and
  reports do not change.

### 3.7 Defined by people or by AI through MCP

Kinds, types, project templates, view styles and links are all **data
written through one definition API**, on the store's server, with its
rules (who may, validation that accepts incomplete input, history).
Three doors, one API:

1. the SES screens (library editors, the node editor);
2. files (import/export, like the `.code` library files);
3. an **MCP server** (`ses-mcp`) whose tools are the same commands:
   `define_kind`, `define_type`, `define_project_template`,
   `link`, `run_check`, `query` (no `create_project` for agents yet:
   aj, only define for now). An AI agent can build
   a crane mat library or a suspension template the same way a person
   does.

Guard rails, because an AI can write a lot fast:

* Everything defined records **who made it** (person or agent, and for an
  agent, on whose behalf).
* A new or changed type or project template is **unchecked** until an
  engineer checks it, and every project using an unchecked one shows a
  finding (ADR 0015 already does this for floor templates).
* The API validates against the core only (levels, faces offered by
  kinds, flow loops, a role's solver accepting the role's kind). It never
  checks domain rules; those belong to the library's checks.
* An MCP session can read and propose freely; issuing (sealing a calc
  package) stays a person's action.

## 4. Design details

### 4.1 Store with stable ids

* `crates/ses-system` (pure): Thing, KindRef, levels, Relationship, Flow,
  Type, Role, View query; the placement solver lifted from
  `suite_draft::design` and generalised to any level and kind-offered
  faces; flow waves (topological, loops flagged).
* `crates/ses-system-store` (server/client, like `ses-calc-store`): one
  node per thing, **`NodeRef` for life**, diff-and-upsert saves (unchanged
  records not re-put, so nothing goes stale for nothing), relationships
  and flows as edges, `system.of` (root → project). Owner rules on its
  server side. Every suite gets it from the composition root. **No suite
  owns things; suites own views of things.**

### 4.2 Relationship edges

Edge kind = meaning id (`rel.flush`, `rel.offset`, `rel.up_to`,
`rel.between`, `rel.centered`, `rel.pattern`, `rel.lock`, `rel.part_of`,
`rel.hosted_in`, `rel.abuts`, `rel.mates`, `rel.bears_on`). Endpoints are
things; the face is an attribute. Labels and synonyms per
[relationship-vocabulary.md](relationship-vocabulary.md). One solver for
the drafting window, the node editor and the drawing view.

### 4.3 Flow edges

`flow.<quantity>`, endpoints `from` port and `to` port (hyperedges
allowed: one diaphragm, many wall lines), attrs for how it shares
(tributary, stiffness, equal). A library says which relationships imply
which flows ("`bears on` makes gravity force flow down"). Checks run in
waves along flows, each wave in parallel.

### 4.4 Types and roles

A type (space 29 reused) has: **shape** (things + relationships against
generic stand-ins `$host`, `$support`, `$end_a`...), **build-up** (layers:
kind, thickness, quantities they add such as dead load), **roles** (role
nodes, each naming a kind, a rule that makes it, and `role.checked_by` →
method + how each input is fed: `span = geometry.clear_span`,
`loads = flow.force in`, `fc = project value`) and **details**. Applying
writes `type.applied` (attr version) and `thing.plays` (thing → role). A
changed type flags its users; it never rewrites them.

### 4.5 Checks

Calc node + **`check.of`** (calc → thing(s), attr role). Inputs: geometry
(from the solver, recorded at the thing's version), flow (quantity in
through its ports, from upstream checks), project values (`calc.link`).
One check per record (a 300-stud pattern is one check of the worst stud).
Slots made when a type is applied; run on demand or "check all". Only
engineers run or adopt; a check never writes geometry.

### 4.6 Links for every other suite

`ses_ports::LinkKind` declared through `SuiteMeta`; `Subjects::linked`
groups `edges_at(thing)` by declared kind; a `ses_ui::Linked` panel shows
"Checks · Details · Sheets · Tasks · Time" for the selected thing. Shared
focus across desktop windows: select a thing anywhere and the other
windows (and later the timer) follow.

## 5. The building library (specifics, as data)

Kinds: §3.2 tree plus building, foundation, floor, wall, roof, beam
system, post line (systems). Quantities: gravity force (from `bears on`,
down), lateral force (diaphragm → shear wall lines → hold-downs →
footings). Site frame: North, grade.

Types (`checked: None` until aj checks them; f'c from the project value,
office default 2500 psi):

| Type | Roles → method |
| --- | --- |
| Roof, trusses @ 24 | `$truss` (schedule only, by maker); system plays `diaphragm` → `wood_diaphragm` |
| Roof, rafters | `$rafter`, `$ridge` → `beam`; system → `wood_diaphragm` |
| Porch roof | `$rafter`, `$beam` → `beam` |
| Wall, 2x6 @ 16 | `$stud` → `wall_stud` (new, NDS); `$header` → `beam`; `$king`, `$trimmer` → `column`; system → `wood_shearwall` |
| Wall, CFS 600S @ 16 | same roles, but `$stud` → `cfs_stud`, not written until `ses-cfs` has a section table: its slot shows "not run" (never a silent pass) |
| Wall, ICF / CMU | `$lintel` → `beam` (concrete) |
| Beam (GLB, LVL) | `$beam` → `beam` |
| Post line | `$post` → `column`; `$footing` (spread) → `foundation` |
| Continuous footing + stem wall | `$footing` → `foundation`; `$stem` → concrete wall |
| Basement wall | `$stem` → `retaining_wall` (propped by the floor), reaction flows into `$footing` |

**Roof diaphragm, the special case**: a role played by a *system* (roof or
floor), checked through a hyperedge (`check.of` to the roof and every
shear wall line under it). Its outputs are the lateral flow into each wall
line's check.

## 6. The lifting library (the proof): later, deferred by aj 2026-12-10

Kinds: crane, outrigger, outrigger pad, crane mat, soil; spreader bar,
lug, sling. Flow: outrigger force → pad → mat → soil. Type: "8x4 ft oak
mat, 3 plies". `$mat` → `crane_pad` (exists). **Rule for the whole plan:
if the lifting library needs a change to app code, the core is wrong.**

## 7. Steps (one PR each, in order)

Every step: re-read `crates/ses-ports/src/node.rs` and
`crates/ses-desktop/src/routes.rs`. Never `cargo fmt --all`.
`CARGO_INCREMENTAL=0` in the cloud container. `cargo test --workspace`
before the PR; `cargo test -p ses-calcs` if a method changed. Update the
matching `docs/` file in the same PR. **No step may add a domain word
(wall, beam, mat, header) to `ses-system` or `ses-system-store`;** a test
greps for it.

1. **Core model** (`crates/ses-system`). **Done 2026-12-10.** Things, kinds, levels,
   relationships, flows, types, roles, view queries; solver lifted from
   `suite_draft::design`; flow waves. Tests: a box-on-box design solves as
   the drafting window does today; a flow loop is flagged; waves are right
   on a 3-level chain. The relationship table is `ses_system::vocab`, and
   the three older models map onto it (`Relation::core`, `Rel::core`,
   `RelKind::core`). Write-up: [architecture/system.md](../architecture/system.md).
2. **Kind libraries as data. Done 2026-12-10.** Space 43
   (`kind_library`) holds content-addressed kinds with `kind.is_a`
   edges. `crates/ses-system/kinds/building.kind` and `lifting.kind`
   import through the graph port; the server seeds them next to the
   code library. `Thing::kind_path` is the typed name. Tests: a header
   is-a `member/beam`; a method for that kind accepts a header and a
   lintel; a kind added from a file needs no Rust change; a second
   import writes nothing.
3. **System store, stable ids. Done 2026-12-10.** Space 44
   (`system_thing`). Spaces 39 and 40 stay the drafting window's until
   step 4 copies them; their records are a different shape. One node per
   thing for life. A save puts a record only when it changed. Parent is
   `thing.in`, membership is `system.has`, the root's `system.of` points
   at the project, a place is `rel.mates`, other relationships use their
   meaning id, and a flow is `flow.<quantity>`. Tests: save twice, change
   one thing: every `NodeRef` stays and only its version moves; delete
   one: only it and its edges go. A person who is not on the project
   cannot read or write it.
4. **Drafting window on the store. Done 2026-12-10.** Design parts and groups (38-40)
   become things; `P1`/`E1` become marks. Copy-and-convert migration (ADR
   0036). Tests: spreader bar and joist floor reopen identical. Typed text
   (formulas) stays in properties; the core gets the worked-out numbers.
   Old designs are copied on start and their ids still open. See
   [architecture/system.md](../architecture/system.md).
5. **Building on the store. Criteria part done 2026-12-10.** Criteria parts are
   things (kind from the building library), a save keeps every `NodeRef`,
   relationships are core edges, drafting reads the building typed from the
   store, tree parents link to part nodes. Still to do: the tree's own nodes
   (32-37) as things, and the `BuildingSource` write side. Criteria parts (24) and the tree (32-37)
   become things from the building library; criteria *links to* the
   building; `BuildingSource` typed (no JSON) or retired; tree parents are
   `NodeRef`s. Snow, wind, seismic read blocks (a projection). Tests: no
   golden moves; Rickert draws the same; a criteria save keeps every
   `NodeRef`.
6. **Types and roles in the graph. Core done 2026-12-10.** Types are space 47
   (`type_def`), roles space 48 (`type_role`), not 29: the drafting
   templates in 29 are a different shape. Done: `type.role`,
   `type.applied`, `thing.plays`, apply with kind checks, check slots,
   out-of-date users, §5 types as seed data. Still to do: convert the tree
   and framing templates, Rickert from converted types, screens. Type library (29), role space (new),
   `type.applied`, `thing.plays`, `role.checked_by`. Convert tree and
   framing templates; add §5 types. Tests: Rickert from converted types
   draws the same; editing a type flags its users.
6b. **Project templates.** `project_template` records (libraries,
   root subtree, flows, expected checks, views, suite links, project
   values); `create_project` from a template; `project.from_template`.
   Residential home and crane mat lift templates as seed data. Tests: a
   project made from each template has the right root system, views and
   links; changing the template flags the project.
7. **Checks linked to things. Core done 2026-12-10.** `check.of`, geometry and flow ports,
   slots on apply, `wall_stud` (wood; CFS flagged), checks found by kind.
   Tests: header span = opening + bearing; changing the opening marks only
   that header stale. Done: `check.of`, `check.reads`, geometry readings
   (`ses_system::Reading`), staleness per thing read, both tests. Still to
   do: flow ports (step 8), checks found by kind. Slots on apply came
   with step 6. `wall_stud` done 2026-12-10 (`ses_wood::stud`, method
   `wall_stud`): NDS axial + wind bending (eq. 3.9-3), bearing on the
   plate, wind deflection, le/d ≤ 50, ASCE 7 ASD combinations each with
   its own CD, and the tallest height that passes. The wood wall type
   feeds `/height_ft` from the stud's `size.z`. Test: a wall raised to
   30 ft stales the stud check, and re-running it fails.
8. **Flows run the checks. Gravity done 2026-12-10.** Gravity and lateral flows, diaphragm
   hyperedge, parallel waves. Tests: porch footing load = sum of its post
   reactions; a roof snow change marks roof → beam → post → footing stale
   in order. Done: flow rules as library data (`kinds/building.flows`,
   `derive_flows`, one hyperedge per thing), `Method::passes`, the
   `flow.<quantity>` reading, staleness through every check upstream,
   `run_flows` in parallel waves, the building save writing its flows,
   both tests. Lateral done 2026-12-10: `rel.braces` (wall
   braces diaphragm at grid A), keyed passes (each end takes its line's
   entry), `length` share, `flow.<q>/<field>` readings, diaphragm 5.0.0
   passes strength-level wind and seismic per line, the wood wall type
   feeds its shear wall. Still to do: tributary and stiffness shares,
   shear wall hold-downs down the load path, the criteria building
   writing wall lines and `braces` itself, staleness on a new flow into an
   already-run check.
8b. **Solver port.** `Solver` registration (numbers or region), region
   snapshots with `calc.input` to every thing read, jobs (running /
   done), results as flows and fields. Today's methods register as
   `numbers` solvers unchanged. A stub region solver (sum of reactions on
   a plate) proves the shape until the meshless solver is plugged in.
   Tests: a region check goes stale when any thing in its region changes;
   its reactions feed the supports' checks.
9. **(Deferred, aj: later) Lifting library proof.** Crane mat system with `crane_pad`. **Done
   only if no app code changed.**
10. **Views.** Drawing view, node editor and S-sheets become view queries
    + styles; status chips; derived schedules; calc package report as a
    view. Tests: the header schedule rows equal the header checks; a crane
    mat bearing report comes out with no new report code.
11. **Links and the Linked panel**, shared focus, `work.about` from plan
    items as the first non-engineering link.
12. **Definition API and `ses-mcp`.** One command set for kinds, types,
    project templates, view styles, links; served to the screens, to
    files and to an MCP server. Author recorded (person or agent);
    unchecked until an engineer checks. Tests: an agent defines a small
    "suspension corner" library and project template over MCP, a person
    makes a project from it, and its views render, with no app code change.

Next, not in this plan: timer `time.about`, invoice lines linked to the
work they bill, RFIs, site visits, and **exchange systems** (aj,
2026-12-10): IFC, STEP and others, each a separate system built on top of
the core that reads things through views and owns its own mapping; the
core never carries a file format's names.

## 8. Spaces and edge kinds

Spaces: `kind_library` is 43 (step 2). `system_thing` is 44 (step 3).
Drafting spaces 39 and 40 stay until step 4 copies them into `system_thing`.
Still to claim, after re-reading `node.rs`: `project_template` (6b),
`type_role` (6). Reused: 29 (types), 9 (checks). Next free id: 45.

| Edge kind | Endpoints | Step |
| --- | --- | --- |
| `kind.is_a` | kind → kind | 2 |
| `system.of` | root thing → project | 3 |
| `system.has` | thing → project | 3 |
| `thing.in` | child → parent | 3 |
| `rel.*` | thing(face) → thing(face) | 1, 3 |
| `flow.*` | port → port (hyperedge allowed) | 1, 3 |
| `type.applied` | thing → type (attr version) | 6 |
| `type.role`, `role.checked_by` | type → role; role (attrs method, inputs) | 6 |
| `thing.plays` | thing → role | 6 |
| `check.of` | calc → thing(s), attr role | 7 |
| `project.from_template` | project → project template (attr version) | 6b |
| `calc.input` (reused) | region check → every thing it read | 8b |
| `work.about` | plan item / task → thing | 11 |
| `defined_by` | library record → person (attr agent) | 12 |

## 9. Open questions for aj

* **Q1.** Kinds: **graph data with is-a (decided, aj 2026-12-10).**
* **Q2.** Drafters may change geometry: **yes (decided, aj 2026-12-10).**
  Every check it touches goes stale; an engineer re-runs them before issue.
* **Q3.** Check slots: **made when a type is applied (decided, aj
  2026-12-10)**; they run on demand or with "check all".
* **Q4.** CFS stud section table: **deferred (aj, 2026-12-10: later).**
  CFS checks say "not available" until then.
* **Q6.** The meshless solver: **to be written later (aj, 2026-12-10).**
  Step 8b builds only the solver port and the stub region solver, kept
  free of where a solver runs (in process, GPU or service).
* **Q7.** AI agents: **only define for now (decided, aj 2026-12-10).**
  An agent may define kinds, types, project templates and view styles over
  MCP; a person creates projects. `create_project` is not an MCP tool yet.
* **Q5.** A second library to prove the core: **not now, later (aj,
  2026-12-10).** Step 9 is deferred; the no-domain-words test still guards
  the core.
