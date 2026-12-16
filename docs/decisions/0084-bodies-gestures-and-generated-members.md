# 0084 Bodies beyond the box, gestures placed by offsets, members worked out by generators

Status: Proposed 2026-12-16 (Phase 0, PR 2 of the plan "Build systems and
details in the graph"; follows ADR 0083).
Context: the system core's body was a box only, so a drawn shape (a
section, an outline) lived only in the drafting window's `Design`. A
prototype's generators (studs every 16", plates along the path, a header
at each opening) were data with nothing reading them, and a thing could
not be drawn from a prototype at all.

## Decision

**Bodies** (`ses_system::Body`). Besides `Box`: `Section { shape, w, d,
length, along }` (a named cross-section running one way; the name is
library data, the core keeps only its outline box) and `Prism { outline,
depth }` (a flat outline from its own origin, up its z). Every body has a
box round it (`sizes`), and the placement solver keeps placing that box,
so every body offers the six face names. `resized` changes what a body
may change: a box any size, a section its length, a prism its depth
(the solver's "up to" uses it; ADR 0029's rule that a rod or profile
only changes its length, now in the core). In the store the box stays in
the thing's record; a section or prism adds a small shape record (n 8),
absent for a box, so things saved before read back unchanged.

**Gestures** (`ses_system_store::protos::draw`, `ses_system::runs`,
`prism`, `place_run`). A drawing tool sends a path or an outline as
offsets on a face of a thing (a level), never a world position. A path
becomes one thing per straight run, placed on that face at the run's
start with a quarter turn; its thickness lies to the left of its way. An
outline becomes one prism. The box comes from the prototype's values:
`draw-by path` reads `height` and `thickness`, `draw-by polygon` reads
`depth`. Each thing is pinned to its prototype (`proto.of`), one save.
Only square runs for now (the solver turns by quarter turns).

**Generated members** (`ses_system::generate`). A prototype's generators
lay out members inside the host, in its frame: `once`, `run along`,
`repeat along <axis> every <value or formula>` (the last one flush with
the far end), `at each <feature>` (features given by the caller: where
each opening starts and ends). `runs up | across | along` says which way
each member runs. A size names a value (`stud`) or is typed; the caller
turns it into width and depth (the shapes catalog), and an unknown one is
drawn 1 1/2" square and flagged. Members are worked out, never stored, at
most 2000 per generator.

## Not done

- Angled runs; corners are butted, not lapped.
- The drafting window does not draw from prototypes yet (Phase 1).
- `design::things` still keeps relationships as `rel.N.*` props; its own
  PR moves them onto the relationship edges.
