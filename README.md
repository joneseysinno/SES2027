# SES

A desktop app (Dioxus) and server (Axum) for engineers, drafters, accountants and billing. Data lives in an embedded [infinite-db](https://crates.io/crates/infinite-db) 0.5 claim ledger (`<SES_DATA_DIR>/ledger`); there is no separate database to install. See [docs/architecture/storage.md](docs/architecture/storage.md).

## Run it

```powershell
# 1. Start the server
cargo run -p ses-server

# 2. Start the desktop app
cargo run -p ses-desktop          # or: dx serve --platform desktop  (from crates/ses-desktop)
```

Debug builds on loopback skip sign-in automatically (server admits every request as the first admin; desktop opens already signed in). Set `SES_AUTH_DISABLED=0` when you want to exercise the real login flow. Release builds keep auth on.

The desktop talks to `http://127.0.0.1:8080` by default. Change it under "Server settings" on the sign-in screen, or set `SES_URL`.

Server settings (environment variables):

| Variable | Default | Meaning |
| --- | --- | --- |
| `SES_DATA_DIR` | `./data` | Where the ledger (`ledger/`) and outside files (`files/`) live. `derived/` there is made again when deleted. Back it up with `ses-server backup`: [files.md](docs/architecture/files.md). An old `graph.redb` there is ignored. |
| `SES_KEY_FILE` | unset | The key of an encrypted ledger, outside `SES_DATA_DIR`. See [encryption.md](docs/architecture/encryption.md). |
| `SES_ADDR` | `127.0.0.1:8080` | Listen address |
| `SES_ADMIN_EMAIL` | `admin@ses.local` | First administrator (created only when the directory is empty) |
| `SES_ADMIN_PASSWORD` | random, printed once | First administrator's password |
| `SES_COMPANY_NAME` | `SES Structural Engineering` | Printed on invoices |
| `SES_COMPANY_ADDRESS` | empty | Invoice address lines, separated by `;` |
| `SES_AUTH_DISABLED` | on in debug (loopback); off in release | Development only. Server treats every request as the first admin; desktop skips the login UI. Loopback `SES_ADDR` required when on. Set `0` to force real sign-in. |

Tests: `cargo test --workspace`.

## How it fits together

```
crates/ses-ports      traits and wire types every suite shares (no suite depends on another)
crates/ses-system     things, kinds, relationships, flows, types, roles and views; no domain words
crates/ses-system-store  things on the graph: one node for life, relationships and flows as edges
crates/ses-graphview     the node editor's scene: any lens laid out by axes, drawn for an eye (no GPU, no domain)
crates/ses-learn         a small learner over a person's corrections: tallies per group, nearest past case, rules as priors, least-sure-first, styles (no domain)
crates/ses-graph-ui      the node editor window: every suite's part of a project on WebGPU
crates/ses-units      exact lengths (integer 1/640 mm), imperial/metric ladders, printing and typing
crates/ses-view       drafting window maths, no GPU: camera, controls, work-plane grid, readouts, picking, snapping
crates/ses-draw       drawing by pulling in the 3D window: points, lines, faces, solids and AISC profiles as a graph of distance fields
crates/ses-wgpu       GPU side (wgpu) of the drafting window and the node editor: shaders, renderers, offscreen renders
crates/ses-wgpu-web   drafting window in a browser/webview (wasm, WebGPU); built pkg/ served by ses-server
crates/ses-graph      the only crate that calls infinite-db: nodes and relationships as claims
crates/ses-blobs      the bytes of outside files, in a folder beside the ledger, plain or sealed
crates/ses-file-read  pages, words and a small picture out of outside files, in a process apart from the server
crates/ses-check      shared calculation language (sheets, load cases, material traits)
crates/ses-building   the one catalog of the building: systems, assemblies, elements, parts
crates/ses-criteria   IBC / IRC / ASCE 7 design criteria and load combinations
crates/ses-concrete   ACI 318-19 section capacity
crates/ses-wood       AWC NDS 2024 wood member checks and SDPWS 2021 diaphragms / shear walls
crates/ses-steel      AISC 360 structural steel checks
crates/ses-cfs        AISI S100 cold-formed steel (trait surface)
crates/ses-soil       earth pressure, bearing, stability
crates/ses-calc       the calculator contract: Method trait, semver versions, ports, Outcome/Governing, fingerprints, golden tests
calcs/*               the methods themselves, one crate per family (criteria, crane-pad, members, retaining-wall, wood-lateral)
crates/ses-calcs      builds the registry of every method SES ships; holds the golden test cases (goldens/)
crates/ses-calc-store calc nodes on the graph: inputs as edges, pinned versions, staleness, upgrades, issue; /api/calc
crates/ses-program    sheets people build: a program as data, what is wrong with it, kept versions run as calculators; /api/programs
crates/ses-calc-ui    calculator input screens generated from a method's description: form, live ratios, sketch
crates/ses-ui         shared Dioxus pieces: data hooks, actions, components, fields, project scope, tree
crates/ses-server     composition root: auth, people, mounts each suite under /api/<suite>
crates/ses-desktop    composition root: sign-in, sidebar, one route per suite screen
suites/project        clients, projects, tasks, time + approval, activity feed (pure Rust)
suites/project-ui     Dioxus screens for the project suite
suites/analysis       groups calc nodes by project, owns design criteria and feeds the criteria port (pure Rust)
suites/analysis-ui    Dioxus screens for the analysis suite
suites/invoice        rates, invoices from approved time, payments, PDF (pure Rust)
suites/invoice-ui     Dioxus screens for the invoice suite
suites/draft          drafting: parts as signed distance fields; joints, welds, bores, zones found from them (pure Rust)
suites/draft-ui       Dioxus screens for drafting: WebGL field view, ledger, sections
suites/library        outside documents filed on projects, and the catalog rows a project sizes from (pure Rust)
suites/library-ui     Dioxus screens for a project's files and the office document library
```

Suites reach each other only through ports in `ses-ports` (`BillableTime`, `ProjectLookup`, `PersonDirectory`, `ActivityLog`) and through named relationships in the graph. Calculations are not owned by a suite: any suite can show calc nodes (see [docs/architecture/calculations.md](docs/architecture/calculations.md)).

## Docs

Design notes and rules live in [`docs/`](docs/README.md); [`AGENTS.md`](AGENTS.md) is the short version for AI tools (Cursor reads `.cursor/rules/`). Start with [saving](docs/architecture/saving.md) before touching how a screen loads or saves.

## Add a suite

1. Create `suites/<name>` depending only on `ses-ports`. `server` mounts the Axum routes; `client` is the typed HTTP API any UI can call. No Dioxus in this crate.
2. Create `suites/<name>-ui` for the Dioxus screens. It depends on the suite (`client` feature), `ses-ui`, and Dioxus.
3. Pick unused space ids in `ses-ports/src/node.rs` (1 to 126) and implement `SuiteMeta` on the pure crate.
4. In `ses-server/src/lib.rs`: add the suite to `suites()`, construct its service, and `.nest("/<name>", router)`.
5. In `ses-desktop/src/routes.rs`: add its routes (from the UI crate) and its `SuiteMeta` to `suites()`.
6. Optional: to give projects a department of its own, return a `ProjectSection` from `SuiteMeta::project_sections` (icon, label, route under `/projects/:id/...`) and add it to `ORDER` in `ses-desktop/src/departments.rs`. For items in the project tree, export a branch component from the UI crate (built from `ses_ui::TreeLeaf`, `TreeGroup`, `TreeEmpty`) and add one arm for it to `tree_branch` in `ses-desktop/src/routes.rs`.

Write each screen once. Pages under `/projects/:id` sit inside a layout that provides the project scope, so a screen calls `ses_ui::use_project_scope()` to learn whether it is inside a project, and `ses_ui::scoped_path` to build links that stay there. Build screens from `ses-ui`: `use_get` to load data, `use_action` for buttons (busy flag and one error slot), the form fields, and `Tone`/`Status` for badges. Debug builds link a gallery of every shared component at `/dev/ui`.

Nothing else is touched, so only the new suite and the two composition roots recompile.
