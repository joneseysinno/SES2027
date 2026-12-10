# 0037 One system core; domains are libraries of data on it

Status: Accepted 2026-12-10 (aj). Kinds are graph data with is-a. Drafters
may change geometry, and every check that geometry touches goes stale.
Check slots are made when a type is applied. Plan:
[docs/plans/system-core.md](../plans/system-core.md). Steps 1 and 2
are in `crates/ses-system`. Step 3, the store, is in
`crates/ses-system-store` (space 44). Later steps stay one at a time.

Context: aj wants every department linked where it needs to be (a beam
linked to its drawing, calc and time), starting with the node editor,
drafting and analysis. A first plan was building-specific; aj pushed back:
"a building should be a system that can be linked together; the system
can be anything: a building, a turbine engine, a crane mat, a suspension
system. The app doesn't know if it is a building or a suspension system,
it controls what is linked and makes the analysis, drawing and reports
work." Today SES has four separate models of things (criteria parts, the
building tree, the drafting window design, field assemblies), kinds are
closed Rust enums, and building parts lose their ids on every criteria
save, so nothing can stay linked to them.

Decision (proposed):
- **The app knows no domain.** Its code knows things, kinds,
  relationships, flows, types, roles, checks, views and link kinds.
  Whether a thing is a header or a spring is data.
- **One store of things with stable ids** (`ses-system`,
  `ses-system-store`); a thing keeps its `NodeRef` for life; saves diff.
  Suites own views of things, never the things.
- **Kinds are graph data** in a kind library with `kind.is_a`; methods,
  faces and views attach to kinds and are inherited (a header is checked
  by `beam` because it is a beam). Material and form are properties.
- **Relationships place things; flows carry quantities.** Checks run in
  waves along flows, in parallel; a diaphragm's check is a hyperedge.
- **Types (templates) carry roles; roles name their checks.** A check is a
  calc node plus `check.of`.
- **Drawings, schedules and reports are views**: a query plus a style.
- **Suites join by declaring link kinds**; a shared Linked panel shows
  everything about the selected thing.
- **A project template creates the linkage** for a kind of project
  (residential home, crane mat lift, suspension system): the libraries it
  loads, its root subtree, flows, expected checks, views, reports and
  suite links. The app does not know what it is.
- **Solvers are plug-ins behind the check link**: a closed-form method
  and a region solver (e.g. a meshless plate solver reading a subgraph's
  fields) are the same to the app; long runs are jobs.
- **Everything is defined as data through one definition API**, used by
  the screens, files and an MCP server, so people or AI agents can define
  libraries and project templates; authors are recorded and new
  definitions are unchecked until an engineer checks them.
- The building is the first library; the crane mat library proves the
  core, with no app code change allowed.

Consequences: adding a domain is adding data (kinds, types, view styles)
and methods, not app code. The four models merge into one, with
copy-and-convert migrations (ADR 0036). ADR 0034's catalog becomes the
building library's typed names. Cost: the largest refactor since the calc
graph; a test keeps domain words out of the core crates.
