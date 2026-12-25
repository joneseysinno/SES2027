# 0197 Pictures beside the wind inputs

Status: Proposed 2026-12-25 (aj: "we need the free body diagrams with the input so if the user only has 1 screen or a small screen can see it. pictures really help understanding the input")

## Decision

* **Every group of wind inputs has a live picture** of what its boxes measure (`ses_criteria::wind_input_views`). The free body of the loaded building stands right under its sizes: the pressure on each face and the shear that holds it, or the zones and their pressures on the C&C page. The results page keeps its own figures.
* **Beside the boxes when there is room, over them when there is not** (a container query, 600 px of pod). Beside, the picture stays in sight down a long list.
* **A box and its place on the picture light together**, and a click on a size goes to its box, as on the member sheets (`go_to_input`, now shared).
* **A blank building shows what to type**, never a size nobody entered.
* **A house with several parts** shows the free body of one part, the one with the most wind unless another is picked. The pick is for the picture only and is not saved.

## Left

* The seismic, snow and building criteria pages still show their pictures only on the results page.
* Boxes in tables do not light the picture; a click on a part of the plan goes to its row.
