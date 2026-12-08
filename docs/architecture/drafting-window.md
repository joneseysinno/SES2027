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

## Drawing it (ADR 0025)

| Need | Use |
| --- | --- |
| Mouse and keys | `ses_view::Controls`: `pointer_down/move/up`, `wheel`, `key`, `readout`, `status` |
| One frame's GPU numbers | `ses_wgpu::FrameGpu::new(&FrameInputs { camera, grid, pivot, cursor, loupe, dpr, theme })` |
| Draw to a canvas or window | `ses_wgpu::Window::new(surface, ..)`, `resize`, `render(&frame, bg)` |
| Draw to memory | `ses_wgpu::Offscreen::render(size, &frame, bg)` returns RGBA8 |
| In the desktop app | `suite_draft_ui::DraftWindow { project }` ("Drafting window (preview)" tab; Building or one field assembly) |

## Scenes (ADR 0026)

| Need | Use |
| --- | --- |
| What is drawn | `ses_view::Scene`: nodes (system > assembly > element > part), `Frame` + `Piece`s (box, cylinder, sphere, extrusion with holes; add/cut/round) |
| Build one | `suite_draft::scene::from_assembly(&asm)`, `from_building(name, &tree, &solved)`; served at `/api/draft/assemblies/{id}/scene` and `/api/draft/projects/{id}/building/scene` |
| Semantic zoom | `Scene::visible(&cam)` (a node opens while a child is ≥ `FOLD_PX` thick on screen) |
| Click a part | `Scene::pick`, `Scene::face_plane` (grid on the face, zero at the part's corner); `Controls` does both |
| GPU | `ses_wgpu::ScenePack::new(&scene)` once, `pack.instances(..)` per frame, `Renderer::set_scene` / `set_instances` |
| Look at a scene without a browser | `cargo run -p ses-wgpu --example scene -- scene.json out.ppm [keys] [click x,y] [hover x,y]` |

The window: `win.set_scene(json)`, `win.picked()` (the clicked node's key).

Keys: middle-drag orbit, shift+middle or right-drag pan, wheel zoom, click
the plane to hook the zero; G grid, Z zero follows/pinned, U units, O
ortho/perspective, T top, L loupe, F home.

Building the web package: `scripts/build-wgpu-web.sh` (or `.ps1`), then
commit `crates/ses-wgpu-web/pkg/`. Needs `rustup target add
wasm32-unknown-unknown` and `cargo install wasm-bindgen-cli --version
0.2.130 --locked` once. The server embeds `pkg/` at `/assets/wgpu/`.

GPU tests: `cargo test -p ses-wgpu` draws real frames and checks pixels. On
a machine with no GPU install a software Vulkan driver (Linux:
`mesa-vulkan-drivers`, which has lavapipe); with no adapter at all the tests
skip with a note. `SES_WGPU_SHOTS=<dir>` writes each frame as a picture.

Rules:

* A scene is view state: never store it. Add a new kind of thing by adding
  it to a scene builder, not a mesh.
* `ses-wgpu` only draws. Anything you would want in a test without a GPU
  (what a key does, what the chip says) goes in `ses-view`.
* On Windows the desktop page is `http://dioxus.index.html`, which WebView2
  does not count as secure, so it hides WebGPU. `ses-desktop`'s
  `base_config()` marks that one origin secure (a WebView2 browser
  argument); every window must use `base_config()`.
* No WebGL path. Where WebGPU is missing, say so; the native window is the
  answer there.
