# 0085 Relationships carry their own words on their edge

Status: Proposed 2026-12-16 (Phase 0, PR 3 of the plan "Build systems and
details in the graph"; follows ADR 0083 and 0084).
Context: the drafting window saved each relationship twice. The core got a
`rel.*` edge (meaning, faces, offset as a number, lock), and the thing's
properties got a numbered copy (`rel.000 = up_to|right|P3|left`,
`rel.000.offset = 1/2"`, `rel.000.source`) so the window could get its
typed text back. The edge was the truth for every other reader and the
props were a second, table-like record of the same link inside a node,
which is what the graph-first rule says not to do.

## Decision

`ses_system::Constraint` gains `said: BTreeMap<String, String>`: what the
writer keeps on the relationship itself. The solver never reads it. The
store writes each entry as a `said.<key>` attribute on the relationship's
edge and reads it back. The core stays domain-free: it does not know the
keys.

The drafting window writes `kind` (its own word, since several window
words can share one core meaning), `offset` as typed, `source` and `order`
(its place in the list) into `said`, and no `rel.N` properties. It reads
relationships back from the edges, in `order`, turning the other end's
thing id back into its mark. `Constraint::same_as` compares everything but
`said`, so the same relationship typed twice is still one edge.

Old saves: a thing whose relationships carry no `said.kind` is read from
its `rel.N` properties as before. The next save writes the edges with
their words and drops the props, so there is no migration step.

## Consequences

* One record per relationship: the node editor, checks and the window
  all read the same edge, and an edge's id now changes when its typed
  text changes (it is content-addressed), which the store treats as
  remove + add, as for any other edit.
* `said` is open: a prototype's connection or a scan can keep its own
  words on a relationship the same way, with no new store code.
* Other numbered props in the window (`hole.N`, `body.outer.N`,
  `value.N`) are parts of the thing's own shape or the design's values,
  not links, and stay as they are.
