# 0164 Loads come from the framing drawn, and go down to the pads

Status: Proposed 2026-12-24 (aj, 2026-12-23, answering "go" to: work out each
beam's load from the truss bays it carries, then pass the reactions down to
posts, pads and footings. Follows ADR 0158, whose "Not yet" began with this).

Context: a beam mark's sheet read its span from the drawing, but its loads were
typed. A set was therefore unsized until somebody worked out every tributary
width by hand, and moving a beam changed its span and not its load.

## Decision

* **A takedown is read off the built things** (`suite_draft::scan::takedown`).
  A bay of trusses, rafters or joists bears on each bearing wall, beam and
  girder it crosses. Each carries half way to the next, and the overhang past
  the last. A header adds the wall over it. A wall adds the storey above. The
  loft floor in attic trusses is shared by the lever to the two walls.
* **The sheet reads it, like a span.** `carried.beam/loads`,
  `carried.beam/span_ft`, `carried.post/areas` and `carried.wall/areas` are
  readings a `ThingReader` supplies. Everything a reading was worked out from
  is recorded, so moving a wall makes the sheet of the beam beside it stale.
* **Drawn rows are the drawing's, typed rows are the engineer's.** A row with
  `drawn` is replaced on each run. Rows added by hand stay in their places.
* **The drawing gives feet, the criteria give psf.** A drawn row points at a
  Building criteria surface. A surface with no dead load leaves the mark
  unsized, and the schedule says which one.
* **One sheet a mark, for its worst place.** Where one member is worst for
  wL, wL² and wL³ it speaks for all. Otherwise the longest carries the widest
  strips found: more than any one of them, never less.
* **Posts and footings have sheets too.** A post takes its share of each beam
  end on it. Its load goes on to the pad under it over a `force` flow, made
  when the set is built. A strip footing takes the wall over it, per foot.
* **Until an engineer keeps a section, a beam's is the lightest that works.**
* **An ordinary roof's live load counts once.** `surface_amounts` gave it as
  both L and Lr, so combinations with 0.75L + 0.75(Lr or S) had it twice. This
  changes every sheet that takes a roof from the Building criteria, not only
  these: they come out slightly lighter when next run.

## What an engineer should know

* These are gravity areas: dead, live, roof live and balanced snow. Drifting,
  sliding and unbalanced snow, wind uplift and truss maker reactions are added
  by hand. The schedule sheet and the button's answer both say so.
* A truss that crosses three supports is taken as bearing on each. If it
  clear-spans, the outer two carry more. The button's answer names each one.
* Girder and drag trusses that end on a beam are named, not loaded.
* Beams are simple spans from post to post.

## Checked against the hand calculation

The example house's beams were worked by hand before (`ses-calcs`,
`bailey_beams`). Roof widths, ft:

| Mark | By hand | From the drawing |
|---|---|---|
| Garage door | 14.6 | 14.58 |
| Great room rear | 18.9 | 18.90 |
| Rear porch beam | 7.65 | 7.74 |
| Side porch beam | 5.1 to 5.3 | 5.0 to 5.11 |

The loft floor differs. By hand it was 6.5 ft on each side; the drawing has it
nearer one wall, giving 7.4 ft on the garage door and 12.5 ft on the other.

## Not yet

* Point loads: girder reactions, and a post standing on a beam.
* Hold-downs from the shear wall sheets (ADR 0162) on the generated schedule.
* Drift from the criteria's roof blocks onto the beams under it.
* Steel, built-up and engineered posts: only solid sawn ones get a sheet, and
  the button says which did not.
