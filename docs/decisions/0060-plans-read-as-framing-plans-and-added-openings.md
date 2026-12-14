# 0060 A plan reads as the framing plan of what its walls carry, members are drawn one by one, and openings can be added

Status: Proposed 2026-12-14
Context: aj, after ADR 0058: "we need to be able to add opening also. we
want these to match structural drawings, so we show what supports what. so
the main floor plan would be the same as the second floor framing
structurally. 2nd floor plan would be the roof framing structurally. add the
joist framing or truss framing also."

## Decision

**A plan is the framing plan above it.** On a structural set, the second
floor framing plan shows the main floor's walls (what bears) with the
second floor's joists or trusses and the headers in those walls (what is
borne). So on the review screen each architectural plan now also draws the
proposed framing its walls carry: `frame::carried_by` gives the storey
whose walls hold a proposal (`walls:<storey>` its headers, `floor:<next>`
the floor framing above it, `roof` the top storey). The main floor plan's
chip reads "= SECOND FLOOR framing", the top plan's "= roof framing".
Proposals stay in the set's frame on the layout view; the plan draws them
moved back by its own offset and moves dragged ones forward again, so a
joist bay dragged on the main floor plan is the same find as on "All
proposed structure". Footings stay on the foundation sheet and the
all-structure view.

**Every member is drawn.** A joist, truss or rafter bay is drawn as its
members, single line, at their spacing (`frame::member_lines`, at most 400 a
bay), on the review picture and on the framing sheets, with the bay's
outline and its arrow and words kept on the sheets.

**Openings can be added.** Select a wall: "Add window" or "Add door" puts a
3 ft opening at its middle; select an outline: "Add floor opening" puts a
4 x 4 ft hole at the selected piece's middle. Either then drags into place
with its handles. `POST /scans/{id}/finds?version=N` (`AddFind`: view, kind,
host, shape) makes a find with key W3.O4 (after its wall's openings) or OP1,
"Added by hand", prop `added`, checked, linked like a read one; proposing
again gives a wall opening its header or lintel.

## Why

- A structural plan is read for load path: what supports what. Putting the
  framing over the walls that hold it is the drawing engineers already read.
- Single-line members at spacing is how framing plans draw joists and
  trusses; the bay box alone hid how many there are and which way they run.
- The reader will miss openings; a person needs to add them, not only fix
  the ones found.
