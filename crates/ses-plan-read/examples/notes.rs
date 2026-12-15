//! `cargo run -p ses-plan-read --example notes -- set.pdf`: the set's general
//! notes and what they say things are built of.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&a[1]).unwrap();
    let mut all = Vec::new();
    for p in 1..=200u32 {
        let Ok(s) = ses_plan_read::read_page(&bytes, p) else { break };
        all.extend(ses_plan_read::notes::general_notes(&s));
    }
    if a.len() > 2 { labels(&bytes); return; }
    println!("{} notes", all.len());
    for (i, x) in ses_plan_read::notes::assemblies(&all) {
        let n = &all[i];
        println!("p{} [{}] {}. {:?} {:?}\n    {}", n.page, n.heading, n.number, x.scope, x.values, n.text.chars().take(160).collect::<String>());
    }
}
// Labels on the plans, by view (run with a second argument).
#[allow(dead_code)]
fn labels(bytes: &[u8]) {
    let set = ses_plan_read::read_set(bytes).unwrap();
    for v in &set.views {
        println!("{} {}", v.sheet, v.title);
        for l in &v.labels {
            println!("   ({:.1},{:.1}) {:?} {:?} {}", l.at[0], l.at[1], l.assembly.scope, l.assembly.values, l.text);
        }
    }
}
