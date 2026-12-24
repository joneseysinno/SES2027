# 0179 A header's or column's reaction is a point load on the stem wall

Status: Proposed 2026-12-24 (the rule is aj's, 2026-12-24; aj reviews the rest
with the pull request)

Context: a strip footing was checked for its wall's heaviest foot only. The
ends of a garage door header, about 9,000 lb each on the Bailey set, reached no
sheet. A post's sheet left out the weight of the beams on it and any load an
engineer typed on their sheets, so the pad below did too.

aj: "make sure we don't double the load. column load would act as a point load
on top of the ftg stem wall and the distributed load over the opening would not
be there cause it went to the point load from beam/column."

Decision:

* **Each reaction is a point load, and the wall load over its opening is not
  on the footing.** Header ends, posts and beam ends on a wall come from the
  drawing as rows of "Point loads along the wall". What is left on the soil
  under an opening is the footing, the stem and the soil on it.
* **The soil left on each side holds the point load up.** The stem and footing
  act as one stiff beam (the grade beam check the sheet already had, ACI 318-19
  13.3.2.1). With `ra` left under the wall and `rb` under the opening, the
  lengths used are `a = P/(ra + √(ra·rb))` and `b = P/(rb + √(ra·rb))`: they
  add up to P and balance about it. `b` may be half the opening at most, because
  the other jamb needs the other half.
* **No foot of soil holds two loads.** Neighbours share the footing between them
  by weight, round a corner or a jog too, where the bars are lapped. A pier of
  4 ft or less between two openings is one load, spread under half of each.
* **Every place is checked with the wall load beside it**, and the worst is
  worked in the steps. The running foot keeps the mark's heaviest foot.
* **A beam's weight and the loads typed on its sheet go down with it**, to a
  post, a pad or a wall, by running its sheet's loads without the drawn rows
  (the drawing brings those itself). Sheets below run again when it changes.

A test adds up a wall with two openings and a beam landing over one: the line
load outside the openings with the point loads is what was put on, once.

Consequences: a wall footing can fail at a point load where it passed before.
Loads less than one foot of the wall beside them are left out, and so is a row
that another beats in every way.

Not covered: the short wall under a window sill (about 36 lb per foot), a stem
wall cut down at a door (enter the lower stem height), two marks of footing
that meet, and a girder truss's reaction, which its maker gives.
