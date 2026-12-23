# 0150 A post is checked about both axes, off centre both ways, down to its base

Status: Proposed 2026-12-23 (aj: "analyze each member and every system ... a complete analysis"; sheet 7 of the residential wood sheets).

Context: `wood.column` 3.1.0 was run against the Bailey house's 6x6 posts and NDS 2024. Four numbers were on the wrong side or left out, and three things a post needs on a drawing were missing.

## Decision

`wood.column` 4.0.0:

* **A built-up column takes the lower CP of its two axes.** Kf (0.6 nailed, 0.75 bolted) lowers CP only across the plies. 3.1.0 picked the axis with the lower FcE first and applied Kf only if that was the weak one, so a (3) 2x4 standing free was called 9% stronger than it is.
* **A load off centre grows by 1 + 0.234 fc/FcE** (NDS 15.4.1). 3.1.0 used Eq. 3.9-3 alone, which leaves it out.
* **A load may be off centre both ways** (`ecc_weak_in`), for a corner post under two beams. Plies bent across their faces act one by one, and no flat use increase is taken. Glulam and SCL need the engineer's own flatwise Fb: SES has none.
* **Compression reports every combination.** It read 0% as soon as a post had any bending.
* **End grain bearing takes the combination with the largest P/CD**, not the heaviest.
* **Uplift adds the wind's bending** in the same combination (3.9.1).
* **The post base is chosen** (`ses_hardware::bases`): Simpson ABA, ABW and ABU, the least that holds the loads, or the engineer's own pick. Where the catalog and ESR-1622 differ the lower load is used. None is offered for a species or a size the tables do not list.
* **The nails or bolts of a built-up post are scheduled** (15.3.3, 15.3.4). Kf depends on them.
* **The three results follow ADR 0148**: checks with demand and capacity, load to the footing by case, every load and combination in a table, and a second look: the buckling stress from the column's own bent shape, CP as the root of its equation, and the exact M·sec(u) of a bent column.

King and trimmer studs at wall openings are sized on the stud wall sheet. This sheet has posts under beams and girder trusses.

## Not done

* The clause text of 15.3.3, 15.3.4 and 15.4.1 is marked `?` in the code library: it was written from memory and needs a look at the printed NDS.
* The anchor bolt in the concrete, side load at the base, the cap, 4x8 and 6x8 bases, and glulam and PSL bases.
* Vertical seismic (0.14 SDS D) in the uplift row.
