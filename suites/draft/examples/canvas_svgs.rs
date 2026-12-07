//! Writes the node editor canvas for the Rickert sample (building scope,
//! inside the main floor, inside the main roof) as SVG:
//! `cargo run -p suite-draft --example canvas_svgs -- out/`.
use suite_draft::tree::canvas::{BUILDING, EditorView, canvas_svg};
use suite_draft::tree::rickert::rickert;
use suite_draft::tree::{DetailNode, Region, RegionKind, Rel, ValueNode};

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let (s, mut t) = rickert();
    t.regions.push(Region {
        id: "d1".into(),
        name: "Diaphragm D1".into(),
        kind: RegionKind::Diaphragm,
        members: vec![
            "floor1.sheathing".into(),
            "floor1.rimS".into(),
            "floor1.rimN".into(),
            "floor1.rimW".into(),
            "floor1.rimE".into(),
        ],
        parent: String::new(),
    });
    t.regions.push(Region {
        id: "lat".into(),
        name: "Lateral system".into(),
        kind: RegionKind::Lateral,
        members: vec![
            "roof1".into(),
            "floor2".into(),
            "floor1".into(),
            "wall1".into(),
            "wall2".into(),
            "wall3".into(),
            "wall4".into(),
        ],
        parent: String::new(),
    });
    t.values.push(ValueNode {
        id: "floor1.depth_fn".into(),
        name: "F1 depth".into(),
        parent: "floor1".into(),
        formula: "floor1.joists1.d + floor1.sheathing.d".into(),
    });
    // A hanger where the first joist bay meets what it runs to.
    if let Some(l) = t
        .links
        .iter()
        .find(|l| l.node == "floor1.joists1" && matches!(l.rel, Rel::Between { .. }))
    {
        let to = l.rel.faces()[1].node.clone();
        t.details.push(DetailNode {
            id: "floor1.hanger1".into(),
            name: String::new(),
            parent: "floor1".into(),
            key: "hanger-face-mount".into(),
            at: vec!["floor1.joists1".into(), to],
            fastener: String::new(),
        });
    }
    let r = t.solve(&s);
    for scope in [BUILDING, "floor1", "roof1"] {
        let c = t.canvas(&s, &r, scope, &EditorView::default());
        let svg = canvas_svg(
            &c,
            if scope == "floor1" {
                Some("floor1.joists1")
            } else {
                None
            },
        );
        // Standalone files need a size.
        let svg = svg.replacen(
            "<svg ",
            &format!(
                r#"<svg width="{:.0}" height="{:.0}" viewBox="-20 0 {:.0} {:.0}" "#,
                c.width + 40.0,
                c.height,
                c.width + 40.0,
                c.height
            ),
            1,
        );
        let path = format!("{dir}/canvas-{scope}.svg");
        std::fs::write(&path, svg).unwrap();
        println!(
            "{path} {} nodes {} edges {} hubs {} regions",
            c.nodes.len(),
            c.edges.len(),
            c.hubs.len(),
            c.regions.len()
        );
    }
}
