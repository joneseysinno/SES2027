//! `cargo run --release -p ses-plan-read --example takeoff -- set.pdf`
//! Prints every find on every plan view (CAD or scanned); `--json out.json`
//! writes the whole takeoff as JSON.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = std::time::Instant::now();
    let set = ses_plan_read::read_set(&std::fs::read(&a[1]).unwrap()).unwrap();
    let views = set.views.clone();
    println!("{} views in {:?}", views.len(), t.elapsed());
    if a.get(2).map(String::as_str) == Some("--json") {
        std::fs::write(&a[3], serde_json::to_string(&set).unwrap()).unwrap();
    }
    for l in &set.facts.levels {
        println!("level {:<22} {:>8.3} ft  x{} {:?}", l.name, l.elev_ft, l.seen, l.sheets);
    }
    println!("pitches {:?}", set.facts.pitches);
    for n in &set.facts.notes {
        println!("note [{}{}] {} @ {:?} : {}", n.about, if n.markup { ", markup" } else { "" }, n.sheet, n.elev_ft, n.text);
    }
    for v in views {
        println!("\n{} {} [{:?}] {:.2} x {:.2} ft at {:?}, {} lines {:?}", v.sheet, v.title, v.source, v.size[0], v.size[1], v.offset, v.lines.len(), v.notes);
        for f in &v.finds {
            println!("  {:<7} {:<18} {:.2} {}", f.key, f.kind, f.confidence, f.why);
        }
    }
}
