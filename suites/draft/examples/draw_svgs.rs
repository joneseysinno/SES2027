//! Writes the drawing view's plans for the Rickert sample, one per storey,
//! with the north wall of the main floor picked (and its grip):
//! `cargo run -p suite-draft --example draw_svgs -- out/`.
use ses_criteria::geometry::Side;
use ses_criteria::parts::PartKind;
use suite_draft::tree::draw::{grips, plan, plan_svg, storeys};
use suite_draft::tree::rickert::rickert;

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let (s, t) = rickert();
    let r = t.solve(&s);
    let north = s
        .parts
        .iter()
        .find(|p| {
            matches!(
                p.kind,
                PartKind::Wall {
                    side: Side::North,
                    ..
                }
            )
        })
        .map(|p| p.id.clone())
        .unwrap_or_default();
    for st in storeys(&s, &r) {
        let v = plan(&t, &r, &st.id);
        let g = grips(&s, &r, &north);
        let svg = plan_svg(&v, Some(&north), &g);
        let name = st.id.trim_start_matches('@');
        std::fs::write(format!("{dir}/draw-{name}.svg"), svg).unwrap();
        println!("{} {} groups", st.label, v.groups.len());
    }
}
