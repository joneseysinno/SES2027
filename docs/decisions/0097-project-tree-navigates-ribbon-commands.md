# 0097 Inside a project the tree navigates and the top bar holds commands

Status: Proposed 2026-12-17 (aj: "when we enter into a project, only things
related to that project should show in the left hand tree ... the tree
should be our navigation with parts and models, systems etc, not the top
bar. top bar should have our ribbon commands").

Context: aj saw the 100t spreader bar in the Drafting screens of every
project. The graph was right: there is one assembly (space 20) with one
`draft.assembly_of` edge, to the Rickert project, and every list on the
server is filtered by project. The screens were not: project pages were
not made again when the project changed, so a view picked in one project
(an assembly in the 3D window, a scene left on the canvas, ids captured
in hooks, AGENTS.md rule 15) could follow the person into the next. The
drafting screens were also chosen by chips across the top (Sheets, Read
drawings, Field assemblies, Drafting window; Building, Model, each
assembly, set and design), so the top bar was navigation.

## Decision

* **Project pages are keyed by the project.** `ProjectLayout` renders the
  outlet inside a component keyed by the project id, and the drafting
  screen keys its body the same way: moving to another project rebuilds
  every screen.
* **A drafting screen has a path**: `/projects/{p}/drafting/{view}`
  (`suite_draft_ui::DraftView`): `sheets` (also `/drafting`), `read`,
  `building`, `model`, `set-{node}`, `design-{node}`, `assemblies`,
  `assembly-{node}`, `assembly3d-{node}`. Views name things by graph node.
* **The project tree is the navigation.** The Drafting branch lists
  Building (Parts, Sheets), Models (3D) (Building, Drawn model, each
  design), Drawing sets (Read a PDF set, each built set) and Field
  assemblies, each read from this project's own list on the server.
* **The 3D window checks the path.** A set, design or assembly not in
  this project's list is not drawn ("That is not in this project"); when
  a view has no scene the canvas is cleared, so nothing drawn before
  lingers. All 3D views share one window, so moving between them swaps
  the scene without restarting the GPU.
* **The top bar is a ribbon of commands.** Drafting window: Design (name,
  New design), Tools (Look, Block, Rod, Sketch, Hole, Place, Relate,
  Member + shape), View (Nodes, Fit all, Top, Grid, Ortho, Units), 3D
  mouse. Field assembly: Show in the 3D window. The overview and a
  project's billing pages drop their link ribbons (the tree has those
  pages). Outside a project the ribbons stay as they were.

## Consequences

* New drafting screens add a `DraftView` and a tree leaf, never a chip.
* Engineering keeps its ribbon: its menus make new sheets (commands); the
  Code library and Audit textbook links there are office-wide pages.
