//! The node editor drawn on a real GPU (lavapipe in containers): three
//! suites' parts assembled, laid out, cut flat and stacked, and checked by
//! pixel. Skips when no adapter exists. `SES_WGPU_SHOTS=<dir>` writes PPMs.

use std::collections::{BTreeMap, BTreeSet};

use ses_graphview::draw::{Cut, Eye, draw, palette, suite_color};
use ses_graphview::{
    AxisMap, AxisValue, GraphPart, GraphScene, Input, LinkDecl, NodeInfo, Tone, assemble, build,
};
use ses_ports::{Edge, EdgeId, Endpoint, NodeRef};
use ses_wgpu::{GraphRenderer, OFFSCREEN_FORMAT};

const SIZE: (u32, u32) = (1000, 700);

fn n(i: u128) -> NodeRef {
    NodeRef::new(1, i)
}

fn link(id: u128, kind: &str, a: (&str, u128), b: (&str, u128)) -> Edge {
    Edge {
        id: EdgeId(id),
        kind: kind.into(),
        endpoints: vec![Endpoint::new(a.0, n(a.1)), Endpoint::new(b.0, n(b.1))],
        attrs: BTreeMap::new(),
    }
}

fn job() -> (GraphScene, Vec<LinkDecl>) {
    let mut drafting = GraphPart::default();
    let lvl = |r: i64, l: &str| AxisValue::rank(r, l);
    drafting.nodes.insert(
        n(1),
        NodeInfo::new("House", "drafting").axis("containment", lvl(0, "system")),
    );
    drafting.nodes.insert(
        n(2),
        NodeInfo::new("North wall", "drafting").axis("containment", lvl(2, "element")),
    );
    drafting.nodes.insert(
        n(3),
        NodeInfo::new("Header H1", "drafting").axis("containment", lvl(2, "element")),
    );
    drafting.nests = vec![(n(2), n(1)), (n(3), n(1))];
    drafting
        .links
        .push(link(20, "rel.hosted_in", ("thing", 3), ("to", 2)));
    let mut analysis = GraphPart::default();
    analysis.nodes.insert(
        n(4),
        NodeInfo::new("Header beam", "analysis")
            .badge("OK", Tone::Good)
            .port("source", "Reads", false)
            .axis("flow_order", AxisValue::rank(0, "Step 1")),
    );
    analysis
        .links
        .push(link(21, "calc.input", ("consumer", 4), ("source", 3)));
    let mut planning = GraphPart::default();
    planning.nodes.insert(
        n(5),
        NodeInfo::new("Frame walls", "planning").badge("Late", Tone::Bad),
    );
    planning.nodes.insert(
        n(6),
        NodeInfo::new("Check header", "planning").badge("To do", Tone::Neutral),
    );
    planning
        .links
        .push(link(22, "plan.depends", ("before", 6), ("after", 5)));
    planning
        .links
        .push(link(23, "work.about", ("task", 6), ("about", 4)));
    let all = assemble(&[drafting, analysis, planning]);
    let decls = vec![
        LinkDecl::new("rel.hosted_in", "drafting", "Hosted in", "thing", "to"),
        LinkDecl::new("calc.input", "analysis", "Reads", "source", "consumer"),
        LinkDecl::new("plan.depends", "planning", "Before", "before", "after"),
        LinkDecl::new("work.about", "planning", "About", "task", "about"),
    ];
    let open: BTreeSet<NodeRef> = [n(1)].into();
    let scene = build(&Input {
        view: &all.view,
        nodes: &all.nodes,
        links: &decls,
        scope: None,
        axes: &AxisMap::xy("flow_order", "containment").with_plane("suite"),
        pins: &BTreeMap::new(),
        open: &open,
    });
    (scene, decls)
}

fn gpu() -> Option<GraphRenderer> {
    let instance = ses_wgpu::instance();
    match pollster::block_on(ses_wgpu::open(&instance, None)) {
        Ok((_, device, queue)) => Some(GraphRenderer::new(device, queue, OFFSCREEN_FORMAT)),
        Err(e) => {
            eprintln!("skipping GPU test: {e}");
            None
        }
    }
}

fn px(rgba: &[u8], p: [f64; 2]) -> [u8; 4] {
    let (x, y) = (p[0].round() as usize, p[1].round() as usize);
    let i = (y * SIZE.0 as usize + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn near(got: [u8; 4], want: [f32; 4], tol: i32) -> bool {
    (0..3).all(|i| (got[i] as i32 - (want[i] * 255.0).round() as i32).abs() <= tol)
}

fn shot(name: &str, rgba: &[u8]) {
    if let Ok(dir) = std::env::var("SES_WGPU_SHOTS") {
        let mut ppm = format!("P6 {} {} 255\n", SIZE.0, SIZE.1).into_bytes();
        for p in rgba.chunks(4) {
            ppm.extend_from_slice(&p[..3]);
        }
        std::fs::write(format!("{dir}/{name}.ppm"), ppm).unwrap();
    }
}

#[test]
fn three_suites_stacked_then_one_flat() {
    let Some(mut gpu) = gpu() else { return };
    let (scene, _) = job();
    assert_eq!(scene.planes.len(), 3);
    if let Ok(dir) = std::env::var("SES_WGPU_SHOTS") {
        let json = serde_json::to_string(&scene).unwrap();
        std::fs::write(format!("{dir}/graph-scene.json"), json).unwrap();
    }
    let mut eye = Eye::new([SIZE.0 as f64, SIZE.1 as f64]);
    eye.fit_scene(&scene);
    let drawing = draw(&scene, &eye);
    gpu.set(&drawing);
    let rgba = gpu.render_rgba(SIZE, &eye, palette::BACKGROUND);
    shot("graph-stacked", &rgba);

    // The analysis card's title band is analysis's colour.
    let card = scene
        .cards
        .iter()
        .find(|c| c.title == "Header beam")
        .unwrap();
    let depth = scene.planes[card.plane].z;
    let band = eye.to_screen([card.rect.x + 40.0, card.rect.y + 4.0], depth);
    assert!(
        near(px(&rgba, band), suite_color("analysis"), 6),
        "{:?}",
        px(&rgba, band)
    );
    // A corner just outside the rounded card is not the card.
    let corner = eye.to_screen([card.rect.x + 0.5, card.rect.y + 0.5], depth);
    assert!(!near(px(&rgba, corner), suite_color("analysis"), 6));
    // Far from everything is the background.
    assert!(near(
        px(&rgba, [3.0, SIZE.1 as f64 - 3.0]),
        palette::BACKGROUND,
        2
    ));
    // Threads cross between planes.
    assert!(drawing.segments.iter().any(|s| s.color == palette::THREAD));

    // Flat: only the planning plane, and its link to analysis is a portal.
    let planning = scene
        .planes
        .iter()
        .position(|p| p.label == "planning")
        .unwrap();
    eye.cut = Cut::Flat { plane: planning };
    eye.fit_scene(&scene);
    let flat = draw(&scene, &eye);
    gpu.set(&flat);
    let rgba = gpu.render_rgba(SIZE, &eye, palette::BACKGROUND);
    shot("graph-flat", &rgba);
    let portal = flat
        .overlay
        .iter()
        .find(|b| b.fill == palette::PORTAL)
        .expect("a portal");
    let at = eye.to_screen(
        [
            (portal.rect[0] + portal.rect[2] / 2.0) as f64,
            (portal.rect[1] + portal.rect[3] / 2.0) as f64,
        ],
        portal.depth as f64,
    );
    assert!(
        near(px(&rgba, at), palette::PORTAL, 6),
        "{:?}",
        px(&rgba, at)
    );
    assert_eq!(flat.hits.len(), 2);
}
