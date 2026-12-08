# Drafting window

The drafting window is an n-D viewer over the graph. Its maths lives in
`crates/ses-view` (no GPU); lengths come from `crates/ses-units`
([units.md](units.md)). Why: [ADR 0024](../decisions/0024-drafting-window-camera-is-the-origin.md).

| Need | Use |
| --- | --- |
| A part's place | `Frame` (rotation + exact `LVec3`) relative to the focus part; `Frame::then` nests, `Frame::refocus` re-expresses |
| GPU positions | `LVec3::rte_mm(cam.eye)`: eye-relative f32 mm; `Frame::to_gpu` |
| Camera | `Camera::orbit(pivot, ..)`, `zoom_at(px, factor, hit)`, `pan(grabbed, from, to)`, `set_projection` (dolly zoom), `view_proj()` (reversed depth) |
| Grid | `Grid` on a `WorkPlane`; `picked` follows unless `ZeroMode::Pinned`; `hit` gives the cursor's u, v from the zero; `uniforms` gives the shader's small numbers |
| Cursor chip | `Readout::at(point, levels, per_px, format)` |
| Pick | `pick::pick(cam, px, parts)` returns part, face and the point in the part's own frame |
| Snap | `snap::grid_candidates`, `snap::rank`, `snap::offset_from`: each gives a `Proposal` to send through the save path |

Rules:

* Never store or send a world position. A click becomes a `Proposal`.
* Do big arithmetic on the CPU in `Length`/`LVec3`; give the GPU only
  eye-relative f32.
* Keep `ses-view` free of GPU and UI crates so it stays testable and
  reusable by a native window.
