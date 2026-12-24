# 0158 An engineer's sheets are used as drawn, and analysis sizes their marks

Status: Proposed 2026-12-24 (aj, 2026-12-23: draw the structural set from the
drawing, with members linked to analysis so the drawings follow it; "we have
started the work on it, but it needs to be perfected". Follows ADR 0052, 0066,
0068 and 0143).

Context: ADR 0052 was written for an architect's set with no structure on it.
Given a set that has a foundation plan and a framing plan, SES read only the
walls, then proposed its own headers, ridge and rafters over the engineer's.

## Decision

* **Structural sheets are read** (`ses_plan_read::structural`): footings and
  pads with their marks, hold-downs, posts and their size, beams and headers
  with their marks, single girder and drag trusses, bays of joists and
  trusses, and the schedules that say what the marks are. A schedule's size
  wins over the drawn one; the drawn one is kept beside it and said.
* **What is read is not proposed.** Footings, headers, ridge, rafters and
  floor joists are proposed only where the set shows none. An opening in a
  bearing wall that the framing plan marks no header over is named in the
  notes, not given one.
* **A framing plan joins the floor plan whose walls it shows**, not the one its
  title counts to. A one storey house's roof framing sits on the main floor.
* **Plans line up by wall faces** when thickness does not match (a stud wall
  on a stem wall), counting the storey below where it is drawn as an outline.
* **Outdoors is found by filling round the plan**, so the walls of a court are
  exterior. A stud wall over a stem wall bears.
* **A mark is one size.** The generated schedule has a row a mark. Its size and
  whether it works are read from the sheets that check the mark's beams
  (`check.of`), through `ses_ports::MemberChecks`, each time the sheets are
  drawn. Nothing is copied into the drawing.
* **One sheet a mark.** "Start beam checks" makes a sheet for each mark without
  one, checking every beam of it over the longest span the drawing gives. The
  span is a live reading, so moving a post makes the sheet stale.
* **No loads, no size.** A sheet nobody has put a load on would pass on its own
  weight. The schedule says it has no loads and leaves the mark unsized.

## What an engineer should know

* With a header and a free beam under one mark, the span is taken as a clear
  opening. For the free beam that is a little long, never short.
* A floor over a foundation with drawn footings, no floor framing and drawn
  framing above is taken as a slab on grade, and the notes say so.
* Attic trusses over half or more of a loft are taken as its floor.

## Not yet

* Loads are typed on each sheet. Tributary widths from the truss bays, and
  the reactions they pass to beams, posts and pads, are the next step.
* Footing and hold-down schedules show a linked check but start none.
* Elevations dimensioned from floor to plate give no levels yet, so wall
  heights are typical ones; plate steps are not drawn.
* Trusses are flat bays, not profiles; hips and valleys are not solved.
* Detail sheets, general notes and callouts are not generated.
