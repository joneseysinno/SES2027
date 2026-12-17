//! Lay a graph model out and draw it once, to a PPM picture, the way the
//! 3D graph editor would show it.
//!
//! `cargo run -p ses-wgpu --example graph3d_shot -- model.json out.ppm [find] [u|d]`
//!
//! The model is what `POST /api/graph/projects/{id}/model` answers
//! (ADR 0111). `find` stands on the first node whose name holds it (as a
//! click would), and `u` or `d` lights what it depends on or feeds.

use ses_graph3d::GraphModel;
use ses_units::{Length, System};
use ses_view::graph3d::Editor;
use ses_view::{Grid, LVec3, WorkPlane};
use ses_wgpu::{FrameGpu, FrameInputs, Offscreen, Theme};

const SIZE: (u32, u32) = (1600, 1000);

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let model: GraphModel =
        serde_json::from_str(&std::fs::read_to_string(&args[1]).expect("model")).expect("json");
    let out = args.get(2).cloned().unwrap_or_else(|| "graph3d.ppm".into());
    let mut e = Editor::new((SIZE.0 as f64, SIZE.1 as f64));
    e.set_model(model, true);
    if let Some(q) = args.get(3) {
        let hit = e.find(q).first().copied().expect("no such node");
        e.go(hit);
    }
    if let Some(k) = args.get(4) {
        e.key(k);
    }
    while e.tick(0.1) {}
    e.refresh();
    e.refresh();
    let (nodes, links) = ses_wgpu::graph3d::pack(&e);

    let instance = ses_wgpu::instance();
    let (_, device, queue) = pollster::block_on(ses_wgpu::open(&instance, None)).expect("gpu");
    let mut gpu = Offscreen::new(device, queue);
    gpu.renderer.set_graph(&nodes, &links);
    gpu.renderer.grid_on = false;
    let grid = Grid::new(
        WorkPlane::new(LVec3::new(Length::ZERO, Length::ZERO, Length::mm(-400)), glam::DVec3::X, glam::DVec3::Y, None),
        System::Imperial,
    );
    let theme = Theme::DARK;
    let frame = FrameGpu::new(&FrameInputs {
        camera: &e.camera,
        grid: &grid,
        pivot: LVec3::ZERO,
        cursor: None,
        loupe: None,
        dpr: 1.0,
        reach: Some(Length::feet(400)),
        theme,
    });
    let rgba = gpu.render(SIZE, &frame, theme.background);
    let mut ppm = format!("P6 {} {} 255\n", SIZE.0, SIZE.1).into_bytes();
    for p in rgba.chunks(4) {
        ppm.extend_from_slice(&p[..3]);
    }
    std::fs::write(&out, ppm).expect("write");
    // The names the window would print, for a check by eye.
    for t in e.tags(12) {
        println!("{:>6.0},{:>5.0} {}{}", t.at.0, t.at.1, if t.here { "* " } else { "" }, t.text);
    }
    println!("{} nodes, {} links -> {out}", nodes.len(), links.len());
}
