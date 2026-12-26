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

## The docks over it (ADR 0187)

| Need | Use |
| --- | --- |
| Add a command | one line in `draft-ui/src/commands.rs` (`CMDS`) and one arm of `run` in `window.rs`; the dock, wheel, search and full list follow |
| What is at hand | `commands::at_hand(tree, held)`: seven codes, in the dock's order and round the wheel from the top |
| What a list holds | `nest::groups(tree, things, pulled)`; `nest::role` says what a thing is |
| What a click means | `nest::meant`: the thing, or the member while members are open or one assembly is gone into |
| Show only some of it | `win.show_only(json keys)` (an empty list for all); `Controls::only`, `Scene::kept`, `Scene::visible_of` |
| Follow a system | `draft-ui/src/follow.rs` over `GET /drawn/follow`; `win.light(json keys)` turns a step gold (`Controls::lit`) |
| Make an assembly or a system from picks | `Gather` in `follow.rs`: pick, name, make |
| Delete what is picked | command `DE` in `window.rs`; a pulled shape goes through the drawing session, the rest through `POST /drawn/delete` |
| Pick several | `several` in `window.rs` (two or more ids, or none; `picked` is the last of them), set only by `pick_all`; `draft-ui/src/several.rs` says what a box or a range means |
| Change several | `SeveralPanel` in `several.rs` over `POST /drawn/several` (`EditSeveral`: values, type, verify, right) and `/drawn/several/shared` (what they have in common); systems, assemblies and delete already take a list |
| Say what is alike | `draft-ui/src/alike.rs`: `families` (type and sizes, from the server's `type_name` and `differs`), `gathered` puts a row over them in any list, `wider` is "all like it" one step wider. Worked out, never stored (ADR 0206) |
| Let a named system take in what is alike | `suites/draft/src/server/takes.rs` over `POST /drawn/named/{node}/takes`; `take_alike` runs after every journaled edit (ADR 0207) |
| Make a command go for several | `Held::Many` in `commands::at_hand`, its line in `off` and its arm of `run` in `window.rs` |
| Pick without moving the camera | `win.pick(key)`; `win.focus(key)` also goes there |
| Icons, lists, dock, wheel, search | `draft-ui/src/docks.rs`: these show and ask, the window does |
| Keys and touch over it | `DOCK_JS` in `window.rs`: Alt+1 to 8, Ctrl+K, two letters, Enter again, hold for the wheel; Shift, Ctrl or "Pick several" makes a click `add:` and a drag `box:` |

## Checking a PDF set over it (ADR 0190)

| Need | Use |
| --- | --- |
| Open it | `DraftView::Check(set)`, path `check-<id>`; command `CK`, and after `RP` has read one |
| The screen | `ScanReviewScreen` in `draft-ui/src/scan.rs`, given a `hung::Hung`; without one it is the flat screen. A new check tool goes in the shared pieces, so both have it |
| Where a plan lies | `hung::lies(view, views, sheets)`: its hung sheet (`SheetDto::zero_in`, `u`, `v`), else lined up with one that hangs |
| Keep it under the camera | `hung::follow_camera`: each frame `win.to_screen(points)` places `g#sc-plan-in`; the wheel, middle and right buttons go on to the canvas |
| Turn the camera to it | `hung::look`, `hung::tip`; `win.turn(dx, dy)` |
| Two fingers | `hung::PINCH_JS` on the sheet and on the canvas; `win.pinch(x0, y0, x1, y1, apart)`, `Controls::pinch` |
| Bring the model up to the check | `DraftService::propose_scan`: a find that was corrected is drawn again (edge attribute `as` says what it was drawn as), a verified one is left and named in the notes |

## Assemblies built part by part (ADR 0196)

What is made with Block, Rod, Sketch, Member, Hole, Relate and Place is an
assembly in the model with a document of its own (`Design`). The commands are
in `commands.rs`, their tools and panels in `built.rs`. Inside one the path is
`design-{id}`: the same window and docks, over that document alone.

| Do | Where |
|---|---|
| Start one in the model | `POST /projects/{id}/drawn/built` (`Service::new_built`) |
| Bring in a design, loose drawing or field assembly | `POST /projects/{id}/drawn/bring` (`Service::bring`); command `BR` |
| Draw the building typed for a project, once (ADR 0210) | `GET`/`POST /projects/{id}/house` (`server/house.rs`; what becomes what is `house::of`); in the `BR` list |
| Say what is drawn, for the sizes wind, snow and seismic read (ADR 0218) | `server/shape.rs` (`DrawnShapes`, port `ShapeSource`); `ses_criteria::parts::drawn::propose` makes the building; taken on Building sizes |
| Draw it where its box stands | `Service::add_built`; its parts' keys are `<thing>/<mark>` |
| Keep the box round it | `built::fit`, from every save of its document |
| Whether a kind has its own document | `drawn::is_built` |

## Mirror, array, offset, align, trim and extend (ADR 0202)

One route does them all: `POST /projects/{id}/drawn/edit` with an `Edit`
(`Service::edit_drawn`, `draft/src/server/edits.rs`). Each is one undo step,
for all that is picked (ADR 0212).

| Need | Use |
|---|---|
| Where an edit leaves a thing | `drawn::edits`: a `Stand` (a box in the model's frame, and the way it runs); `seat` makes it a place on a face again |
| What it then stands on | `Work::host`: what it stood on while it is still over it, or else a level |
| What was picked, by pick | `Work::units`; `Work::picked` is each thing once |
| Which side of several stays, or lines up | `drawn::edits::trim`, `line_up_each` |
| Copy type and values too | `protos::save_copies` |
| The bar, and what it sends | `draft-ui/src/cad.rs` (`Editing`, `EditBar`); the window holds one as `editing` |
| A click that is for the edit | `for_edit` in `window.rs`, before anything is picked |

## Structural sheets from the model (ADR 0192)

| Need | Use |
| --- | --- |
| Open them | command `SS`; `StructuralSheets` in `draft-ui/src/scan.rs`, over the window |
| The model in the sheets' words | `scan::model::for_sheets`, worked out at each read and never saved |
| What a set says of a drawn thing | prop `scan.said` (`scan::model::Said`); its header's is `scan.header` on the opening |
| A header on a sheet | `model::header_id(opening)`; `model::drawn_id` goes back |
| Draw a new kind from a set | a line in `scan/place.rs`; without a library part it is a `What::Box` |
| A copy an earlier version built | `server/bring_in.rs` moves its picks and calculations over and deletes it |

## Drawing it (ADR 0025)

| Need | Use |
| --- | --- |
| Mouse and keys | `ses_view::Controls`: `pointer_down/move/up`, `wheel`, `key`, `readout`, `status` |
| One frame's GPU numbers | `ses_wgpu::FrameGpu::new(&FrameInputs { camera, grid, pivot, cursor, dpr, reach, theme })` |
| Draw to a canvas or window | `ses_wgpu::Window::new(surface, ..)`, `resize`, `render(&frame, bg)` |
| Zoom | `Controls::zoom(px, factor)`: toward the part, then the lens from `RADIUS` on (ADR 0145) |
| Go to another view | `Controls::fly(camera, about)`; `fly_on(dt)` each frame while `flying()` |
| The second camera | `Controls::glass`, `glass_view()`; `Renderer::render_glass` with its own instances and lines set, then the window's |
| The best angle | `ses_view::best_angle(scene, drawn, &Subject, from, size)` |
| Draw to memory | `ses_wgpu::Offscreen::render(size, &frame, bg)` returns RGBA8 |
| In the desktop app | `suite_draft_ui::DraftWindow { project, view }`; the model is Drafting's home |

## Drawing by pulling (ADR 0128)

| Need | Use |
| --- | --- |
| The drawing | `ses_draw::Drawing`: `Piece`s, each with the face it sits on (`On { piece, face }`), what keeps it there (`Keep`, ADR 0137), a `Shape` and a `pull` |
| What relates pieces | `Piece::upto` (its end runs up to a face), `Keep::With` (in line, flush), `Set` (a row, one length), `Piece::pins`; ADR 0140 |
| Which snap wins | `session/snap.rs`; dragging and the sentence are in `session/hold.rs`, finishing and rocking in `session/finish.rs` |
| Where a piece is | `Drawing::frames()`, worked out from what it sits on; never stored |
| What a piece measures | `Piece::measure()` (area, centroid, inertia), `volume()` |
| Its distance fields | `Profile::edges()`; `Drawing::graph()` for the pieces as a bigraph |
| Mouse and keys | `ses_draw::Session` over `Controls`: left button and typing are the session's, the camera stays `Controls`' |
| The face being drawn on | `Drawing::field(on)`: a `Field` with its outline, `span` (to the edges each way), `settle` (edges, middles, thirds, quarters, whole steps from the near edge) |
| Its distances | `Session::tags` (words) and `overlay` (ties); a typed `6, 1'-6` places from the nearest edges |
| The grid | laid by the session on the face under the cursor, zero at its nearest corner; Z pins it. An aid to the hand, never where a piece is stored |
| In the browser | `win.set_drawing(json, fresh)`, `on_drawing(f)`, `set_draw_tool("pull" / "point" / "profile")`, `set_profile("W10x22")`, `undo_drawing(redo)`; `set_scene` closes the drawing |
| Kept views | `ses_draw::View` held to a face, a joint or a detail (`Holds`); `Drawing::spots(view)` for its places, `View::camera(axes, like)`; `session/look.rs` (B, V, going along); `win.look_at_view(id)`, `win.keep_view(id or 0)`; ADR 0145 |
| Store it | `Doc<DrawingDto>` under `keys::drawing(id)`; routes `/api/draft/projects/{id}/drawings`, `/api/draft/drawings/{id}`; `server/drawing.rs` |

Rules: a pull never waits for the server. Library shapes keep their sizes, so
only their ends pull. Add a kind of pull in `session.rs`, not in the page.

## Scenes (ADR 0026)

| Need | Use |
| --- | --- |
| What is drawn | `ses_view::Scene`: nodes (system > assembly > element > part), `Frame` + `Piece`s (box, cylinder, sphere, extrusion with holes; add/cut/round) |
| Build one | `suite_draft::scene::from_assembly(&asm)`; served at `/api/draft/assemblies/{id}/scene` |
| Semantic zoom | `Scene::visible(&cam)` (a node opens while a child is ≥ `FOLD_PX` thick on screen; a node in `Scene.open_px` also waits until its own thinnest side is that many px, so a wall stays whole until you are close, ADR 0058) |
| Click a part | `Scene::pick`, `Scene::face_plane` (grid on the face, zero at the part's corner); `Controls` does both |
| GPU | `ses_wgpu::ScenePack::new(&scene)` once, `pack.instances(..)` per frame, `Renderer::set_scene` / `set_instances` |
| Look at a scene without a browser | `cargo run -p ses-wgpu --example scene -- scene.json out.ppm [keys] [click x,y] [hover x,y]` |

The window: `win.set_scene(json)`, `win.picked()` (the clicked node's key).

Keys: middle-drag orbit, shift+middle or right-drag pan, wheel zoom, click
the plane to hook the zero; G grid, Z zero follows/pinned, U units, O
ortho/perspective, T top, L second camera (closer, see through, angle), F home, N nodes view; right click (no
drag) for a node's relationships.

## Nodes view and right click (ADR 0050)

| Need | Use |
| --- | --- |
| Turn it on | key N, `win.set_nodes_view(true)`, the Nodes button; `Controls::nodes_view` |
| Which boundaries | `Controls::boundaries()` (what holds the drawn parts, plus drawn systems and assemblies); `Controls::drawn_solid()` is what stays opaque |
| Boundary maths | `ses_view::nodes`: `Scene::subtree_extent`, `heart`, `boundaries`, `pick_boundary`, `node_lines` (dots, threads, wires), `node_labels`, `margin_in(level)` |
| GPU | `ScenePack::hull_instances(..)`, `Renderer::set_hulls`; `fs_hull` in parts.wgsl (blended, depth tested, not written); a `LineGpu::wide` with both ends at one point is a dot |
| What a node is in the graph | `Scene.about` (key to graph node + facts), `Scene.links`; `Scene::chain(i)`, `Scene::find(key or node)` |
| Right click | a right press released within 4 px; `Controls::take_context()`; the window calls `on_context(json)` with `{x, y, chain}`; `win.focus(key or node)` flies to a node |
| The card | `suites/draft-ui/src/node_card.rs`, asking `GET /api/graph/projects/{id}/around/{node}` (`ses_graphview::around`) |
| Names | the window writes them into the element given to `win.set_labels(id)` |

## Making parts (ADR 0027)

| Need | Use |
| --- | --- |
| Pick a tool | `Controls::set_tool(Tool::Block)`, or keys B (block), R (rod), S (sketch), H (hole), P (place), Esc back out |
| Type a size | while a tool is out, type `4'-6`, `300mm` or `2', 3'6` and Enter (`Maker::typed`) |
| What a tool made | `Controls::take_made()` gives `Made` proposals (plane, outline, depth, node); `win.on_made(f)` in the browser |
| Draw what a tool is drawing | `Controls::overlay()` lines, `ses_wgpu::LineGpu::of`, `Renderer::set_lines` |
| Turn a proposal into a part | `suite_draft::design::Design::apply(&made)`; `Design::solve()` for poses and flags; `Design::scene(&solved)` for the window |
| Store it | `Doc<DesignDto>` under `keys::design(id)`; routes `/api/draft/projects/{id}/designs`, `/api/draft/designs/{id}` |
| Redraw without moving the camera | `Controls::update_scene`, `win.update_scene(json)` |
| Exact size text | `ses_units::exact(len)` (reads back to the quantum) |

Rules: a part's body is in its own frame; its place is one `sits_on`
relationship to a face of another part (face, at, gap, turn, flip). Only the
first part has none. Never store where a part is.

## Assemblies and systems (ADR 0028)

| Need | Use |
| --- | --- |
| Gather parts or groups | `Design::group(&members, GroupLevel::Assembly, name, kind)`; panel "Make assembly from checked" |
| What is in what | `Design::up`, `ancestors`, `within`, `parts_in`; `ungroup`, `set_parent` |
| The part a group moves by | `Design::base_part(group)` |
| Pick a group in the window | click a part, Tab (element, assembly, system, back to the part) |
| Move a group | Place tool: click a part, Tab, click the face it goes on (`Made::SitOn { part: "E1", .. }`) |
| Copy | C in the window (`Made::Copy`), Copy in the panel, `Design::copy(key)` |
| Repeat | `Part::repeat` / `Group::repeat` = `Repeat { count, spacing, along }`; `Solved::copies` |

Rules: a group never stores where it is; it moves by its base part (the one
part in it related to something outside it). A group only goes into a bigger
one. A repeat is one record; copies are new records.

## Flush, up to, centred (ADR 0029)

| Need | Use |
| --- | --- |
| A joist between two beams | `Part::rels`: left `flush` with beam A's right, right `up_to` beam B's left |
| Line up middles | `RelKind::Centred` |
| Relate in the window | Relate tool (A): click a face, type an offset (optional), click a face of another part; M cycles the kind (`Made::Relate`) |
| Break one copy out of a repeat | `Design::split(key, k)`; panel "Split copy" |
| Stored as | `draft.relates` edges (part, to; kind, own, face, offset, order) |

Rules: the place comes first (which face it sits on); relationships pin one
more direction or a size each, in order. The offset is off the other face.

## Shapes (ADR 0032)

| Need | Use |
| --- | --- |
| Look up a shape | `ses_shapes::find("W12x26")` (outline + props), `suggest(typed, n)`, `lumber("2x10")` |
| A part that is a shape | `Body::Section { shape, length, along }` |
| Draw one | Member tool (W): shape box, click start and end (or type a length); V for a standing column |
| Refresh the steel data | `crates/ses-shapes/data/README.md` |

Rules: shape data lives in `ses-shapes` only; a part stores the name, never
the dimensions.



## 3D mouse (ADR 0027)

The desktop app reads a 3Dconnexion SpaceMouse from USB
(`crates/ses-desktop/src/spacemouse.rs`, no SDK, no driver needed) and
publishes it through `ses_ui::devices::six_dof()`; the window passes it to
`Controls::six_dof` (`win.six_dof(tx, ty, tz, rx, ry, rz, speed, turn)`; the frame time is measured in the window).
Object mode: the model follows the cap; it turns about the point in the
middle of the window. Left button: all in view; right: look down. Set
`SES_NO_SPACEMOUSE=1` to stop the reader.

* Windows: works with or without 3DxWare installed (its settings do not
  apply; use the speed and turn sliders).
* Linux: give your user the device, e.g. `/etc/udev/rules.d/70-spacemouse.rules`:
  `KERNEL=="hidraw*", ATTRS{idVendor}=="256f", MODE="0660", TAG+="uaccess"`
  (and the same with `046d` for older Logitech-made ones).
* macOS: 3Dconnexion's driver holds the device; quit 3DxWare.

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
