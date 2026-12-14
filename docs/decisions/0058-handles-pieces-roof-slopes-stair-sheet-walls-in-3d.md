# 0058 Every find has handles, outlines and roofs split into pieces, roof slopes come off the elevations, stairs get a sheet, and walls open up close in 3D

Status: Proposed 2026-12-14
Context: aj, reviewing ADR 0054 on the Anderson set:
"it does not give handles for the floor framing elements or window
elements. we need the handles for every element, not just wall elements.
the handles on the wall elements do not do anything, just show. for the
diaphragm handles, we need to be able to split them to cover popout in the
diaphragm. use that to calculate if we have re-entrant corners and such.
L-shape. roof framing need to let me divide roof and fix pitches. ...
completely missed roof framing changes in slope per roof. ... still no
stair framing. the page layout is not good. the drawing should take the
majority of the page ... shrink checklist to small panel on right hand
side. 3d window does not show the walls and their openings. right idea with
the transparency. should be able to zoom into a wall and see the lintel/hdrs
of the wall, even reinforcement if zoomed in."

## Decision

**A drag follows the window, not the picture.** The handles of ADR 0054
listened for mouse moves on the plan's SVG; WebView2 sends those to
whatever child is under the pointer and the drag never moved. A press on a
handle now runs a small script (`document::eval`) that listens on the
window, turns each move into the picture's own units with the SVG's
screen matrix (`getScreenCTM`), and sends it back until the button comes
up. The picture's size on screen no longer has to be measured.

**Every find has handles.** Click any find to select it. A line (wall,
opening, header, beam, footing, stringer) gets a circle at each end, which
slides along the line, and a square in the middle, which moves it. A box
(an outline, a joist or rafter bay, a pad) gets a circle on each side and a
square in the middle, per piece. Everything snaps: to the drawing's own
lines across the moving edge, to other finds' ends, faces, centerlines and
sides, and to the find's own other pieces (so pieces stay joined).

**An outline or a roof bay is pieces.** "Split left | right" and "Split top /
bottom" cut the selected piece in two; dragging pieces' sides makes an L, a
pop-out or a notch; "Remove this piece" drops one. The pieces are kept on
the review as `pieces` ("x0 y0 x1 y1; ...") with `moved` as the box round
them, so everything that only reads a box still works
(`suite_draft::scan::pieces`). A roof bay's pieces each take a pitch
(`pitches`), and the sheets draw each piece as its own bay (R1a, R1b) at its
pitch.

**The shape is checked.** From the pieces: re-entrant corners, where three
of the four cells round a point are inside, with how far the plan reaches
past the corner each way as a share of its size that way; both over 15% is
horizontal irregularity Type 2 of ASCE 7-16 and 7-22 Table 12.3-1, and the
note says what follows (12.3.3.4's 25% increase in SDC D to F, and a strut or
chord across the corner). Openings (stairs) over half the floor's area are
Type 3. The selected outline shows this as it is dragged; the proposal's
notes and the schedules sheet carry it.

**Roof slopes come off the elevations.** The elevation reader now also
keeps each sloped roof edge (4 ft or longer, 1.5:12 to 24:12, 6 ft or more
above the lowest floor; lines drawn twice merge) with its pitch and the
elevations of its ends, the building's width on the paper, and every
upright. `SetFacts.roofs` turns each edge into fractions across its face,
and, on a face at right angles, where walls rise to its eave (how far that
roof runs the other way). The proposal groups the slopes by pitch and
height; the main pitch seen with no such walls is the main roof; every
other group becomes its own roof piece (R3, R4 ...) placed across the plan
where the elevations draw it. On Anderson this gives the tower's own 6:12
gable (ridge at 137'-7") over its end of the house and the 6:12 upper part of
the main roof, beside the 10:12 main roof. Where nothing says how far a
roof runs it is drawn full length, and the why says to drag it.

**Stairs get a sheet.** STAIR FRAMING: each flight in plan at 1/2" with the
walls round it, its header, trimmers and footing, and a section with the
floors, risers and treads, the stringer, the header it hangs from and the
footing at its foot. A plan that shows less run than the risers need (a
landing, a turn) is drawn at 10" treads and says so.

**The screen is the drawing.** One slim line of counts and buttons, one
line of view chips with the notes folded into a drop-down, the drawing
filling the rest of the window's height, and a 300 px checklist on the
right that scrolls on its own. A selected row shows its why; the rest stay
one line. The "Read a drawing set" panel only shows before the first set;
after that "+ Add a set" is a chip.

**Walls in 3D are walls.** A wall's openings are cut right through it
(`Piece.cut`), with a thin pane in each opening. Heads and heights read
from the elevations size the openings. Checked headers and lintels are now
built as things inside their walls, over their openings: a header 11 1/4"
deep bearing 3" past each side, a lintel 16" deep bearing 8" past each side
in the ICF core, both no deeper than the room read over the head. A lintel
carries four #5 bars in the scene (view-only, starting sizes). A new
`Scene.open_px` keeps a node shut until its own thinnest side is that big on
screen: a wall opens at 36 px (its glass, in the nodes view, then shows the
header and the panes), a lintel at 48 px (its bars).

## Why

- Window-level listening is how every drag in a webview works; the
  screen matrix makes the maths the browser's job and removes the async
  measurement that could fail.
- Pieces keep one find per diaphragm (one thing when built) while letting a
  person draw any orthogonal shape, and the irregularity check needs only
  the cells.
- The roofs were in the set all along: aj could see the tower and the
  changes in slope on the elevations, and the reader threw the sloped lines
  away.
- A wall that vanished as soon as anything inside it was two pixels wide
  (the old rule) was the "no walls" aj saw.

## Not done

- Rebar beyond a lintel's four bars; studs, jacks and kings in wood walls.
- Roofs built as sloped things (the roof diaphragm is still flat).
- Scanned (image) elevations: their titles and level marks need text,
  which needs OCR.
- A loft floor the elevations mark but no plan shows (Anderson's 122'-0"
  finish floor) is not proposed; it needs its plan or an outline drawn.
