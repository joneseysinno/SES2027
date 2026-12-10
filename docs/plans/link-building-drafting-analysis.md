# Plan: link the node editor, drafting and analysis through the building

Status: **Plan, waiting for aj's OK before Step 1.** Decision record:
[ADR 0037](../decisions/0037-building-is-the-hub.md). Written 2026-12-10.

This file is written for Cursor (or any agent) to execute one step at a
time. Each step is one PR. Do the steps in order. Every step lists what to
read first, what to change, what must stay true, and how to prove it is
done. Read [AGENTS.md](../../AGENTS.md) before any step; its rules win over
anything here.

---

## 1. What aj asked for

> If someone is working on a beam then that should be linked to the
> drafting, timer, etc. Every department should be linked where it needs
> to be linked. Start with the node editor, the drafter and analysis. The
> base is templates for the main elements and systems of a building: roof
> diaphragm (special case), walls (headers, lintels, wood and CFS studs),
> beams, columns, foundations (footings, spread footings, retaining walls
> as the stem wall of a footing). Make it robust so other suites can be
> added easily next.

## 2. What SES has today (review, 2026-12-10, main at `8091e64`)

### 2.1 Three pictures of the same building

| Store | Spaces | Who owns it | What it holds |
| --- | --- | --- | --- |
| `ses_criteria::parts::Structure` | 24 `building_part`, 28 `framing_system` | analysis suite, under the criteria node | Systems: foundation, floor, wall, roof, beam, post line, footing; relationships `part.on/attaches/held/beside/adjoins` |
| `suite_draft::tree` (the node editor and drawing view) | 32-37 | drafting suite | Elements under those systems: rims, joists, headers, studs, plates, trusses, rafters, openings; relationships `draft.rel`; detail nodes |
| `suite_draft::design` (the wgpu drafting window) | 38-40 | drafting suite | Parts drawn from scratch, grouped into elements, assemblies and systems (ADR 0027/0028) |

`ses_building::Thing` (ADR 0034) already gives all three **one vocabulary**.
They do not yet share **one identity**.

### 2.2 The calculators

`ses-calcs` registers: criteria sheets, `crane_pad`, `retaining_wall`,
`beam`, `column`, `foundation`, `floor_joist`, `wood_diaphragm`,
`wood_shearwall`. A saved calculation is a calc node (space 9) linked to
its **project** (`analysis.about`), to what it read (`calc.input`, with the
source's graph version, so a change marks it stale), and to shared values
(`calc.link`). `PortKind::CaseLoads` exists but no calc feeds another yet.
`calcs/members/src/wall.rs` and `diaphragm.rs` are helpers, not methods.
`ses-cfs` has the trait surface only (no stud table, every option fails).

### 2.3 Templates (two kinds, not joined)

* `suite_draft::tree::library::Template` (stored in space 29): a relational
  subtree with stand-ins (`$asm`, `$on`, `$eave_a` ...). `AppliesTo` is
  only `Floor`, `Roof`, `AttachedRoof`. **No wall, foundation, beam or post
  templates.**
* `ses_framing::template`: floor build-ups (layers with dead load, joist,
  spacing, rules, details, `checked: Option<Checked>`). Rust code, not
  graph data. Floors only.

Neither one says **which calculator checks which element**.

### 2.4 The gaps that block linking (in order of how much they block)

1. **Building systems have no stable identity.** Every criteria save runs
   `drop_block_ops` + `block_ops`
   (`suites/analysis/src/server/criteria.rs`, about line 711): every wall,
   roof and footing node is deleted and allocated again. Anything linked to
   "wall W3" by `NodeRef` loses its link on the next save. This is why tree
   nodes name their parent as a **string** (`Node::parent: String`) and
   why `draft.rel` names assembly faces "in the edge's attributes by part
   id". ADR 0034 already names this as the next step.
2. **The building crosses the port as one JSON blob.**
   `ses_ports::BuildingSource::building()` returns `serde_json::Value` of
   the whole `Structure`, and `set_building` sends the whole thing back.
   That is table-passing, not graph links (graph-first rule).
3. **Nothing links a calc to the thing it checks.** A beam calc knows its
   project, not its beam. ADR 0015 lists `member.checked_by` as not done.
4. **Templates do not carry checks**, and there are no wall, foundation,
   beam or column templates.
5. **No shared "what touches this?" query.** Each suite would have to know
   every other suite's edge kinds to show links.

## 3. The idea in one picture

```
                 ┌──────────── project ────────────┐
                 │                                 │
   template ──applies──▶  SYSTEM (wall W3) ◀──about── task, plan item,
   (W-2x6-16)             │   ▲      ▲               time entry (later)
       │                  │   │      └──drawn_on── sheet / view / detail
       │ role $header     ▼   │
       └──────────▶ ELEMENT (header H3-1) ◀──checks── calc node (beam)
                          │                              │ calc.input
                          ▼                              ▼
                    ELEMENT (trimmer)  ◀──checks── calc (column) ── loads ─▶ calc (footing)
```

**The building is the hub. Every suite points at the building; the building
never points at a suite.** A wall does not know it has a calc, a sheet or a
task. Each of those holds one edge to the wall. Then:

* "Everything about this beam" is one query: `edges_at(beam)`.
* A new suite (timer, invoicing, RFIs, site visits, procurement) adds its
  own edge kind to things it already has. Nothing in the building, the
  drafting suite or analysis changes. That is the "add suites easily" part.
* Deleting a suite deletes its edges; the building is untouched.

This is the same rule that already keeps suites from importing each other,
applied to data: **dependencies point inward, toward the building.**

## 4. Words used in this plan

| Word | Meaning here |
| --- | --- |
| Thing | A node of the building: a system, assembly, element or part (`ses_building::Thing`, ADR 0034). |
| Subject | A thing another suite links to. Any thing can be a subject. |
| Template | The office's reusable way to build an assembly, *including* how it is checked. |
| Role | A named slot in a template (`$header`, `$stud`, `$sill`). A role says what thing fills it, how it is placed, and which method checks it. |
| Check | A calc node linked to the thing it checks, by a `check.of` edge. |
| Kind / role / material | Three different questions. Kind = what it is (`Thing::Stud`). Role = what it does here (bearing stud, jamb stud). Material = what it is made of (wood, CFS, steel, concrete, masonry). **A CFS stud is a `Stud` with material CFS, not a new Thing.** |

## 5. Design

### 5.1 One owner for the building, stable ids (fixes gap 1 and 2)

New crate **`crates/ses-building-store`**, modelled on `ses-calc-store`
(a shared store that any suite gets from the composition root, the same way
calcs are shared). It owns:

* system nodes (space 24, the existing `PartRec`, no format change);
* their relationships (`part.on`, `part.attaches`, `part.held`,
  `part.beside`, `part.adjoins`, unchanged kinds);
* framing systems (space 28, `part.system`, unchanged);
* one new edge **`building.of`** (role `thing` → role `project`).

**Saves upsert, never re-create.** A system keeps its `NodeRef` for life.
The store keys systems by their tree id (`W3`) inside the project using a
text tag (`Tag::text`) on the record, so lookup is `find_tag`, not a scan.
A save diffs: put changed records, `Op::Unlink` removed relationships,
`Op::Link` new ones, delete only systems that are really gone (and say so
in the response, because their links go with them).

Criteria **links to** the building instead of containing it: the criteria
node keeps `criteria.part` edges for one release (read only, for old data),
and new saves write nothing building-shaped. Blocks for snow, wind and
seismic stay a projection (`Structure::blocks`), read from the store.

`BuildingSource` becomes typed: it returns `ses_building::...` records and
`NodeRef`s, not `serde_json::Value`. The drafting tree's `Node::parent`
becomes a `NodeRef` (with the old string read for migration), and
`draft.rel` faces of systems become endpoints, not attributes.

Who may change the building stays a rule on the store's server side
(AGENTS rule 2). Today `set_building` is "engineers only"; keep that until
aj decides the drafter rule (open question Q2).

### 5.2 One template, four faces (fixes gap 4)

A template is one graph node (space 29 `draft_library` is reused and
renamed in docs to "template library"; the space id and claim kind do not
change). It has four faces, each optional:

1. **Shape**: the relational subtree that exists today (nodes + `draft.rel`
   written against stand-ins). Unchanged format.
2. **Build-up**: layers top down with thickness and dead load (what
   `ses_framing::template` has for floors), now for walls and roofs too.
   This is where a wall's dead load and a roof's dead load come from.
3. **Roles**: one **role node** per checkable or schedulable slot (new
   space, see §7). A role node holds: the stand-in name (`$header`), the
   `Thing`, the material, sizing defaults, and the rule that makes it
   (e.g. "one per opening"). Its links:
   * `template.role` (template → role);
   * `role.checked_by` (role → method id as an attribute `method=beam`,
     plus `ports` and `links` attributes that say where each input comes
     from: `span=geometry.clear_span`, `loads=above`, `fc=project.fc`).
4. **Details**: the connections it uses (`ses_framing::detail`), as links
   to detail library entries.

A template also keeps `checked` (who checked it, when, at which version):
an unchecked template raises a finding on every assembly that uses it
(ADR 0015 already does this for floors).

**Applying a template** to a system:

* writes the subtree's element nodes (as today);
* writes one **`template.applied`** edge (system → template, attr
  `version` = the template's graph version);
* links every element it made to its role: **`element.plays`** (element →
  role).

If the template is edited later, every system whose `template.applied`
version is older shows "template changed" (a flag, not an automatic
rewrite, the same choice as stale calcs).

Why roles are nodes and not fields: an engineer can link *one* role to a
different method (header by `beam` today, by a future `header` method
tomorrow) and every building that uses the template sees it. A field
copied into each element could not do that.

### 5.3 Checks are links (fixes gap 3)

A check is an ordinary calc node (space 9, `ses-calc-store`) plus one edge:

* **`check.of`** (role `calc` → role `thing`, attr `role` = the template
  role it came from, if any).

Its inputs come through ports that already exist in `ses-calc`:

* **Geometry port** (new `PortKind::Geometry`): span, height, tributary
  width, spacing, opening width, from `Tree::solve` for that element. The
  `calc.input` edge points at the *element node* with its graph version, so
  moving a wall end marks the header check stale. Solved geometry is never
  stored (relationships stay the truth).
* **Loads port** (`PortKind::CaseLoads`, exists): unfactored loads by case
  from the check of what this thing carries. Header ← roof/floor above;
  trimmer ← header reaction; footing ← trimmer/post. The source is the
  upstream **calc node**, so a roof change ripples down as stale flags,
  wave by wave.
* **Links** (`calc.link`, exists): f'c, fy, species and grade, soil
  bearing from the project's criteria values.

**One check per record, not per piece.** A stud pattern at 16" o.c. is one
tree record with many stations (ADR 0018 repeats). It gets one check: the
worst stud. 300 studs cost one calc node. A split copy (ADR 0029) gets its
own check only if its load differs.

**When are checks created?** Recommended: when a template is applied, the
store creates the `check.of` *slot* as an edge to a not-yet-run calc node
(cheap), and the calc runs when an engineer opens it or presses "Check
all". The drawing shows "not checked" until then. (Open question Q3.)

**Who may run or adopt a check** stays the calc store's rule: engineers.
A check never writes geometry. "Use this size" is an engineer action that
sets the element's section through the building store (one write, owner's
rules, history kept).

### 5.4 The load path is the evaluation order (hyperedges help parallelism)

`part.on` is already a hyperedge (one upper, many lower) and is the gravity
load path (ADR 0013). Checks inherit it:

```
roof checks ─▶ header / beam checks ─▶ trimmer / post / stud checks ─▶ footing checks
   wave 1            wave 2                     wave 3                       wave 4
```

All checks in one wave are independent and run in parallel (`rayon` on the
server; methods are pure). A loop in the load path is flagged, never
guessed (same rule as `Structure::resolve`). This is where aj's
"hyperedges help parallelism" pays off: the hyperedge *is* the wave
boundary.

### 5.5 The special case: the roof diaphragm

A diaphragm is not a member, it is a **system-level check** that reads many
things at once: the roof (or floor) system, its sheathing role, and every
wall line under it that resists shear. So its link is a **hyperedge**:

* **`check.of`** with one `calc` endpoint (the `wood_diaphragm` calc) and
  several `thing` endpoints: the roof system (role `diaphragm`) and each
  shear wall line (role `support`).

Its outputs (shear per wall line, by case) feed each wall's
`wood_shearwall` check through a `CaseLoads` port, and the shear wall's
overturning feeds the hold-down and footing. ADR 0032 links wall lines "by
label" today; Step 6 replaces the label with the wall's `NodeRef`.

The same hyperedge shape later serves: collector/drag struts, a floor
diaphragm, a moment frame, a load takedown table.

### 5.6 What drafting shows (the drafter side of the link)

The drawing view and node editor read `check.of` edges for the things on
screen and show, per element: not checked / OK (ratio) / fails / stale.
Schedules are **derived tables** from the graph (never stored): header
schedule, footing schedule, stud schedule, hold-down schedule, each row a
thing + its role + its check's chosen size. A detail node
(`draft.detail_at`, space 37) links to the checks of the things it joins,
so a connection detail shows the load it was checked for.

### 5.7 The seam for every other suite: link kinds and the "Linked" panel

New in `ses-ports`: **`LinkKind`** declarations, registered by each suite
through `SuiteMeta` (the same place suites declare their spaces):

```rust
pub struct LinkKind {
    pub kind: &'static str,        // "work.about"
    pub suite: &'static str,       // "plan"
    pub label: &'static str,       // "Tasks"
    pub from_role: &'static str,   // "task"
    pub to_role: &'static str,     // "thing"
}
```

And one shared read, **`Subjects::linked(thing) -> Vec<LinkedItem>`**, that
groups `edges_at(thing)` by declared kind. A `ses_ui::Linked` panel shows
it anywhere a thing is selected: "Checks (3) · Details (2) · Sheets (S-1,
S-2) · Tasks (1) · Time (4.5 h)".

Adding the timer link later is then: declare `time.about`, write the edge
when an entry starts. The panel shows it with no change to drafting or
analysis.

**Out of the box: the selection is the subject.** The desktop already opens
the node editor in its own OS window (`ses-desktop` `windows.rs`). Add one
shared *focus* (in memory, per person, not stored): selecting header H3-1
in the drawing makes the analysis window show its check, and makes the
timer (later) offer "log time to H3-1". A time entry then knows the beam
without anyone typing it. This is the "if someone is working on a beam,
the timer knows" link, for free.

### 5.8 Templates aj listed (the starter library)

Every template below is a graph record made by a starter (like
`starters::rickert`), marked `checked: None` until aj checks it.

| Key | Applies to | Roles (Thing, material) → method |
| --- | --- | --- |
| `R-TRUSS-24` | Roof on walls | `$truss` (Truss, wood) → none (by maker, schedule only); `$sheathing` → part of diaphragm; system → `wood_diaphragm` (§5.5) |
| `R-RAFTER` | Roof on walls | `$rafter` (Rafter, wood) → `beam`; `$ridge` (Beam) → `beam`; system → `wood_diaphragm` |
| `R-PORCH` | Attached roof | `$rafter` → `beam`; `$beam` (Beam) → `beam`; uses `P-POST` below |
| `W-2X6-16` | Wall | `$stud` (Stud, wood) → `wall_stud` (new, NDS 3.9 axial + bending); `$header` (Header, wood) → `beam`; `$king`, `$trimmer` (King/Trimmer, wood) → `column`; `$plate` → bearing (NDS 3.10) |
| `W-CFS-600S` | Wall | same roles, material CFS → `wall_stud` CFS path **flagged "not available"** until `ses-cfs` has a section table (no silent pass) |
| `W-ICF-8` / `W-CMU-8` | Wall | `$lintel` (Lintel, concrete/masonry) → `beam` concrete path (ACI 318 via `ses-concrete`) |
| `B-GLB` / `B-LVL` | Beam | `$beam` → `beam` |
| `P-POST` | Post line | `$post` (Post) → `column`; `$footing` (Footing, spread) → `foundation` |
| `F-CONT` | Foundation | `$footing` (Footing, continuous) → `foundation`; `$stem` (StemWall, concrete) → wall out-of-plane (concrete) |
| `F-SPREAD` | Footing | `$footing` (Footing, spread) → `foundation` |
| `F-BSMT` | Foundation | `$footing` (Footing, continuous) + `$stem` (StemWall) → `retaining_wall` (propped: floor at top). The retaining wall **is** the stem wall of the footing: one thing, one check, no second wall. |

Default office f'c = 2500 psi everywhere (aj, 2026-12-02); templates read it
from the project's criteria value, never a constant.

---

## 6. Steps (one PR each, in order)

Every step: re-read `crates/ses-ports/src/node.rs` and
`crates/ses-desktop/src/routes.rs` first (other threads edit them). Never
`cargo fmt --all` (main is not rustfmt-clean; format only files you
touched). Use `CARGO_INCREMENTAL=0` in the cloud container. Run
`cargo test --workspace` before the PR; `cargo test -p ses-calcs` if any
method changed. Update the matching `docs/` file in the same PR.

### Step 1. Stable building ids (`ses-building-store`)

Read: ADR 0013, 0034, 0036; `suites/analysis/src/server/criteria.rs`
(`block_ops`, `drop_block_ops`, save path); `crates/ses-calc-store` (the
pattern to copy); `crates/ses-ports/src/building.rs`.

Do:
1. Create `crates/ses-building-store` (`server` and `client` features like
   `ses-calc-store`). Move `PartRec` writing and the relationship edges
   into it. Record keyed by `Tag::text(<key>, part.id)` and linked with
   `building.of`.
2. Save = diff: unchanged records are not re-put (so their graph version
   does not move and nothing goes stale for nothing).
3. Criteria save stops writing parts; criteria reads the building from the
   store. Old criteria with `criteria.part` edges: copy-and-convert
   migration (ADR 0036 style) into the store on first read, once.
4. Keep `BuildingSource` working for this step (JSON) so drafting does not
   change yet.

Must stay true: no snow, wind or seismic number changes; no golden moves.

Done when (tests):
* save the Rickert building twice, change one wall length: every
  `NodeRef` is the same, only that wall's version moved;
* delete a porch: its systems and edges are gone, the rest keep ids;
* an old project saved with `criteria.part` reads back identically.

### Step 2. Typed building port; tree parents are node refs

Read: `suites/draft/src/server/building.rs`, `suites/draft/src/tree.rs`.

Do:
1. `BuildingSource` returns typed records + `NodeRef`s (no
   `serde_json::Value`); `set_building` takes a typed diff (changed
   systems, added/removed relationships), not a whole `Structure`.
2. `tree::Node::parent` becomes an enum `Parent::System(NodeRef) |
   Parent::Node(String)`; old string parents are converted on read.
3. `draft.rel` faces of a system become endpoints (role `face_of`) with the
   face in an attribute, not a part id string.

Done when: the drawing view changes a wall length and only that wall node
and its dependents move version; the tree survives a criteria save; all
existing drafting tests pass.

### Step 3. Catalog: kinds, roles, materials

Read: `crates/ses-building/src/lib.rs`, `docs/architecture/building.md`.

Do:
1. Add `Thing::Lintel` (Element), `Thing::StemWall` (Element of a
   foundation). Map them in every store's `thing()` (the compiler lists
   where).
2. Add `ses_building::Material { Wood, Cfs, Steel, Concrete, Masonry }`
   and `FootingForm { Continuous, Spread }` (a form, not a new Thing: a
   doubled joist is still a joist).
3. Add `ses_building::Role` for structural roles that are not kinds:
   `Bearing`, `Jamb`, `ShearWall`, `Diaphragm`, `Collector`, `Support`.
4. Start storing king studs (the catalog already names them).

Done when: catalog tests cover the new entries; `building.md` table
updated.

### Step 4. Templates become graph records with roles

Read: `suites/draft/src/tree/library.rs`, `crates/ses-framing/src/template.rs`,
ADR 0015, 0018. Claim the next free space id (see §7).

Do:
1. Move the template *model* to `ses-building::template` (pure, no
   storage): `Template { key, name, applies_to: Thing, shape, build_up,
   roles, details, checked }`. `shape` is today's `nodes` + `rels`.
2. Role nodes in the new space; edges `template.role`, `role.checked_by`
   (method id + port/link mapping as attributes).
3. Applying writes `template.applied` (with version) and `element.plays`.
4. Convert the built-in floor and roof templates and the
   `ses_framing` floor template into records (starter function), so there
   is one template library.
5. `AppliesTo` gains `Wall`, `Foundation`, `Footing`, `Beam`, `PostLine`.

Done when: Rickert re-framed from the converted templates draws the same
sheets as before (compare the SVG output in a test); editing a template
flags the systems that use it.

### Step 5. Check links and the geometry port

Read: `crates/ses-calc/src/port.rs`, `crates/ses-calc-store/src/store.rs`,
`calcs/members/src/*.rs`, ADR 0003, 0005.

Do:
1. `PortKind::Geometry` and a `PortSource` that reads `Tree::solve` for one
   element and records `calc.input` to the element node at its version.
2. Edge `check.of` (calc → thing, attr `role`), hyperedge-capable.
3. Building store API `checks_for(thing)` and `create_checks(system)` that
   makes one calc node per role-filled record (patterns: one).
4. Header → `beam`, king/trimmer/post → `column`, footing → `foundation`
   with geometry from the element and loads `CaseLoads::default()` for
   now (loads come in Step 7).
5. New method `wall_stud` in `calcs/members` (wood: NDS 3.6/3.7/3.9 with
   CD, CF, Cr from the code library; CFS: returns a flagged "not
   available" outcome, never a pass). Goldens for both.

Done when: on Rickert, each header has a check whose span equals the
opening + bearing; changing the opening width marks only that header
check (and nothing else) stale.

### Step 6. Roof diaphragm and shear walls as one hyperedge

Read: ADR 0032, `calcs/wood-lateral/src/diaphragm*.rs`, `shearwall.rs`.

Do: `check.of` hyperedge for `wood_diaphragm` (roof + wall lines);
replace "wall lines linked by label" with wall `NodeRef`s; diaphragm
outputs feed each wall's `wood_shearwall` check through `CaseLoads`.

Done when: adding a wall line under the roof adds an endpoint and marks
the diaphragm stale; the existing diaphragm goldens do not move.

### Step 7. Loads flow down the load path (waves)

Do: each check's `loads` port is bound to the check(s) of what it carries
(from `part.on`, `element.plays` and the tree's `sits_on`). Evaluate in
topological waves, each wave in parallel; flag loops. Foundations: the
basement stem wall check is `retaining_wall` with the floor above as the
prop and its reaction into the footing.

Done when: on Rickert, the front porch footing's load equals the sum of
the post reactions it carries (test), and a roof snow change marks the
chain roof → beam → post → footing stale, in that order.

### Step 8. Drafting shows the checks

Do: status chips (not checked / ratio / fails / stale) on the drawing view
and node editor; derived schedules (header, footing, stud, hold-down) on
the S sheets; "Open check" from an element; detail nodes show the load
they were checked for.

Done when: the S-1 header schedule rows equal the header checks' chosen
sizes; a failing header is red on the plan.

### Step 9. The seam for the next suites

Do: `ses_ports::LinkKind` registered through `SuiteMeta`;
`Subjects::linked`; `ses_ui::Linked` panel on the drawing view, the node
editor and every calc page; shared focus across desktop windows. Plan
items get `work.about` (thing) as the first non-engineering link.

Done when: a test suite declaring a new link kind shows up in the panel
with no change to drafting or analysis code.

### Next (not in this plan): timer `time.about`, invoicing lines linked to
the work they bill, RFIs and site visits linked to things, the wgpu design
parts (spaces 38-40) linked to the tree element they realise
(`draft.realizes`).

## 7. Spaces and edge kinds this plan adds

Spaces (claim at the time of the step, after re-reading `node.rs`; 43 was
free on 2026-12-10):

| Space | Name | Step |
| --- | --- | --- |
| 43 (next free) | `template_role` | 4 |

Reused, not new: 24 `building_part`, 28 `framing_system`, 29
`draft_library` (templates), 33 `tree_node`, 9 `analysis_run` (checks).

Edge kinds:

| Kind | Endpoints (roles) | Step |
| --- | --- | --- |
| `building.of` | thing → project | 1 |
| `template.role` | template → role | 4 |
| `role.checked_by` | role (attrs: method, ports, links) | 4 |
| `template.applied` | system → template (attr version) | 4 |
| `element.plays` | element → role | 4 |
| `check.of` | calc → thing(s) (attr role); hyperedge for diaphragms | 5, 6 |
| `work.about` | plan item / task → thing | 9 |

## 8. Open questions for aj

* **Q1. Who owns the building?** Recommended: a shared store crate
  (`ses-building-store`) like `ses-calc-store`, so analysis, drafting and
  later suites are equals. Alternative: analysis keeps it behind
  `BuildingSource` (less moving now, but drafting stays a second-class
  writer).
* **Q2. May a drafter change the building?** Today only engineers can
  (`set_building`). Proposal: drafters may change geometry; every check it
  touches goes stale and an engineer must re-run it before issue.
* **Q3. Checks made when a template is applied, or only when asked?**
  Recommended: slots made on apply, run on demand or "Check all".
* **Q4. CFS studs:** which section table (SSMA 2015 catalog?) should
  `ses-cfs` use first? Until then CFS checks say "not available".
