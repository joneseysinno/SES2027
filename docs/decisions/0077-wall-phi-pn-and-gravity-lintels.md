# 0077 Special wall: φMn at φPn = Pu, lintels for gravity only, one value per line

Status: Accepted 2026-12-15

Context: aj (2026-12-15), after the audit of the office "Tower top wall"
spreadsheet and the φMn explanation: "let's fix 1 and from previous, also
have ability to turn off coupling beam from lateral system ... the
equations in the results don't line up".

Decision (method `concrete.special_shearwall` 9.0.0):

* φMn is read where φ(εt)·Pn(c) = Pu, the design (φ-reduced) interaction
  diagram, as the concrete column sheet does. Before, c was found at
  Pn = Pu and φ applied afterwards. The 18.10.6.2 displacement check keeps
  its own c at nominal Pn = Pu (`DirectionStrength::c_nominal`), since the
  code words it that way.
* New input `lintel_role`: `coupling` (default, as before) or `gravity`.
  Gravity lintels are not in the lateral system: nothing carries a
  push-pull couple, so each pier with the wall above it is a cantilever and
  takes its length share of the whole moment at the foot of its band
  (`ses_concrete::wall::opening_forces_with(.., coupled: false)`). Lintels
  get no lateral shear; their strut-and-tie model runs without the 23.11
  seismic factors and 18.10.7.2 is not checked. ACI 18.14 added to the
  library (`?`).
* Result typesetting: a substitution like "f′c = 2500 psi, fy = 60000 psi"
  is split into one aligned line per value (`ses_report::math::
  split_assignments`), on screen and in print.

Consequences: stored walls keep coupling beams (serde default); numbers
change slightly where Pu is large (φ < 0.9 at the point), hence the major
version. Pier moments in gravity mode include the moment of the forces
above the band, which the office spreadsheet left out (V × opening height
only).
