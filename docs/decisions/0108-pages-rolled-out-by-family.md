# 0108 Pages rolled out by family (stage F)

Status: Proposed 2026-12-17. This is stage F of the plan "Analysis pages as bigraphs" (ADR 0100).

Context: Stages A to E proved the pattern on the wood beam. A page is a place graph of pods, values and compute nodes. Formula nodes print and re-run their own math, and the Rust lives inside sealed nodes with plain names (ADR 0105). Stage F gives every other calculator its page, family by family. `NOT_YET` in `ses-calcs/src/pages.rs` lists what is left, and it may only shrink.

## Decision

* **Same rules for every page.** Each one must hold all of the following on every golden case:
  * it is well formed;
  * every formula gives its value again;
  * every library equation agrees with the code library's own encoding (the dual run);
  * the page runs as a graph from its inputs and gives every number the Rust gave.
* **A kernel calls the calculator's own Rust.** Where a calculator did one long pass, the pass is split so the sealed node and the check run the same function, fed with the page's numbers:
  * `ses_wood::column::{section_and_factors, by_case, combos_of}`.
  * `ses_wood::stud::{StudNumbers, combo_rows, combos_at, size_factors}`. `run` now builds `StudNumbers` and calls `combos_at`.
* **Wood family.**
  * **Wood column.** Lengths, section, adjusted Emin, FcE on both axes, CP (Eq. 3.7-1 dual run), Fc′, Eq. 3.9-3, bearing and uplift are formulas. The sealed nodes are Ke, axial load by case, reference values (keyed by species and grade), factors, the ASD combinations, the base, and Ft′.
  * **Floor joist.** Tributary width, line loads, M, V, the allowed moment and shear (CD live and dead), EI, deflections and limits are formulas. The sealed nodes are reference values (keyed by species and grade), the NDS factors, or, for an I-joist, the maker's values and CD.
  * **Wall stud.** Slenderness, the side that buckles (`if(sh > 0, d, b)`), FcE, FcE1, CP (Eq. 3.7-1 dual run), Eq. 3.9-3, bearing on the plate and the wind deflection at 0.42 W are formulas. The sealed nodes are reference values, size factors with c, the ASD combinations, and the tallest passing height.
  * **Shear transfer.** Unit shear, dowel bearing (16,600 G^1.84), Re, Rt, Rd, k1 to k3, all six yield modes of Table 12.3.1A, Z = min, Z′, nails and clips per foot are formulas. The sealed nodes are only the ASD factors, CD, the nail's size and the clip's catalog value.
* **The dual run caught a real slip.** The stud's CP first wrote c = 0.8 inline, so the library check could not bind `c`. c is now a page value that the factors node makes.
* **`page_check::close`** treats equal values as agreeing, including ∞ = ∞ (an unloaded axis).

## Limits

* The ASD combinations are still one sealed node per page. Pattern nodes (ADR 0102) are the next step for them.
* Each kernel is handed its calculator's raw input. Where the project's criteria choose a different ASCE 7 edition than the input names, the run would differ, and the test would say so. No golden case does that yet.
* The yield-mode formulas cite Table 12.3.1A, but the library does not encode them as equations yet, so there is no dual run on them.
