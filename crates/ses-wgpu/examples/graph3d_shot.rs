//! Lay a graph model out and draw it once, to a PPM picture.
//!
//! `cargo run -p ses-wgpu --example graph3d_shot -- model.json out.ppm`
//!
//! The model is what `POST /api/graph/projects/{id}/model` answers
//! (ADR 0111). Layout is `ses_graph3d::lay_out` (ADR 0113); drawing is the
//! graph pass (ADR 0112). A check by eye of the two together before the
//! editor window uses them.

use glam::DVec3;
use ses_graph3d::{GraphModel, Hints, lay_out};
use ses_units::{Length, System};
use ses_view::{Camera, Grid, LVec3, Projection, WorkPlane};
use ses_wgpu::{FrameGpu, FrameInputs, LinkGpu, NodeGpu, Offscreen, Shape, Theme};

const SIZE: (u32, u32) = (1600, 1000);

fn mm(v: [f64; 3]) -> LVec3 {
    let q = |x: f64| Length::from_quanta((x / ses_view::MM_PER_Q).round() as i64);
    LVec3::new(q(v[0]), q(v[1]), q(v[2]))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let model: GraphModel =
        serde_json::from_str(&std::fs::read_to_string(&args[1]).expect("model")).expect("json");
    let out = args.get(2).cloned().unwrap_or_else(|| "graph3d.ppm".into());
    let l = lay_out(&model, &Hints::default());

    // Fit: look from front-left and above at the middle of everything.
    let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
    for p in &l.nodes {
        let c = DVec3::from(p.at);
        let h = DVec3::from(p.half);
        lo = lo.min(c - h);
        hi = hi.max(c + h);
    }
    let mid = (lo + hi) / 2.0;
    let span = (hi - lo).length();
    let eye = mid + DVec3::new(-0.15, -0.75, 0.55).normalize() * span * 0.62;
    let cam = Camera::looking_at(
        mm(eye.into()),
        mm(mid.into()),
        DVec3::Z,
        Projection::Perspective { fov_y: 0.75 },
        (SIZE.0 as f64, SIZE.1 as f64),
    );

    let depth_tone = |z: f64| {
        let t = (z / 2100.0).clamp(0.0, 1.0) as f32;
        [0.25 + 0.15 * t, 0.45 + 0.2 * t, 0.85 - 0.25 * t, 1.0]
    };
    let mut nodes = Vec::new();
    for (i, p) in l.nodes.iter().enumerate() {
        if !p.shown {
            continue;
        }
        let compute = model.nodes[i].title.contains('=') || model.nodes[i].subtitle.contains("factor");
        let (shape, color) = if p.plate {
            (Shape::Box, [0.32, 0.34, 0.4, 0.55])
        } else if compute {
            (Shape::Hex, [0.35, 0.75, 0.45, 1.0])
        } else {
            (Shape::Box, depth_tone(p.at[2]))
        };
        nodes.push(NodeGpu::new(&cam, mm(p.at), shape, DVec3::from(p.half), color, false));
    }
    let mut links = Vec::new();
    for (j, k) in model.links.iter().enumerate() {
        let ends: Vec<u32> = k.ends.iter().filter_map(|e| l.end_at(&model, e.node)).collect();
        let color = if k.kind == "makes" { [0.95, 0.7, 0.25, 0.9] } else { [0.85, 0.85, 0.9, 0.7] };
        let top = |i: u32| {
            let p = &l.nodes[i as usize];
            [p.at[0], p.at[1], p.at[2] + p.half[2]]
        };
        if let Some(h) = l.hubs[j] {
            nodes.push(NodeGpu::new(&cam, mm(h), Shape::Sphere, DVec3::splat(180.0), [0.95, 0.65, 0.2, 1.0], false));
            for &e in &ends {
                links.push(LinkGpu::flow(&cam, mm(top(e)), mm(h), 2.0, color));
            }
        } else if let [a, b] = ends[..] && a != b {
            let (pa, pb) = (&l.nodes[a as usize], &l.nodes[b as usize]);
            let from = [pa.at[0] + pa.half[0], pa.at[1], pa.at[2]];
            let to = [pb.at[0] - pb.half[0], pb.at[1], pb.at[2]];
            links.push(LinkGpu::flow(&cam, mm(from), mm(to), 2.0, color));
        }
    }

    let instance = ses_wgpu::instance();
    let (_, device, queue) = pollster::block_on(ses_wgpu::open(&instance, None)).expect("gpu");
    let mut gpu = Offscreen::new(device, queue);
    gpu.renderer.set_graph(&nodes, &links);
    let grid = Grid::new(
        WorkPlane::new(mm([0.0, 0.0, -50.0]), DVec3::X, DVec3::Y, None),
        System::Imperial,
    );
    let theme = Theme::DARK;
    let frame = FrameGpu::new(&FrameInputs {
        camera: &cam,
        grid: &grid,
        pivot: mm(mid.into()),
        cursor: None,
        loupe: None,
        dpr: 1.0,
        reach: None,
        theme,
    });
    let rgba = gpu.render(SIZE, &frame, theme.background);
    let mut ppm = format!("P6 {} {} 255\n", SIZE.0, SIZE.1).into_bytes();
    for p in rgba.chunks(4) {
        ppm.extend_from_slice(&p[..3]);
    }
    std::fs::write(&out, ppm).expect("write");
    println!("{} nodes, {} links -> {out}", nodes.len(), links.len());
}
