# 0172 A person adds, splits and corrects what was read

Status: Proposed 2026-12-24 (aj, 2026-12-23: "i want to be able to add a beam
and or posts, walls--any member or assembly. we need to be able to split walls
in the same wall line also as plate heights could change", and "diaphragms--
floors and roof--will need to be split to match elevations also". Follows ADR
0060, 0066, 0081 and 0158.)

Context: the reader learned the engineer's marks (ADR 0158), and since ADR 0164
a mark decides which check and size a beam gets. The check screen could accept
or discard those finds, but could not add one that was missed or put a misread
mark right. One wall had one plate height and one storey one floor height.

## Decision

* **Every member and assembly has a tool** (`suite_draft::scan::add`): 17 of
  them, drawn on the plan by a drag or a click that snaps to the drawing. What
  a tool makes is plain tested geometry; the screen only draws it. With no
  proposed layout, framing goes on the plan itself. The earlier refusal
  ("propose the structure first") is gone.
* **A split makes two finds, not one find with pieces** (`scan::split`). Each
  has its own plate height, elevation, roles and check. They remember the one
  they came from (`split`), so a joint dragged moves both and Join back undoes
  it. Openings go with the side they are on; a cut through one is refused.
* **A split wall is one wall to the lateral side.** Its pieces take one line,
  and the least length for a shear wall is judged on the whole.
* **A floor or roof piece is its own diaphragm at its own elevation**, with
  `piece_of` naming the main one. The main floor is the first outline, or, when
  some pieces were given an elevation, the largest of the rest. Walls, posts
  and hold-downs stand on the piece under them; framing sits on the plates
  under it; walls brace the piece over them.
* **What crosses a step is named, not guessed at.** A bay over plates at two
  heights, or a wall on two floor heights, is built and the build says to split
  it.
* **Shear lines are given per storey**, before anything is braced. Walls with
  no roof drawn over them keep their line and are named.
* **A typed word wins over the read one** (`mark`, `size`, `product`), for the
  build, the sheets and the member checks alike (`scan::settle`). A corrected
  mark brings the size its schedule gives that mark.
* **The original sheet lies faint behind the finds**, drawn from the PDF kept
  with the project by `hayro`, a renderer in Rust (MIT or Apache 2.0). A view
  joined from several sheets offers each of them.
* **A second click picks what lies under**, so a floor under its trusses can be
  reached.

## Checked on a real set

An 11 sheet house, through the screen. Its framing plan notes a step in plate
height at the kitchen wall: split there, one piece tops out at 9 ft, the other
at 14 ft, and the trusses over the tall walls rise with them. Its garage slab,
split off and typed 6 in lower, takes its walls and trusses down 6 in and
nothing else.

## What an engineer should know

* A step in a shear wall's plate breaks its top plate and its panels. SES keeps
  the pieces on one line. It does not detail the drag strap across the step, or
  check each piece's height to width ratio by itself.
* A split floor is two diaphragms. Passing force across the step is not checked.

## Not yet

* Proposing splits from the "step in plate height" notes on the plan.
* The original sheet of a set whose PDF was not kept.
* Angled walls: tools draw along x or y.
