# 0083 Systems and connection details are prototypes; things hold only what they change

Status: Proposed 2026-12-16 (Phase 0, PR 1 of the plan "Build systems and
details in the graph"; aj: "let's build", recommendations on all open
questions accepted).
Context: aj wants to build structural systems in the graph from scratch
and to make connection detail -> drawing -> analysis -> permit set easy.
Starter systems: 2x wood wall, special concrete wall, wood diaphragm, deck
with beam and post, roof and floor beam, concrete diaphragm, and the details
that join them. "Nothing hard coded: everything a node that is easy to
find, duplicate and modify." Before this, `types::apply` only tagged things
that already existed, details were a Rust `const` (`ses_framing::detail::
DETAILS`), and nothing could be duplicated with a link to what it came from.

## Decision

**Prototypes** (`ses_system::proto`). A prototype is a small graph in a
library: values (`param`, as typed: a length, a number, a word, or `=
formula` over the other values in inches), ports, generators (`once`,
`repeat along <path> every <value>`, `run along <path>`, `at each
<feature>`), held prototypes (`use`), joins, roles with their checks (the
existing `Role`), notes, `draw-by` (the gesture a drawing tool will use),
source and `checked` (false until an engineer checks it).

**Variations, not copies.** A prototype may derive from another (`from`)
and then holds only what it changes. `Protos::resolve` merges the chain
by name, nearest first; notes add up. Several prototypes of the same thing
form a family tree. aj (2026-12-16): tweaks happen on the project first; a
person may then **save the tweak to the library as a variation**
(`protos::save_as_variation`), which re-points the thing at it.

**Things made from a prototype hold only their own values.** A thing keeps
`proto.of` to its prototype, pinned at the version it was made from, and
an override node (space 76 `value_set`) per value it changes (`value.on`).
Reading a value walks the thing, the prototype, its parent, and up
(`protos::values`, each with its `Source`). A changed prototype flags its
things (`out_of_date`) and never rewrites them; `update_pin` takes the new
version (aj accepted pinned + flag).

**Ports and port kinds.** A port is where something may meet a prototype.
Its kind is library data with is-a (`kinds/connections.kind`: a support's
top is bearing and shear; a plane's edge is shear), so the core has no
domain words.

**A connection is a physical edge** (aj: "a connection is something
physical, so a different kind of edge... I like the edge being the
connection"). Relationships (sits on, flush, `proto.of`, `check.of`) are
logical edges and never have parts. A connection is a `conn.joins`
hyperedge whose endpoints are the things it joins (roles = the join roles,
attrs `<role>.port`) plus a thing of its own (role `conn`), so it can hold
parts and smaller connections (aj: "edges are nodes; a detail could have
several parts"), be drawn, scheduled and checked. A held connection's
values can follow its holder (`set product from clip`), so a variation of
the detail changes the inner chain. `Protos::connections_for` lists the
connections that fit two port kinds, either way round.

**Storage** (`ses_system_store::protos`). Space 74 `proto_def` (one node
per prototype, content-addressed by id), 75 `proto_item` (one node per
value, port, generator, use, set, end, join, note), 76 `value_set`.
Edges: `proto.derives` (attr version), `proto.is`, `proto.item` (attr
order), `item.is`, `item.uses`, `proto.type` (the roles are saved as a
type `proto:<id>`, so `apply`, `expected` and check slots keep working),
`proto.of`, `value.on`, `conn.joins`. `Store::commit` writes ops that hang
off things without changing a thing record, refused unless the system is
still at `base`, and moves the revision like a save. Shipped prototypes are
seeded once at start (`protos::seed`), unchecked.

**The formula language** moved from `suite_draft::expr` to
`ses_system::formula` (the drafting suite re-exports it).

**Starter library** (`kinds/building.protos`): wall 2x6 @ 16, wood floor
diaphragm, nailing and clips (inner connections), and the detail "wood
floor diaphragm to wood wall top plate, blocking + clips" with its LTP4
variation.

## Not done yet (later Phase 0 and Phase 1 PRs)

- Bodies beyond the box in the core (section along a path, polygon slab),
  and generators expanded into members.
- `design::things` still keeps relationships as `rel.N.*` props.
- The rest of the starter library, the connector check, drawing tools,
  the detail drawing, the permit set.
- Who may change a library prototype: today anyone who may write the
  project; aj accepted "anyone makes variations, engineers check them".
