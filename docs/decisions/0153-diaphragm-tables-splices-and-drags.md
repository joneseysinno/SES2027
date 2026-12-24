# 0153 Diaphragm tables retyped; splices and drags are designed

Status: Accepted 2026-12-23 (aj asked for a complete diaphragm, chord and
drag sheet that sizes from the forces)

Context: `wood_diaphragm` 6.1 found the chord and drag forces and stopped.
Its nail table had been typed from design examples. Checking it for the
Bailey roof showed several rows did not match the published table.

## Decision

* **Table 4.2A (blocked) and 4.2C (unblocked) are retyped** from AWC's
  published SDPWS 2015 chapter 4. SDPWS 2021 keeps the 2015 wind column as
  its single nominal value. Every sheathing row for 8d and 10d nails, over
  2.8, lands on APA Form L350's ASD values, and a test holds that.
  * The rows for 8d nails on 2x framing were those for 3x framing, 11 to 12%
    high. 19/32 in. with 10d on 2x framing was about 1% high.
  * Structural I has its own rows.
  * The high-load rows matched nothing printed. They are gone: the engineer
    types vn and Ga from Table 4.2B.
  * The rows stay marked to verify until someone reads the printed 2021 book.
* **Chord force beside an opening** was `v b a/2`, which is lb-ft. It is now
  `M/W + V (a/2) / net depth`: each strip bends with no moment at
  mid-opening.
* **The sheet designs the joints**: nails or a strap at a plate splice, clips
  from the drag to the wall, and the sheathing nails into the drag. A blank
  count is sized; a typed one is checked.
* **A wall line may be shorter than the depth** (`depth_ft`), for L-shaped
  plans.
* **ASCE 7 12.3.3.4** (25% on collectors of an irregular building, SDC D to
  F) is a toggle. It is not added to Ω0.
* **Load factors come from the project's ASCE 7 edition.**
* **Chord and drag members print the combination that governs with its own
  load duration.** They paired the largest force with the shortest duration,
  so a smaller force under permanent earth load could govern unseen.
* **The three results follow ADR 0148**: every check with its capacity, every
  combination, line and drag tabled, and a second solution (bays by direct
  stiffness, a rigid plate on springs, the drag in slices).
* **The nailing schedule is the sheet's choice** (ADR 0131): the input page
  lists every schedule the tables have for the panel.

The major version is 7. Stored diaphragms need a reviewed upgrade, because
8d on 2x framing now carries less.

## Left

* The struts across the ends of an opening are not designed.
* Nail bending strength in `shear_transfer::fyb` is one band low against NDS
  Table 12N (conservative). `diaphragm::joints::fyb` has the right bands;
  the connections sheet should take them.
