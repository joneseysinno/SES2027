# 0044 A wood header is the NDS beam check, one combination at a time

Status: Proposed 2026-12-12

Context: A wood header, ridge, or beam pointed at the multi-material
`beam` design aid. That aid picks one combination by comparing moments,
uses fixed CD, CF and CL = 1, and does not check bearing or deflection
limits. aj asked for a wood beam / header worksheet.

Decision: method `wood.beam` 1.0.0, engineering in `ses_wood::beam`.

* One simple span, ASD. Member: plies of 2x (DF-L, Hem-Fir, SPF; Select
  Structural, No.1, No.2), glulam (24F-V4, 24F-V8, 24F-1.8E), or SCL
  (generic LVL, PSL, LSL grades, flagged until checked against a report).
* Loads by case (D, L, S, Lr): floor and roof strips (psf × width), a
  wall above, partial line loads and point loads. Each ASD combination of
  ASCE 7 2.4.1 with gravity loads is checked with the CD of its shortest
  load, so CL (which depends on Fb*) is also per combination. The dead-only
  check at 0.9 is always run.
* Factors come from the code library (NDS 2024): CD, CF and wet CM for
  sawn (Table 4A), glulam CM (Table 5A), Ci (4.3.8), Cr (4.3.9; 8.3.7 for
  SCL), Kcr (3.5.2). CL (3.3.3, single span le "any load"), glulam CV
  (Eq. 5.3-1) and the SCL depth factor are computed. Glulam and SCL use the
  lesser of CL and CV. Ct = 1. Cr is off unless asked, and needs 3 plies.
* Shear leaves out loads within d of the support face (3.4.3.1). Bearing
  uses the smaller of the beam's and the support's Fc′⊥ with Cb = 1 at the
  end, and reports jack studs. Deflection superposes each case: transient
  is the largest of L, S, Lr and the 0.75 combinations; total uses D, 0.5D
  (IBC 1604.3 note d) or Kcr·D.
* Wet SCL is refused (no maker publishes wet values).
* A sizing table runs the same check over common 2x, LVL, PSL and glulam
  sections; "Use" puts a row back on the sheet.
* Building types: the wood wall `$header`, the rafter roof `$ridge`, the
  porch `$beam` and `beam/engineered` point at `wood.beam`. Rafters and
  the CFS header stay on `beam`.
* Links: floor dead/live, roof snow and roof live link by themselves;
  roof dead is manual (it usually differs from the floor's).

Not in this step: continuous spans and cantilevers, LRFD, wind uplift,
live load reduction, notches, 4x and timber sizes, Southern Pine
(Table 4B), connections of point loads to plies.
