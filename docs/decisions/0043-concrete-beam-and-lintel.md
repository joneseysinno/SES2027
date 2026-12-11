# 0043 A concrete lintel is the beam check with opening loads

Status: Accepted 2026-12-10

Context: A lintel over a door or window in a masonry or ICF wall was
pointed at the multi-material `beam` design aid. That aid offers a trial
section. It does not check flexure, shear, minimum steel, tensile strain,
or deflection. A lintel that is part of a special structural wall is
already a strut-and-tie coupling beam on `concrete.special_shearwall`
(0042). A lintel that is not in the lateral system is not that coupling
beam.

Decision: method `concrete.beam` 1.0.0, with the section math in
`ses_concrete::beam`.

* One rectangular, singly reinforced, simply supported check to ACI
  318-19: Whitney flexure with φ from εt and εty = fy/Es, As,min, shear at
  d from the inside face of the bearing, Vc from Table 22.5.5.1 (a) when
  stirrups meet Av,min and (c) with λs when they do not, Vs, spacing, and
  immediate plus long-term deflection with the Bischoff Ie.
* A lintel is the same check. The span fed from the thing is already
  center to center. Bearing, wall height, wall weight, and the arching
  conditions stay typed. Arching, when it applies, carries the triangular
  wall load and drops superimposed floor and roof loads. Self-weight is
  b·h/144 × 150 plf unless a weight is typed.
* Clear span over h of 4 or less is reported as a deep beam. φMn is shown
  and is not the design strength. The sheet points at ACI 9.9.
* The masonry wall's `$lintel` role points at `concrete.beam`. Wood
  headers stay on `beam`. `phi_vc_one_way` is unchanged; foundations still
  call it.

Chapter 9 provisions added for this sheet are flagged `?` until they are
checked against a printed ACI 318-19.
