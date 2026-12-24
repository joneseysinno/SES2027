# 0159 One sheet for every wood connection

Status: Accepted 2026-12-23 (aj: "we want to be able to analyze each member and every system" and "the analysis sheet should do the sizing with the forces applied").

Context: SES could check one detail, a floor edge nailed and clipped to a wall (`wood.shear_transfer`). Nothing sized a hanger, a strap, a ledger's lags or a post base for the forces the other sheets find.

## Decision

* **One method, `wood.connection`, two families.** Nails, wood screws, lag screws and bolts are worked out by NDS 2024 (yield modes, withdrawal, head pull-through, both together, group action, distances). Hangers, strap ties, framing angles, post bases and post caps are the maker's tested loads, for a model that fits the wood.
* **Every ASD combination is set against its own strength.** Fasteners take CD by combination. A connector takes the maker's column for that duration, with no CD on top.
* **The maker's tables are data**, read from Simpson C-C-2026 into `crates/ses-hardware/data/`, with the page of each row. `wood.shear_transfer` reads its clips there too. Another maker's connector is typed in by name with its own loads.
* **The sheet picks a connector when the model is blank**: of those that fit and hold, the one with the least to spare. It never picks a fastener; the size list gives the fewest of each size that hold.
* **The second look at a fastener** (ADR 0148) finds the largest force the dowel can hold in balance, by statics, without the yield equations. The two must agree.
* Roof uplift ties stay with the roof sheet and hold-downs with the shear wall sheet.

## Corrected on the way

`wood.shear_transfer` (2.0.0) took nail bending strength one step low: 0.148 in wire is 90,000 psi, not 80,000. Its nails gain up to 6%.

## Left

* Row and group tear-out and the net section (NDS Appendix E), bolts in tension, eccentric groups, and the concrete side of an anchor. The sheet says so where it matters.
* Clauses marked `?` in the code library are not checked against the printed NDS.
* The other sheets do not hand their reactions over by themselves yet, except by the force flow (`/loads`).
