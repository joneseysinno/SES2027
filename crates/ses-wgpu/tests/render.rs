//! Draw real frames on whatever GPU the machine has (a software one,
//! lavapipe, on CI and in containers) and look at the pixels.
//!
//! Skips, with a note, when no adapter exists. Set `SES_WGPU_SHOTS=<dir>`
//! to also write each frame as a PPM picture.

use glam::DVec3;
use ses_units::{Length, System};
use ses_view::{Camera, Grid, LVec3, Projection, WorkPlane};
use ses_wgpu::{FrameGpu, FrameInputs, GlassGpu, Offscreen, Theme};

const SIZE: (u32, u32) = (800, 600);

fn gpu() -> Option<Offscreen> {
    let instance = ses_wgpu::instance();
    match pollster::block_on(ses_wgpu::open(&instance, None)) {
        Ok((_, device, queue)) => Some(Offscreen::new(device, queue)),
        Err(e) => {
            eprintln!("skipping GPU test: {e}");
            None
        }
    }
}

fn floor(zero: LVec3, system: System) -> Grid {
    Grid::new(WorkPlane::new(zero, DVec3::X, DVec3::Y, None), system)
}

fn plan(over: LVec3, height_ft: i64) -> Camera {
    let eye = over + LVec3::new(Length::ZERO, Length::ZERO, Length::feet(10));
    Camera::looking_at(
        eye,
        over,
        DVec3::Y,
        Projection::Ortho {
            height: Length::feet(height_ft).quanta() as f64,
        },
        (SIZE.0 as f64, SIZE.1 as f64),
    )
}

struct Shot {
    rgba: Vec<u8>,
}

impl Shot {
    fn px(&self, x: f64, y: f64) -> [u8; 3] {
        let (x, y) = (x.round() as usize, y.round() as usize);
        let i = (y * SIZE.0 as usize + x) * 4;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]]
    }
    /// Brightness 0..765.
    fn lum(&self, x: f64, y: f64) -> u32 {
        self.px(x, y).iter().map(|&c| c as u32).sum()
    }
}

fn draw(gpu: &mut Offscreen, name: &str, inputs: FrameInputs<'_>) -> Shot {
    let frame = FrameGpu::new(&inputs);
    let rgba = gpu.render(SIZE, &frame, inputs.theme.background);
    if let Ok(dir) = std::env::var("SES_WGPU_SHOTS") {
        let mut ppm = format!("P6 {} {} 255\n", SIZE.0, SIZE.1).into_bytes();
        for p in rgba.chunks(4) {
            ppm.extend_from_slice(&p[..3]);
        }
        std::fs::write(format!("{dir}/{name}.ppm"), ppm).unwrap();
    }
    Shot { rgba }
}

fn inputs<'a>(camera: &'a Camera, grid: &'a Grid, pivot: LVec3) -> FrameInputs<'a> {
    FrameInputs {
        camera,
        grid,
        pivot,
        cursor: None,
        dpr: 1.0,
        reach: None,
        theme: Theme::DARK,
    }
}

#[test]
fn plan_view_draws_lines_and_the_zero() {
    let Some(mut gpu) = gpu() else { return };
    let over = LVec3::new(Length::feet(3), Length::feet(2), Length::ZERO);
    let cam = plan(over, 8);
    let grid = floor(LVec3::ZERO, System::Imperial);
    let shot = draw(&mut gpu, "plan", inputs(&cam, &grid, over));

    let bg = shot.lum(1.0, 1.0);
    // The zero line x = 0 is drawn in the zero colour (blue leads).
    let (zx, _) = cam.project(LVec3::ZERO).unwrap();
    let z = shot.px(zx, 300.0);
    assert!(z[2] > z[0] + 60, "zero line at x={zx}: {z:?}");
    // A coarse line (1 ft at 8 ft per 600 px: levels 3", 6", 1') is brighter
    // than the middle of a 3" cell.
    let (lx, _) = cam
        .project(LVec3::new(Length::feet(4), Length::ZERO, Length::ZERO))
        .unwrap();
    let (cx, _) = cam
        .project(LVec3::new(
            Length::feet(4) + Length::inch_fraction(3, 2),
            Length::ZERO,
            Length::ZERO,
        ))
        .unwrap();
    assert!(shot.lum(lx, 160.0) > bg + 150, "1' line");
    assert!(shot.lum(cx, 160.0) < bg + 20, "mid-cell is background");
}

#[test]
fn lines_stay_put_a_million_feet_from_the_zero() {
    let Some(mut gpu) = gpu() else { return };
    let far = Length::feet(1_000_000);
    let over = LVec3::new(far + Length::inches(5), far, Length::ZERO);
    let cam = plan(over, 8);
    let grid = floor(LVec3::ZERO, System::Imperial);
    let shot = draw(&mut gpu, "far", inputs(&cam, &grid, over));
    let bg = shot.lum(1.0, 1.0);
    // The 1' line just right of centre lands on its exact pixel.
    let (lx, _) = cam
        .project(LVec3::new(far + Length::feet(1), far, Length::ZERO))
        .unwrap();
    assert!(shot.lum(lx, 160.0) > bg + 150, "line at {lx}");
    assert!(shot.lum(lx + 4.0, 160.0) < bg + 20);
}

#[test]
fn turning_the_grid_off_leaves_the_board() {
    let Some(mut gpu) = gpu() else { return };
    let over = LVec3::ZERO;
    let cam = plan(over, 8);
    let mut grid = floor(LVec3::ZERO, System::Metric);
    grid.toggle();
    let shot = draw(&mut gpu, "off", inputs(&cam, &grid, over));
    let bg = shot.px(1.0, 1.0);
    assert!(shot.rgba.chunks(4).all(|p| p[..3] == bg));
}

#[test]
fn perspective_and_the_second_camera() {
    let Some(mut gpu) = gpu() else { return };
    let pivot = LVec3::new(Length::feet(6), Length::feet(4), Length::ZERO);
    let eye = LVec3::new(Length::feet(-6), Length::feet(-10), Length::feet(9));
    let cam = Camera::looking_at(
        eye,
        pivot,
        DVec3::Z,
        Projection::Perspective {
            fov_y: 45f64.to_radians(),
        },
        (SIZE.0 as f64, SIZE.1 as f64),
    );
    let grid = floor(LVec3::ZERO, System::Imperial);
    let mut i = inputs(&cam, &grid, pivot);
    let shot = draw(&mut gpu, "perspective", i);
    // Above the horizon is empty board.
    assert_eq!(shot.px(400.0, 2.0), shot.px(1.0, 1.0));

    let cursor = cam.project(pivot).unwrap();
    i.cursor = Some(cursor);
    let crop = cam.crop(cursor, 70.0, 4.0);
    let at = GlassGpu { at: [cursor.0 as f32, cursor.1 as f32, 70.0, 0.0], rim: Theme::DARK.glass };
    gpu.renderer.render_glass(&at, &FrameGpu::new(&inputs(&crop, &grid, pivot)), Theme::DARK.background);
    let with = draw(&mut gpu, "second-camera", i);
    // The rim is drawn in its own colour (red leads).
    let rim = with.px(cursor.0 + 70.0, cursor.1);
    assert!(rim[0] > rim[2] + 60, "rim {rim:?}");
    // Outside it nothing changed; inside, a line lands where the crop has it.
    assert_eq!(with.px(cursor.0 + 90.0, cursor.1), shot.px(cursor.0 + 90.0, cursor.1));
    let near = pivot + LVec3::new(Length::inches(3), Length::ZERO, Length::ZERO);
    let (x, y) = crop.project(near).unwrap();
    let on = with.lum(cursor.0 - 70.0 + x, cursor.1 - 70.0 + y);
    assert!(on > shot.lum(1.0, 1.0) + 60, "3 in line inside the circle: {on}");
    gpu.renderer.no_glass();
    assert_eq!(draw(&mut gpu, "without", i).rgba, shot.rgba);
}

mod parts {
    use super::*;
    use ses_view::Frame;
    use ses_view::scene::{Level, Node, Piece, Prim, Scene, Tone, at};
    use ses_wgpu::ScenePack;

    fn ft(x: f64) -> Length {
        Length::from_ft_f64(x)
    }
    fn p(x: f64, y: f64, z: f64) -> LVec3 {
        LVec3::new(ft(x), ft(y), ft(z))
    }
    fn block(half_in: [f64; 3]) -> Vec<Piece> {
        vec![Piece::add(
            Prim::Box {
                half: half_in.map(Length::from_in_f64),
            },
            Frame::IDENTITY,
        )]
    }

    /// A 12' x 10' floor on 2x10 joists at 16", a steel plate with a bore
    /// standing on it.
    fn scene() -> Scene {
        let mut nodes = vec![Node {
            key: "f1".into(),
            label: "Floor".into(),
            level: Level::Assembly,
            tone: Tone::Sheathing,
            parent: None,
            frame: at(p(6.0, 5.0, 9.25 / 24.0)),
            pieces: block([72.0, 60.0, 9.25 / 2.0]),
        }];
        for i in 0..10 {
            nodes.push(Node {
                key: format!("j{i}"),
                label: format!("J{i}"),
                level: Level::Part,
                tone: Tone::Wood,
                parent: Some(0),
                frame: at(p(0.5 + i as f64 * 16.0 / 12.0, 5.0, 9.25 / 24.0)),
                pieces: block([0.75, 60.0, 9.25 / 2.0]),
            });
        }
        let i = Length::inches;
        nodes.push(Node {
            key: "P1".into(),
            label: "Plate".into(),
            level: Level::Part,
            tone: Tone::Steel,
            parent: None,
            // Standing up: its profile in x-z, 1" thick along y.
            frame: Frame::new(
                glam::DQuat::from_rotation_x(std::f64::consts::FRAC_PI_2),
                p(2.0, 3.0, 9.25 / 12.0),
            ),
            pieces: vec![Piece::add(
                Prim::Extrusion {
                    outer: vec![[i(0), i(0)], [i(36), i(0)], [i(30), i(24)], [i(6), i(24)]],
                    holes: vec![([i(18), i(12)], i(4))],
                    depth: i(1),
                },
                Frame::IDENTITY,
            )],
        });
        Scene {
            open_px: Vec::new(),
            name: "test".into(),
            up: [0.0, 0.0, 1.0],
            nodes,
            notes: vec![],
            ..Default::default()
        }
    }

    #[test]
    fn parts_draw_from_their_fields_and_hide_the_grid() {
        let Some(mut gpu) = gpu() else { return };
        let s = scene();
        let cam = Camera::looking_at(
            p(-4.0, -8.0, 9.0),
            p(5.0, 4.0, 0.0),
            DVec3::Z,
            Projection::Perspective {
                fov_y: 45f64.to_radians(),
            },
            (SIZE.0 as f64, SIZE.1 as f64),
        );
        let grid = floor(LVec3::ZERO, System::Imperial);
        let pack = ScenePack::new(&s);
        let drawn = s.visible(&cam);
        // The joists are big enough to show; the floor slab folds open.
        assert!(drawn.len() == 11 && !drawn.contains(&0), "{drawn:?}");
        gpu.renderer.set_scene(&pack);
        gpu.renderer
            .set_instances(&pack.instances(&s, &cam, &drawn, None));
        let shot = draw(&mut gpu, "parts", inputs(&cam, &grid, p(5.0, 4.0, 0.0)));

        // A joist's top: wood (red over blue).
        let (jx, jy) = cam
            .project(p(0.5 + 5.0 * 16.0 / 12.0, 5.0, 9.25 / 12.0))
            .unwrap();
        let j = shot.px(jx, jy);
        assert!(j[0] > j[2] + 40, "joist at {jx},{jy}: {j:?}");
        // The plate: steel (blue over red).
        let (sx, sy) = cam.project(p(2.0 + 0.25, 3.0, 9.25 / 12.0 + 0.25)).unwrap();
        let st = shot.px(sx, sy);
        assert!(st[2] > st[0], "plate at {sx},{sy}: {st:?}");
        // Through the bore: not steel.
        let (bx, by) = cam.project(p(2.0 + 1.5, 3.0, 9.25 / 12.0 + 1.0)).unwrap();
        let b = shot.px(bx, by);
        assert_ne!(b, st, "bore");

        // Far away the joists fold into the floor.
        let far = Camera::looking_at(
            p(-400.0, -800.0, 900.0),
            p(5.0, 4.0, 0.0),
            DVec3::Z,
            Projection::Perspective {
                fov_y: 45f64.to_radians(),
            },
            (SIZE.0 as f64, SIZE.1 as f64),
        );
        assert!(s.visible(&far).contains(&0));
    }

    /// The nodes view: the floor the joists sit in shows as glass over
    /// them (lighter than the bare joist below it, but still the joist's
    /// colour through it), and its dot is drawn at its heart.
    #[test]
    fn the_nodes_view_draws_see_through_boundaries_and_dots() {
        use ses_wgpu::LineGpu;
        let Some(mut gpu) = gpu() else { return };
        let s = scene();
        let cam = Camera::looking_at(
            p(-4.0, -8.0, 9.0),
            p(5.0, 4.0, 0.0),
            DVec3::Z,
            Projection::Perspective {
                fov_y: 45f64.to_radians(),
            },
            (SIZE.0 as f64, SIZE.1 as f64),
        );
        let grid = floor(LVec3::ZERO, System::Imperial);
        let pack = ScenePack::new(&s);
        let drawn = s.visible(&cam);
        let shown = s.boundaries(&drawn);
        assert_eq!(shown, vec![0], "the floor holds what is drawn");
        gpu.renderer.set_scene(&pack);
        gpu.renderer
            .set_instances(&pack.instances(&s, &cam, &drawn, None));
        let bare = draw(&mut gpu, "nodes-off", inputs(&cam, &grid, p(5.0, 4.0, 0.0)));
        gpu.renderer
            .set_hulls(&pack.hull_instances(&s, &cam, &shown, None));
        let lines: Vec<LineGpu> = s
            .node_lines(&shown, None)
            .iter()
            .map(|l| LineGpu::wide(l, &cam, 9.0))
            .collect();
        assert_eq!(lines.len(), 1, "one dot, no parent, no links");
        gpu.renderer.set_lines(&lines);
        let glass = draw(&mut gpu, "nodes-on", inputs(&cam, &grid, p(5.0, 4.0, 0.0)));

        let (jx, jy) = cam
            .project(p(0.5 + 5.0 * 16.0 / 12.0, 5.0, 9.25 / 12.0))
            .unwrap();
        let (a, b) = (bare.px(jx, jy), glass.px(jx, jy));
        assert_ne!(a, b, "glass over the joist");
        assert!(b[0] > b[2] + 20, "still wood through the glass: {b:?}");
        // The dot at the floor's heart: the assembly's blue, opaque.
        let (hx, hy) = cam.project(s.heart(0).unwrap()).unwrap();
        let d = glass.px(hx, hy);
        assert!(d[2] > 200 && d[1] > 150, "dot at {hx},{hy}: {d:?}");
        gpu.renderer.set_hulls(&[]);
        gpu.renderer.set_lines(&[]);
    }
}

#[test]
fn a_tools_lines_draw_over_the_grid() {
    use ses_view::{Button, Controls, Mods};
    use ses_wgpu::LineGpu;
    let Some(mut gpu) = gpu() else { return };
    let mut c = Controls::new((SIZE.0 as f64, SIZE.1 as f64), System::Imperial);
    c.key("b");
    let at = |x: i64, y: i64| {
        c.camera
            .project(LVec3::new(Length::feet(x), Length::feet(y), Length::ZERO))
            .unwrap()
    };
    let (a, b) = (at(-2, -2), at(3, 2));
    c.pointer_down(a, Button::Left, Mods::default());
    c.pointer_up(a);
    c.pointer_move(b);
    let lines: Vec<LineGpu> = c
        .overlay()
        .iter()
        .map(|s| LineGpu::of(s, &c.camera))
        .collect();
    assert_eq!(lines.len(), 6);
    gpu.renderer.set_lines(&lines);
    let pivot = c.pivot();
    let shot = draw(
        &mut gpu,
        "tool-lines",
        inputs(&c.camera, &c.grid, pivot),
    );
    // Half-way along the rectangle's near side: the tool's amber.
    let near = c
        .camera
        .project(LVec3::new(
            Length::inches(6),
            Length::feet(-2),
            Length::ZERO,
        ))
        .unwrap();
    let p = shot.px(near.0, near.1);
    assert!(p[0] > 200 && p[1] > 120 && p[2] < 120, "{near:?}: {p:?}");
}

#[test]
fn graph_nodes_and_links_draw_lit_and_hide_each_other() {
    use ses_wgpu::{LinkGpu, NodeGpu, Shape};
    let Some(mut gpu) = gpu() else { return };
    let ft = Length::feet;
    let cam = Camera::looking_at(
        LVec3::new(ft(0), ft(-30), ft(12)),
        LVec3::new(ft(0), ft(0), ft(2)),
        DVec3::Z,
        Projection::Perspective { fov_y: 0.8 },
        (SIZE.0 as f64, SIZE.1 as f64),
    );
    let grid = floor(LVec3::ZERO, System::Imperial);
    let a = LVec3::new(ft(-8), ft(0), ft(2));
    let hub = LVec3::new(ft(0), ft(0), ft(3));
    let b = LVec3::new(ft(8), ft(0), ft(2));
    // In front of the link from the hub to b: hides it where it crosses.
    let wall = LVec3::new(ft(4), ft(-6), ft(3));
    let mm = |f: f64| f * 304.8;
    let blue = [0.25, 0.5, 0.95, 1.0];
    let nodes = [
        NodeGpu::new(&cam, a, Shape::Box, DVec3::new(mm(1.5), mm(0.8), mm(0.5)), blue, false),
        NodeGpu::new(&cam, hub, Shape::Sphere, DVec3::splat(mm(0.7)), [0.95, 0.7, 0.2, 1.0], false),
        NodeGpu::new(&cam, b, Shape::Hex, DVec3::new(mm(1.0), mm(1.0), mm(0.6)), [0.3, 0.8, 0.4, 1.0], true),
        NodeGpu::new(&cam, wall, Shape::Box, DVec3::new(mm(1.0), mm(0.3), mm(3.0)), [0.6, 0.6, 0.6, 1.0], false),
    ];
    let red = [1.0, 0.1, 0.1, 1.0];
    let links = [
        LinkGpu::flow(&cam, a, hub, 4.0, red),
        LinkGpu::flow(&cam, hub, b, 4.0, red),
    ];
    gpu.renderer.set_graph(&nodes, &links);
    let shot = draw(&mut gpu, "graph3d", inputs(&cam, &grid, hub));
    gpu.renderer.set_graph(&[], &[]);

    // The box: blue, lit (not the flat colour times 1 everywhere).
    let (ax, ay) = cam.project(a).unwrap();
    let p = shot.px(ax, ay);
    assert!(p[2] > p[0] + 60, "box at {ax},{ay}: {p:?}");
    // The sphere is round: its centre is amber, a point just outside its
    // square's corner is not.
    let (hx, hy) = cam.project(hub).unwrap();
    let p = shot.px(hx, hy);
    assert!(p[0] > 150 && p[2] < 120, "hub {p:?}");
    // The link half-way from a to the hub is red.
    let mid = LVec3::new(ft(-4), ft(0), ft(2) + Length::inches(6));
    let (mx, my) = cam.project(mid).unwrap();
    let hit = (-3..=3)
        .flat_map(|dy| (-3..=3).map(move |dx| (dx, dy)))
        .any(|(dx, dy)| {
            let p = shot.px(mx + dx as f64, my + dy as f64);
            p[0] > 180 && p[1] < 80
        });
    assert!(hit, "link near {mx},{my}");
    // The grey box stands in front of the second link: no red shows through.
    let (wx, wy) = cam.project(wall).unwrap();
    let p = shot.px(wx, wy);
    assert!(p[0].abs_diff(p[1]) < 30, "wall hides the link: {p:?}");
}

/// A drawing's W10x22, standing: the shader's field is the one ses-draw
/// integrates. Looking down its axis, web and flanges are steel and the
/// pockets beside the web show the floor.
#[test]
fn a_library_profile_draws_its_flanges_web_and_pockets() {
    use ses_draw::{Drawing, Piece, Shape};
    use ses_wgpu::ScenePack;
    let Some(mut gpu) = gpu() else { return };
    let mut d = Drawing::default();
    let o = Length::ZERO;
    d.add(Piece {
        id: 0,
        on: None,
        over: None,
        at: [o, o],
        kept: [None; 2],
            upto: None,
            pins: [false; 3],
        lay: None,
        shape: Shape::Named("W10x22".into()),
        pull: Length::feet(1),
    });
    d.add(Piece {
        id: 0,
        on: None,
        over: None,
        at: [Length::feet(1), o],
        kept: [None; 2],
            upto: None,
            pins: [false; 3],
        lay: Some([o, Length::feet(1)]),
        shape: Shape::Named("L8x6x1".into()),
        pull: Length::feet(2),
    });
    let s = d.scene();
    let grid = floor(LVec3::ZERO, System::Imperial);
    let pack = ScenePack::new(&s);
    let mut shot = |name: &str, cam: &Camera| {
        gpu.renderer.set_scene(&pack);
        gpu.renderer
            .set_instances(&pack.instances(&s, cam, &s.visible(cam), None));
        draw(&mut gpu, name, inputs(cam, &grid, LVec3::ZERO))
    };
    let cam = plan(LVec3::ZERO, 2);
    let top = shot("profile-plan", &cam);
    let at = |x: f64, y: f64| {
        let i = Length::from_in_f64;
        let (px, py) = cam.project(LVec3::new(i(x), i(y), o)).unwrap();
        top.px(px, py)
    };
    let (web, flange, tip) = (at(0.0, 0.0), at(2.0, 4.92), at(-2.6, -4.92));
    assert_eq!(web, flange);
    assert_eq!(web, tip);
    for (x, y) in [(1.0, 0.0), (-1.0, 3.0), (2.6, 4.5), (3.2, 4.92), (0.0, 5.4)] {
        assert_ne!(at(x, y), web, "air at {x}, {y}");
    }
    let eye = LVec3::new(Length::feet(3), Length::feet(-3), Length::feet(3));
    let iso = Camera::looking_at(
        eye,
        LVec3::new(Length::inches(6), Length::inches(4), Length::inches(4)),
        DVec3::Z,
        Projection::Perspective { fov_y: 0.7 },
        (SIZE.0 as f64, SIZE.1 as f64),
    );
    shot("profile-iso", &iso);
}

/// The grid hooked to a part's top shows on the part, not only round it.
#[test]
fn the_grid_draws_on_the_face_it_is_hooked_to() {
    use ses_draw::{Drawing, Piece, Shape};
    use ses_wgpu::ScenePack;
    let Some(mut gpu) = gpu() else { return };
    let (o, ft) = (Length::ZERO, Length::feet);
    let mut d = Drawing::default();
    d.add(Piece {
        id: 0,
        on: None,
        over: None,
        at: [o, o],
        kept: [None; 2],
            upto: None,
            pins: [false; 3],
        lay: None,
        shape: Shape::Drawn { pts: vec![[o, o], [ft(4), o], [ft(4), ft(4)], [o, ft(4)]], closed: true },
        pull: ft(1),
    });
    let s = d.scene();
    let pack = ScenePack::new(&s);
    let over = LVec3::new(ft(2), ft(2), ft(1));
    for (name, cam) in [
        ("grid-on-face", plan(over, 6)),
        (
            "grid-on-face-persp",
            Camera::looking_at(
                LVec3::new(ft(9), ft(-8), ft(9)),
                over,
                DVec3::Z,
                Projection::Perspective { fov_y: 0.6 },
                (SIZE.0 as f64, SIZE.1 as f64),
            ),
        ),
    ] {
        let grid = floor(LVec3::new(o, o, ft(1)), System::Imperial);
        gpu.renderer.set_scene(&pack);
        gpu.renderer.set_instances(&pack.instances(&s, &cam, &s.visible(&cam), None));
        let mut i = inputs(&cam, &grid, over);
        i.reach = Some(ft(12));
        let shot = draw(&mut gpu, name, i);
        // Along a line across the top, some of it is grid and some is face.
        let lums: Vec<u32> = (0..200)
            .map(|k| {
                let x = Length::from_in_f64(6.0 + 36.0 * k as f64 / 200.0);
                let (px, py) = cam.project(LVec3::new(x, Length::inches(20), ft(1))).unwrap();
                shot.lum(px, py)
            })
            .collect();
        let (lo, hi) = (lums.iter().min().unwrap(), lums.iter().max().unwrap());
        assert!(hi - lo > 40, "{name}: {lo}..{hi}");
        // A see-through part stays in sight under the grid too.
        let mut g = s.clone();
        g.nodes[0].tone = ses_view::Tone::GenericWall;
        let pack = ScenePack::new(&g);
        gpu.renderer.set_scene(&pack);
        gpu.renderer.set_instances(&[]);
        let mut mean = |glass: bool| {
            gpu.renderer.set_hulls(&if glass { pack.glass_instances(&g, &cam, &g.visible(&cam), None) } else { Vec::new() });
            let mut i = inputs(&cam, &grid, over);
            i.reach = Some(ft(12));
            let shot = draw(&mut gpu, &format!("{name}-glass-{glass}"), i);
            let (px, py) = cam.project(over).unwrap();
            (0..400).map(|k| shot.lum(px + (k % 20) as f64, py + (k / 20) as f64)).sum::<u32>() / 400
        };
        let (with, without) = (mean(true), mean(false));
        assert!(with > without + 10, "{name}: glass {with}, bare {without}");
    }
}
