# 0115 Nesting as zoom in the 3D graph editor (stage 5)

Status: Proposed 2026-12-17. Stage 5 of the plan "3D graph editor: plan and theory" (https://claude.ai/artifact/3DKxfcyWJxgdAUBx6XQrxy), after travel ([ADR 0114](0114-travel-in-the-3d-graph-editor.md)).

Context: aj nests nodes inside nodes, and a real page or project holds far more than a screen can show. The plan calls for nesting to work like zoom: a container you are far from reads as one thing, and opens as you come close. Links that land inside it should arrive as one bundle that says how many links it carries.

## Decision

`ses_view::graph3d::view` works out each frame's `View` from the camera:

* **Fold far, open near.**
  * An open container narrower than 150 CSS px on screen draws as one solid block over its plate, labelled "Title · N inside". It opens again above 210 px. Because the two thresholds differ, a container at the edge does not flicker.
  * Zoom folding never moves anything: the layout stays the open one, so zooming does not shuffle the picture.
  * The containers that hold where you stand, and your second pick, always stay open.
* **Fold by hand (O, or "Fold / open").** This folds the pod you stand on, or the one holding the node you stand on. It packs the layout tight around the pod (`Hints::folded`, ADR 0113), and you are left standing on the pod.
* **Bundles with counts.**
  * Every link is drawn between what is shown, so a link into a folded container lands on the block.
  * Links that land on the same two shown things become one wire, its width growing with the log of its count, with "×N" printed at its middle.
  * A bundle is lit when any of its links is lit, and a folded block is lit when anything inside it is.
* **Gates.** A link that leaves an open container leaves through the container's right side, and a link that comes in enters through the left side. So the links between two pods run together between them instead of crossing the page one by one. Links inside one pod have no gates.
* Picking, labels and drawing (`ses_wgpu::graph3d::pack`) all read the `View`. `Editor::refresh` runs once a frame.

## Checks

* Unit tests:
  * near, everything is open and links pass through the gates;
  * far, both pods fold, the blocks sit over their plates, and three links become one bundle while the link inside a pod drops out;
  * between the two thresholds, a container keeps what it was;
  * the pod holding where you stand stays open;
  * O folds by hand and you stand on the pod;
  * zooming out folds by distance.
* In headless Chromium on the wood beam page, a middle zoom folds the small pods ("Section · 8 inside", "Shear · 6 inside", "Result · 2 inside") while the big ones stay open, and a ×2 bundle is labelled. The picture is in `/mnt/project-files/graph3d/stage5-zoomed-out.png`.

## Limits

* Bundles join links that end on the same two shown things. Links from many cards inside one open pod to one card elsewhere still draw one by one, though the gates pull them together. True edge bundling, which merges nearby curves, is left for stage 7 if big projects need it.
* The thresholds are fixed numbers in pixels. If aj wants them adjustable, they can become settings.
