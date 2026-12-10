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
