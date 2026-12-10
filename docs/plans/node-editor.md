# Plan: the node editor is the visual graph king

Status: **Theory and plan only, no code (aj, 2026-12-10).** Questions
answered by aj (§7); waiting for go on G1. Decision record: [ADR 0038](../decisions/0038-node-editor-graph-king.md).
Builds on the [system core plan](system-core.md) (ADR 0037) and the
drafting window (ADR 0024-0029).

This file is for Cursor (or any agent) to run one step at a time, one PR
per step, after aj says go. Read [AGENTS.md](../../AGENTS.md) first.

## 0. What aj asked for (2026-12-10)

> The node editor should be our visual graph king. It has to connect to
> almost every suite to show the relationships between them. A node can be
> a bigraph, higraph, etc. We can build analysis sheets with it, link to
> billing nodes, etc. With the system in place, we should be able to start
> the node editor and link the 3 main structural engineering suites:
> analysis, drafting, planning (project management).
>
> We should be able to do the editor now in n-D, similar to the drafting
> window: move everything to wgpu (WebGPU) and move in multi-dimensional
> space. How to cut that to make it visually attractive? On 2D?

Earlier (ADR 0019, 2026-12-06): "study Blender's node editor; instead of
groups we have actual higraphs and bigraphs; build them flat first, move
the editor into 3D when we build wgpu; we can link values with edges."

## 1. Where it stands today

| Piece | Where | What it is | Limits |
| --- | --- | --- | --- |
| Node editor canvas | `suite_draft::tree::canvas` (2,045 lines) + `draft-ui/canvas_view.{rs,js}` | Blender-style canvas over the **building tree**: scopes (bigraph place), value edges, relationship edges, hub diamonds for hyperedges, regions as higraph blobs, pins in `EditorView` (space 36) | **Drafting only, building only.** SVG. Cannot show a calc, a task or an invoice. |
| Drafting window | `ses-view` (maths, no GPU) + `ses-wgpu` / `ses-wgpu-web` (draws) | n-D viewer, camera is the origin, semantic zoom (`Scene::visible`, `FOLD_PX`), picking, proposals instead of positions, SpaceMouse | Draws parts (boxes, shapes), not graphs. |
| Graph lenses | `ses_ports::lens` (`HigraphSpec`, `Graph::higraph`) | Reads **nesting** (bigraph place), **membership** (higraph blobs, with orthogonal regions) and **links** from the stored graph at a sealed cut; derived, never stored | Nothing draws a lens yet (the code library browser reads one). |
| System core | `crates/ses-system` (step 1 done, 2026-12-10) | Things, kinds with is-a, relationships with one stored id, flows with waves, types, roles, view queries | Store (stable ids) and link kinds are later steps. |

So the parts exist: a graph reader that already understands bigraphs and
higraphs (the lens), a GPU viewer with an n-D camera (the drafting window),
and a node editor that shows the right look but on the wrong scope (one
suite, SVG). The plan joins them.

## 2. The idea

**The node editor draws lenses, not suites.** It is a general graph window
over the whole project graph. It does not know what a beam, a calc or a
task is, the same way the core does not (ADR 0037). Each suite *declares*
how its nodes look and which links it allows; the editor composes those
declarations and draws them.

```
           suites declare                      the editor composes and draws
 ┌──────────────────────────────┐        ┌───────────────────────────────────────┐
 │ analysis:  calc, check, value│        │ lens (nest + membership + links)       │
 │ drafting:  thing, sheet, view│  ───▶  │ + node styles + link kinds             │
 │ planning:  plan item, task   │        │ + axes (which dimension is which)      │
 │ (billing:  time, invoice)    │        │ = GraphScene  ──▶  ses-wgpu  ──▶  you  │
 └──────────────────────────────┘        └───────────────────────────────────────┘
          edits go back as proposals to the suite that owns the node
```

### 2.1 What a suite declares (no editor code per suite)

Through `SuiteMeta`, next to the spaces it already declares:

* **Node style** per space: title (which field), subtitle, badge (status:
  OK / fails / stale / done / overdue), colour family, and the **ports**
  the node shows (a calc's inputs and outputs, a thing's faces and flow
  ports, a task's start and finish).
* **Link kinds** (system-core step 11, pulled earlier): kind, label, which
  node kinds may sit at each end. The editor offers only legal wires, so a
  wire is "typed" the same way Blender sockets are, but the rule comes
  from data.
* **Lens fragments**: which of its edges mean nesting (e.g. `rel.part_of`,
  `plan.item` under a plan), which mean membership (regions), which are
  links.
* **Commands** for edits (create a link, remove it, open the node's own
  screen). The editor never writes the graph itself. A wire drawn is a
  **proposal** sent to the owner, the same rule as the drafting window
  ("never store or send a position, a click becomes a proposal").

### 2.2 A node can be a graph (bigraph, higraph, hypergraph)

The lens already gives the three structures; the editor draws each one in
its own visual language so they never get confused:

| Structure | Meaning | Drawn as |
| --- | --- | --- |
| Bigraph **place** (nesting) | inside, exactly one parent: a header inside a wall, a task inside a plan | **Nested cards.** A container is a card with its children inside; zoom in and it opens (semantic zoom, the drafting window's `FOLD_PX` rule). Tab in, Shift+Tab out (as ADR 0019). |
| Bigraph **link** | connection across the nesting: a check to its thing, a task to a wall | **Wires** that may cross card walls, entering at a port on the card's edge. |
| Higraph **blob** (membership, regions) | belongs to, not inside: "storey 2", "roof load path", "issued for permit" | **Soft blobs**: a smooth-union signed distance field around the members. Orthogonal regions are blobs split by a dashed line, Harel style. SES already renders SDF fields, so blobs are cheap and beautiful. |
| **Hyperedge** | one relation, many ends: a diaphragm and its wall lines; `part.on` | A **hub** (the diamond of ADR 0019) with spokes, or a tinted hull when the ends are near each other. |
| **Flow** | a quantity moving (force, money, hours) | Wires with direction and animated dashes; thickness by magnitude when known. |

### 2.3 Linking the three suites (first)

| From | Link | To | What it gives |
| --- | --- | --- | --- |
| check (analysis) | `check.of` | thing (drafting/core) | the beam shows its ratio; the calc shows what it checks |
| calc input | `calc.input`, `calc.link` | thing, criteria value, another calc | the calc's wiring, drawn the way Blender draws value edges |
| sheet / view / detail (drafting) | `view.shows` | things | which sheet shows the header |
| plan item / task (planning) | `work.about` | thing, check, sheet | "design roof framing" is linked to the roof, its checks and S-2 |
| plan item | `plan.depends` (exists) | plan item | the schedule's own graph |
| (later) time entry, invoice line | `time.about`, `bill.for` | task, thing | billing nodes, as aj said |

**Out of the box: the flow suggests the schedule.** The system core
already orders things in waves along flows (roof, then headers, then
posts, then footings). The editor can lay a "suggested order" blob over
plan items linked to those things, and flag a plan where "design footings"
is scheduled before "design roof". Planning learns from the structure
without anyone typing a dependency.

**Building analysis sheets in the editor.** An analysis sheet is a
subgraph: method nodes (beam, column), value nodes (criteria, spans),
wires between ports. You build it by wiring, like Grasshopper or Blender's
geometry nodes. The printed sheet is a **view** of that subgraph (the
existing generated sheet layout, ADR 0030), so wiring and the page are
the same data seen two ways. A finished subgraph can be saved as a
**type** (template) and reused, which is how an engineer turns one good
calc chain into an office standard.

## 3. n-D: what the dimensions of a graph are

In the drafting window the axes are space (x, y, z) and the user may add
more (ADR 0024). A graph has no natural space. **So in the node editor
every axis is a meaning the user picks**, and the layout puts each node
at its value on that axis:

| Axis option | Node's value on it | Example use |
| --- | --- | --- |
| Flow order | its wave number along a flow | load path left to right |
| Containment depth | system 0, assembly 1, element 2, part 3 | big things on top |
| Suite (discipline) | analysis, drafting, planning, billing ... | one layer per department |
| Time | schedule date, or graph version (history) | the project unfolding; scrub to see what changed |
| Status | not started, stale, failing, OK, issued | where the risk is |
| Kind (is-a tree) | position in the kind tree | all beams together |
| Person | assignee, author | who owns what |
| Free | pinned by hand (`EditorView` pins) | the drafter's own arrangement |

A view is then: a **lens** (what is in it) + an **axis map** (which meaning
on which of n axes) + **pins**. The view itself is a stored node (space 36
generalised), so a good view ("roof: load path × discipline × time") can
be shared and reused, and a type can carry its views.

Moving in n-D uses the drafting window's camera and controls: orbit,
pan, zoom to cursor, SpaceMouse. Two extra moves make the extra axes
usable:

* **Rotate between axes.** A rotation in the plane of two axes (say
  "flow order" and "time") turns one into the other smoothly. Instead of
  jumping from a load path view to a schedule view, the picture rotates
  and every node slides to its new place. People keep their mental map
  because they watched it move.
* **Slide a slice.** For an axis that is not on screen, a slider (or
  the SpaceMouse's spare twist) moves a cut along it: scrub time and watch
  checks go stale and tasks complete.

## 4. Cutting n-D down to an attractive 2D

The screen is 2D, and most work will be 2D. The trick is to choose *which
loss* we accept for each job. Five cuts, all from the same scene:

1. **Slice (the working view, default).** Fix every axis but two; show
   only what lies on that plane. Clean, flat, Blender-like: this is the
   current node editor look, on WebGPU. Everything off the slice is gone,
   except wires that leave the slice, which end in a small **portal** dot
   at the card's edge labelled with where they go ("→ S-2", "→ Task 14").
   Click a portal and the view rotates to that node.
2. **Stacked planes (the hero view).** Each suite is a translucent plane,
   tilted a few degrees and stacked like the storey tabs aj liked in the
   drawing view (ADR 0020). Links between suites become **vertical threads**
   between planes. One glance shows "this beam has a check, is on two
   sheets and has an open task". It reads well because each plane is still
   a clean 2D graph, and the threads are the only thing crossing.
3. **Fade by distance in hidden dimensions ("dimension fog").** Project
   everything, then fade, shrink and blur nodes by how far they are from
   the current slice in the axes you cannot see, like depth of field in a
   photo. The slice is sharp; neighbours are a soft context.
4. **Filmstrip (small multiples).** Along the bottom, thumbnails of the
   neighbouring slices (last week, next week; analysis, planning). Hover to
   peek, click to rotate there.
5. **Focus + context.** Pick a node: it and its links stay full size; the
   rest of the graph shrinks with graph distance (fisheye). Good for "what
   does this beam touch?".

What makes it attractive, not just correct:

* **Stable layout.** Positions come from the axes, computed in Rust
  (layered layout along flow order, nesting by containment), so the same
  graph always looks the same and small edits move little. Pins override.
* **Edge bundling.** Wires that go the same way are drawn as one bundle
  that splits near the ends: no hairball even with hundreds of links.
* **Signed distance fields for everything drawn**: cards with real rounded
  corners and soft shadows, blobs as smooth unions, crisp text at any zoom
  (MSDF fonts), all in one shader family with the existing part renderer.
* **Colour carries meaning, never decoration**: one hue per suite
  (layers), status as the badge, units on value wires (as ADR 0019). The
  palette follows the dataviz rules (light and dark themes).
* **Motion as explanation**: every change of view (rotate, slice, open a
  card) is animated over ~250 ms, so the eye follows.
* **Semantic zoom**: far away, a system is a coloured block with a count;
  closer, its cards appear; closer still, ports and values. The same rule
  as the drafting window, so both windows feel like one app.

## 5. How it is built (mirrors the drafting window)

| Crate | Does | Like |
| --- | --- | --- |
| `ses-graphview` (new, pure, no GPU) | `GraphScene` from a lens + declarations + axis map; layout; slices, projection, fog, bundling; picking; proposals | `ses-view` |
| `ses-wgpu` (extend) | pipelines for SDF cards, wires, blobs, MSDF text; same window, camera, offscreen tests | parts pipeline |
| `ses-wgpu-web` (extend) | the browser package, `GraphWindow` | `DraftWindow` |
| server route `/api/graph/view` | lens + view → `GraphScene`; follows the change feed | `/building/scene` |
| suites | node styles, link kinds, lens fragments, commands | spaces in `SuiteMeta` |

Rules (copied from the drafting window, they hold here too):

* A graph scene is view state: never stored. Only views (lens + axes +
  pins) are stored.
* Never store or send a position of a node except a pin. A wire drawn is a
  proposal to the owning suite.
* Anything testable without a GPU goes in `ses-graphview`.
* No domain words in `ses-graphview` (same test as `ses-system`).
* No WebGL. Where WebGPU is missing, say so; the native window is the
  answer.

## 6. Steps (one PR each; theory first, so these wait for aj's go)

Needs from the system core plan: the store with stable ids (system-core
step 3) before cross-suite links are drawn from real data. Steps G1-G4
can start before it, on today's lenses.

* **G1. `ses-graphview` model. Done 2026-12-10**
  (`crates/ses-graphview`, [graph-view.md](../architecture/graph-view.md)). `GraphScene` (nodes with ports, nested
  cards, blobs, hubs, wires, portals), built from a `HigraphView` and
  declarations. Layered layout by an axis map. Tests: the same lens gives
  the same layout twice; a pin moves one node only; a node in two
  containers is reported, not drawn twice.
* **G2. Declarations. Done 2026-12-10.** Each source implements
  `ses_ports::describe::GraphSource` (cards, nests, links, axes, link
  kinds); `ses_graphview::assemble` merges them into one lens. Sources:
  `ses_system_store::SystemGraph` (drafting: containment, kind),
  `CalcStore` (analysis: flow order, check status; `calc.input`,
  `calc.link`), `PlanService` (planning: schedule, task status;
  `plan.depends` made from the plan, `work.about` to drafting or
  analysis). The trait lives beside the store, not in `SuiteMeta`, so a
  source with no screens (the system store) can describe itself. Tests:
  `offer` gives a task `work.about` to a thing and nothing to an invoice;
  families (`rel.*`) are drawn, never offered.
* **G3. Scene route and change feed. Route done 2026-12-10.**
  `ses_graphview::GraphHub` composes the sources; `GET
  /api/graph/declarations` and `POST /api/graph/projects/{id}/scene`
  (body `SceneRequest`: axes, scope, pins, open, hidden suites). The reply
  lists the change-feed keys to follow and any source that could not
  answer (the rest are still drawn). Tests: a calc's check status is an
  axis (unit); over HTTP a planned project draws its tasks and the next
  scene shows a task moved to done. **Saved views and plan announcements
  added 2026-12-10 (PR 51):** a view (axes, slice, scope, pins, open
  cards, hidden suites, cut) is a CBOR node in a new space 46
  `graph_view`, tied by `graph_view.of` to its project, saved by name
  with a version check (`GET/POST /api/graph/projects/{id}/views`,
  `DELETE .../views/{view}`); anyone who can read the project may keep
  views. Space 36 stays the drafting tree's. The plan suite announces
  `plan/project/{id}` on every save.
* **G4. Draw it on WebGPU (flat slice and stacked suite planes, aj: both
  at first). Done 2026-12-10.** `ses_graphview::draw` (pure: eye with an
  oblique stacked cut or one plane face on, semantic zoom, portals named
  for where they go, picking) and `controls` (pan, zoom, pick,
  double-click to open, `S` stacked/flat, `[` `]` planes, `F` fit);
  `ses_wgpu::graph` (rounded boxes by signed distance, wires as screen
  quads, under the cards); `start_graph` in `ses-wgpu-web` with DOM text
  over the canvas; `ses-graph-ui` (`GraphWindow`, opened from the
  drafting building screen's **Graph** button in its own window,
  refetching on every announced save). Tests: pixels on lavapipe; checked
  in headless Chromium with WebGPU. **Not yet:** GPU text (MSDF), wire
  bundling and routing round cards, SDF smooth-union blobs (drawn as soft
  boxes), animated turns between axes.
* **G5. Edit through proposals. Wires done 2026-12-10.** Drag from one
  card to another: the window asks `POST /api/graph/projects/{id}/offers`
  (both ways round) which declared links fit; one is sent at once, several
  are offered as buttons, none is explained. `POST .../links` goes through
  `GraphHub::link`, which checks the declaration and hands it to the
  owning source's `GraphSource::link` (its own rule). `POST .../unlink`
  takes a link away the same way. Planning owns `work.about` (a project
  member ties a task to what it is about; one edge per pair) and
  `plan.depends` (through `edit_task`, so circles are refused). The
  picked card's links are listed with a button to take each away. Plan
  saves are now announced (`plan/project/{id}`). Tests: a member wires,
  a stranger cannot, an undeclared kind is refused (unit and HTTP).
  **Not yet:** Tab into a card, pins, drafting and analysis drawing their
  own kinds (`rel.*`, `calc.link`).
* **G6. The three suites linked.** Checks, sheets, plan items around a
  thing; the suggested schedule from flow waves. Tests: on Rickert, the
  roof's card shows its checks, its sheets and its tasks; a footing task
  scheduled before the roof task is flagged.
* **G7. n-D.** Axis map UI over the suites' declared axes (§7), rotate
  between axes (animated), slice slider, dimension fog, filmstrip, focus + context. Tests in
  `ses-graphview` for each projection's maths.
* **G8. Analysis sheets by wiring.** Method and value nodes, wiring ports
  makes `calc.input` / `calc.link` through the calc store, the printed
  sheet is the existing generated layout; save a subgraph as a type.
* **G9. Retire the SVG canvas** once the new editor does all it did
  (tree scopes, value edges, regions, pins). Copy-and-convert the pins.

Later: billing nodes (time entries, invoice lines), code library nodes
(ADR 0006 higraph) in the same window, other projects' graphs.

## 7. Decided by aj (2026-12-10)

* **Default look: both at first.** G4 builds the flat slice *and* the
  stacked suite planes; one key switches. Dimension fog, filmstrip and
  focus + context stay in G7.
* **Two windows** (node editor and drafting window), sharing the
  selected thing (shared focus, system-core step 11 / G5).
* **Axes: only what the three suites need, then grow.** Each suite brings
  its own axes, declared like its node styles (the editor still knows no
  domain):

  | Suite | Axes it declares first |
  | --- | --- |
  | Analysis | flow order (waves); check status (not run, stale, fails, OK) |
  | Drafting | containment (system > part); kind (is-a); free (pins) |
  | Planning | schedule time (dates); task status (to do, doing, done, late) |
  | All (the stacking axis) | suite |

  Schedule time and task status are planning's, as aj said. Two near
  cousins stay with the suite that owns the data: check status is
  analysis's (a calc going stale is not a task), and version history (the
  graph's own time, scrubbing what changed) is a later core axis, not a
  planning one. Person, billing and code-library axes wait.
