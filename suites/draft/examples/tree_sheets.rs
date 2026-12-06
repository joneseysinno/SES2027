//! Writes the Rickert sheet set from the relational tree:
//! `cargo run -p suite-draft --example tree_sheets -- out_dir`.
use suite_draft::tree::{rickert::rickert, sheet::sheet_set, svg::page_svg};

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let (s, t) = rickert();
    let r = t.solve(&s);
    for f in &r.flags {
        eprintln!("flag {}: {}", f.node, f.text);
    }
    let mut pages = sheet_set(&t, &r, "Rickert Residence");
    for p in &mut pages {
        p.subtitle = "PARCEL #32-10-000-0005 \u{b7} LAKETOWN, UTAH".into();
        let path = format!("{dir}/{}.svg", p.number);
        std::fs::write(&path, page_svg(p, None)).unwrap();
        println!("{path}");
    }
}
