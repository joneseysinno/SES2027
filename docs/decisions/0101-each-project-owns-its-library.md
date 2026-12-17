# 0101 Each project owns its library

Status: Proposed 2026-12-17 (step 2 of the plan "Fix the base before
more library systems"; follows ADR 0083, 0093, 0097, 0099).
Context: prototypes had one office-wide id (`proto|wall/wood-2x6-16`)
and every project read the same library, so a change for one job was a
change for every job, and a variation made on one project showed in all
of them. The office asked for project ownership "like Rust ownership":
the project owns what it copies in, and keeps a link to where it came
from.

## Decision

* **A project's copy has the project's own id**, `@<project>/<id>`
  (`ses_system_store::library::owned`), a node of its own in
  `proto_def`. Its parents and held prototypes are copied with it, so
  the copy resolves without the office.
* **Copied on use.** Drawing, connecting, proposing a scan or changing a
  thing's prototype copies the office prototype into the project first
  (`library::adopt`); "Copy in" does it on purpose. Things are made from
  the project's copy.
* **`proto.came_from`** (copy → source, attr `version`) is provenance
  only, like a weak reference: nothing acts through it. When the source's
  version is newer the library shows "Its source has changed" and offers
  **Take update** (`library::take_update`), which writes the source over
  the copy; things made from it then show Update, one at a time. Nothing
  changes until taken. `save_proto` keeps the edge.
* **What a project sees** (`library::library`): its own copies under
  their plain ids, then the office prototypes it has none of, offered.
  Never another project's copies. The server works in plain ids and turns
  one into the project's own just before a write
  (`DraftService::own`); every list it returns is the project's.
* **Copy between projects** (`library::copy_from_project`) is the same
  step with another project as the source, offered only from projects
  the person may open (`GET /projects/{id}/protos/sources`).
* **Save to office library** (`library::save_to_office`) is a deliberate
  step for people who may change the office library; its parents go
  first when the office lacks them. Other projects that copied it are
  offered the update.
* **Variations are made in the project** (`POST
  /projects/{id}/protos/variations`, and "save as variation" on a
  thing).
* **Projects drawn before this** get their copies once, when someone who
  may edit the project opens its drawn model (`library::adopt_things`).
* **Routes**: `GET /projects/{id}/protos`, `POST
  /projects/{id}/protos/{copy,take,to-office}`; `GET /protos` is the
  office library.

## Consequences

* The kind library (what a wall *is*) stays office-wide: it is the
  vocabulary, not a system. Drafting assemblies, drawing sets and the
  tree were already per project (ADR 0097).
* A project holds copies of what it uses, so the graph grows by a few
  nodes per system per project; unchanged copies share nothing with the
  office copy.
