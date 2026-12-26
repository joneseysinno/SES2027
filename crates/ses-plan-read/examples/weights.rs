//! `cargo run -p ses-plan-read --example weights -- set.pdf 1`
//! Line weights and layers on one page.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&a[1]).unwrap();
    let s = ses_plan_read::read_page(&bytes, a[2].parse().unwrap()).unwrap();
    println!("{} strokes, {} texts, {} images, layers {:?}", s.strokes.len(), s.texts.len(), s.images.len(), s.layers().len());
    let mut w: std::collections::BTreeMap<i64, (usize, f64)> = Default::default();
    for st in &s.strokes {
        let e = w.entry((st.width * 100.0).round() as i64).or_default();
        e.0 += 1;
        for p in &st.pieces { for x in p.windows(2) { e.1 += ((x[1][0]-x[0][0]).powi(2)+(x[1][1]-x[0][1]).powi(2)).sqrt(); } }
    }
    for (k, (n, l)) in w { println!("w {:.2} pt: {n} strokes, {:.0} pt long", k as f64 / 100.0, l); }
    let t: Vec<_> = s.texts.iter().filter(|t| t.text.to_uppercase().contains("PLAN")).map(|t| (t.text.clone(), t.size)).collect();
    println!("plan texts {t:?}");
    let mut by: std::collections::BTreeMap<(String, i64), usize> = Default::default();
    for st in &s.strokes { *by.entry((st.layer.clone(), (st.width*100.0).round() as i64)).or_default() += 1; }
    for ((l, w), n) in by { println!("  {l:<30} {:.2} {n}", w as f64/100.0); }
}
