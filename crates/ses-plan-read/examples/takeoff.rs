//! `cargo run --release -p ses-plan-read --example takeoff -- set.pdf`
//! Prints every find on every plan view (CAD or scanned); `--json out.json`
//! writes the whole takeoff as JSON.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = std::time::Instant::now();
    let views = ses_plan_read::read_takeoff(&std::fs::read(&a[1]).unwrap()).unwrap();
    println!("{} views in {:?}", views.len(), t.elapsed());
    if a.get(2).map(String::as_str) == Some("--json") {
        std::fs::write(&a[3], serde_json::to_string(&views).unwrap()).unwrap();
    }
    for v in views {
        println!("\n{} {} [{:?}] {:.2} x {:.2} ft, {} lines {:?}", v.sheet, v.title, v.source, v.size[0], v.size[1], v.lines.len(), v.notes);
        for f in &v.finds {
            println!("  {:<7} {:<18} {:.2} {}", f.key, f.kind, f.confidence, f.why);
        }
    }
}
