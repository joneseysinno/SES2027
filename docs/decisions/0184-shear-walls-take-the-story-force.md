# 0184 Shear walls take the story force Fx

Status: Accepted 2026-12-24 (aj: "use story force Fx")

Context: the wood diaphragm sheet passed its own seismic reaction, worked
from Fpx (ASCE 7 12.10.1.1), to the shear walls on each line. Walls are
designed for the story force Fx (12.8.3). In a one-story house Fpx is the
least allowed, 0.2 SDS, and Fx is SDS / 6.5, so the walls got 1.3 times
their force.

Decision:

* A seismic row has a second coefficient, Fx/w, beside Cp. The seismic sheet
  prints it for each diaphragm (`seismic.cx`), so it can be linked like Cp.
* A wall line's `seismic_lb`, its ASD force into the walls and their unit
  shear come from Fx, through the same distribution, with accidental torsion
  worked from Fx. Wood and concrete shear walls read these.
* The diaphragm's shear, chords, drags, straps and openings stay on Fpx. The
  line keeps that force too (`seismic_fpx_lb`, `diaphragm_reaction_lb`).
* With Fx/w blank the walls are given Fpx, as before, and the sheet says so.
  A sheet saved earlier keeps its numbers until Fx/w is entered.
* A row with weight and Fx/w of zero, or less, is refused. More than Cp is
  allowed with a note, since Fpx is usually the larger.
* A seismic point load goes to both as typed.

Not covered: the force from the stories above, which a wall line does not
add. ρ stays with the wall sheet's 0.7E factor.

Consequences: `wood_diaphragm` 9.0.0. On Bailey the walls' seismic falls by
23% and no drag moves.

The Bailey west side also gets the dead load its roof trusses bring (219 plf
of roof and 108 of wall, for an estimated 120) and the wind sheet's roof
uplift (371 plf). Dead load covers nearly all the seismic pull; wind lifts as
much as it weighs, so the wind pull is V h / arm and the wall north of the
tub needs a hold-down at each end (aj: "add the holddowns if needed").
