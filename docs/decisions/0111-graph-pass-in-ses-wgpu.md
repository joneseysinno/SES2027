# 0111 The 3D graph editor's GPU pass (stage 2)

Status: Proposed 2026-12-17. Stage 2 of the plan "3D graph editor: plan and theory" (https://claude.ai/artifact/3DKxfcyWJxgdAUBx6XQrxy), after the model of [ADR 0110](0110-graph-model-for-the-3d-editor.md).

Context: the 3D mode of ADR 0109 draws cards as parts (ray-marched glass) and edges as tool lines. Tool lines are drawn over everything, so an edge behind a card still shows through it and a busy graph turns into a web. Every card is also a part with its own field, which is far more than a node needs. The plan asks for 5,000 nodes and 20,000 links at 60 frames a second.

## Decision

* **`ses_wgpu::graph3d::GraphPass`**, owned by `Renderer` and fed by `Renderer::set_graph(nodes, links)`. It draws in **two instanced draws** however big the graph is: one for nodes, one for links. It runs after the parts and before the grid, so the grid hides behind nodes.
* **Nodes** (`NodeGpu`) are one instance each, in one of three shapes (`Shape`):
  * **Box** for a card;
  * **Sphere** for a hub that joins a link's many ends. A sphere is a camera-facing square that traces its own ray and writes its true depth, so it stays round at any zoom with six vertices.
  * **Hex prism** for a compute node.
  Nodes are lit by a light that rides with the camera. A picked node draws a gold rim.
* **Links** (`LinkGpu`) are cubic curves cut into 16 pieces in the vertex shader, each piece a screen-space quad a few pixels wide. Unlike tool lines, **links are depth tested**, so a node in front hides the link behind it. `LinkGpu::flow` makes the editor's curve: it leaves and arrives heading +x, so a link reads left to right whatever the difference in height (nesting depth) between its ends.
* Positions are exact `LVec3`s made eye-relative on the CPU, as parts and lines already are, so a graph far from the origin does not shake.
* The pass only draws what it is given. Where nodes sit is stage 3 (layout); which ones are lit, folded or travelled to is stages 4 and 5.

## Checks

* A GPU test draws a box, a sphere hub, a picked hex prism and a grey slab between two links. It checks the colours, that the sphere is round, that a link shows where it should, and that the slab hides the link behind it. The picture is in `/mnt/project-files/graph3d/stage2-pass.png`.
* A CPU test packs 5,000 nodes and 20,000 links and requires it to take under 200 ms in a debug build. A release build is far faster.

## Limits

* The 60 frames a second target is not measured in CI, which only has a software GPU. It has to be checked on a real GPU once stage 3 puts a big graph on screen.
* Nothing calls `set_graph` yet. The node editor window still draws the ADR 0109 way until stages 3 and 4 wire the model, layout and pass together.
* Transparent nodes (folded or dimmed) blend but are not sorted. Stage 5 sorts them if it needs to.
