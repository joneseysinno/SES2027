# 0111 One graph model for the 3D graph editor (stage 1)

Status: Proposed 2026-12-17. This is stage 1 of the plan "3D graph editor: plan and theory" (https://claude.ai/artifact/3DKxfcyWJxgdAUBx6XQrxy), which aj accepted on 2026-12-17 along with all seven of its recommendations ("lets build it").

Context: aj said "node editor needs huge refactor. we want to use a 3d editor that should make it simple to navigate complex graphs. i use graphs as generic for hi, bi, hyper, and regular graphs." Today the hub lays the graph out in 2D (cards, rects, wires, hubs) and the 3D mode of ADR 0109 lifts that 2D picture into 3D. The plan moves layout into the editor, so the server has to send the graph itself and nothing about where it goes.

## Decision

* **New crate `ses-graph3d`.** It is pure data and maths, with only `serde` as a dependency, so it builds for the browser too. Stage 1 adds `GraphModel`, which holds:
  * **nodes** in a place tree, every parent before its children, each with its title, suite, badge, ports, facts, axis values and its own screen;
  * **links**, each with any number of ends. Every end carries its role, the node it lands on (or only that node's key when the node is outside the scope), and its port. A directed link puts its "from" end first.
  * **words**, the link words as their suites declared them;
  * **regions**, the higraph rooms inside a node;
  * **missing**, which says plainly what could not be read.
* **The four graph kinds fit this one model.** A plain graph uses two-ended links. A hypergraph uses links with three or more ends. A higraph uses nesting and regions. A bigraph uses nesting plus links that cross it. `GraphModel::kinds()` reports which of the four a model uses, and `problems()` reports anything malformed.
* **`ses_graphview::model::model`** turns the assembled parts into a `GraphModel`. **`GraphHub::model`** gathers the same parts as `scene` (now through a shared `gather`) and serves them at `POST /api/graph/projects/{id}/model`. That route takes the same request as `/scene`, and its reply has no layout.
* **Tests:**
  * one small sample of each graph kind survives the wire whole and reads as its kind;
  * a page with pods, a link crossing the pods and a three-ended code cell reads as all four kinds;
  * looking into a card leaves the card itself out, and keeps the far end of a link by its key;
  * the hub's model holds every card the scene draws;
  * a real calc page from `ses-calc-store` becomes a model with no problems.

## Limits

* Whether a node has more inside it than was sent (`Node::closed`) is not known yet. Sources answer `inside` only when asked, so `closed` is always false until stage 5 adds a way to ask.
* Nothing draws the model yet. The 3D editor of ADR 0109 still runs on the scene, and stages 2 to 4 move it onto the model.
