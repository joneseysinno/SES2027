//! Dump a page's segments as JSON lines: layer, width, ax, ay, bx, by.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let s = ses_plan_read::read_page(&std::fs::read(&a[1]).unwrap(), a[2].parse().unwrap()).unwrap();
    for (p, q, st) in s.segments(|_| true) {
        println!("[{:?},{},{},{},{},{}]", st.layer, st.width, p[0], p[1], q[0], q[1]);
    }
}
