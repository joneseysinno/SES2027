# 0112 Layout for the 3D graph editor (stage 3)

Status: Proposed 2026-12-17. Stage 3 of the plan "3D graph editor: plan and theory" (https://claude.ai/artifact/3DKxfcyWJxgdAUBx6XQrxy). It builds on the model of [ADR 0110](0110-graph-model-for-the-3d-editor.md) and the GPU pass of [ADR 0111](0111-graph-pass-in-ses-wgpu.md).

Context: aj accepted these points of the plan:
* the layout runs in the editor, not on the server, and sits behind a trait;
* z is nesting depth and x is flow;
* drags are view data, never graph edits.

## Decision

`ses_graph3d::layout`: `lay_out(model, hints) -> Layout`, behind `trait Layouter` (`Layered` is the plan's layout). It is pure Rust, so it builds for the browser.

* **Containment.** Sizes are worked out bottom up. A container is a plate at its own depth, and what it holds floats one level above it, inside its outline.
* **x is flow.** Within each container, the children are put in columns by the longest chain of directed links that reaches them. A link whose end is deeper inside is lifted to the child that holds that end, so pods line up by what feeds what. Cycles are broken by dropping, for column purposes only, the edges that close a cycle, found by a depth-first search in key order.
* **y is closeness.** Six barycentre sweeps order each column. Undirected links pull only here, never on columns.
* **Stable.** Every tie is broken by key, never by input order or chance. The same graph always lays out the same, and an edit inside one container leaves the insides of another unchanged (tested).
* **Pins win** (`Hints::pins`, keyed by node key). A pinned node carries what it holds with it.
* **Folding** (`Hints::folded` or `Node::closed`) turns a container into a card. `Layout::end_at` sends a hidden end to the folded card that holds it, so stage 5's bundles have something to count.
* **Hubs.** A link with more than two ends in view gets a hub above the middle of its ends.

`ses-wgpu/examples/graph3d_shot.rs` lays out a model JSON and draws it with the stage 2 pass, as a check by eye. The wood beam page (104 nodes, 156 links) is in `/mnt/project-files/graph3d/stage3-wood-beam-page.png`.

## Checks

The tests cover:
* children inside their container and one level up;
* flow left to right, inside pods and across them;
* the hub sitting above its ends;
* the same layout twice, and edits staying local;
* pins carrying what they hold;
* folding;
* cycles;
* 5,000 nodes laid out in well under 2 s in a debug build (about 70 ms).

## Limits

* The input pod of the wood beam page fans out about 20 links at once. Bundling those (stage 5) and lighting only the links of the focused node (stage 4) are what make that readable. The layout alone does not.
* Plates are laid out flat, so a deep page grows wide. Stacking sibling containers in y, or in z for orthogonal regions, may follow if real projects need it.
* No editor window uses this yet; stage 4 puts it on screen.
