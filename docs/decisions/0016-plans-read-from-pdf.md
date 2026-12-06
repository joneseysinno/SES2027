# 0016 Plans are read from the PDF's lines, and proposed to the parts

Status: Accepted 2026-12-06
Context: aj wants the PDF reader to "scan the picture and change wall lines
into our wall". The plan sets the office receives are mostly exported from
CAD: the PDF keeps every line, the line weights and the CAD layers (as
optional content groups named A-WALL, A-DOOR, A-GLAZ, A-FLOR-STAR, or
`wall`, `door`, `stairs`, or an xref's `flrpln 3 bsmt|wall`). Reading that
geometry is exact; reading pixels would only estimate it.

Decision: `ses-plan-read` reads vector PDFs (pure Rust, `lopdf`, so it also
builds for the web). A page becomes strokes by layer and weight plus text
(ToUnicode decoded). A plan view is a cluster of wall lines with a
"... PLAN" title over its "SCALE: 1/4" = 1'-0"" line. Walls are pairs of
parallel wall lines 2 1/2 to 14 in apart, joined along their centerline
across doors and windows (door or glazing drawn in the gap) and the breaks
where a crossing wall meets one face, then run to the centerlines they
meet. A wall that sees nothing on one side is exterior. The drawn thickness
names the stud (5 in and up: 2x6). Stairs are runs of four or more treads.
Coordinates are ft from the south-west corner of the plan's main outline
(the face carrying the most wall on each side, so a fireplace bump-out or an
areaway is left out).

What is read is a **proposal**. `Structure::propose_from_plan` matches a
plan to a floor (by title, or the user's pick), checks the plan's size
against the floor's, and offers the interior walls as the floor framing's
walls above and the stair as its stair opening, snapped to beam lines within
6 in. `accept_plan` writes them into the floor's system with evidence (sheet
and view). The framing then doubles joists under walls running with them,
skips walls on beam lines, and flags walls crossing the joists.

Consequences: on Rickert all eight plan views read at the right size (38 x
28 for the floors, 37'-7 1/2" x 27'-7 1/2" for the foundation), with 2x6
exterior and 2x4 interior walls as the general notes say. Not yet: scanned
(raster) sets, which need line detection first; walls as their own part
nodes with a construction (wall templates) instead of lines on a floor;
storing the sheet and the read as graph nodes with `read_from` links; doors
and windows as headers in wall framing; reading beams, dimensions and
callouts from framing sheets.
