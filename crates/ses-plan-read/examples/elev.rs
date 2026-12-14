//! Scratch: the elevations a PDF shows. `cargo run -p ses-plan-read --example elev -- set.pdf`
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&a[1]).unwrap();
    for s in ses_plan_read::read_all(&bytes).unwrap() {
        for e in ses_plan_read::elevations(&s) {
            println!("{} {} {} floors {:?}", e.sheet, e.face, e.title, e.floors);
            for o in &e.openings { println!("  x {:.2}-{:.2} ({:.2} wide)  {:.2} to {:.2} ({:.2} tall)", o.x0, o.x1, o.width(), o.bottom, o.top, o.top - o.bottom); }
        }
    }
}
