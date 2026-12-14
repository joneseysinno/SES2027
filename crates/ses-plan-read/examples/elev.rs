//! Scratch: the elevations a PDF shows. `cargo run -p ses-plan-read --example elev -- set.pdf`
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&a[1]).unwrap();
    let all = ses_plan_read::read_all(&bytes).unwrap();
    let elevs: Vec<_> = all.iter().flat_map(ses_plan_read::elevations).collect();
    for r in ses_plan_read::roofs_seen(&elevs) { println!("seen {} {:.2}-{:.2} {}:12 {:.2}-{:.2} along {:?}", r.face, r.from, r.to, r.pitch, r.low, r.high, r.along); }
    for s in all {
        for e in ses_plan_read::elevations(&s) {
            println!("{} {} {} floors {:?} span {:?}", e.sheet, e.face, e.title, e.floors, e.span);
            for r in &e.roofs { println!("  roof x {:.2}-{:.2} {}:12 {} {:.2} to {:.2}", r.x0, r.x1, r.pitch, if r.up_right { "up-right" } else { "down-right" }, r.low, r.high); }
            for o in &e.openings { println!("  x {:.2}-{:.2} ({:.2} wide)  {:.2} to {:.2} ({:.2} tall)", o.x0, o.x1, o.width(), o.bottom, o.top, o.top - o.bottom); }
        }
    }
}
