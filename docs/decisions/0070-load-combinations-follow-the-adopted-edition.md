# 0070 Load combinations come from the code library in the project's ASCE 7 edition; every calculator ships its audit textbook

Status: Proposed 2026-12-15

Context: aj (2026-12-15): "build the general audit sheets for each
calculator. whenever we build a calculator, they should include these audit
sheets. if we find that calculator is not following stated code, we need to
fix that calculator to follow code."

Writing the wood beam's book (ADR 0069) showed the beam citing ASCE 7-22
2.4.1 while using the ASCE 7-16 snow factors (1.0S, 0.75S). Since the code
library finding F1 was fixed (2026-12-05), the criteria compute snow in the
adopted edition: strength-level under ASCE 7-22. So every calculator with
typed-in combinations overstated snow under IBC 2024, by up to 1/0.7 in ASD
and 1.6 in strength design. A sweep found typed combinations in the wood
beam, wood column and wall stud (ASD), the concrete beam (1.2D + 1.6L with
the larger roof load at 1.6), the concrete column (ACI Table 5.3.1, which
repeats ASCE 7-16), the special wall's point loads, the retaining wall
(ACI 5.3.1 rows with 1.6S / 0.5S / 0.2S), and the member design aids and
footing (1.2D + 1.6L only, snow and roof live left out or added at 1.6).

Decision:

* `ses_codes::combos` reads ASCE 7 Chapter 2 (2.3.1 + 2.3.6, or 2.4.1 +
  2.4.5) of an edition from the code library: `combos`, `governing` (the
  row with the largest factored sum, gravity rows first), and
  `snow_factors` for calculators that build ACI-shaped rows (retaining
  wall, special wall). No calculator types a load factor in any more.
  Lateral earth H is carried at 1.6 (strength) and 1.0 (ASD) where it adds.
* Every calculator that combines loads has an `asce7` input (edition key;
  empty or absent means `asce-7-22`, IBC 2024). It is not an engineer's
  choice: a calculator with the criteria port linked takes
  `ses_criteria::bound_asce7` (the adopted edition of the project's design
  criteria), so a change of adoption marks its runs stale through the
  existing `calc.input` edge. Live previews use `use_project_asce7`.
* Wood ASD rows each carry the NDS load duration factor of their shortest
  load, read from NDS 2024 Table 2.3.2 (`ses_wood::combos`).
* ACI 318-19 5.3.1 repeats the ASCE 7-16 rows. IBC 1605.1 sends strength
  design to ASCE 7 Chapter 2, so the ASCE 7 rows of the adopted edition
  govern; concrete sheets cite ASCE 7 2.3.1 / 2.3.6 beside ACI 5.3.1.
* Versions (numbers changed): wood.beam 3.0.0, wood.column 3.0.0,
  wall_stud 2.0.0, concrete.beam 2.0.0, concrete.column 2.0.0,
  concrete.special_shearwall 7.0.0, retaining_wall 10.0.0, beam / column /
  foundation 2. Goldens re-recorded. Inputs only gain `asce7`, with a
  default, so no migration is needed. The concrete beam now also tries
  1.4D, and the design aids try every row instead of 1.2D + 1.6L only.
* Every registered calculator must have an audit textbook
  (`crates/ses-book/books/<method>.book`). `ses-calcs/src/books.rs` fails
  for a method with none, and for a book whose method is not registered.
  Every method has its book, so there is no exception list.
* The criteria sheets cite ASCE 7 26.2 (mean roof height) and 28.1
  (envelope scope), which were missing from the library and printed with no
  cite; both are added to the 7-16 and 7-22 files, marked `?`.

Consequences:

* Under IBC 2024 a typed snow load must be the ASCE 7-22 (strength-level)
  value; the sheets multiply it by 0.7 (ASD) or 1.0 (strength). A snow load
  typed from an ASCE 7-16 report would be under-counted by 30%: projects
  under IBC 2021 must keep their criteria on IBC 2021.
* ASCE 7-22 2.4.5 row 9's snow factor is still marked `?` in the library
  (0.1?); it is used as recorded and shows as unverified.
* The wood lateral sheets (0.6W, 0.7E) are the same in both editions and
  were not changed.
