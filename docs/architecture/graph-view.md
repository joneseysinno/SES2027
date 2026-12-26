# The graph view (node editor scene)

[`ses_graphview`](../../crates/ses-graphview/src/lib.rs) turns a lens of
the graph into what the node editor draws. Why:
[decision 0038](../decisions/0038-node-editor-graph-king.md). The plan:
[node-editor.md](../plans/node-editor.md).

The node editor draws **lenses, not suites**. It knows nothing about a
beam, a calc or a task. A suite says how its nodes look and which links it
draws; this crate puts that together with the lens and the axes the
person picked.

| Need | Use |
| --- | --- |
| What is in the picture | a `HigraphView` from `Graph::higraph` (nesting, blobs with regions, links) |
| How a node looks | `NodeInfo { title, subtitle, suite, badge, ports, axes }` from the suite that owns it |
| How a link reads | `LinkDecl { kind, suite, label, from_role, to_role }`; undeclared kinds are drawn plain |
| Which meaning on which direction | `AxisMap { x, y, plane, slice }`; `suite` is an axis every node has |
| Build the scene | `build(&Input { view, nodes, links, scope, axes, pins, open })` |

What comes out (`GraphScene`), and how each is meant to be drawn:

| Piece | Is | Drawn as |
| --- | --- | --- |
| `Card` | a node | a card; an open container holds its children inside (`parent`, `depth`) |
| `Wire` | a two-ended link between cards on screen | a wire, to a port when the end's role or the edge's `port` attribute names one; `across` = a thread between planes |
| `Hub` | a link with three or more ends | a diamond with spokes; `away` lists ends not on screen |
| `Portal` | a link whose other end is not on screen | a dot on the card's edge; clicking goes to `target` |
| `SceneBlob` | a higraph blob | a soft shape around its member cards, split by region |
| `Plane` | one value of the plane axis | stacked (z = `PLANE_GAP` apart) or one at a time (flat) |
| `Flag` | what the reading found wrong | shown, never repaired |

Rules:

* A scene is view state: never store it. Only pins and views are kept.
* The layout is deterministic: columns by the x axis (no value last), order
  by the y axis, then title, then id. A pin moves its own card only; pins
  are relative to the card the node sits in (or the plane).
* A closed card stands for everything inside it: links into its children
  land on it (`WireEnd::node` says which child), links inside it are
  counted (`inner_links`).
* A node the lens could not nest (two containers) is drawn once, at the
  top, and flagged. A node no suite described is drawn with its id.
* No domain words in this crate; a test reads the source.

## Sources (G2)

Each source implements `ses_ports::describe::GraphSource`: a suite name,
the link kinds it owns (`LinkDecl`, with `reaching` to say which suites
the far end may be in), the axes it fills (`AxisDecl`), and `part`, its
cards, nests, blobs and links for one project. `assemble` merges the
parts into one `HigraphView` (first description of a node wins; a node
in two containers is flagged; nest cycles are cut and reported).
`offer(decls, from, to)` is what the editor may let a person draw.

| Source | Suite | Axes | Links |
| --- | --- | --- | --- |
| `ses_system_store::SystemGraph` | set by the composition root (drafting) | `containment`, `kind` | `rel.*` (one decl per meaning), `flow.*` |
| `ses_calc_store::CalcStore` | analysis | `flow_order`, `check_status` | `calc.input`, `calc.link` |
| `suite_plan::server::PlanService` | planning | `schedule`, `task_status` | `plan.depends` (from the plan, not stored), `work.about` |

## Routes (G3)

`ses-server` builds one `GraphHub` from the sources (system store as
drafting, calc store, plan) and mounts it at `/api/graph`:

* `GET /declarations`: suites, axes (`suite` first), link kinds.
* `POST /projects/{id}/scene` with a `SceneRequest` (`axes`, `scope`,
  `pins`, `open`, `hide`): a `SceneReply` (`scene`, `axes`, `links`,
  `follow`, `missing`). A source that fails is named in `missing`; the
  others are still drawn. Only when every source fails is it an error.

The scene is built per request and never stored. Follow keys: the system
store announces `system/project/{id}`, calcs `calc/node/{id}`. Plans
announce `plan/project/{id}`.

## Drawing (G4)

`draw(scene, eye)` gives a `Drawing`: `back` (plane sheets, blobs),
`segments` (wires, threads, arrows), `boxes` (cards, ports, badges),
`overlay` (portals, hubs, the picked ring) and `labels` (screen-placed
text). The renderer draws them in that order. `Eye::matrix` is the one
projection both the CPU (labels, picking) and the GPU use: screen px =
m · (x, y, depth, 1).

* Flat cut: one plane face on. A link to another plane is a portal with
  the far card's name.
* Stacked cut: every plane, deeper ones up and right and squashed; links
  between planes are straight threads.
* Semantic zoom: below a title band of 12 px a card has no title; port
  names need 11 px rows; badges' text needs 18 px.
* Fitting never goes below `MIN_FIT` (0.45); a bigger graph starts at its
  top left.

Window: `ses-wgpu-web` `start_graph(canvas, labels)`, `set_scene(json,
fit)`, `on_said(f)` (`picked` / `toggle`), `key(k)`. Host:
`ses-graph-ui::GraphWindow` (the **Graph** button on the drafting
building screen).

## Editing (G5)

A wire drawn in the window is a proposal. `GraphHub::offers(from, to)`
lists the `LinkDecl`s whose suite is `from`'s and whose `reaches` covers
`to`'s suite (families such as `rel.*` are never offered). `GraphHub::link`
refuses anything not offered, then calls the owning source's
`GraphSource::link`, which applies its own permission and shape rules.
`unlink` finds the edge in the sources' parts and asks its owner. Routes:
`POST /api/graph/projects/{id}/offers` `{from,to}`, `.../links`
`{kind,from,to}`, `.../unlink` `{edge}`.

## Saved views

`ses_graphview::views`: `list`, `save` (by name; refuses a second view of
the same name and a save from an older version), `delete`. One CBOR node
per view in space 46 `graph_view`, edge `graph_view.of` (view, project).
A view is view state: anyone who can read the project may keep one.
Change-feed key `graph/views/{project}`.
A view saved from the 3D editor also keeps its look (`Look3d`: drags,
hand folds, camera; CBOR field 12, ADR 0117).

## The 3D graph editor

The node editor's 3D mode (ADRs 0111–0114) does not draw the scene above.
It asks for the graph itself, `POST /api/graph/projects/{id}/model` →
`ses_graph3d::GraphModel` (place tree, regions, links with any number of
ends and roles, ports; no positions), and lays it out in the editor:

* `ses_graph3d::layout`: plates by nesting depth (z), columns by flow (x),
  rows by closeness (y), ties by key so it is stable, pins win.
* `ses_graph3d::travel`: steps, upstream/downstream, shortest path,
  search, trail.
* `ses_view::graph3d::Editor`: camera, picking, flights, keys.
* `ses_wgpu::graph3d`: the GPU pass (two instanced draws) and `pack`.
* `ses-wgpu-web` `start_graph3d`, and `ses_graph_ui::editor3d` for the
  screen and side panel.

Editing (ADR 0116): the link tool (L), taking a link away and undo/redo all go through `offers`, `links` and `unlink` above, so the owning suite decides. The flat 2D editor and the ADR 0109 graph mode of the drafting window retired with it.

Views, print and scale (ADR 0117): a saved view keeps the 3D look
(`Editor::eye_target`, `folded`, `set_look`; wasm `look`/`set_look`) and
its scope. "Flat cut (print)" shows `ses_graph3d::print::flat_svg` (the
layout from above: plates, cards, curves, hubs) and prints it landscape.
A 5,000-node, 20,000-link model lays out in about 130 ms and views and
packs in about 50 ms per frame in a debug build
(`ses-wgpu` test `a_five_thousand_node_model_lays_out_views_and_packs`).

## Beside a page (ADR 0229)

The right edge of every page in a project (`ses_graph_ui::Beside`) asks
`GET /api/graph/projects/{id}/around/{node}` for the open item. `around` reads
the editor's sources, their links to the project itself
(`GraphSource::on_project`), and the sources given with
`GraphHub::with_beside` (projects, files, invoices), which the editor does not
draw. A source that refuses the person is left out.
