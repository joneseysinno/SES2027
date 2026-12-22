# 0124 Pictures are laid out for the size they are shown at

Status: Proposed 2026-12-22

Context: aj (2026-12-22) asked for the graphics window in the pods to be
refined, read the plan ("Pod pictures: plan for the graphics window"), and
said to build it. Measured on the golden inputs, 652 pictures: in a 440 px
pod 372 had text under 9 px and 196 had a line through a label. The cause
was one choice: text was sized in the picture's own units, so it shrank with
the drawing. The screen and the report also each had their own copy of the
painter. aj's rule on the numbers: **values go on the drawing; a tag, when
one is needed, goes with the user's input row; there is no second table
under a picture.**

Decision:

* A `Sketch` still says **what is there**, in feet, inches or kips. A new
  crate, `ses-figure`, decides **how it looks at one size**:
  `layout(&sketch, &Page) -> Drawing`, marks in px, already styled. It has no
  screen code, so desktop, web and server share it.
* **Text has a size on the page** (12 px, ticks 11), as on a drawing sheet;
  only the thing drawn is scaled. The scale is found by trying: lay out, see
  what room the words took, give the rest to the thing.
* **Every label looks for a clear spot**: beside its own place first, never
  on another label, away from lines, not inside a shape it does not belong
  to, with a leader when it had to go far. Parallel dimensions stack 20 px
  apart, outside the thing and the words.
* **One style table** (`ses_figure::style`): cut material has the heaviest
  outline, dimensions the lightest; concrete and earth are hatched; each kind
  of load has one color on every sheet, and its letter is always in the text,
  so a black-and-white print still reads.
* **Two thin painters**: `ses_figure::svg` for print and
  `ses_calc_ui::SketchView` for the screen. Neither decides anything.
* **Paper uses standard scales** (1/4" = 1'-0") for a sketch that says it is
  a real thing (`Sketch::in_units`), and prints the scale. Charts and
  exaggerated shapes do not.
* **The window**: fits its pod's width; holds its scale while an input is
  edited, until the picture no longer fits or fills under 60% of the room;
  reads out V, M and deflection where the pointer is (`Sketch::probe`);
  lights the field of the item pointed at and the item of the field in hand;
  opens over the whole window with zoom and drag. The wheel over a picture in
  a pod still scrolls the page.
* `Item::Key` is gone. Free bodies carry their values in the item text, and
  the equilibrium sums as a note. Numbers a step works out many at a time
  (each bar's strain and force) are the step's own table (`Work::tables`).
* **A test marks up every picture** the way a drafter would
  (`ses_figure::check`, `ses-report/tests/pictures.rs`): every golden input,
  at a narrow pod, a pod and a printed page. Small text, labels on labels and
  cut-off labels must be zero. Labels with a line through them have a limit
  that only goes down.

Addendum 2026-12-22 (aj): "the pictures in each pod just need to show what
that pod is responsible for." The wood beam's load pod shows the beam, its
supports and its loads; the full picture (with reactions and dimensions) is
the free body the report prints. `Group::view` is the pod's picture and
`Group::report` the one printed in its place. `Sketch::without` leaves items
out, so the part and the whole are drawn by the same code. The retaining
wall, both columns, the concrete beam and the special wall follow the rule.

Consequences:

* Supersedes the key table and tags of ADR 0087; the rest of it stands.
* A picture no longer has to guess text sizes: `Note::size` and hand-kept
  gaps between words are ignored by the layout.
* The special wall's own seismic force (Cs·W) was drawn pointing down. It is
  a lateral force in the calculation and is now drawn as one. No number
  changed.
* Left for later: moving the wood beam's and special wall's hand-drawn
  bodies onto `FreeBody`, a chart kind with real axes, sections cut from the
  drawn model shown in a pod, and `Note::size` removed from the methods.
