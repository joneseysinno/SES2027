//! `cargo run -p ses-plan-read --example texts -- set.pdf 1`: every text item.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&a[1]).unwrap();
    let s = ses_plan_read::read_page(&bytes, a[2].parse().unwrap()).unwrap();
    for t in &s.texts {
        println!("{:7.1} {:7.1} {:5.1} {:?}", t.at[0], t.at[1], t.size, t.text);
    }
}
