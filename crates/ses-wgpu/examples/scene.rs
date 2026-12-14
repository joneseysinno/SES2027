//! Render a scene (JSON, as the server sends it) to a PPM picture, with
//! the same controls the window uses. For docs and for looking at a scene
//! without a browser.
//!
//! cargo run -p ses-wgpu --example scene -- scene.json out.ppm [keys] [click x,y] [hover x,y]
//!
//! `keys` are pressed in order after the scene is framed ("t" = top, "o" =
//! orthographic, "n" = the nodes view, "-" for none). With the nodes view
//! on, the names it would print are written beside the picture as
//! `<out>.labels.tsv` (x, y, level, name).

use ses_units::System;
use ses_view::{Button, Controls, Mods, Scene};
use ses_wgpu::{FrameGpu, FrameInputs, Loupe, Offscreen, ScenePack, Theme};

fn px(arg: Option<&String>) -> Option<(f64, f64)> {
    let (x, y) = arg?.split_once(',')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (input, out) = (&args[1], &args[2]);
    let scene: Scene = serde_json::from_str(&std::fs::read_to_string(input).unwrap()).unwrap();
    let size = (1200u32, 800u32);
    let mut c = Controls::new((size.0 as f64, size.1 as f64), System::Imperial);
    c.set_scene(scene);
    if let Some(keys) = args.get(3) {
        for k in keys.chars().filter(|k| *k != '-') {
            c.key(&k.to_string());
        }
    }
    if let Some(at) = px(args.get(4)) {
        c.pointer_down(at, Button::Left, Mods::default());
        c.pointer_up(at);
    }
    if let Some(at) = px(args.get(5)) {
        c.pointer_move(at);
    }
    let instance = ses_wgpu::instance();
    let (_, device, queue) = pollster::block_on(ses_wgpu::open(&instance, None)).unwrap();
    let mut gpu = Offscreen::new(device, queue);
    let s = c.scene.as_ref().unwrap();
    let pack = ScenePack::new(s);
    let drawn = c.drawn_solid();
    gpu.renderer.set_scene(&pack);
    gpu.renderer
        .set_instances(&pack.instances(s, &c.camera, &drawn, c.picked));
    let shown = c.boundaries();
    gpu.renderer
        .set_hulls(&pack.hull_instances(s, &c.camera, &shown, c.picked));
    let lines: Vec<ses_wgpu::LineGpu> = s
        .node_lines(&shown, c.picked)
        .iter()
        .map(|l| {
            let px = if l.a == l.b {
                9.0
            } else if l.color == ses_view::nodes::THREAD {
                1.0
            } else {
                2.5
            };
            ses_wgpu::LineGpu::wide(l, &c.camera, px)
        })
        .collect();
    gpu.renderer.set_lines(&lines);
    if !shown.is_empty() {
        let tsv: String = s
            .node_labels(&c.camera, &shown, 60)
            .iter()
            .map(|l| format!("{:.0}\t{:.0}\t{:?}\t{}\n", l.at.0, l.at.1, l.level, l.text))
            .collect();
        std::fs::write(format!("{out}.labels.tsv"), tsv).unwrap();
    }
    let frame = FrameGpu::new(&FrameInputs {
        camera: &c.camera,
        grid: &c.grid,
        pivot: c.pivot(),
        cursor: c.cursor,
        loupe: c.loupe.then(Loupe::default),
        dpr: 1.0,
        reach: c.grid_reach(),
        theme: Theme::DARK,
    });
    let rgba = gpu.render(size, &frame, Theme::DARK.background);
    let mut ppm = format!("P6 {} {} 255\n", size.0, size.1).into_bytes();
    for p in rgba.chunks(4) {
        ppm.extend_from_slice(&p[..3]);
    }
    std::fs::write(out, ppm).unwrap();
    eprintln!("{} drawn · {}", drawn.len(), c.status());
    if let Some(r) = c.readout() {
        eprintln!("{} | {}", r.u.tape, r.v.tape);
    }
}
