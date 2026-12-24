# 0149 Ground motion can be typed, and the seismic sheet gives each diaphragm its force

Status: Proposed 2026-12-23

Context: the Bailey house (Sanpete County, Utah) was run through the seismic
sheet. Its plans print SS 0.80, S1 0.26 and SDS 0.667, and there was no way to
type them: seismic values came only from the USGS service, always from its
ASCE 7-22 address, also for a project on IBC 2021. The sheet stopped at the
level forces, though ADR 0076 had left diaphragm forces (12.10.1.1) to do, and
its ASD base shear left out the redundancy factor.

Decision:

* **One reader.** `DesignCriteria::motion` answers the ground motion in the
  adopted edition, with its site coefficients, source and notes. Nothing else
  reads the `seismic` field.
* **Typed values** (`TypedMotion`) sit in the snapshot and are worked each
  time, so a new site class moves SDS. ASCE 7-16 works SDS and SD1 from SS and
  S1 (Fa and Fv on a straight line between columns; Fa at least 1.2 for an
  unknown soil). ASCE 7-22 has no such tables: the sheet says that SDS and SD1
  have to come from the Hazard Tool.
* **The lookup asks for the adopted edition.** A 7-16 answer keeps only SS, S1
  and TL. A frozen answer for another edition, site class or risk category
  says so.
* **Category** (11.6) is worked for typed values from the two tables, with E
  and F at S1 of 0.75 g.
* **11.4.8, exception 2** for 7-16 Site Class D with S1 of 0.2 g or more.
* **Diaphragm forces.** Each story-table level is a diaphragm. Levels at one
  height share its force by weight; each gets Fpx between 0.2 and 0.4 SDS Ie wpx,
  and Cp = Fpx/wpx for the diaphragm sheet (`seismic.fpx`, `seismic.cpx`).
* **ρ is in the ASD base shear** (0.7 ρ V). The level forces stay without it.
* **Every step has a picture**, so the sheet is off the `levels.rs` list.
* The sheet has its own major version, 7, so other criteria sheets stay at 6.

Consequences: stored seismic building results need a reviewed upgrade. V, Cs and
Fx do not move on ASCE 7-22. TL is taken as 8 s when not typed, and the sheet
says so. Not done: the 1.5 cap on SS (12.8.1.3), 12.10.3, irregularities, drift.
