//! `cargo run --release -p ses-plan-read --example scan_dump -- scan.pdf 1 [out.svg]`
//! Reads a page (CAD or scan) and prints what it found; writes the lines
//! it saw as an SVG when asked.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&a[1]).unwrap();
    let t = std::time::Instant::now();
    let (s, info) = ses_plan_read::read_page_any(&bytes, a[2].parse().unwrap()).unwrap();
    println!("read in {:?}; scan: {info:?}", t.elapsed());
    let mut count = std::collections::BTreeMap::new();
    for st in &s.strokes {
        *count.entry(st.layer.clone()).or_insert(0) += 1;
    }
    println!("{} x {} pt, strokes by layer {count:?}", s.width, s.height);
    let layers = if info.is_some() { ses_plan_read::Layers::scanned() } else { Default::default() };
    for v in ses_plan_read::plans(&s, &layers) {
        println!("\n{} ({}) outline {:.2} x {:.2} ft, origin {:?} pt {:?}", v.title, v.scale_text, v.outline.width(), v.outline.height(), v.origin_pt, v.notes);
        for w in &v.walls {
            println!("  {} {} {:>5.2}\" {:>6.2} ft  ({:.2},{:.2})-({:.2},{:.2}) {:?}", w.id, if w.exterior { "ext" } else { "int" }, w.thickness_in, w.length(), w.a[0], w.a[1], w.b[0], w.b[1], w.openings.iter().map(|o| format!("{:?} {:.2}@{:.2}", o.kind, o.width_ft, o.at_ft)).collect::<Vec<_>>());
        }
    }
    if let Some(out) = a.get(3) {
        let mut svg = format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {} {}' style='background:#fff'>", s.width, s.height);
        for st in &s.strokes {
            let c = match st.layer.as_str() { "SCAN-SOLID" => "#000", "SCAN-DASHED" => "#d00", _ => "#99a" };
            for p in &st.pieces {
                let pts: Vec<String> = p.iter().map(|q| format!("{:.1},{:.1}", q[0], s.height - q[1])).collect();
                svg.push_str(&format!("<polyline points='{}' fill='none' stroke='{c}' stroke-width='0.6'/>", pts.join(" ")));
            }
        }
        svg.push_str("</svg>");
        std::fs::write(out, svg).unwrap();
    }
}
