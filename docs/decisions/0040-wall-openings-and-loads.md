# 0040 Special structural wall: derived forces, openings, and the bar drawings

Status: Accepted 2026-12-10

Supersedes, in [0039](0039-special-structural-wall.md), the decision that
demands are typed and that openings, coupling beams and wall piers are out
of method `concrete.special_shearwall`. The section checks from 0039 stay.

Context: The first sheet asked for Pu, Mu and Vu at one section. The office
works the other way. The force is a strength-level shear at the top of the
wall, or the reaction of a wall line on a wood diaphragm, and the sheet
finds the shear and the moment. Seismic design sometimes adds the wall's
own weight. Openings are part of the same wall. Analysis is run at 2500 psi
so the strength is conservative; the drawings still require the code
minimum. Gravity axial and out-of-plane flexure are one later sheet, and
they are neglected here unless an axial force is entered.

Decision: the method is 2.0.0. A stored 1.0.0 sheet migrates by taking the
largest Vu as the top force and that row's Pu as the optional axial.

* The point load is already strength-level and is not divided. A blank
  height is the top of the wall.
* The diaphragm port is optional JSON. The input names the calc
  (`diaphragm_id`) and the wall line. Evaluation reads that calc's result,
  records a `calc.input` edge, and divides the stored ASD reaction by 0.6
  for wind or 0.7 for seismic. The step shows the division. A missing line
  is said, and no force is invented.
* Seismic self-weight is a toggle. The weight is the net concrete volume
  (gross wall minus openings) times the unit weight, default 150 pcf. Base
  shear is the top force plus Cs times that weight. The base moment includes
  Cs·W at the centroid of the net wall. The top force is the diaphragm or
  the point load only.
* Gravity axial is zero unless Pu is typed, or the diaphragm result carries
  one. The axial step says it is neglected. Overturning axial in the piers
  beside an opening is calculated, and it is not this gravity axial.
* f′c below 3000 psi does not fail the run. The outcome warns that the
  analysis used the entered strength and that the drawings and the
  specification shall require not less than 3000 psi (18.2.5). Capacity is
  computed at the entered value. The blank sheet uses 2500 psi so the flag
  is visible. f′c above 10000 psi still fails.
* Openings are rectangles: distance from the left end, sill, width, height.
  Intersecting openings are refused. The wall is sliced at every opening
  edge. A solid band keeps the cantilever shear and moment. A band with
  openings shares that shear to the piers in proportion to length. Each
  pier's end moment is its shear times half the band height. The rest of
  the overturning is an axial couple between the pier centroids. One pier
  alone keeps the whole moment. The lintel shear is that axial force, and
  its end moment is the lintel shear times half the opening width. Each
  pier and lintel reports V/(tw·length) and P/A ± Mc/I, and is checked with
  the same shear and flexure math as the wall. The chip is the worst. A
  segment with the proportions of a wall pier (18.10.8) or a coupling beam
  (18.10.7) is named. Diagonal coupling-beam reinforcement is not designed.
* The pods are Wall, Loading, Construction, in that order, one field per
  row. The five chips stay Shear, Flexure, Axial, Reinforcement, Boundary.
* Every result tab draws the elevation (load, openings, bar marks), the
  base section, a jamb section, and a schedule whose marks match the
  drawing. The sheet checks the bars that were entered. It does not search
  for a size. Detail results keeps the calculation steps under the drawings.

Consequences: a stored 1.0.0 run must be upgraded before it can be edited.
The golden for the blank sheet is re-recorded because f′c, the loads and
the ratios changed. Chapter 18 provisions, including 18.10.7 and 18.10.8,
stay marked until they are checked against a printed ACI 318-19.
