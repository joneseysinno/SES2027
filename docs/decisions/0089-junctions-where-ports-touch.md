# 0089 Junctions are found where drawn ports touch; a detail joins them

Status: Proposed 2026-12-16 (Phase 1c of the plan "Build systems and
details in the graph"; follows ADR 0083, 0086, 0088).
Context: ADR 0083 gave prototypes ports (with port kinds) and details
as connection prototypes whose `joins` name the port kinds they take;
`protos::connect` makes the connection. Nothing yet said *where* two
drawn things meet, so a person had to know which ports to join.

## Decision

**A port is a set of faces.** A port's `at` names faces of its thing's
body: `top`, `bottom` (`underside`), `start`/`left` (x lo), `end`/`right`
(x hi), `front`, `back`, `each edge` (the four sides).
`drawn::port_faces` turns each into a flat box in the model's frame from
the solved pose.

**Two ports touch** (`drawn::touching`) when their faces, each grown by
one inch, overlap *and* the overlap runs more than a foot along some
axis. The foot keeps a wall's end grazing a floor's side (a corner) from
counting; a wall's top under a floor's edge runs the wall's length.

**A junction** is a pair of touching ports on two drawn things for
which the library has a detail: `Protos::connections_for` with the two
port kinds. Junctions are worked out each time the drawn model is read
(`DrawnDto.junctions`), never stored; only the connection made at one
is stored (the `conn.joins` hyperedge of ADR 0083). A junction names
the connection already joining those two ports.

**Specific beats generic.** A detail whose ends all take the root
`port` kind (nailing, clips) fits anything. When two things meet at
several port pairs (a floor's edge and its underside both on a wall's
top), the pairs a specific detail is made for name the junction and
the rest are dropped as the same meeting. Offered details list specific
ones first.

**Connect.** `POST /api/draft/projects/{id}/drawn/connect` {revision,
detail, a, a_port, b, b_port}: the server finds the junction again
(either order), refuses a detail that does not fit or a junction already
joined, matches the detail's roles to the two ports by kind and calls
`protos::connect` inside the drawn model. The Model panel lists
junctions ("Wall 1 top · Floor 1 edge, at ...") with a button per
detail.

## Consequences

* The detail is a node a person picks at a place in the model; its
  roles land on the right things because port kinds say which is which.
* The body box stands in for an L-shaped outline (a prism's box), so a
  re-entrant corner of a floor reads as an edge too. Faces of prisms
  come later.
* A wall under the middle of a floor meets only its underside, so it
  shows a generic junction until the library has a bearing detail.
* Phase 1d slices the model at a junction to draw the detail section.
