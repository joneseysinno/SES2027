# 0178 Pictures, hand drawings and the architect's sheets

Status: Proposed 2026-12-24 (aj, 2026-12-23: "we want the pdf sheets or
pictures--sometimes we get hand drawn pictures--converted to our format for
the linking and graph capabilities ... we can also overlay final architecture
sheets to make sure we match with structural". Follows ADR 0051, 0064, 0158
and 0173.)

Context: the reader took CAD PDFs and straight scans. A phone photo leans, is
half in shadow and has no scale. A pen line wanders, so the scan tracer, which
follows rows of pixels, found nothing on a sketch.

## Decision

* **A picture becomes a page the reader already knows**
  (`ses_plan_read::photo`). The sheet's corners are found and pulled square,
  the light is evened, and the page is made the size at which 1/4" = 1'-0" is
  true. From there it is a scan like any other: same finds, same check screen,
  same build.
* **A person says the few things a picture cannot:** a box round the building,
  its overall width, which plan it is, which way is up, and whether it was
  drawn by hand. With no box, the door schedule was read as a house. For a set
  that has plans, an untyped width is that of its widest plan, and the notes
  say a difference in overall width cannot show then.
* **What was said lies on the kept page unseen** (the title and scale as
  invisible text; the box and a sketch's traced lines on layers `SCAN-FRAME`
  and `SCAN-SOLID` at no opacity), so the kept file reads the same every time.
* **A hand drawing has its own tracer** (`ses_plan_read::sketch`): lines are
  followed wherever they wander and drawn again straight, square and meeting.
  Where few lines have a partner a wall's thickness away, each is the middle
  of a 2x6 wall. Every group of walls in the box is kept.
* **A boxed picture with no readable walls is still a plan**, empty, with the
  picture behind it to draw over with the tools of ADR 0173.
* **The architect's sheets are laid over, never merged** (`scan::overlay`).
  Plans line up by their walls, not their corners, so one moved wing is a
  difference and not the reason all else looks wrong. Storeys pair by title;
  a framing plan is laid over the floor whose walls it shows; with no
  foundation plan of theirs, their lowest floor's outside walls are laid over
  the foundation. Nothing is saved and nothing in the set changes.
* **A picture is compared loosely:** walls within 3 in agree, openings are
  left out, and extra lines are counted, not listed as mismatches.

## Measured on a real set

One house, its architect's main floor over its roof framing plan. PDF: 97
walls and openings agree, 0 differ; all 24 outside walls land on the
foundation. The hand drawing and the angled photo were made by a program, not
by a person, so real ones still have to be tried.

## Not included

Reading handwriting or typed words on a picture (dimensions, room names,
marks); walls at an angle on a sketch; windows told from doors on a sketch (a
gap is an opening to name); several plans in one picture (box each in turn).
