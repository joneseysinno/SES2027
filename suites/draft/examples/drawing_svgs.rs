//! Write every view of the starter drawing as SVG files:
//! `cargo run -p suite-draft --example drawing_svgs -- out_dir`
use suite_draft::drawing::{builtins, svg, views};

fn main() {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "drawing-svgs".into());
    std::fs::create_dir_all(&dir).unwrap();
    let d = builtins::sample_drawing();
    let m = d.resolve();
    let mut specs = vec![("iso".to_string(), views::ViewSpec::Iso)];
    for f in views::Face::ALL {
        specs.push((
            format!("elev-{}", f.label()),
            views::ViewSpec::Elevation {
                face: f,
                structural: false,
            },
        ));
    }
    for s in m.storeys(&d) {
        for (k, disc) in [
            ("s", views::Discipline::Structural),
            ("a", views::Discipline::Architectural),
        ] {
            specs.push((
                format!("plan-{}-{k}", s.name.replace(' ', "-")),
                views::ViewSpec::Plan {
                    storey: s.id.clone(),
                    discipline: disc,
                    reference: true,
                },
            ));
        }
    }
    for (name, spec) in specs {
        let sh = views::sheet(&d, &m, &spec).unwrap();
        std::fs::write(format!("{dir}/{name}.svg"), svg::to_svg(&sh, None)).unwrap();
    }
}
