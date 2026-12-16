# 0094 Undo and redo of drawn-model edits put the system back by snapshot, same ids

Status: Proposed 2026-12-16 (Phase 2 follow-up of the plan "Build systems
and details in the graph"; follows ADR 0093).
Context: drawing, joining and editing (ADR 0086-0093) could not be taken
back. The graph keeps every revision of a node's payload but no history of
edges, and a thing's meaning lives mostly in edges (made from, values,
connections, check slots), so "go back to version N" is not something the
graph can answer by itself.

## Decision

* **A snapshot is the whole system and what hangs on it**
  (`ses_system_store::Snapshot`, `Store::snapshot(who, project, owned)`):
  the saved model and flows, every unmanaged edge at any of its things
  (`made from`, `value.on`, connections, `plays`, `check.of` ...), and the
  payloads of the nodes those edges reach in the `owned` spaces (the
  drawn model passes `VALUE_SET`, so a thing's own values come and go with
  it).
* **Restore puts it back with the same node ids** (`Store::restore`): the
  model is saved through a store that may *revive* the snapshot's thing
  ids (a deleted node comes back as a new revision of itself, never a new
  node), then one commit unlinks edges the snapshot did not have, deletes
  owned nodes it did not have, rewrites changed owned payloads and links
  the snapshot's edges again under their own ids (`Op::LinkAs`). Anything
  else that pointed at a thing (a calc run, a sheet, another suite) still
  finds it. A restore is a new revision like any other edit; the ledger
  keeps everything.
* **The journal** (`suite_draft::server::undo`): every drawn-model edit
  (add level, draw, connect, values, change prototype, update, save
  variation, place, delete) runs through `DraftService::journaled`, which
  keeps the snapshot from before the edit and the revision it left. Per
  person, per project, at most 50 steps. A new edit clears redo.
* **Undo never takes back someone else's work.** If the system's revision
  is not the one this person's last step left (anyone saved in between,
  any suite), undo refuses with a conflict and the journal starts again.
  After a restore the revision moves on, so steps that left the system in
  the restored state are re-pointed at the new revision.
* `POST .../drawn/undo` and `.../drawn/redo` answer the drawn model;
  `DrawnDto.undo` / `.redo` say how many steps there are. The model panel
  has ↶ Undo / ↷ Redo buttons and Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z while it
  has focus.

## Consequences

* The journal is in memory: it is gone when the server restarts. Keeping
  it in the graph (a step node per edit holding the edge set) is the next
  step if people want undo across sessions; the restore itself would not
  change.
* Library edits (a variation saved to the library) are not undone: the
  library is shared, and a variation is only ever added. Undo takes the
  thing's pin back, not the library's new prototype.
* A snapshot reads every edge at every thing, so its cost grows with the
  model. Fine for drawn models of a building's size; a diff journal would
  replace it if that stops being true.
