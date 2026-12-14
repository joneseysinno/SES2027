# 0052 An architectural set becomes a proposed structure and structural sheets

Status: Proposed 2026-12-14
Context: aj, with the Anderson set (a 9-page AutoCAD export: two floor
plans, four elevations, two sections, renders): "it is not necessarily plan
drawings. Most of the time they will look like this. We need to be able to
read this and create the structural drawings from the primitive set."

An architect's design set has no foundation plan, framing plans or
headers. It has walls and openings on the floor plans, and the heights on
the elevations and sections ("FINISH FLOOR / ELEV. 111'-0\"", "T.O. ICF",
"B.O. BEAM"), the roof pitch triangles, a few framing notes ("12\" tji at
24\" o.c.", "19.2\" o.c.") and, often, a reviewer's typed markups ("18\"
floor truss", "42ft glb ridge beam 30\" deep"). ADR 0051 read only the plans,
and only on layers named the usual way (A-WALL); Anderson draws its walls on
`A-FLOR-WALL-CMU`, so nothing was found.

## Decision

**Read the whole set, not only the plans** (`ses-plan-read`):

- Wall layers: the usual names, any layer with WALL as a word or an ending
  (not hatching, future, text or dimensions), and where no layer is named
  for walls, the layers whose lines run in pairs a wall's thickness apart.
- `facts`: level marks (a name just above an "ELEV." value), pitch
  triangles (a "12" with a rise beside it; a section's count twice), and
  framing notes from the drawing's text and the PDF's free-text
  annotations, each placed at an elevation where its sheet has level marks
  (a note up in the roof is about the roof).
- `line_up`: plans of one building are drawn apart on their sheets; each is
  shifted onto the lowest plan by the shift that lays the most wall length
  on a wall of the same thickness. The offset is stored on the view.

**Propose the structure as finds** (`suite_draft::scan::frame`). From the
plans as checked (rejected walls left out, changed kinds used) and the
facts:

1. Bearing walls: exterior, 7" and thicker (concrete, ICF), or carrying 4 ft
   or more of wall above. Under 3 1/2" is a rail, not bearing.
2. Footings under the lowest storey's bearing walls (24" x 12" under
   concrete, 20" x 10" under studs, starting sizes) unless the set has a
   foundation plan; pads under posts with nothing below.
3. Each floor above: joists run the way that makes the longest span
   between bearing walls below shortest. Bays are strips with the same
   supports; floor past the last support is flagged for a cantilever or a
   beam. Depth and spacing from the floor notes, else typical for the span.
4. Headers over every opening in a bearing wall (a lintel in concrete/ICF).
5. Roof: ridge along the long side of the top storey's bearing walls; a
   ridge beam where a section marks B.O. BEAM or a note says ridge beam
   (its depth and glulam read from the note); rafters both sides at the main
   pitch, from the roof note.

The proposal is kept as one more view of the set, "STRUCTURAL LAYOUT
(PROPOSED)", whose finds are checked, re-kinded or rejected like any other
(`POST .../scans/{id}/frame`). Proposing again keeps each key's node, its
status, and a checked kind.

**Heights are read, not assumed.** Building stacks storeys at the finish
floors (gap = next floor - floor depth - this floor), walls stand to the
next floor or to the top-of-wall mark, and upper plans sit at their offset.
`*.assumed` is set only where nothing was read. Checked footings and pads
are built under the lowest floor.

**Sheets from the graph** (`suite_draft::scan::sheets`, `GET
.../scans/{id}/sheets`): S-1 foundation plan, a framing plan per floor above,
roof framing, and schedules and notes (headers and lintels, footings, every
level read, every note quoted with its sheet). Drawn with the drafting
sheets' page and SVG writer. Unchecked members carry a `?` and the sheets say
"PRELIMINARY" until everything is checked; sizes stay "by engineer".

## Consequences

- Anderson: both floors read (53 x 32 ft, 12" ICF), lined up (second floor
  -4'-6"), floors 100'-0" and 111'-0", top of ICF 116'-0", 10:12; 9
  footings, 2 pads, second floor trusses north-south (31 ft, the markup's
  18" floor truss at the section's 19.2" o.c.), 23 headers/lintels, a 30"
  glulam ridge beam (markup) on B.O. BEAM 127'-11", 12" TJI rafters at 24".
- Elevation-only levels (a "FINISH FLOOR 122'-0\"" with no plan) are listed
  but not used: floors go to plans, lowest first.
- Framing members other than footings are drawn, not yet built as things
  placed on their walls (next step), and not yet linked to the wood beam or
  concrete lintel sheets (ADR 0044, 0043, 0049).
- Rules are plain and quoted in each find's why, so a wrong one is easy to
  see and to change; an ML detector can vote later without changing them.
