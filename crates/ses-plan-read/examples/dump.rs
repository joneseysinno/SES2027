//! `cargo run -p ses-plan-read --example dump -- set.pdf 1`
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&a[1]).unwrap();
    let s = ses_plan_read::read_page(&bytes, a[2].parse().unwrap()).unwrap();
    println!("sheet {:?}", s.number());
    println!("{} x {} pt, {} strokes, {} texts, layers {:?}", s.width, s.height, s.strokes.len(), s.texts.len(), s.layers());
    for v in ses_plan_read::plans(&s, &Default::default()) {
        println!("\n{} ({}) outline {:.2} x {:.2} ft, origin {:?} pt {:?}", v.title, v.scale_text, v.outline.width(), v.outline.height(), v.origin_pt, v.notes);
        for w in &v.walls {
            println!("  {} {} {:>5.2}\" {:>6.2} ft  ({:.2},{:.2})-({:.2},{:.2}) {:?}", w.id, if w.exterior { "ext" } else { "int" }, w.thickness_in, w.length(), w.a[0], w.a[1], w.b[0], w.b[1], w.openings.iter().map(|o| format!("{:?} {:.2}@{:.2}", o.kind, o.width_ft, o.at_ft)).collect::<Vec<_>>());
        }
        for st in &v.stairs { println!("  stair {:.2},{:.2} - {:.2},{:.2}", st.x0, st.y0, st.x1, st.y1); }
    }
}
