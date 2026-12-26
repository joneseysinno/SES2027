# SES docs

Shared notes for everyone working on SES, people and AI tools alike (Cursor,
Claude, Copilot). If a rule here and the code disagree, the code wins. Fix the
doc in the same change.

Start with the top-level [README](../README.md) for how to run SES and how the
crates fit together. Then:

| Doc | Read it when |
| --- | --- |
| [architecture/saving.md](architecture/saving.md) | A screen loads or saves anything. One save path for the whole app. |
| [architecture/graph.md](architecture/graph.md) | You add a node kind, an edge, or link one suite's data to another's. |
| [architecture/files.md](architecture/files.md) | You store an outside document, tag it, or size an element from a manufacturer catalog. |
| [architecture/storage.md](architecture/storage.md) | You touch `ses-graph`, or need to know how SES data sits in the infinite-db ledger. |
| [architecture/workflows.md](architecture/workflows.md) | You work on plan templates and workflows, or want a workflow to wait for or ask your suite. |
| [infinite-db/feedback.md](infinite-db/feedback.md) | SES works around infinite-db or its reader, or you bump either. What to change there, and why SES gains. |
| [architecture/units.md](architecture/units.md) | You store, print, type or compare a length, or draw a grid. |
| [architecture/drafting-window.md](architecture/drafting-window.md) | You work on the drafting window: camera, grid, picking, snapping, the WebGPU renderer and its wasm build. |
| [architecture/calculations.md](architecture/calculations.md) | You add or change a calculator, or show calculations in a suite. |
| [architecture/programs.md](architecture/programs.md) | You work on sheets people build: the record, its units, its versions. |
| [architecture/building.md](architecture/building.md) | You add a wall, a beam, a header, an opening, or any other part of the building. One catalog. |
| [architecture/system.md](architecture/system.md) | You add a thing, a kind, a relationship, a flow, a type or a view. The app knows no domain. |
| [codes/README.md](codes/README.md) | You cite a code clause, need a code coefficient, or add an edition. [codes/verify.md](codes/verify.md) is the check list. |
| [plans/system-core.md](plans/system-core.md) | You link drafting, analysis or another suite to things, add a kind of system (building, crane mat ...), or build types (templates). Step-by-step plan (ADR 0037). Steps 1–2 are in `ses-system`; the store is `ses-system-store`. |
| [architecture/graph-view.md](architecture/graph-view.md) | You build or draw a node editor scene: lens + suite declarations + axes → cards, wires, hubs, portals, blobs, planes. |
| [plans/node-editor.md](plans/node-editor.md) | You work on the node editor: the graph window over every suite, n-D axes, 2D cuts, WebGPU (ADR 0038, proposed). |
| [decisions/](decisions/) | You want to know *why* something is the way it is. One short file per decision; `sh scripts/decisions.sh` lists them. |

AI tools: [`AGENTS.md`](../AGENTS.md) at the repo root is the short version of
these rules, and `.cursor/rules/` points Cursor at the right doc for the file
it is editing.

## Keeping docs useful

* One subject per file. Prefer editing a file to adding a new one.
* Say what to do, then why. Link to the code (`crates/ses-ui/src/doc.rs`)
  rather than copying it; copies go stale.
* A decision that changes how suites work together gets an entry in
  `decisions/` ([how to add one](decisions/README.md)).
