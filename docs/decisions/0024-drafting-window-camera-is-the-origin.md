# 0024 Drafting window: the camera is the origin; WebGPU only; n-D

Status: Accepted 2026-12-08. Plan: "ses-wgpu: the 3D drafting window"
(Claude Doc, 2026-12-08). Supersedes the "no 3D view" part of 0018 for the
drafting window; 2D sheets stay as they are until the window replaces the
field and drawing views.
Context: SES stores no coordinates; positions come from relationships. aj
(2026-12-08): the window is an n-D viewer (2D locked plane, 3D default,
4D, 5D, other axes the user chooses, following what SES has built); WebGPU
with modern shaders, no WebGL2; the camera is the origin and decides what
is seen; zooming out hides inner levels; grid zero follows the pick or stays
pinned (keyboard toggle); the new window replaces the field and drawing
views; wasm in the web view for now, native wgpu window where a web view
lacks WebGPU (Linux).

Decision:
- `crates/ses-view` holds the window's maths with no GPU, tested natively:
  exact positions relative to a focus part (`LVec3`, `Frame`), the camera
  (orbit about the cursor, zoom to the cursor, pan, dolly-zoom switch,
  reversed-depth matrices), the work-plane grid, the tape readout, an exact
  CPU ray march for picking, and snapping that returns a `Proposal` (a
  relationship), never a coordinate.
- Relative to eye: the camera's position is subtracted in integers; the GPU
  only gets small f32 millimetres. The grid shader gets an anchor (a coarse
  line crossing near the eye), never the zero, so it is sharp at any range.
- Renderer crates (`ses-wgpu`, `ses-wgpu-web`) come next and only draw.

Consequences: picking, snapping and readouts can be tested without a
browser; a native window later reuses the same crate.
