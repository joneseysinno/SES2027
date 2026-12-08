# 0025 Drafting window on WebGPU: one Rust renderer, served as wasm

Status: Accepted 2026-12-08 (step 3 of the plan in ADR 0024).
Context: aj chose WebGPU only (no WebGL2), wasm in the desktop web view for
now, and a native wgpu window where a web view lacks WebGPU (Linux
WebKitGTK). The window must replace the field view and the drawing view.
The desktop page has another origin than the server and loads JavaScript
through `document::eval`, so an ES module import cannot carry the bearer
token.

Decision:
- `crates/ses-wgpu` draws, nothing else: `FrameGpu` (one uniform block built
  from ses-view's exact camera and grid), `GridPass` (WGSL), `Renderer`,
  `Window` (a surface: canvas or native window) and `Offscreen` (tests,
  thumbnails). wgpu with only `webgpu` on wasm; Vulkan/Metal/DX12 natively.
- The grid is one full-screen triangle. Each pixel rebuilds its ray from the
  camera basis, meets the work plane, and measures its distance to the lines
  of each level from the anchor (never the zero). Lines are a constant pixel
  width; a level fades in as its lines spread from 8 to 32 CSS px, per axis
  and per pixel, so slanted views thin out instead of shimmering. The plane
  writes reversed depth so parts can hide it later.
- The loupe magnifies around the cursor (×4) inside the same shader, which
  brings in the next finer ladder step: a real magnifier, not more lines.
- `ses_view::Controls` turns mouse and keys into camera and grid changes
  (Blender-like: middle orbit about the point under the cursor, shift-middle
  or right pan, wheel zoom to the cursor; G, Z, U, O, T, L, F). Pure, so the
  native window will reuse it.
- `crates/ses-wgpu-web` (cdylib) wires a canvas to it and draws on demand
  (one requestAnimationFrame per burst of changes, nothing while idle).
- `scripts/build-wgpu-web.sh` (and `.ps1`) builds the package into
  `crates/ses-wgpu-web/pkg/`, which is committed. `ses-server` embeds it and
  serves `/assets/wgpu/{file}` publicly with `Access-Control-Allow-Origin: *`
  and `application/wasm`. It is code, the same for every office, so public
  is fine; nothing private passes through it.
- `suites/draft-ui` `DraftWindow` makes the canvas, imports the module from
  the server and starts it. It sits behind a "Drafting window (preview)"
  tab until parts draw in it (step 4), then replaces the old views.

Consequences: one renderer for web view, browser and native; the GPU path is
tested headless (lavapipe) with pixel checks, and the web path in Chromium's
WebGPU. A changed renderer needs the build script run and `pkg/` committed
(the wasm-bindgen CLI must match the pinned crate, 0.2.130). Where the web
view lacks WebGPU the tab says so; the native window is still to come.
