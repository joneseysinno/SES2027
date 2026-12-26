# 0217 Pictures beside the snow and building criteria inputs

Status: Proposed 2026-12-25 (aj, asked whether seismic, snow and building criteria should have the live pictures the wind sheets got: "Yes")

## Decision

* **Snow and building criteria follow ADR 0197**: a picture with each group of inputs, beside the boxes or over them, the box in hand and its place lit together, a click on a size going to its box. The shared pieces are in `suites/analysis-ui/src/pictured.rs`.
* **Each typed roof has its own picture** (`ses_criteria::snow_input_views`): its slope, eave to ridge and overhang, with the balanced snow on it at its depth, and beside it the unbalanced case where the code asks for one. The words Ce, Ct and Cs stand for the choices that set them, and light with those boxes.
* **Drift and sliding snow have their own pod** among the inputs. They are two pictures, because the code adds each to the even snow and never to the other (7.9). A house with several roof steps shows the one with the largest surcharge unless another is picked; the pick is for the picture only and is not saved. Where W2 is missing, the pod says so.
* **Ground snow and W2 on Site criteria** share the picture of the snow factors.
* **Building criteria pictures show what a pick means** (`ses_criteria::building_input_views`): a flexible roof sagging between walls against a rigid one turning, the system racking under its load, the framing and foundation picked. They are diagrams, not to scale; the plan is the drawing's own.
* **Every number on a picture is read from the sheet's own lines**, so a picture cannot disagree with the result.

## Left

* A drawn roof nobody typed has no boxes, so it has no picture among the inputs. The results page draws every roof.
